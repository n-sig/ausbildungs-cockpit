//! Wiederverwendbare Bausteine: Code-Editor, Markdown-Anzeige, Bilder aus dem Repo.

use crate::state::{ctx, Ctx};
use leptos::html;
use leptos::prelude::*;
use leptos::task::spawn_local;
use std::cell::RefCell;
use std::collections::HashMap;
use wasm_bindgen::JsCast;

// ---------------------------------------------------------------------------
// Blob-URLs fuer Dateien aus dem Repository (Bilder, Audio, PDF)
// ---------------------------------------------------------------------------

thread_local! {
    static BLOBS: RefCell<HashMap<String, String>> = RefCell::new(HashMap::new());
}

/// Blob-URL fuer eine Datei im Repository (zwischengespeichert pro sha).
pub async fn repo_blob_url(ctx: Ctx, path: &str) -> Option<String> {
    blob_url_for(ctx, path, false).await
}

/// Wie `repo_blob_url`, aber ohne Fehlermeldung (fuer Vorschaubilder in Listen).
pub async fn repo_blob_url_quiet(ctx: Ctx, path: &str) -> Option<String> {
    blob_url_for(ctx, path, true).await
}

/// Adresse eines Inhalts merken, den das Cockpit selbst hochgeladen hat (Vorschau ohne neuen Download)
pub fn remember_blob(sha: &str, url: &str) {
    BLOBS.with(|b| b.borrow_mut().insert(sha.to_string(), url.to_string()));
}

async fn blob_url_for(ctx: Ctx, path: &str, quiet: bool) -> Option<String> {
    let entry = ctx.file(path)?;
    if let Some(u) = BLOBS.with(|b| b.borrow().get(&entry.sha).cloned()) {
        return Some(u);
    }
    let bytes = if quiet { ctx.read_file_quiet(path).await? } else { ctx.read_file(path).await? };
    let url = crate::util::blob_url(&bytes, crate::util::mime_for(path))?;
    BLOBS.with(|b| b.borrow_mut().insert(entry.sha.clone(), url.clone()));
    Some(url)
}

// ---------------------------------------------------------------------------
// Markdown
// ---------------------------------------------------------------------------

/// Zeigt Markdown an. Bilder aus dem Repository werden nachgeladen. Webadressen
/// oeffnen sich in einem neuen Fenster, Links auf Dateien im Repository im Cockpit.
#[component]
pub fn Markdown(
    #[prop(into)] text: Signal<String>,
    #[prop(optional, into)] base: String,
    /// nur Webadressen oeffnen und keine Bilder aus dem Repository laden (Release-Notizen)
    #[prop(optional)]
    web_only: bool,
) -> impl IntoView {
    let ctx = ctx();
    let node = NodeRef::<html::Div>::new();
    let b = base.clone();
    let base_dir = StoredValue::new(base);
    let html = Memo::new(move |_| crate::md::render(&text.get(), &b));
    Effect::new(move |_| {
        html.track();
        let Some(div) = node.get() else { return };
        // nach dem Einsetzen: Bilder aus dem Repository laden (nicht in den Release-Notizen)
        let list = if web_only { None } else { div.query_selector_all("img[data-repo]").ok() };
        if let Some(list) = list {
            for i in 0..list.length() {
                let Some(n) = list.item(i) else { continue };
                let Ok(img) = n.dyn_into::<web_sys::Element>() else { continue };
                let Some(path) = img.get_attribute("data-repo") else { continue };
                let _ = img.remove_attribute("data-repo");
                spawn_local(async move {
                    match repo_blob_url(ctx, &path).await {
                        Some(u) => {
                            let _ = img.set_attribute("src", &u);
                        }
                        None => {
                            let _ = img.set_attribute("alt", &format!("Bild nicht gefunden: {}", path));
                        }
                    }
                });
            }
        }
        // Link aus einer anderen Notiz mit Sprungmarke: jetzt, wo der Text steht, anspringen.
        // Nur die Notiz-Anzeige aus dem Ordner des Ziels nimmt die Marke, und nur wenn das Ziel offen ist.
        if !web_only {
            let dir = base_dir.get_value();
            let mine = PENDING_ANCHOR.with(|p| {
                let mut p = p.borrow_mut();
                let open = crate::ui::notes::current_path();
                let ok = p.as_ref().is_some_and(|(path, _)| crate::md::takes_anchor(path, &dir, open.as_deref()));
                if ok {
                    p.take()
                } else {
                    None
                }
            });
            if let Some((path, frag)) = mine {
                let name = format!("„{}“", path.rsplit('/').next().unwrap_or(&path));
                set_timeout(
                    move || {
                        // inzwischen eine andere Notiz gewaehlt: still bleiben
                        if node.try_get_untracked().flatten().is_some() {
                            jump(ctx, node, &frag, &name);
                        }
                    },
                    std::time::Duration::ZERO,
                );
            }
        }
    });
    // Links nie vom Browser oeffnen lassen: Webadressen in einem neuen Fenster,
    // Dateien aus dem Repository im Cockpit selbst.
    let follow = move |ev: &web_sys::MouseEvent| {
        use crate::md::LinkTarget;
        let Some(t) = ev.target() else { return };
        let Ok(el) = t.dyn_into::<web_sys::Element>() else { return };
        let Ok(Some(a)) = el.closest("a") else { return };
        ev.prevent_default();
        let href = a.get_attribute("href").unwrap_or_default();
        let target = crate::md::link_target(&base_dir.get_value(), &href);
        if web_only && !matches!(target, LinkTarget::Web(_)) {
            return;
        }
        match target {
            LinkTarget::Web(u) => crate::util::open_url(&u),
            LinkTarget::Anchor(frag) => jump(ctx, node, &frag, "dieser Notiz"),
            LinkTarget::Repo(path, frag) => open_repo_link(ctx, node, &path, frag),
            LinkTarget::Blocked => ctx.toast(
                "warn",
                "Diesem Link folgt das Cockpit nicht. Es öffnet nur Webadressen und Dateien aus deinem Repository, keine Windows- oder Netzwerkpfade.",
            ),
            LinkTarget::Outside => {
                ctx.toast("warn", format!("Der Link zeigt aus deinem Repository heraus: {}", crate::md::readable_href(&href)))
            }
        }
    };
    let on_click = move |ev: web_sys::MouseEvent| follow(&ev);
    // Mittelklick: sonst oeffnet der Browser den relativen Link als Seite des Cockpits
    let on_aux = move |ev: web_sys::MouseEvent| {
        if ev.button() == 1 {
            follow(&ev);
        }
    };
    view! { <div class="md" node_ref=node inner_html=move || html.get() on:click=on_click on:auxclick=on_aux></div> }
}

thread_local! {
    /// Sprungmarke fuer die Notiz, die gerade ueber einen Link geoeffnet wird: (Pfad, Marke)
    static PENDING_ANCHOR: RefCell<Option<(String, String)>> = const { RefCell::new(None) };
}

/// Beim Wechsel in den Notizen: eine vorgemerkte Sprungmarke fuer eine andere Datei verwerfen.
pub fn keep_anchor_only_for(path: Option<&str>) {
    PENDING_ANCHOR.with(|p| {
        let mut p = p.borrow_mut();
        if p.as_ref().map(|(q, _)| q.as_str()) != path {
            *p = None;
        }
    });
}

fn scroll_top() {
    crate::util::window().scroll_to_with_x_and_y(0.0, 0.0);
}

/// Zur Sprungmarke springen. Leer oder "#top" ohne passende Ueberschrift: an den Anfang, wie im Browser.
fn jump(ctx: Ctx, node: NodeRef<html::Div>, frag: &str, wo: &str) {
    if frag.is_empty() {
        scroll_top();
    } else if !scroll_to_heading(node, frag) {
        if frag.eq_ignore_ascii_case("top") {
            scroll_top();
        } else {
            ctx.toast("info", format!("Die Überschrift „#{}“ gibt es in {} nicht.", frag, wo));
        }
    }
}

/// Zur Ueberschrift mit dieser Sprungmarke scrollen (Zaehlung wie auf GitHub).
fn scroll_to_heading(node: NodeRef<html::Div>, frag: &str) -> bool {
    // try_: die Anzeige kann inzwischen weg sein (Klick auf eine andere Notiz)
    let Some(div) = node.try_get_untracked().flatten() else { return false };
    let Ok(list) = div.query_selector_all("h1, h2, h3, h4, h5, h6") else { return false };
    let want = frag.trim().to_lowercase();
    let mut seen: HashMap<String, usize> = HashMap::new();
    for i in 0..list.length() {
        let Some(n) = list.item(i) else { continue };
        let slug = crate::md::heading_slug(&n.text_content().unwrap_or_default());
        let count = seen.entry(slug.clone()).or_insert(0);
        let id = if *count == 0 { slug } else { format!("{}-{}", slug, count) };
        *count += 1;
        if id == want {
            // Abstand zur festen Kopfleiste kommt aus scroll-margin-top (style.css).
            // Nur senkrecht: scrollIntoView schiebt eine zu breite Seite sonst auch zur Seite.
            if let Ok(el) = n.dyn_into::<web_sys::Element>() {
                let w = crate::util::window();
                let x = w.scroll_x().unwrap_or(0.0);
                el.scroll_into_view();
                w.scroll_to_with_x_and_y(x, w.scroll_y().unwrap_or(0.0));
            }
            return true;
        }
    }
    false
}

fn open_week(ctx: Ctx, y: i32, kw: u32) {
    ctx.select_week(y, kw);
    ctx.tab.set(crate::state::Tab::Woche);
    scroll_top();
}

/// Verlinkte Datei aus dem Repository oeffnen: Wochen im Berichtsheft, alles andere in den Notizen.
fn open_repo_link(ctx: Ctx, node: NodeRef<html::Div>, path: &str, frag: String) {
    if path.is_empty() {
        ctx.toast("info", "Der Link zeigt auf dein ganzes Repository, nicht auf eine Datei.");
        return;
    }
    let lower = path.to_lowercase();
    // genau so geschrieben, sonst eindeutig ohne Gross-/Kleinschreibung (Links aus Windows)
    let hit = ctx.file(path).map(|e| e.path).or_else(|| {
        ctx.files.with_untracked(|f| {
            let mut it = f.iter().filter(|e| e.path.to_lowercase() == lower);
            match (it.next(), it.next()) {
                (Some(e), None) => Some(e.path.clone()),
                _ => None,
            }
        })
    });
    let start = ctx.start_date();
    let Some(p) = hit else {
        // Woche ohne Datei: das Berichtsheft zeigt sie trotzdem (leer)
        if let Some((y, kw)) = crate::week::parse_week_path(path, start) {
            open_week(ctx, y, kw);
            return;
        }
        let dir = format!("{}/", lower.trim_end_matches('/'));
        if ctx.files.with_untracked(|f| f.iter().any(|e| e.path.to_lowercase().starts_with(&dir))) {
            ctx.toast("info", format!("„{}“ ist ein Ordner. Wähle eine Datei daraus in der Liste.", path));
        } else if !ctx.files_loaded.get_untracked() {
            ctx.toast("info", "Die Dateiliste lädt noch. Klick gleich noch einmal.");
        } else {
            ctx.toast("warn", format!("Die verlinkte Datei gibt es nicht (mehr): {}", path));
        }
        return;
    };
    if let Some((y, kw)) = crate::week::parse_week_path(&p, start) {
        open_week(ctx, y, kw);
    } else if crate::ui::notes::is_note(&p) {
        if crate::ui::notes::current_path().as_deref() == Some(p.as_str()) {
            // Verweis auf die Notiz, die gerade offen ist
            jump(ctx, node, &frag, "dieser Notiz");
            return;
        }
        // Sprungmarken gibt es nur in Markdown-Notizen (nicht z. B. skript.pdf#page=5)
        let md = p.to_lowercase().ends_with(".md");
        PENDING_ANCHOR.with(|x| *x.borrow_mut() = (md && !frag.is_empty()).then(|| (p.clone(), frag)));
        crate::ui::notes::open_path(p.clone());
        if crate::ui::notes::current_path().as_deref() != Some(p.as_str()) {
            // Wechsel abgebrochen (ungespeicherte Aenderungen behalten): Marke verwerfen
            keep_anchor_only_for(None);
            return;
        }
        ctx.tab.set(crate::state::Tab::Notizen);
        scroll_top();
    } else {
        ctx.toast("info", format!("„{}“ zeigt das Cockpit nicht an.", p));
    }
}

/// Code-Block mit Hervorhebung (Python oder Pseudocode).
#[component]
pub fn CodeBlock(#[prop(into)] code: String, #[prop(into)] lang: String) -> impl IntoView {
    let html = crate::md::highlight(&code, &lang);
    let badge = if lang == "pseudo" { "Pseudocode" } else { "Python" };
    view! {
        <div class="codewrap">
            <span class="lang-badge">{badge}</span>
            <pre class="code"><code inner_html=html></code></pre>
        </div>
    }
}

// ---------------------------------------------------------------------------
// Code-Editor (Textfeld mit Einrueckhilfe)
// ---------------------------------------------------------------------------

fn splice(ta: &web_sys::HtmlTextAreaElement, start: u32, end: u32, insert: &str, caret: u32) -> String {
    let v = ta.value();
    let chars: Vec<u16> = v.encode_utf16().collect();
    let s = (start as usize).min(chars.len());
    let e = (end as usize).min(chars.len()).max(s);
    let mut out: Vec<u16> = chars[..s].to_vec();
    out.extend(insert.encode_utf16());
    out.extend_from_slice(&chars[e..]);
    let nv = String::from_utf16_lossy(&out);
    ta.set_value(&nv);
    let _ = ta.set_selection_range(caret, caret);
    nv
}

/// Einfacher Editor: Tab = 4 Leerzeichen, Enter uebernimmt die Einrueckung
/// (nach ":" eine Stufe mehr), Strg+Enter fuehrt aus.
#[component]
pub fn CodeEditor(
    code: RwSignal<String>,
    #[prop(optional)] on_run: Option<Callback<()>>,
    #[prop(default = 8)] rows: u32,
) -> impl IntoView {
    let node = NodeRef::<html::Textarea>::new();
    let initial = code.get_untracked();
    // Wenn der Code von aussen ersetzt wird (Loesung zeigen, Zuruecksetzen)
    Effect::new(move |_| {
        let c = code.get();
        if let Some(ta) = node.get() {
            if ta.value() != c {
                ta.set_value(&c);
            }
        }
    });
    let on_key = move |ev: web_sys::KeyboardEvent| {
        let Some(ta) = node.get() else { return };
        let start = ta.selection_start().ok().flatten().unwrap_or(0);
        let end = ta.selection_end().ok().flatten().unwrap_or(start);
        let key = ev.key();
        if key == "Enter" && (ev.ctrl_key() || ev.meta_key()) {
            ev.prevent_default();
            if let Some(cb) = on_run {
                cb.run(());
            }
            return;
        }
        if key == "Tab" && !ev.shift_key() {
            ev.prevent_default();
            let nv = splice(&ta, start, end, "    ", start + 4);
            code.set(nv);
            return;
        }
        if key == "Tab" && ev.shift_key() {
            ev.prevent_default();
            // Zeile um 4 Leerzeichen ausruecken
            let v: Vec<u16> = ta.value().encode_utf16().collect();
            let mut ls = start as usize;
            while ls > 0 && v[ls - 1] != b'\n' as u16 {
                ls -= 1;
            }
            let mut n = 0;
            while n < 4 && ls + n < v.len() && v[ls + n] == b' ' as u16 {
                n += 1;
            }
            if n > 0 {
                let caret = (start as usize).saturating_sub(n).max(ls) as u32;
                let nv = splice(&ta, ls as u32, (ls + n) as u32, "", caret);
                code.set(nv);
            }
            return;
        }
        if key == "Enter" {
            ev.prevent_default();
            let v: Vec<u16> = ta.value().encode_utf16().collect();
            let s = (start as usize).min(v.len());
            let mut ls = s;
            while ls > 0 && v[ls - 1] != b'\n' as u16 {
                ls -= 1;
            }
            let line = String::from_utf16_lossy(&v[ls..s]);
            let indent: String = line.chars().take_while(|c| *c == ' ').collect();
            let extra = if line.trim_end().ends_with(':') { "    " } else { "" };
            let ins = format!("\n{}{}", indent, extra);
            let caret = start + ins.encode_utf16().count() as u32;
            let nv = splice(&ta, start, end, &ins, caret);
            code.set(nv);
        }
    };
    view! {
        <textarea
            class="editor"
            node_ref=node
            rows=rows
            spellcheck="false"
            autocomplete="off"
            autocapitalize="off"
            prop:value=initial
            on:input=move |ev| code.set(event_target_value(&ev))
            on:keydown=on_key
        ></textarea>
    }
}

// ---------------------------------------------------------------------------
// Mitwachsende Textfelder
// ---------------------------------------------------------------------------

/// Hoehe eines Textfelds an den Inhalt anpassen, wo der Browser
/// `field-sizing: content` nicht kennt (z. B. Safari auf dem iPhone).
pub fn autosize(el: &web_sys::HtmlTextAreaElement) {
    let native = crate::util::window()
        .get_computed_style(el)
        .ok()
        .flatten()
        .and_then(|cs| cs.get_property_value("field-sizing").ok())
        .is_some_and(|v| v == "content");
    // Der Browser misst selbst, oder das Feld ist leer (dann gilt die Hoehe aus dem CSS; ein
    // leeres Neu-Feld hat dort `field-sizing: fixed`, damit der Platzhalter es nicht vergroessert).
    // Eine frueher gesetzte Hoehe muss weg, sonst ueberstimmt sie `field-sizing: content`.
    if native || el.value().is_empty() {
        let _ = web_sys::HtmlElement::style(el).remove_property("height");
        return;
    }
    // versteckt (Notizen oder Lernen offen) oder nicht mehr im Dokument: nichts zu
    // messen, das Feld bekaeme sonst die Hoehe 0. Gemessen wird beim Anzeigen (`autosize_all`).
    if el.client_width() == 0 {
        return;
    }
    // `height: auto` laesst die Seite kurz schrumpfen. Steht sie unten, kappt der Browser
    // dabei die Scrollposition, und die Seite sprang bei jedem Tastendruck nach oben.
    // Deshalb die Scrollpositionen merken und danach zuruecksetzen.
    let mut scrolled = vec![];
    let mut up = el.parent_element();
    while let Some(p) = up {
        if p.scroll_top() != 0 {
            scrolled.push((p.clone(), p.scroll_top()));
        }
        up = p.parent_element();
    }
    let st = web_sys::HtmlElement::style(el);
    // ohne Scrollbalken messen, sonst ist das Feld beim Messen schmaler
    let _ = st.set_property("overflow-y", "hidden");
    let _ = st.set_property("height", "auto");
    let border = el.offset_height() - el.client_height();
    // 1 px Luft, damit ein gerundetes scrollHeight keinen Scrollbalken erzeugt
    let _ = st.set_property("height", &format!("{}px", el.scroll_height() + border + 1));
    let _ = st.remove_property("overflow-y");
    for (p, top) in scrolled {
        if p.scroll_top() != top {
            p.set_scroll_top(top);
        }
    }
}

/// Alle sichtbaren mitwachsenden Felder neu messen (nach Groessenaenderung oder wenn
/// ein Bereich wieder sichtbar wird). Mit `field-sizing: content` passiert nichts.
pub fn autosize_all(selector: &str) {
    let Ok(list) = crate::util::document().query_selector_all(selector) else { return };
    for i in 0..list.length() {
        if let Some(el) = list.item(i).and_then(|n| n.dyn_into::<web_sys::HtmlTextAreaElement>().ok()) {
            autosize(&el);
        }
    }
}

// ---------------------------------------------------------------------------
// Zwischenablage
// ---------------------------------------------------------------------------

pub fn clipboard_image(ev: &web_sys::ClipboardEvent) -> Option<web_sys::File> {
    let dt = ev.clipboard_data()?;
    let items = dt.items();
    for i in 0..items.length() {
        let item = items.get(i)?;
        if item.kind() == "file" && item.type_().starts_with("image/") {
            return item.get_as_file().ok().flatten();
        }
    }
    None
}

pub async fn file_bytes(file: &web_sys::File) -> Option<Vec<u8>> {
    let buf = wasm_bindgen_futures::JsFuture::from(file.array_buffer()).await.ok()?;
    Some(js_sys::Uint8Array::new(&buf).to_vec())
}
