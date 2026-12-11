//! Linien-Symbole, selbst gezeichnet (keine fremde Lizenz im Hauptordner): viewBox 24, Strich 1,75,
//! runde Enden, Textfarbe. Groesse ueber font-size (`.ico svg` ist 1em gross, ueblich 16/20/24).
//! Immer `aria-hidden`: Knoepfe mit Symbol tragen ein eigenes `aria-label` oder sichtbaren Text.
//! Der ganze Satz steht hier; andere Module zeichnen keine eigenen Symbole.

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

/// Alle Namen des Satzes (fuer den Test und als Uebersicht)
pub const NAMES: &[&str] = &[
    // Navigation, Grundformen
    "chevron-left", "chevron-right", "chevron-down", "check", "x", "plus", "minus", "more-horizontal",
    // Bearbeiten, Aktionen
    "pencil", "trash", "arrow-up", "arrow-down", "undo", "copy", "printer", "tray-in", "paperclip", "external-link", "play",
    // Dateien
    "image", "file", "file-text", "folder", "search", "calendar", "mic",
    // Status
    "cloud-check", "cloud-off", "alert-triangle", "info",
    // Bereiche
    "settings", "book", "note", "cap",
];

/// SVG-Text eines Symbols (unbekannter Name: leer)
pub fn svg(name: &str) -> &'static str {
    match name {
        "chevron-left" => svg!(r#"<path d="M15 6l-6 6 6 6"/>"#),
        "chevron-right" => svg!(r#"<path d="M9 6l6 6-6 6"/>"#),
        "chevron-down" => svg!(r#"<path d="M6 9l6 6 6-6"/>"#),
        "check" => svg!(r#"<path d="M5 12.5l4.5 4.5L19 7.5"/>"#),
        "x" => svg!(r#"<path d="M6 6l12 12M18 6L6 18"/>"#),
        "plus" => svg!(r#"<path d="M12 5v14M5 12h14"/>"#),
        "minus" => svg!(r#"<path d="M4.75 12h14.5"/>"#),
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
        "folder" => svg!(r#"<path d="M3.5 7.25c0-1.24 1-2.25 2.25-2.25h3.3c.6 0 1.17.24 1.6.66L12.1 7.1h6.15c1.24 0 2.25 1 2.25 2.25v7.9c0 1.24-1 2.25-2.25 2.25H5.75c-1.24 0-2.25-1-2.25-2.25z"/><path d="M3.5 10.5h17"/>"#),
        "mic" => svg!(r#"<rect x="9" y="3" width="6" height="11" rx="3"/><path d="M5.5 11a6.5 6.5 0 0 0 13 0M12 17.5V21"/>"#),
        "play" => svg!(r#"<path d="M8 5.5v13l10.5-6.5z"/>"#),
        "cloud-check" => svg!(r#"<path d="M7.6 18.75A3.85 3.85 0 0 1 7.4 11.06A5 5 0 0 1 17.4 11.1A3.85 3.85 0 0 1 16.75 18.75Z"/><path d="M9.6 14.6l1.75 1.75 3.3-3.3"/>"#),
        "cloud-off" => svg!(r#"<path d="M7.6 18.75A3.85 3.85 0 0 1 7.4 11.06A5 5 0 0 1 17.4 11.1A3.85 3.85 0 0 1 16.75 18.75Z"/><path d="M4 4l16 16"/>"#),
        "info" => svg!(r#"<circle cx="12" cy="12" r="9"/><path d="M12 11v5.25"/><circle cx="12" cy="7.85" r="1" fill="currentColor" stroke="none"/>"#),
        "settings" => svg!(r#"<path d="M10.46 4.81L10.57 3.8A.9 .9 0 0 1 11.46 3L12.54 3A.9 .9 0 0 1 13.43 3.8L13.54 4.81A.9 .9 0 0 0 14.09 5.54L15.09 5.96A.9 .9 0 0 0 15.99 5.83L16.78 5.19A.9 .9 0 0 1 17.98 5.26L18.74 6.02A.9 .9 0 0 1 18.81 7.22L18.17 8.01A.9 .9 0 0 0 18.04 8.91L18.46 9.91A.9 .9 0 0 0 19.19 10.46L20.2 10.57A.9 .9 0 0 1 21 11.46L21 12.54A.9 .9 0 0 1 20.2 13.43L19.19 13.54A.9 .9 0 0 0 18.46 14.09L18.04 15.09A.9 .9 0 0 0 18.17 15.99L18.81 16.78A.9 .9 0 0 1 18.74 17.98L17.98 18.74A.9 .9 0 0 1 16.78 18.81L15.99 18.17A.9 .9 0 0 0 15.09 18.04L14.09 18.46A.9 .9 0 0 0 13.54 19.19L13.43 20.2A.9 .9 0 0 1 12.54 21L11.46 21A.9 .9 0 0 1 10.57 20.2L10.46 19.19A.9 .9 0 0 0 9.91 18.46L8.91 18.04A.9 .9 0 0 0 8.01 18.17L7.22 18.81A.9 .9 0 0 1 6.02 18.74L5.26 17.98A.9 .9 0 0 1 5.19 16.78L5.83 15.99A.9 .9 0 0 0 5.96 15.09L5.54 14.09A.9 .9 0 0 0 4.81 13.54L3.8 13.43A.9 .9 0 0 1 3 12.54L3 11.46A.9 .9 0 0 1 3.8 10.57L4.81 10.46A.9 .9 0 0 0 5.54 9.91L5.96 8.91A.9 .9 0 0 0 5.83 8.01L5.19 7.22A.9 .9 0 0 1 5.26 6.02L6.02 5.26A.9 .9 0 0 1 7.22 5.19L8.01 5.83A.9 .9 0 0 0 8.91 5.96L9.91 5.54A.9 .9 0 0 0 10.46 4.81Z"/><circle cx="12" cy="12" r="3"/>"#),
        "book" => svg!(r#"<path d="M12 7c-1.9-1.5-4.6-2.2-8.25-2v12.75c3.65-.2 6.35.5 8.25 2 1.9-1.5 4.6-2.2 8.25-2V5c-3.65-.2-6.35.5-8.25 2z"/><path d="M12 7v12.5"/>"#),
        "note" => svg!(r#"<path d="M19.75 13.75V6a2.25 2.25 0 0 0-2.25-2.25h-11A2.25 2.25 0 0 0 4.25 6v12a2.25 2.25 0 0 0 2.25 2.25h7.25z"/><path d="M13.75 20v-3.75a2.25 2.25 0 0 1 2.25-2.25h3.5"/><path d="M8 8.5h8M8 12h4.5"/>"#),
        "cap" => svg!(r#"<path d="M12 5.5 2.75 10 12 14.5 21.25 10z"/><path d="M6.5 12.25v4.25c1.45 1.4 3.4 2.1 5.5 2.1s4.05-.7 5.5-2.1v-4.25"/><path d="M21.25 10v5"/>"#),
        _ => "",
    }
}

/// Symbol als Inline-SVG
#[component]
pub fn Icon(name: &'static str) -> impl IntoView {
    view! { <span class="ico" aria-hidden="true" inner_html=svg(name)></span> }
}

/// Logo „Raster“: Wochenraster Mo–Fr ueber vier Wochen, fuenf Tage bilden den Haken des erbrachten
/// Nachweises. Dieselbe Zeichnung wie app.ico im Hauptordner (Favicon, Desktop-Icon).
pub const LOGO: &str = r##"<svg viewBox="0 0 512 512" focusable="false"><defs><linearGradient id="cockpit-logo-bg" x1="0" y1="0" x2="0" y2="512" gradientUnits="userSpaceOnUse"><stop offset="0" stop-color="#3b76f6"/><stop offset="1" stop-color="#1d4fd7"/></linearGradient></defs><path fill="url(#cockpit-logo-bg)" d="M329.5 0C393.5 0 425.5 0 450 12.5A114 114 0 0 1 499.5 62C512 86.5 512 118.5 512 182.5L512 329.5C512 393.5 512 425.5 499.5 450A114 114 0 0 1 450 499.5C425.5 512 393.5 512 329.5 512L182.5 512C118.5 512 86.5 512 62 499.5A114 114 0 0 1 12.5 450C0 425.5 0 393.5 0 329.5L0 182.5C0 118.5 0 86.5 12.5 62A114 114 0 0 1 62 12.5C86.5 0 118.5 0 182.5 0Z"/><g fill="#fff" fill-opacity=".16"><rect x="80" y="112" width="64" height="64" rx="14"/><rect x="152" y="112" width="64" height="64" rx="14"/><rect x="224" y="112" width="64" height="64" rx="14"/><rect x="296" y="112" width="64" height="64" rx="14"/><rect x="80" y="184" width="64" height="64" rx="14"/><rect x="152" y="184" width="64" height="64" rx="14"/><rect x="224" y="184" width="64" height="64" rx="14"/><rect x="368" y="184" width="64" height="64" rx="14"/><rect x="152" y="256" width="64" height="64" rx="14"/><rect x="296" y="256" width="64" height="64" rx="14"/><rect x="368" y="256" width="64" height="64" rx="14"/><rect x="80" y="328" width="64" height="64" rx="14"/><rect x="224" y="328" width="64" height="64" rx="14"/><rect x="296" y="328" width="64" height="64" rx="14"/><rect x="368" y="328" width="64" height="64" rx="14"/></g><g fill="#fff"><rect x="368" y="112" width="64" height="64" rx="14"/><rect x="296" y="184" width="64" height="64" rx="14"/><rect x="80" y="256" width="64" height="64" rx="14"/><rect x="224" y="256" width="64" height="64" rx="14"/><rect x="152" y="328" width="64" height="64" rx="14"/></g></svg>"##;

/// Logo als Kachel; dekorativ, der Name „Ausbildungs-Cockpit“ steht daneben
#[component]
pub fn Logo(#[prop(optional)] big: bool) -> impl IntoView {
    view! { <span class="logo" class:big=big aria-hidden="true" inner_html=LOGO></span> }
}

#[cfg(test)]
mod tests {
    #[test]
    fn known_icons_are_complete_svgs() {
        // 31 Symbole laut Konzept, dazu Abspielen und Mikrofon (Lernen, Material)
        assert_eq!(super::NAMES.len(), 34);
        for n in super::NAMES {
            let s = super::svg(n);
            assert!(s.starts_with("<svg ") && s.ends_with("</svg>"), "{}", n);
            assert!(s.contains("<path") || s.contains("<circle") || s.contains("<rect"), "{}", n);
            // Strich und Farbe kommen aus dem gemeinsamen Rahmen, nie fest im Symbol
            assert_eq!(s.matches("stroke-width").count(), 1, "{}", n);
            assert!(!s.contains('#'), "{}", n);
        }
        let mut seen = std::collections::HashSet::new();
        assert!(super::NAMES.iter().all(|n| seen.insert(*n)), "doppelter Name");
        assert_eq!(super::svg("gibt-es-nicht"), "");
    }

    #[test]
    fn logo_is_one_svg_with_its_own_gradient() {
        let s = super::LOGO;
        assert!(s.starts_with("<svg ") && s.ends_with("</svg>") && s.matches("<svg").count() == 1);
        assert!(s.contains(r#"id="cockpit-logo-bg""#) && s.contains("url(#cockpit-logo-bg)"));
        assert!(!s.contains("<title") && !s.contains("<script"));
        // die fuenf Haken-Kacheln (voll weiss) und das Raster dahinter
        assert_eq!(s.matches("<rect").count(), 20);
    }
}
