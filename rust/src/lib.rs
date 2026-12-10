//! Ausbildungs-Cockpit 2 – Berichtsheft, Notizen und Programmieren lernen.
//! Komplett in Rust geschrieben, laeuft als WebAssembly im Browser.

pub mod attach;
pub mod demo;
pub mod fs;
pub mod gh;
pub mod import;
pub mod learn;
pub mod material;
pub mod md;
pub mod migrate;
pub mod runner;
pub mod state;
pub mod ui;
pub mod update;
pub mod util;
pub mod week;

use wasm_bindgen::prelude::*;

#[wasm_bindgen(start)]
pub fn start() {
    console_error_panic_hook::set_once();
    // Ladeanzeige aus der HTML-Seite entfernen
    if let Some(el) = util::document().get_element_by_id("loading") {
        el.remove();
    }
    leptos::mount::mount_to_body(ui::App);
}
