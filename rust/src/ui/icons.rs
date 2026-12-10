//! Linien-Symbole, selbst gezeichnet (keine fremde Lizenz im Hauptordner): viewBox 24, Strich 1,75,
//! runde Enden, Textfarbe. Groesse ueber font-size (`.ico svg` ist 1em gross). Immer `aria-hidden`:
//! Knoepfe mit Symbol tragen ein eigenes `aria-label` oder sichtbaren Text.

use leptos::prelude::*;

macro_rules! svg {
    ($body:expr) => {
        concat!(
            r#"<svg viewBox="0 0 24 24" fill="none" stroke="currentColor" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" focusable="false">"#,
            $body,
            "</svg>"
        )
    };
}

/// SVG-Text eines Symbols (unbekannter Name: leer)
pub fn svg(name: &str) -> &'static str {
    match name {
        "chevron-left" => svg!(r#"<path d="M15 6l-6 6 6 6"/>"#),
        "chevron-right" => svg!(r#"<path d="M9 6l6 6-6 6"/>"#),
        "chevron-down" => svg!(r#"<path d="M6 9l6 6 6-6"/>"#),
        "check" => svg!(r#"<path d="M5 12.5l4.5 4.5L19 7.5"/>"#),
        "x" => svg!(r#"<path d="M6 6l12 12M18 6L6 18"/>"#),
        "plus" => svg!(r#"<path d="M12 5v14M5 12h14"/>"#),
        "more-horizontal" => svg!(r#"<circle cx="5.5" cy="12" r="1.4" fill="currentColor" stroke="none"/><circle cx="12" cy="12" r="1.4" fill="currentColor" stroke="none"/><circle cx="18.5" cy="12" r="1.4" fill="currentColor" stroke="none"/>"#),
        "pencil" => svg!(r#"<path d="M4.5 19.5l1-4L16 5a2.1 2.1 0 0 1 3 3L8.5 18.5z"/><path d="M14 7l3 3"/>"#),
        "trash" => svg!(r#"<path d="M4 7h16M9.5 7V4.5h5V7M6 7l1 12.5a1.8 1.8 0 0 0 1.8 1.5h6.4a1.8 1.8 0 0 0 1.8-1.5L18 7M10 11v6M14 11v6"/>"#),
        "arrow-up" => svg!(r#"<path d="M12 19V5M6 11l6-6 6 6"/>"#),
        "arrow-down" => svg!(r#"<path d="M12 5v14M6 13l6 6 6-6"/>"#),
        "undo" => svg!(r#"<path d="M9 14L4 9l5-5"/><path d="M4 9h10.5a5.5 5.5 0 0 1 0 11H11"/>"#),
        "copy" => svg!(r#"<rect x="9" y="9" width="11" height="11" rx="2"/><path d="M15 5.5V5a2 2 0 0 0-2-2H6a2 2 0 0 0-2 2v7a2 2 0 0 0 2 2h.5"/>"#),
        "printer" => svg!(r#"<path d="M7 9V3.5h10V9"/><rect x="3" y="9" width="18" height="8" rx="2"/><path d="M7 14h10v6.5H7z"/>"#),
        "tray-in" => svg!(r#"<path d="M12 3.5v10M7.5 9.5L12 14l4.5-4.5"/><path d="M3.5 14v4.5a2 2 0 0 0 2 2h13a2 2 0 0 0 2-2V14"/>"#),
        "paperclip" => svg!(r#"<path d="M20.5 11.5l-8.4 8.4a5.4 5.4 0 0 1-7.6-7.6l8.4-8.4a3.6 3.6 0 0 1 5.1 5.1l-8.4 8.4a1.8 1.8 0 0 1-2.6-2.6l7.8-7.8"/>"#),
        "alert-triangle" => svg!(r#"<path d="M10.3 4.3L2.7 17.6a2 2 0 0 0 1.7 2.9h15.2a2 2 0 0 0 1.7-2.9L13.7 4.3a2 2 0 0 0-3.4 0z"/><path d="M12 9.5v4M12 17h.01"/>"#),
        "calendar" => svg!(r#"<rect x="3.5" y="5" width="17" height="15.5" rx="2"/><path d="M3.5 10h17M8 3v4M16 3v4"/>"#),
        "image" => svg!(r#"<rect x="3" y="4.5" width="18" height="15" rx="2"/><circle cx="8.5" cy="10" r="1.8"/><path d="M21 16l-5-5-9.5 8.5"/>"#),
        "file" => svg!(r#"<path d="M14 3H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8z"/><path d="M14 3v5h5"/>"#),
        "file-text" => svg!(r#"<path d="M14 3H7a2 2 0 0 0-2 2v14a2 2 0 0 0 2 2h10a2 2 0 0 0 2-2V8z"/><path d="M14 3v5h5M8.5 12.5h7M8.5 16.5h7"/>"#),
        "external-link" => svg!(r#"<path d="M14 4h6v6M20 4l-9 9"/><path d="M18 14v4.5a1.5 1.5 0 0 1-1.5 1.5h-11A1.5 1.5 0 0 1 4 18.5v-11A1.5 1.5 0 0 1 5.5 6H10"/>"#),
        "search" => svg!(r#"<circle cx="11" cy="11" r="6.5"/><path d="M20 20l-4.2-4.2"/>"#),
        _ => "",
    }
}

/// Symbol als Inline-SVG
#[component]
pub fn Icon(name: &'static str) -> impl IntoView {
    view! { <span class="ico" aria-hidden="true" inner_html=svg(name)></span> }
}

#[cfg(test)]
mod tests {
    #[test]
    fn known_icons_are_complete_svgs() {
        for n in ["chevron-left", "chevron-right", "chevron-down", "check", "x", "plus", "more-horizontal", "pencil", "trash", "arrow-up",
            "arrow-down", "undo", "copy", "printer", "tray-in", "paperclip", "alert-triangle", "calendar", "image", "file", "file-text", "external-link", "search"]
        {
            let s = super::svg(n);
            assert!(s.starts_with("<svg ") && s.ends_with("</svg>"), "{}", n);
            assert!(s.contains("<path") || s.contains("<circle") || s.contains("<rect"), "{}", n);
        }
        assert_eq!(super::svg("gibt-es-nicht"), "");
    }
}
