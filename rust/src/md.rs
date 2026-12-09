//! Markdown -> sicheres HTML und eine kleine Syntax-Hervorhebung.
//! Rohes HTML aus Notizen wird nie ausgefuehrt, sondern als Text gezeigt.

use crate::util::escape_html;
use pulldown_cmark::{CodeBlockKind, CowStr, Event, Options, Parser, Tag, TagEnd};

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
                let safe = safe_href(&dest_url);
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
    } else if l.contains(':') || l.starts_with("//") || l.starts_with("\\\\") || l.starts_with("/\\") || l.starts_with("\\/") {
        "#".into()
    } else {
        // relativer Link auf eine Datei im Repository - wird beim Klick behandelt
        url.to_string()
    }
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
    fn safe() {
        let h = render("Hallo <script>alert(1)</script> [x](javascript:alert(1)) ![b](../04_Assets_Screenshots/a%20b.png)", "03_Betrieb_Notizen");
        assert!(!h.contains("<script>"), "{}", h);
        assert!(h.contains("&lt;script&gt;"));
        assert!(h.contains("href=\"#\""));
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
}
