//! Markdown -> sicheres HTML und eine kleine Syntax-Hervorhebung.
//! Rohes HTML aus Notizen wird nie ausgefuehrt, sondern als Text gezeigt.

use crate::util::escape_html;
use pulldown_cmark::{CodeBlockKind, CowStr, Event, LinkType, Options, Parser, Tag, TagEnd};

/// `base_dir`: Ordner der Notiz, damit relative Bildpfade aufgeloest werden.
pub fn render(text: &str, base_dir: &str) -> String {
    let mut opts = Options::empty();
    opts.insert(Options::ENABLE_TABLES);
    opts.insert(Options::ENABLE_STRIKETHROUGH);
    opts.insert(Options::ENABLE_TASKLISTS);
    let parser = Parser::new_ext(text, opts);

    let mut out_events: Vec<Event> = Vec::new();
    let mut code_lang: Option<String> = None;
    let mut code_buf = String::new();
    let mut img: Option<(String, String)> = None; // (src, alt)

    for ev in parser {
        if let Some((_, alt)) = img.as_mut() {
            match ev {
                Event::Text(t) | Event::Code(t) => {
                    alt.push_str(&t);
                    continue;
                }
                Event::End(TagEnd::Image) => {
                    let (src, alt) = img.take().unwrap();
                    out_events.push(Event::Html(CowStr::from(image_html(&src, &alt, base_dir))));
                    continue;
                }
                _ => continue,
            }
        }
        if code_lang.is_some() {
            match ev {
                Event::Text(t) => {
                    code_buf.push_str(&t);
                    continue;
                }
                Event::End(TagEnd::CodeBlock) => {
                    let lang = code_lang.take().unwrap_or_default();
                    let html = format!(
                        "<pre class=\"code\"><code>{}</code></pre>",
                        highlight(code_buf.trim_end_matches('\n'), &lang)
                    );
                    code_buf.clear();
                    out_events.push(Event::Html(CowStr::from(html)));
                    continue;
                }
                _ => continue,
            }
        }
        match ev {
            Event::Start(Tag::CodeBlock(kind)) => {
                code_lang = Some(match kind {
                    CodeBlockKind::Fenced(l) => l.to_string(),
                    CodeBlockKind::Indented => String::new(),
                });
            }
            Event::Start(Tag::Image { dest_url, .. }) => {
                img = Some((dest_url.to_string(), String::new()));
            }
            Event::Start(Tag::Link { link_type, dest_url, title, id }) => {
                // E-Mail-Autolinks (<name@host>) bekommen erst danach ein "mailto:" davor
                let safe = if link_type == LinkType::Email { dest_url.to_string() } else { safe_href(&dest_url) };
                out_events.push(Event::Start(Tag::Link { link_type, dest_url: CowStr::from(safe), title, id }));
            }
            Event::Html(h) | Event::InlineHtml(h) => out_events.push(Event::Text(h)),
            other => out_events.push(other),
        }
    }
    let mut html = String::new();
    pulldown_cmark::html::push_html(&mut html, out_events.into_iter());
    html
}

fn safe_href(url: &str) -> String {
    let l = url.trim().to_lowercase();
    if l.starts_with("http://") || l.starts_with("https://") || l.starts_with("mailto:") || l.starts_with('#') {
        url.to_string()
    } else if scheme_like(&l) || l.starts_with("//") || l.starts_with("\\\\") || l.starts_with("/\\") || l.starts_with("\\/") {
        BLOCKED_HREF.into()
    } else {
        // relativer Link auf eine Datei im Repository - wird beim Klick behandelt
        url.to_string()
    }
}

/// Steht ein ':' vor dem ersten '/', '?' oder '#'? Dann kann der Browser ein Schema lesen
/// (javascript:, data:, C: ...); wir sperren vorsichtshalber jeden solchen Link.
/// Ein ':' weiter hinten gehoert zu Pfad oder Sprungmarke.
fn scheme_like(l: &str) -> bool {
    l.split(['/', '?', '#']).next().unwrap_or("").contains(':')
}

/// Relativen Pfad gegen den Ordner der Notiz aufloesen.
pub fn resolve(base_dir: &str, rel: &str) -> Option<String> {
    let rel = rel.split(['?', '#']).next().unwrap_or("");
    let rel = String::from(js_decode(rel));
    let mut parts: Vec<String> = if rel.starts_with('/') {
        vec![]
    } else {
        base_dir.split('/').filter(|s| !s.is_empty()).map(String::from).collect()
    };
    for seg in rel.split('/') {
        match seg {
            "" | "." => {}
            ".." => {
                parts.pop()?;
            }
            s => parts.push(s.to_string()),
        }
    }
    if parts.is_empty() {
        None
    } else {
        Some(parts.join("/"))
    }
}

/// So schreibt `render` Links, denen das Cockpit nie folgt (javascript:, data:, //host ...).
/// Mit ':', den heading_slug nie erzeugt: keine Ueberschrift hat diese Marke.
pub const BLOCKED_HREF: &str = "#cockpit:gesperrt";

/// Wohin ein Link in einer Notiz fuehrt (das `href`, wie `render` es geschrieben hat).
#[derive(Debug, PartialEq)]
pub enum LinkTarget {
    /// http(s) oder mailto: im Browser oeffnen
    Web(String),
    /// Sprungmarke in derselben Notiz, dekodiert und ohne '#' (leer = Anfang der Notiz)
    Anchor(String),
    /// Datei oder Ordner im Repository (leer = das ganze Repository) und die Sprungmarke dazu
    Repo(String, String),
    /// fremdes Schema, Windows- oder Netzwerkpfad: nie folgen
    Blocked,
    /// fuehrt aus dem Repository heraus
    Outside,
}

pub fn link_target(base_dir: &str, href: &str) -> LinkTarget {
    let h = href.trim();
    if h == BLOCKED_HREF {
        return LinkTarget::Blocked;
    }
    let l = h.to_lowercase();
    if l.starts_with("http://") || l.starts_with("https://") || l.starts_with("mailto:") {
        return LinkTarget::Web(h.to_string());
    }
    let (core, frag) = match h.split_once('#') {
        Some((c, f)) => (c, js_decode(f)),
        None => (h, String::new()),
    };
    let core = core.split('?').next().unwrap_or("");
    if core.is_empty() {
        return LinkTarget::Anchor(frag);
    }
    // erst dekodiert pruefen: render schreibt '\' als %5C, ':' kann als %3A kommen
    let d = js_decode(core);
    if scheme_like(&d) || d.contains('\\') || d.starts_with("//") {
        return LinkTarget::Blocked;
    }
    match resolve(base_dir, core) {
        Some(p) => LinkTarget::Repo(p, frag),
        // genau die oberste Ebene ("/", "../..") ist kein Ausbruch
        None if resolve(base_dir, &format!("{}/x", core.trim_end_matches('/'))).is_some() => LinkTarget::Repo(String::new(), frag),
        None => LinkTarget::Outside,
    }
}

/// Nimmt die Anzeige einer Notiz aus dem Ordner `view_dir` die vorgemerkte Sprungmarke fuer
/// `target`? Nur wenn sie aus dem Ordner des Ziels kommt und das Ziel in den Notizen offen ist
/// (es gibt immer nur eine Notiz-Anzeige; die Release-Notizen haben keinen Ordner).
pub fn takes_anchor(target: &str, view_dir: &str, open: Option<&str>) -> bool {
    target.rsplit_once('/').map(|(d, _)| d) == Some(view_dir) && open == Some(target)
}

/// Link so, wie man ihn lesen kann (%20 usw. dekodiert), fuer Hinweise.
pub fn readable_href(href: &str) -> String {
    js_decode(href.trim())
}

/// Sprungmarke einer Ueberschrift wie auf GitHub: klein, Leerzeichen werden zu '-',
/// andere Satzzeichen fallen weg. Gleiche Ueberschriften zaehlt der Aufrufer weiter (-1, -2, ...).
pub fn heading_slug(text: &str) -> String {
    text.to_lowercase()
        .chars()
        .filter_map(|c| match c {
            ' ' => Some('-'),
            '-' | '_' => Some(c),
            // kombinierende Akzente (zerlegtes ü) zaehlen wie auf GitHub mit
            c if c.is_alphanumeric() || ('\u{300}'..='\u{36f}').contains(&c) => Some(c),
            _ => None,
        })
        .collect()
}

fn js_decode(s: &str) -> String {
    // %20 usw. - ohne Browser-Abhaengigkeit, damit Tests nativ laufen
    let bytes = s.as_bytes();
    let hex = |b: u8| (b as char).to_digit(16).map(|d| d as u8);
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let (Some(a), Some(b)) = (hex(bytes[i + 1]), hex(bytes[i + 2])) {
                out.push(a * 16 + b);
                i += 3;
                continue;
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| s.to_string())
}

/// Weg von einem Ordner zu einer Datei, z. B. ("03_Betrieb_Notizen", "04_Bilder/a.png") -> "../04_Bilder/a.png".
pub fn relative_path(from_dir: &str, to: &str) -> String {
    let from: Vec<&str> = from_dir.split('/').filter(|s| !s.is_empty()).collect();
    let to: Vec<&str> = to.split('/').filter(|s| !s.is_empty()).collect();
    let common = from.iter().zip(to.iter()).take_while(|(a, b)| a == b).count().min(to.len().saturating_sub(1));
    let mut out = "../".repeat(from.len() - common);
    out.push_str(&to[common..].join("/"));
    out
}

/// Ziel fuer einen Markdown-Link: Leerzeichen und Klammern kodiert, damit der Link haelt.
pub fn md_dest(path: &str) -> String {
    let mut o = String::with_capacity(path.len());
    for c in path.chars() {
        match c {
            ' ' => o.push_str("%20"),
            '(' => o.push_str("%28"),
            ')' => o.push_str("%29"),
            '<' => o.push_str("%3C"),
            '>' => o.push_str("%3E"),
            '%' => o.push_str("%25"),
            '#' => o.push_str("%23"),
            '?' => o.push_str("%3F"),
            // anderer Leerraum (geschuetztes Leerzeichen …) und Steuerzeichen: kodiert, damit
            // jedes Programm den Link bis zum Ende liest
            c if c.is_whitespace() || c.is_control() => {
                let mut b = [0u8; 4];
                for x in c.encode_utf8(&mut b).bytes() {
                    o.push_str(&format!("%{:02X}", x));
                }
            }
            _ => o.push(c),
        }
    }
    o
}

/// Ziel in spitzen Klammern: nur was dort stoeren wuerde, kodieren.
fn angle_dest(path: &str) -> String {
    let mut o = String::with_capacity(path.len());
    for c in path.chars() {
        match c {
            '%' => o.push_str("%25"),
            '#' => o.push_str("%23"),
            '?' => o.push_str("%3F"),
            '<' => o.push_str("%3C"),
            '>' => o.push_str("%3E"),
            _ => o.push(c),
        }
    }
    o
}

fn link_opts() -> Options {
    let mut opts = Options::empty();
    opts.insert(Options::ENABLE_TABLES);
    opts.insert(Options::ENABLE_STRIKETHROUGH);
    opts.insert(Options::ENABLE_TASKLISTS);
    opts
}

/// Bereiche echter Links und Bilder, dazu Text und Code darin (dort ist `](` kein Linkziel).
fn link_ranges(text: &str) -> (Vec<std::ops::Range<usize>>, Vec<std::ops::Range<usize>>) {
    let (mut links, mut inner) = (vec![], vec![]);
    for (ev, r) in Parser::new_ext(text, link_opts()).into_offset_iter() {
        match ev {
            // Referenz-Links ("![r]") haben kein `](ziel)`
            Event::Start(Tag::Link { link_type: LinkType::Inline, .. }) | Event::Start(Tag::Image { link_type: LinkType::Inline, .. }) => links.push(r),
            Event::Text(_) | Event::Code(_) | Event::InlineHtml(_) | Event::Html(_) => inner.push(r),
            _ => {}
        }
    }
    (links, inner)
}

/// Verweise `](ziel)` auf `old_path` in einer Notiz auf `new_path` umstellen.
/// `note_dir`: Ordner der Notiz. Gibt den neuen Text nur zurueck, wenn sich etwas geaendert hat.
pub fn rewrite_links(text: &str, note_dir: &str, old_path: &str, new_path: &str) -> Option<String> {
    map_links(text, |dest| {
        (resolve(note_dir, dest).as_deref() == Some(old_path))
            .then(|| if dest.starts_with('/') { format!("/{}", new_path) } else { relative_path(note_dir, new_path) })
    })
}

/// Eine Notiz zieht von `old_path` nach `new_path` um: ihre eigenen relativen Verweise
/// so umstellen, dass sie weiter auf dieselben Dateien zeigen.
pub fn rebase_links(text: &str, old_path: &str, new_path: &str) -> Option<String> {
    let dir = |p: &str| p.rsplit_once('/').map(|(d, _)| d.to_string()).unwrap_or_default();
    let (old_dir, new_dir) = (dir(old_path), dir(new_path));
    map_links(text, |dest| {
        if dest.starts_with('/') {
            return None;
        }
        let p = resolve(&old_dir, dest)?;
        let p = if p == old_path { new_path.to_string() } else { p };
        Some(relative_path(&new_dir, &p))
    })
}

/// Alle Verweisziele `](ziel)` echter Links durchgehen; `f` bekommt das Ziel ohne `?`/`#`-Teil
/// und gibt bei Bedarf ein neues (unkodiertes) Ziel zurueck. Code, Linktexte, Titel und
/// Fliesstext bleiben unberuehrt.
fn map_links(text: &str, f: impl Fn(&str) -> Option<String>) -> Option<String> {
    let first = map_inline(text, &f);
    let second = map_refdefs(first.as_deref().unwrap_or(text), &f);
    second.or(first)
}

/// Neues Ziel fuer `dest` (ohne spitze Klammern) oder None, wenn es bleibt
fn new_dest(dest: &str, angle: bool, f: &impl Fn(&str) -> Option<String>) -> Option<String> {
    if dest.is_empty() || dest.contains(':') {
        return None;
    }
    let tail_start = dest.find(['?', '#']).unwrap_or(dest.len());
    // reine Sprungmarke (#abschnitt) zeigt auf die Notiz selbst
    if tail_start == 0 {
        return None;
    }
    let target = f(&dest[..tail_start])?;
    let target = if angle { angle_dest(&target) } else { md_dest(&target) };
    (target != dest[..tail_start]).then(|| format!("{}{}", target, &dest[tail_start..]))
}

/// Referenz-Definitionen (`[p]: bild.png "Titel"`) umstellen. Nur echte Definitionen laut Parser,
/// nichts aus Code-Bloecken oder Fliesstext.
fn map_refdefs(text: &str, f: &impl Fn(&str) -> Option<String>) -> Option<String> {
    if !text.contains("]:") {
        return None;
    }
    let parser = Parser::new_ext(text, link_opts());
    let mut edits: Vec<(usize, usize, String)> = vec![];
    for (_, d) in parser.reference_definitions().iter() {
        let Some(s) = text.get(d.span.clone()) else { continue };
        let Some(c) = s.match_indices("]:").map(|(i, _)| i).find(|&i| i == 0 || s.as_bytes()[i - 1] != b'\\') else { continue };
        let rest = &s[c + 2..];
        let lead = rest.len() - rest.trim_start_matches(|ch: char| ch.is_whitespace() || ch == '>').len();
        let body = &rest[lead..];
        let (dest, angle) = if let Some(b) = body.strip_prefix('<') {
            match b.find(['>', '\n']) {
                Some(e) if b.as_bytes()[e] == b'>' => (&b[..e], true),
                _ => continue,
            }
        } else {
            (&body[..body.find(char::is_whitespace).unwrap_or(body.len())], false)
        };
        // nur einfache Ziele, die der Parser genauso gelesen hat (keine Escapes)
        if dest != &*d.dest {
            continue;
        }
        let Some(new) = new_dest(dest, angle, f) else { continue };
        let start = d.span.start + c + 2 + lead + usize::from(angle);
        edits.push((start, start + dest.len(), new));
    }
    if edits.is_empty() {
        return None;
    }
    edits.sort_by_key(|e| e.0);
    let mut out = String::with_capacity(text.len());
    let mut copied = 0;
    for (a, b, n) in edits {
        if a < copied {
            continue;
        }
        out.push_str(&text[copied..a]);
        out.push_str(&n);
        copied = b;
    }
    out.push_str(&text[copied..]);
    Some(out)
}

/// Inline-Links `](ziel)` umstellen
fn map_inline(text: &str, f: &impl Fn(&str) -> Option<String>) -> Option<String> {
    if !text.contains("](") {
        return None;
    }
    let (links, inner) = link_ranges(text);
    let mut out = String::with_capacity(text.len());
    let mut copied = 0;
    let mut search = 0;
    let mut changed = false;
    while let Some(i) = text[search..].find("](") {
        let at = search + i;
        search = at + 2;
        if inner.iter().any(|r| r.start <= at && at < r.end) {
            continue;
        }
        // der innerste Link, zu dem dieses `](` gehoert
        let Some(link) = links.iter().filter(|r| r.start <= at && at + 2 < r.end).min_by_key(|r| r.end - r.start) else {
            continue;
        };
        // Ziel lesen: <mit Leerzeichen> oder bis zum Leerraum bzw. zur schliessenden Klammer
        let rest = &text[at + 2..];
        let lead = rest.len() - rest.trim_start_matches([' ', '\t']).len();
        let body = &rest[lead..];
        let (dest, len, angle) = if let Some(b) = body.strip_prefix('<') {
            match b.find(['>', '\n']) {
                Some(e) if b.as_bytes()[e] == b'>' => (&b[..e], e + 2, true),
                _ => continue,
            }
        } else {
            let mut depth = 0i32;
            let mut end = body.len();
            for (j, c) in body.char_indices() {
                match c {
                    '(' => depth += 1,
                    ')' if depth == 0 => {
                        end = j;
                        break;
                    }
                    ')' => depth -= 1,
                    c if c.is_whitespace() => {
                        end = j;
                        break;
                    }
                    _ => {}
                }
            }
            (&body[..end], end, false)
        };
        // gehoert dieses `](` wirklich zum Link? Danach darf nur noch ein Titel bis zur Klammer kommen
        let after = at + 2 + lead + len;
        // Folgezeilen in Zitaten beginnen mit ">"
        let title = text.get(after..link.end - 1).map(|t| {
            t.split('\n').enumerate().map(|(k, l)| if k == 0 { l } else { l.trim_start_matches(|c: char| c == '>' || c == ' ' || c == '\t') }).collect::<Vec<_>>().join("\n")
        });
        let fits = match title.as_deref().map(str::trim) {
            Some("") => true,
            Some(t) => t.len() >= 2 && matches!((t.as_bytes()[0], t.as_bytes()[t.len() - 1]), (b'"', b'"') | (b'\'', b'\'') | (b'(', b')')),
            None => false,
        };
        if !fits {
            continue;
        }
        // den Rest des Links (Titel) nicht weiter durchsuchen
        search = search.max(link.end);
        let Some(target) = new_dest(dest, angle, f) else { continue };
        let dest_start = at + 2 + lead;
        out.push_str(&text[copied..dest_start]);
        if angle {
            out.push('<');
        }
        out.push_str(&target);
        if angle {
            out.push('>');
        }
        copied = dest_start + len;
        changed = true;
    }
    out.push_str(&text[copied..]);
    changed.then_some(out)
}

fn image_html(src: &str, alt: &str, base_dir: &str) -> String {
    let l = src.to_lowercase();
    if l.starts_with("http://") || l.starts_with("https://") || l.starts_with("data:") || l.contains(':') {
        // Fremde Bilder laedt die App aus Datenschutzgruenden nicht.
        return format!(
            "<span class=\"img-ext\">Bild: {}</span>",
            escape_html(if alt.is_empty() { src } else { alt })
        );
    }
    match resolve(base_dir, src) {
        Some(p) => format!(
            "<img class=\"repo-img\" data-repo=\"{}\" alt=\"{}\">",
            escape_html(&p),
            escape_html(alt)
        ),
        None => format!("<span class=\"img-ext\">Bild: {}</span>", escape_html(if alt.is_empty() { src } else { alt })),
    }
}

// ---------------------------------------------------------------------------
// Syntax-Hervorhebung fuer Python und Pseudocode
// ---------------------------------------------------------------------------

const PY_KW: &[&str] = &[
    "False", "None", "True", "and", "as", "assert", "break", "class", "continue", "def", "del", "elif", "else", "except",
    "finally", "for", "from", "global", "if", "import", "in", "is", "lambda", "not", "or", "pass", "raise", "return",
    "try", "while", "with", "yield",
];
const PY_BUILTIN: &[&str] = &[
    "print", "input", "len", "int", "str", "float", "bool", "range", "list", "dict", "type", "sum", "max", "min", "abs",
    "round", "sorted", "enumerate", "zip", "set", "tuple", "open",
];
const PS_KW: &[&str] = &[
    "WENN", "DANN", "SONST", "ENDE", "SOLANGE", "TUE", "FÜR", "VON", "BIS", "WIEDERHOLE", "FUNKTION", "RÜCKGABE",
    "AUSGABE", "EINGABE", "UND", "ODER", "NICHT", "DIV", "MOD", "LÄNGE", "SCHRITT", "PROZEDUR", "WAHR", "FALSCH",
    // englische Schreibweise wie im Berufsschul-Unterricht
    "IF", "THEN", "ELSE", "ELSIF", "END", "ENDIF", "WHILE", "ENDWHILE", "DO", "FOR", "ENDFOR", "TO", "STEP", "IN",
    "REPEAT", "UNTIL", "FUNCTION", "RETURN", "OUTPUT", "INPUT", "AND", "OR", "NOT", "LEN", "TRUE", "FALSE", "BEGIN",
];

pub fn highlight(code: &str, lang: &str) -> String {
    let pseudo = lang.eq_ignore_ascii_case("pseudo") || lang.eq_ignore_ascii_case("pseudocode");
    let python = lang.is_empty() || lang.eq_ignore_ascii_case("python") || lang.eq_ignore_ascii_case("py");
    if !pseudo && !python {
        return escape_html(code);
    }
    let chars: Vec<char> = code.chars().collect();
    let mut out = String::new();
    let mut i = 0;
    let span = |out: &mut String, cls: &str, s: &str| {
        out.push_str(&format!("<span class=\"{}\">{}</span>", cls, escape_html(s)));
    };
    while i < chars.len() {
        let c = chars[i];
        // Kommentar
        if (python && c == '#') || (pseudo && c == '/' && chars.get(i + 1) == Some(&'/')) {
            let start = i;
            while i < chars.len() && chars[i] != '\n' {
                i += 1;
            }
            span(&mut out, "c", &chars[start..i].iter().collect::<String>());
            continue;
        }
        // String (auch f-Strings)
        if c == '"' || c == '\'' || ((c == 'f' || c == 'F') && python && matches!(chars.get(i + 1), Some('"') | Some('\''))) {
            let start = i;
            if c == 'f' || c == 'F' {
                i += 1;
            }
            let q = chars[i];
            i += 1;
            while i < chars.len() && chars[i] != q && chars[i] != '\n' {
                if chars[i] == '\\' {
                    i += 1;
                }
                i += 1;
            }
            i = (i + 1).min(chars.len());
            span(&mut out, "s", &chars[start..i].iter().collect::<String>());
            continue;
        }
        if c.is_ascii_digit() {
            let start = i;
            while i < chars.len() && (chars[i].is_ascii_digit() || chars[i] == '.' || chars[i] == '_') {
                i += 1;
            }
            span(&mut out, "n", &chars[start..i].iter().collect::<String>());
            continue;
        }
        if c.is_alphabetic() || c == '_' {
            let start = i;
            while i < chars.len() && (chars[i].is_alphanumeric() || chars[i] == '_') {
                i += 1;
            }
            let w: String = chars[start..i].iter().collect();
            if python && PY_KW.contains(&w.as_str()) || pseudo && PS_KW.contains(&w.as_str()) {
                span(&mut out, "k", &w);
            } else if python && PY_BUILTIN.contains(&w.as_str()) && chars.get(i) == Some(&'(') {
                span(&mut out, "b", &w);
            } else if python && chars.get(i) == Some(&'(') {
                span(&mut out, "f", &w);
            } else {
                out.push_str(&escape_html(&w));
            }
            continue;
        }
        if c == '←' {
            span(&mut out, "o", "←");
            i += 1;
            continue;
        }
        if pseudo && c == '<' && chars.get(i + 1) == Some(&'-') {
            span(&mut out, "o", "<-");
            i += 2;
            continue;
        }
        out.push_str(&escape_html(&c.to_string()));
        i += 1;
    }
    out
}

/// Färbt `code` und teilt das HTML an jedem `sep` (Lücken im Lückentext).
/// `highlight` erzeugt nur flache `<span>`s; liegt eine Lücke in einem gefärbten
/// Abschnitt, wird er davor geschlossen und danach neu geöffnet. Jedes Stück ist
/// für sich gültiges HTML, die Anzahl entspricht `code.split(sep)`.
pub fn highlight_parts(code: &str, lang: &str, sep: &str) -> Vec<String> {
    let html = highlight(code, lang);
    let mut parts = vec![String::new()];
    let mut open: Option<&str> = None;
    let mut rest = html.as_str();
    while let Some(ch) = rest.chars().next() {
        let cur = parts.last_mut().expect("mindestens ein Teil");
        if rest.starts_with("<span ") {
            let end = rest.find('>').map(|e| e + 1).unwrap_or(rest.len());
            open = Some(&rest[..end]);
            cur.push_str(&rest[..end]);
            rest = &rest[end..];
        } else if rest.starts_with("</span>") {
            open = None;
            cur.push_str("</span>");
            rest = &rest["</span>".len()..];
        } else if !sep.is_empty() && rest.starts_with(sep) {
            if open.is_some() {
                cur.push_str("</span>");
            }
            parts.push(open.map(str::to_string).unwrap_or_default());
            rest = &rest[sep.len()..];
        } else {
            cur.push(ch);
            rest = &rest[ch.len_utf8()..];
        }
    }
    parts
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn luecken_gefaerbt() {
        let code = "FOR i <- 1 TO ___\n  OUTPUT \"Port ___\"\nEND FOR";
        let p = highlight_parts(code, "pseudo", "___");
        assert_eq!(p.len(), code.split("___").count());
        assert!(p[0].contains("<span class=\"k\">FOR</span>") && p[0].contains("<span class=\"o\">&lt;-</span>"), "{:?}", p);
        assert!(p[1].ends_with("<span class=\"s\">&quot;Port </span>"), "{:?}", p);
        assert!(p[2].starts_with("<span class=\"s\">&quot;</span>") && p[2].contains("<span class=\"k\">END</span>"), "{:?}", p);
        for s in &p {
            assert_eq!(s.matches("<span").count(), s.matches("</span>").count(), "{}", s);
        }
        let py = highlight_parts("for x in ___:\n    print(x)", "python", "___");
        assert_eq!(py.len(), 2);
        assert!(py[0].contains("<span class=\"k\">for</span>") && py[1].contains("print"), "{:?}", py);
    }

    #[test]
    fn links_folgen_umbenennung() {
        let old = "04_Assets_Screenshots/img_2026-10-14_085335_b38d.jpg";
        let new = "04_Assets_Screenshots/2026-10-14_085335_Switch (Raum 2).jpg";
        let t = "Vorher ![Foto](../04_Assets_Screenshots/img_2026-10-14_085335_b38d.jpg) und [x](https://a.b/c) und ![b](../04_Assets_Screenshots/anderes.jpg)\n![t](<../04_Assets_Screenshots/img_2026-10-14_085335_b38d.jpg> \"Titel\")";
        let r = rewrite_links(t, "03_Betrieb_Notizen", old, new).expect("geaendert");
        assert!(r.contains("![Foto](../04_Assets_Screenshots/2026-10-14_085335_Switch%20%28Raum%202%29.jpg)"), "{}", r);
        assert!(r.contains("![t](<../04_Assets_Screenshots/2026-10-14_085335_Switch (Raum 2).jpg> \"Titel\")"), "{}", r);
        assert!(r.contains("[x](https://a.b/c)") && r.contains("anderes.jpg"), "{}", r);
        // der neue Link zeigt wirklich auf die neue Datei
        let h = render(&r, "03_Betrieb_Notizen");
        assert!(h.contains("data-repo=\"04_Assets_Screenshots/2026-10-14_085335_Switch (Raum 2).jpg\""), "{}", h);
        // tiefer liegende Notiz, Link im selben Ordner, nichts zu tun
        let deep = rewrite_links("![a](../../04_Assets_Screenshots/img_2026-10-14_085335_b38d.jpg)", "02_Berufsschule/LF02", old, new).unwrap();
        assert!(deep.starts_with("![a](../../04_Assets_Screenshots/2026-10-14"), "{}", deep);
        let same = rewrite_links("![a](img_2026-10-14_085335_b38d.jpg)", "04_Assets_Screenshots", old, new).unwrap();
        assert_eq!(same, "![a](2026-10-14_085335_Switch%20%28Raum%202%29.jpg)");
        assert_eq!(rewrite_links("nichts ](ohne) [a](b.png", "03_Betrieb_Notizen", old, new), None);
        assert_eq!(relative_path("03_Betrieb_Notizen", "04_A/b.png"), "../04_A/b.png");
        assert_eq!(relative_path("04_A", "04_A/b.png"), "b.png");
        assert_eq!(relative_path("", "04_A/b.png"), "04_A/b.png");
    }

    #[test]
    fn verschobene_notiz_behaelt_ihre_links() {
        let t = "![a](../04_Assets_Screenshots/x%20y.png) [b](bild.png#oben) [c](/04_Assets_Screenshots/z.png) [d](https://a.b/c) [e](<../04_Assets_Screenshots/x y.png>)";
        let r = rebase_links(t, "03_Betrieb_Notizen/n.md", "02_Berufsschule/LF02/n.md").unwrap();
        assert_eq!(
            r,
            "![a](../../04_Assets_Screenshots/x%20y.png) [b](../../03_Betrieb_Notizen/bild.png#oben) [c](/04_Assets_Screenshots/z.png) [d](https://a.b/c) [e](<../../04_Assets_Screenshots/x y.png>)"
        );
        let h = render(&r, "02_Berufsschule/LF02");
        assert!(h.contains("data-repo=\"04_Assets_Screenshots/x y.png\""), "{}", h);
        // nur umbenannt (gleicher Ordner): nichts zu tun
        assert_eq!(rebase_links(t, "03_Betrieb_Notizen/n.md", "03_Betrieb_Notizen/neu.md"), None);
        // Verweis auf sich selbst folgt dem neuen Namen
        assert_eq!(rebase_links("[ich](n.md)", "03_Betrieb_Notizen/n.md", "03_Betrieb_Notizen/neu.md").as_deref(), Some("[ich](neu.md)"));
    }

    #[test]
    fn code_und_sprungmarken_bleiben() {
        let (a, b) = ("03_Betrieb_Notizen/n.md", "02_Berufsschule/LF02/n.md");
        // Sprungmarken und reine Abfragen zeigen auf die Notiz selbst
        for t in ["- [VLAN](#vlan)", "[x](#)", "[x](?q=1)"] {
            assert_eq!(rebase_links(t, a, b), None, "{}", t);
            assert_eq!(rebase_links(t, a, "03_Betrieb_Notizen/neu.md"), None, "{}", t);
        }
        // Code-Bloecke, Inline-Code und Fliesstext sind keine Links
        let t = "```python\nprint(ops[op](a, b))\n```\n\n`^[A-Z](\\d{3})$` und `![Beschreibung](bild.png)`\n\nSiehe [1](S. 5).\n\n    handlers[event](*args)\n";
        assert_eq!(rebase_links(t, a, b), None);
        // echter Link neben Code wird trotzdem umgestellt
        let r = rebase_links("`[x](bild.png)` und [y](bild.png)", a, b).unwrap();
        assert_eq!(r, "`[x](bild.png)` und [y](../../03_Betrieb_Notizen/bild.png)");
        // # und ? im Dateinamen werden kodiert
        let r = rewrite_links("[C#](C%23%20Grundlagen.md)", "02_Berufsschule", "02_Berufsschule/C# Grundlagen.md", "03_Betrieb_Notizen/C# Grundlagen.md").unwrap();
        assert_eq!(r, "[C#](../03_Betrieb_Notizen/C%23%20Grundlagen.md)");
        assert_eq!(resolve("02_Berufsschule", "../03_Betrieb_Notizen/C%23%20Grundlagen.md").as_deref(), Some("03_Betrieb_Notizen/C# Grundlagen.md"));
        // Code und Klammern im Linktext, Titel: nur das echte Ziel aendert sich
        let r = rebase_links("[Aufruf `ops[op](a, b)`](python.md)", a, b).unwrap();
        assert_eq!(r, "[Aufruf `ops[op](a, b)`](../../03_Betrieb_Notizen/python.md)");
        let r = rebase_links("[siehe [1](S. 5)](quelle.md)", a, b).unwrap();
        assert_eq!(r, "[siehe [1](S. 5)](../../03_Betrieb_Notizen/quelle.md)");
        let r = rebase_links("[x](a.png \"vgl. [1](S. 5)\") und [y](https://a.de \"[2](c)\")", a, b).unwrap();
        assert_eq!(r, "[x](../../03_Betrieb_Notizen/a.png \"vgl. [1](S. 5)\") und [y](https://a.de \"[2](c)\")");
        let r = rebase_links("[![a](b.png)](c.md)", a, b).unwrap();
        assert_eq!(r, "[![a](../../03_Betrieb_Notizen/b.png)](../../03_Betrieb_Notizen/c.md)");
        // Referenz-Bild im Linktext: nur das echte Ziel
        let r = rebase_links("[r]: bild.png\n\n[![r](Stand 2024)](c.md)", a, b).unwrap();
        assert_eq!(r, "[r]: ../../03_Betrieb_Notizen/bild.png\n\n[![r](Stand 2024)](../../03_Betrieb_Notizen/c.md)");
        let r = rebase_links("[r]: x.md\n\n[![a](b.png)][r] und [t](<mit leer.md> 'Titel')", a, b).unwrap();
        assert_eq!(r, "[r]: ../../03_Betrieb_Notizen/x.md\n\n[![a](../../03_Betrieb_Notizen/b.png)][r] und [t](<../../03_Betrieb_Notizen/mit leer.md> 'Titel')");
        // Titel in der Folgezeile eines Zitats
        let r = rebase_links("> Netzplan: ![Plan](netzplan.png\n> \"Etage 2\")\n", a, b).unwrap();
        assert_eq!(r, "> Netzplan: ![Plan](../../03_Betrieb_Notizen/netzplan.png\n> \"Etage 2\")\n");
        // Referenz-Definitionen, aber nicht im Code-Block
        let r = rebase_links("Netzplan: ![Plan][p]\n\n[p]: netzplan.png\n[q]: <mit leer.png> \"Titel\"\n[w]: https://example.org/x.png\n", a, b).unwrap();
        assert_eq!(r, "Netzplan: ![Plan][p]\n\n[p]: ../../03_Betrieb_Notizen/netzplan.png\n[q]: <../../03_Betrieb_Notizen/mit leer.png> \"Titel\"\n[w]: https://example.org/x.png\n");
        assert_eq!(rebase_links("```\n[p]: netzplan.png\n```\n", a, b), None);
        let old = "04_Assets_Screenshots/img_2026-10-14_085335_b38d.jpg";
        let r = rewrite_links("![P][f]\n\n[f]: ../04_Assets_Screenshots/img_2026-10-14_085335_b38d.jpg \"Patchfeld\"\n", "03_Betrieb_Notizen", old, "04_Assets_Screenshots/2026-10-14_085335_Patchfeld Raum 2.jpg").unwrap();
        assert_eq!(r, "![P][f]\n\n[f]: ../04_Assets_Screenshots/2026-10-14_085335_Patchfeld%20Raum%202.jpg \"Patchfeld\"\n");
    }

    #[test]
    fn safe() {
        let h = render("Hallo <script>alert(1)</script> [x](javascript:alert(1)) ![b](../04_Assets_Screenshots/a%20b.png)", "03_Betrieb_Notizen");
        assert!(!h.contains("<script>"), "{}", h);
        assert!(h.contains("&lt;script&gt;"));
        assert!(h.contains("href=\"#cockpit:gesperrt\""), "{}", h);
        assert!(h.contains("data-repo=\"04_Assets_Screenshots/a b.png\""), "{}", h);
    }

    #[test]
    fn code() {
        let h = render("```python\nprint(\"<hi>\")  # x\n```", "");
        assert!(h.contains("<span class=\"b\">print</span>"));
        assert!(h.contains("&lt;hi&gt;"));
        assert_eq!(resolve("a/b", "../c.png").as_deref(), Some("a/c.png"));
        assert_eq!(resolve("a", "../../c.png"), None);
        let p = highlight("summe ← 0\nWENN x DANN // ok", "pseudo");
        assert!(p.contains("<span class=\"k\">WENN</span>"));
        assert!(p.contains("<span class=\"c\">// ok</span>"));
        let e = highlight("i <- 1
IF i <> 2 THEN
    OUTPUT \"ok\"
END IF", "pseudo");
        assert!(e.contains("<span class=\"k\">IF</span>") && e.contains("<span class=\"k\">END</span>"), "{}", e);
        assert!(e.contains("<span class=\"o\">&lt;-</span>"), "{}", e);
        assert!(!highlight("if x:", "python").contains("<span class=\"k\">IF</span>"));
    }

    #[test]
    fn links_in_notizen() {
        use LinkTarget::*;
        let b = "02_Berufsschule/LF02";
        let r = |p: &str| Repo(p.to_string(), String::new());
        // Klick liest das href so, wie render es schreibt
        let href = |md: &str| {
            let h = render(md, b);
            let i = h.find("href=\"").expect(&h) + 6;
            let v = &h[i..];
            v[..v.find('"').unwrap()].replace("&amp;", "&").replace("&#x27;", "'")
        };
        let go = |md: &str| link_target(b, &href(md));
        assert_eq!(go("[a](andere.md)"), r("02_Berufsschule/LF02/andere.md"));
        assert_eq!(go("[a](./andere.md#abschnitt)"), Repo("02_Berufsschule/LF02/andere.md".into(), "abschnitt".into()));
        assert_eq!(go("[a](<mit leer.md>)"), r("02_Berufsschule/LF02/mit leer.md"));
        assert_eq!(go("[a](mit%20leer.md)"), r("02_Berufsschule/LF02/mit leer.md"));
        assert_eq!(go("[a](<Übung & Test.md>)"), r("02_Berufsschule/LF02/Übung & Test.md"));
        assert_eq!(go("[a](../../04_Assets_Screenshots/Switch%20(Raum%202).jpg)"), r("04_Assets_Screenshots/Switch (Raum 2).jpg"));
        assert_eq!(go("[a](/03_Betrieb_Notizen/x.md)"), r("03_Betrieb_Notizen/x.md"));
        assert_eq!(go("[a](../)"), r("02_Berufsschule"));
        assert_eq!(go("[a](/)"), r(""));
        assert_eq!(go("[a](../../)"), r(""));
        assert_eq!(go("[a](../../01_Berichtsheft/Ausbildungsjahr_1/KW45_2026.md)"), r("01_Berichtsheft/Ausbildungsjahr_1/KW45_2026.md"));
        assert_eq!(go("[a](../../../draussen.md)"), Outside);
        assert_eq!(go("[a](#vlan-konfiguration)"), Anchor("vlan-konfiguration".into()));
        assert_eq!(go("[a](#übersicht)"), Anchor("übersicht".into()));
        assert_eq!(go("[a](#)"), Anchor(String::new()));
        assert_eq!(go("[a](?x#y)"), Anchor("y".into()));
        assert_eq!(go("[a](https://example.org/a)"), Web("https://example.org/a".into()));
        assert_eq!(go("<https://example.org/auto>"), Web("https://example.org/auto".into()));
        assert_eq!(go("[a](MAILTO:a@example.org)"), Web("MAILTO:a@example.org".into()));
        // "Link in neuem Tab oeffnen" und Ziehen gehen am Klick vorbei: schon das href muss harmlos sein
        for bad in [
            "[a](javascript:alert(1))",
            "[a](data:text/html,x)",
            "[a](file:///C:/x)",
            "[a](//evil.example/x)",
            "[a](<//evil.example/x>)",
            r"[a](/\evil.example)",
            "[a](C:/Users/x.md)",
            "[a](vbscript:x)",
            "<javascript:alert(1)>",
            "<data:text/html,x>",
        ] {
            assert_eq!(href(bad), BLOCKED_HREF, "{}", bad);
            assert_eq!(go(bad), Blocked, "{}", bad);
        }
        // Windows- und Netzwerkpfade: render kodiert '\' als %5C, der Klick sperrt sie
        for bad in [
            r"[a](\\fs01\daten)",
            r"[a](<\\server\share>)",
            r"[a](..\04_Assets_Screenshots\Netzplan.svg)",
            "[a](C%3A%5CUsers%5Cx.md)",
        ] {
            let h = href(bad);
            assert!(!h.starts_with("//") && !h.contains('\\'), "{} -> {}", bad, h);
            assert_eq!(go(bad), Blocked, "{} -> {}", bad, h);
        }
        assert_eq!(go("<a.b@example.org>"), Web("mailto:a.b@example.org".into()));
        // E-Mail-Autolinks laufen nicht durch safe_href (sonst "mailto:#cockpit:gesperrt")
        assert_eq!(href("<//x@example.org>"), "mailto://x@example.org");
        // ':' nach dem ersten '/' oder in der Sprungmarke ist kein Schema
        assert_eq!(go("[a](notiz.md#teil:2)"), Repo("02_Berufsschule/LF02/notiz.md".into(), "teil:2".into()));
        assert_eq!(go("[a](ordner/x:y.md)"), r("02_Berufsschule/LF02/ordner/x:y.md"));
        assert_eq!(go("[a](./x:y.md)"), r("02_Berufsschule/LF02/x:y.md"));
        // kodierter ':' vor dem ersten '/' wird nach dem Dekodieren gesperrt
        assert_eq!(go("[a](x%3Ay.md)"), Blocked);
        assert_eq!(go("[a](javascript%3Aalert(1))"), Blocked);
        assert_eq!(go("[a](#cockpit:gesperrt)"), Blocked);
        assert_eq!(go("[a](#Cockpit-gesperrt)"), Anchor("Cockpit-gesperrt".into()));
        assert_eq!(readable_href("../../../%C3%9Cbersicht.md"), "../../../Übersicht.md");
        // Sprungmarken wie auf GitHub
        assert_eq!(heading_slug("VLAN-Konfiguration"), "vlan-konfiguration");
        assert_eq!(heading_slug("Übersicht: Ports & Dienste (Teil 2)"), "übersicht-ports--dienste-teil-2");
        assert_eq!(heading_slug("snake_case und `Code`"), "snake_case-und-code");
        assert_eq!(heading_slug(" Titel"), "-titel");
        assert_eq!(heading_slug("U\u{308}bersicht"), "u\u{308}bersicht");
        // welche Anzeige die Sprungmarke nach dem Oeffnen nimmt
        let n = "02_Berufsschule/LF02/andere.md";
        assert!(takes_anchor(n, "02_Berufsschule/LF02", Some(n)));
        assert!(!takes_anchor(n, "02_Berufsschule/LF02", Some("02_Berufsschule/LF02/zweite.md")));
        assert!(!takes_anchor(n, "02_Berufsschule/LF02", None));
        assert!(!takes_anchor(n, "", Some(n)));
        assert!(!takes_anchor("x.md", "", Some("x.md")));
    }
}
