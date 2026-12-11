//! Kleine Helfer: Browser-Zugriffe, Zeit, Zahlen, Base64, Hash.

use base64::Engine;
use chrono::{Datelike, Local, NaiveDate, NaiveDateTime, Timelike};
use wasm_bindgen::JsCast;

pub fn window() -> web_sys::Window {
    web_sys::window().expect("kein window")
}

pub fn document() -> web_sys::Document {
    window().document().expect("kein document")
}

// ---------------------------------------------------------------------------
// localStorage
// ---------------------------------------------------------------------------

fn storage() -> Option<web_sys::Storage> {
    window().local_storage().ok().flatten()
}

/// Gibt es localStorage ueberhaupt (nicht vom Browser gesperrt)?
pub fn has_storage() -> bool {
    storage().is_some()
}

pub fn ls_get(key: &str) -> Option<String> {
    storage()?.get_item(key).ok().flatten()
}

/// Gibt false zurueck, wenn der Browser nicht speichern konnte (Kontingent).
pub fn ls_set(key: &str, value: &str) -> bool {
    storage().map(|s| s.set_item(key, value).is_ok()).unwrap_or(false)
}

pub fn ls_remove(key: &str) {
    if let Some(s) = storage() {
        let _ = s.remove_item(key);
    }
}

pub fn ls_get_json<T: serde::de::DeserializeOwned>(key: &str) -> Option<T> {
    ls_get(key).and_then(|s| serde_json::from_str(&s).ok())
}

pub fn ls_set_json<T: serde::Serialize>(key: &str, value: &T) -> bool {
    serde_json::to_string(value).map(|s| ls_set(key, &s)).unwrap_or(false)
}

// ---------------------------------------------------------------------------
// Zeit
// ---------------------------------------------------------------------------

pub fn now() -> NaiveDateTime {
    Local::now().naive_local()
}

pub fn today() -> NaiveDate {
    now().date()
}

pub fn now_ms() -> f64 {
    js_sys::Date::now()
}

pub fn now_iso() -> String {
    String::from(js_sys::Date::new_0().to_iso_string())
}

/// 2026-12-09
pub fn iso_date(d: NaiveDate) -> String {
    format!("{:04}-{:02}-{:02}", d.year(), d.month(), d.day())
}

pub fn parse_iso_date(s: &str) -> Option<NaiveDate> {
    NaiveDate::parse_from_str(s.trim(), "%Y-%m-%d").ok()
}

/// 09.12.
pub fn de_short(d: NaiveDate) -> String {
    format!("{:02}.{:02}.", d.day(), d.month())
}

/// 09.12.2026
pub fn de_date(d: NaiveDate) -> String {
    format!("{:02}.{:02}.{:04}", d.day(), d.month(), d.year())
}

/// Zeitstempel fuer Dateinamen ohne Doppelpunkt: 2026-12-09_143005
pub fn file_stamp() -> String {
    let n = now();
    format!(
        "{:04}-{:02}-{:02}_{:02}{:02}{:02}",
        n.year(),
        n.month(),
        n.day(),
        n.hour(),
        n.minute(),
        n.second()
    )
}

// ---------------------------------------------------------------------------
// Zahlen
// ---------------------------------------------------------------------------

/// Stunden deutsch: 7,75 / 8 / 1,5
pub fn fmt_h(h: f64) -> String {
    let r = (h * 100.0).round() / 100.0;
    let s = if (r - r.trunc()).abs() < 1e-9 {
        format!("{}", r as i64)
    } else if ((r * 10.0) - (r * 10.0).trunc()).abs() < 1e-9 {
        format!("{:.1}", r)
    } else {
        format!("{:.2}", r)
    };
    s.replace('.', ",")
}

/// Stunden fuer Markdown/v1-Kompatibilitaet mit Punkt: 7.75
pub fn fmt_h_dot(h: f64) -> String {
    fmt_h(h).replace(',', ".")
}

/// "1,5" / "1.5" / "1:30" / "90m" -> Stunden
pub fn parse_hours(s: &str) -> Option<f64> {
    let t = s.trim().to_lowercase().replace(' ', "");
    let t = t.trim_end_matches('h');
    if t.is_empty() {
        return None;
    }
    if let Some(m) = t.strip_suffix('m') {
        return m.parse::<f64>().ok().map(|v| v / 60.0).filter(|v| *v >= 0.0 && *v <= 24.0);
    }
    if let Some((a, b)) = t.split_once(':') {
        let h: f64 = a.parse().ok()?;
        let m: f64 = b.parse().ok()?;
        let v = h + m / 60.0;
        return (v >= 0.0 && v <= 24.0).then_some(v);
    }
    t.replace(',', ".").parse::<f64>().ok().filter(|v| *v >= 0.0 && *v <= 24.0)
}

// ---------------------------------------------------------------------------
// Base64 / Bytes
// ---------------------------------------------------------------------------

pub fn b64_encode(bytes: &[u8]) -> String {
    base64::engine::general_purpose::STANDARD.encode(bytes)
}

pub fn b64_decode(s: &str) -> Option<Vec<u8>> {
    let clean: String = s.chars().filter(|c| !c.is_whitespace()).collect();
    base64::engine::general_purpose::STANDARD.decode(clean).ok()
}

pub fn b64_decode_str(s: &str) -> Option<String> {
    b64_decode(s).and_then(|b| String::from_utf8(b).ok())
}

// ---------------------------------------------------------------------------
// Hash (exakt wie hashStr() aus Version 1, arbeitet auf UTF-16-Einheiten)
// ---------------------------------------------------------------------------

fn to_base36(mut n: u32) -> String {
    if n == 0 {
        return "0".into();
    }
    let digits = b"0123456789abcdefghijklmnopqrstuvwxyz";
    let mut out = Vec::new();
    while n > 0 {
        out.push(digits[(n % 36) as usize]);
        n /= 36;
    }
    out.reverse();
    String::from_utf8(out).unwrap_or_default()
}

pub fn hash_str(s: &str) -> String {
    let mut h1: u32 = 0xdeadbeef;
    let mut h2: u32 = 0x41c6ce57;
    for ch in s.encode_utf16() {
        let ch = ch as u32;
        h1 = (h1 ^ ch).wrapping_mul(2654435761);
        h2 = (h2 ^ ch).wrapping_mul(1597334677);
    }
    h1 = (h1 ^ (h1 >> 16)).wrapping_mul(2246822507) ^ (h2 ^ (h2 >> 13)).wrapping_mul(3266489909);
    h2 = (h2 ^ (h2 >> 16)).wrapping_mul(2246822507) ^ (h1 ^ (h1 >> 13)).wrapping_mul(3266489909);
    format!("{}{}", to_base36(h2), to_base36(h1))
}

// ---------------------------------------------------------------------------
// IDs, Text
// ---------------------------------------------------------------------------

thread_local! {
    static ID_COUNTER: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
}

/// Eindeutige, zeitlich sortierbare ID (wie v1: Millisekunden, plus Zaehler).
pub fn new_id() -> String {
    let c = ID_COUNTER.with(|c| {
        let v = c.get().wrapping_add(1);
        c.set(v);
        v
    });
    format!("{}{:03}", now_ms() as i64, c % 1000)
}

/// Fuer Dateinamen: nur a-z0-9-, Umlaute umschreiben, max 40 Zeichen.
pub fn slug(s: &str) -> String {
    let mut out = String::new();
    for ch in s.trim().to_lowercase().chars() {
        match ch {
            'ä' => out.push_str("ae"),
            'ö' => out.push_str("oe"),
            'ü' => out.push_str("ue"),
            'ß' => out.push_str("ss"),
            c if c.is_ascii_alphanumeric() => out.push(c),
            _ => {
                if !out.ends_with('-') && !out.is_empty() {
                    out.push('-')
                }
            }
        }
        if out.len() >= 40 {
            break;
        }
    }
    let t = out.trim_matches('-').to_string();
    if t.is_empty() {
        "notiz".into()
    } else {
        t
    }
}

pub fn escape_html(s: &str) -> String {
    let mut o = String::with_capacity(s.len());
    for c in s.chars() {
        match c {
            '&' => o.push_str("&amp;"),
            '<' => o.push_str("&lt;"),
            '>' => o.push_str("&gt;"),
            '"' => o.push_str("&quot;"),
            '\'' => o.push_str("&#39;"),
            _ => o.push(c),
        }
    }
    o
}

// ---------------------------------------------------------------------------
// Browser-Aktionen
// ---------------------------------------------------------------------------

pub fn copy_text(text: &str) {
    let clip = window().navigator().clipboard();
    let _ = clip.write_text(text);
}

/// Warten, ohne den Browser anzuhalten
pub async fn sleep(ms: i32) {
    let p = js_sys::Promise::new(&mut |res, _| {
        if let Some(w) = web_sys::window() {
            let _ = w.set_timeout_with_callback_and_timeout_and_arguments_0(&res, ms);
        }
    });
    let _ = wasm_bindgen_futures::JsFuture::from(p).await;
}

/// Kopieren mit Rueckmeldung: false, wenn der Browser es ablehnt (keine Berechtigung, kein Fokus)
pub async fn copy_text_checked(text: &str) -> bool {
    let clip = window().navigator().clipboard();
    wasm_bindgen_futures::JsFuture::from(clip.write_text(text)).await.is_ok()
}

pub fn confirm(msg: &str) -> bool {
    window().confirm_with_message(msg).unwrap_or(false)
}

pub fn prompt(msg: &str, default: &str) -> Option<String> {
    window().prompt_with_message_and_default(msg, default).ok().flatten()
}

/// Bytes als Blob-URL (fuer Bilder, Audio, PDF, Downloads).
pub fn blob_url(bytes: &[u8], mime: &str) -> Option<String> {
    let arr = js_sys::Uint8Array::from(bytes);
    let parts = js_sys::Array::new();
    parts.push(&arr.buffer());
    let opts = web_sys::BlobPropertyBag::new();
    opts.set_type(mime);
    let blob = web_sys::Blob::new_with_buffer_source_sequence_and_options(&parts, &opts).ok()?;
    web_sys::Url::create_object_url_with_blob(&blob).ok()
}

pub fn download(bytes: &[u8], mime: &str, filename: &str) {
    if let Some(url) = blob_url(bytes, mime) {
        if let Ok(a) = document().create_element("a") {
            let a: web_sys::HtmlAnchorElement = a.unchecked_into();
            a.set_href(&url);
            a.set_download(filename);
            a.click();
        }
        let u = url.clone();
        leptos::prelude::set_timeout(
            move || {
                let _ = web_sys::Url::revoke_object_url(&u);
            },
            std::time::Duration::from_secs(30),
        );
    }
}

pub fn open_url(url: &str) {
    let _ = window().open_with_url_and_target_and_features(url, "_blank", "noopener");
}

pub fn mime_for(path: &str) -> &'static str {
    let ext = path.rsplit('.').next().unwrap_or("").to_lowercase();
    match ext.as_str() {
        "png" => "image/png",
        "jpg" | "jpeg" => "image/jpeg",
        "gif" => "image/gif",
        "webp" => "image/webp",
        "svg" => "image/svg+xml",
        "pdf" => "application/pdf",
        "oga" | "ogg" | "opus" => "audio/ogg",
        "mp3" => "audio/mpeg",
        "m4a" => "audio/mp4",
        "wav" => "audio/wav",
        "md" | "txt" => "text/plain;charset=utf-8",
        "json" => "application/json",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hash_matches_v1() {
        // Referenzwerte mit hashStr() aus v1 (node) erzeugt.
        assert_eq!(hash_str(""), "k4n83c7h0j2b");
        assert_eq!(hash_str("abc"), "y0biex7f9bbh");
        assert_eq!(hash_str("Größe ✓"), "1tiz8ipq24drw");
        assert_eq!(hash_str("😀x"), "1yjycru1ayun52");
    }

    #[test]
    fn hours() {
        assert_eq!(fmt_h(7.75), "7,75");
        assert_eq!(fmt_h(8.0), "8");
        assert_eq!(fmt_h(1.5), "1,5");
        assert_eq!(parse_hours("1,5"), Some(1.5));
        assert_eq!(parse_hours("1:30"), Some(1.5));
        assert_eq!(parse_hours("45m"), Some(0.75));
        assert_eq!(parse_hours("x"), None);
    }

    #[test]
    fn slugs() {
        assert_eq!(slug("VLAN-Übung: Teil 2!"), "vlan-uebung-teil-2");
        assert_eq!(slug("???"), "notiz");
    }
}
