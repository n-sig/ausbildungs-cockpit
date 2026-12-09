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
    let entry = ctx.file(path)?;
    if let Some(u) = BLOBS.with(|b| b.borrow().get(&entry.sha).cloned()) {
        return Some(u);
    }
    let bytes = ctx.read_file(path).await?;
    let url = crate::util::blob_url(&bytes, crate::util::mime_for(path))?;
    BLOBS.with(|b| b.borrow_mut().insert(entry.sha.clone(), url.clone()));
    Some(url)
}

#[component]
pub fn RepoImage(#[prop(into)] path: String, #[prop(optional, into)] class: String) -> impl IntoView {
    let ctx = ctx();
    let src = RwSignal::new(None::<String>);
    let p = path.clone();
    spawn_local(async move {
        if let Some(u) = repo_blob_url(ctx, &p).await {
            src.set(Some(u));
        }
    });
    let alt = path.rsplit('/').next().unwrap_or("").to_string();
    view! {
        {move || match src.get() {
            Some(u) => view! { <img src=u alt=alt.clone() class=class.clone() loading="lazy"/> }.into_any(),
            None => view! { <div class=format!("img-loading {}", class)>"🖼"</div> }.into_any(),
        }}
    }
}

// ---------------------------------------------------------------------------
// Markdown
// ---------------------------------------------------------------------------

/// Zeigt Markdown an. Bilder aus dem Repository werden nachgeladen, Links
/// oeffnen sich in einem neuen Fenster.
#[component]
pub fn Markdown(#[prop(into)] text: Signal<String>, #[prop(optional, into)] base: String) -> impl IntoView {
    let ctx = ctx();
    let node = NodeRef::<html::Div>::new();
    let b = base.clone();
    let html = Memo::new(move |_| crate::md::render(&text.get(), &b));
    Effect::new(move |_| {
        html.track();
        let Some(div) = node.get() else { return };
        // nach dem Einsetzen: Bilder laden
        if let Ok(list) = div.query_selector_all("img[data-repo]") {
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
    });
    let on_click = move |ev: web_sys::MouseEvent| {
        let Some(t) = ev.target() else { return };
        let Ok(el) = t.dyn_into::<web_sys::Element>() else { return };
        let Ok(Some(a)) = el.closest("a") else { return };
        let href = a.get_attribute("href").unwrap_or_default();
        ev.prevent_default();
        if href.starts_with("http://") || href.starts_with("https://") || href.starts_with("mailto:") {
            crate::util::open_url(&href);
        }
    };
    view! { <div class="md" node_ref=node inner_html=move || html.get() on:click=on_click></div> }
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
