//! Bruecke zur Python-Umgebung (`python-runner.html`).
//!
//! Python (Pyodide = echtes CPython als WebAssembly) laeuft in einem
//! abgeschotteten iframe ohne Zugriff auf Token oder Speicher dieser Seite,
//! dort in einem Worker, der bei Endlosschleifen nach einigen Sekunden
//! beendet wird.

use serde::{Deserialize, Serialize};
use std::cell::RefCell;
use std::collections::HashMap;
use wasm_bindgen::prelude::*;
use wasm_bindgen::JsCast;

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct PyError {
    #[serde(rename = "type")]
    pub kind: String,
    #[serde(default)]
    pub line: Option<u32>,
    #[serde(default)]
    pub msg: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct TestResult {
    pub name: String,
    pub ok: bool,
    #[serde(default)]
    pub msg: String,
}

#[derive(Clone, Debug, Default, Deserialize, PartialEq)]
pub struct RunResult {
    #[serde(default)]
    pub out: String,
    #[serde(default)]
    pub error: Option<PyError>,
    #[serde(default)]
    pub tests: Vec<TestResult>,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Outcome {
    Done(RunResult),
    /// Zeitlimit (Endlosschleife?), Laden fehlgeschlagen (offline?) usw.
    Failed(String),
}

#[derive(Serialize)]
struct Req<'a> {
    #[serde(rename = "type")]
    kind: &'a str,
    id: u32,
    code: &'a str,
    stdin: &'a [String],
    tests: &'a [crate::learn::Test],
}

type Callback = Box<dyn FnOnce(Outcome)>;

struct Runner {
    frame: web_sys::HtmlIFrameElement,
    ready: bool,
    queue: Vec<String>,
    pending: HashMap<u32, Callback>,
    seq: u32,
}

thread_local! {
    static RUNNER: RefCell<Option<Runner>> = const { RefCell::new(None) };
}

fn post(frame: &web_sys::HtmlIFrameElement, msg: &str) {
    if let Some(w) = frame.content_window() {
        let _ = w.post_message(&JsValue::from_str(msg), "*");
    }
}

fn ensure() {
    RUNNER.with(|r| {
        if r.borrow().is_some() {
            return;
        }
        let doc = crate::util::document();
        let frame: web_sys::HtmlIFrameElement = doc.create_element("iframe").unwrap().unchecked_into();
        let _ = frame.set_attribute("sandbox", "allow-scripts");
        let _ = frame.set_attribute("src", "python-runner.html");
        let _ = frame.set_attribute("title", "Python-Umgebung");
        let _ = frame.set_attribute("aria-hidden", "true");
        let _ = frame.set_attribute("style", "display:none");
        let _ = doc.body().unwrap().append_child(&frame);

        let cb = Closure::<dyn FnMut(web_sys::MessageEvent)>::new(move |ev: web_sys::MessageEvent| on_message(ev));
        let _ = crate::util::window().add_event_listener_with_callback("message", cb.as_ref().unchecked_ref());
        cb.forget();

        *r.borrow_mut() = Some(Runner { frame, ready: false, queue: vec![], pending: HashMap::new(), seq: 0 });
    });
}

#[derive(Deserialize)]
struct Msg {
    #[serde(rename = "type")]
    kind: String,
    #[serde(default)]
    id: u32,
    #[serde(default)]
    json: String,
    #[serde(default)]
    msg: String,
    #[serde(default)]
    reason: String,
}

fn on_message(ev: web_sys::MessageEvent) {
    let Some(text) = ev.data().as_string() else { return };
    // Nur Nachrichten aus unserem eigenen iframe annehmen
    let from_frame = RUNNER.with(|r| {
        r.borrow().as_ref().and_then(|run| run.frame.content_window()).map(|w| {
            ev.source().map(|s| js_sys::Object::is(&s, w.as_ref())).unwrap_or(false)
        })
    });
    if from_frame != Some(true) {
        return;
    }
    let Ok(msg) = serde_json::from_str::<Msg>(&text) else { return };
    match msg.kind.as_str() {
        "ready" => RUNNER.with(|r| {
            if let Some(run) = r.borrow_mut().as_mut() {
                run.ready = true;
                for m in run.queue.drain(..) {
                    post(&run.frame, &m);
                }
            }
        }),
        "result" | "fail" => {
            let cb = RUNNER.with(|r| r.borrow_mut().as_mut().and_then(|run| run.pending.remove(&msg.id)));
            if let Some(cb) = cb {
                let outcome = if msg.kind == "result" {
                    match serde_json::from_str::<RunResult>(&msg.json) {
                        Ok(r) => Outcome::Done(r),
                        Err(_) => Outcome::Failed("Antwort der Python-Umgebung unlesbar.".into()),
                    }
                } else {
                    Outcome::Failed(match msg.reason.as_str() {
                        "timeout" => "Zeitlimit überschritten: Dein Programm lief länger als 5 Sekunden, wahrscheinlich in einer Endlosschleife.".into(),
                        "load" => "Python konnte nicht geladen werden. Für Code-Übungen brauchst du einmal Internet (ca. 10 MB, danach aus dem Zwischenspeicher).".into(),
                        _ => format!("Die Python-Umgebung ist abgestürzt: {}", msg.msg),
                    })
                };
                cb(outcome);
            }
        }
        _ => {}
    }
}

/// Python-Code ausfuehren. `tests` leer = nur ausfuehren.
pub fn run(code: &str, stdin: &[String], tests: &[crate::learn::Test], cb: impl FnOnce(Outcome) + 'static) {
    ensure();
    RUNNER.with(|r| {
        let mut b = r.borrow_mut();
        let run = b.as_mut().unwrap();
        run.seq += 1;
        let id = run.seq;
        let msg = serde_json::to_string(&Req { kind: "run", id, code, stdin, tests }).unwrap_or_default();
        run.pending.insert(id, Box::new(cb));
        if run.ready {
            post(&run.frame, &msg);
        } else {
            run.queue.push(msg);
        }
    });
}

/// Python schon im Hintergrund laden (beim Oeffnen einer Lektion).
pub fn warm_up() {
    ensure();
}

/// Python-Fehler fuer Anfaenger erklaeren.
pub fn explain_error(e: &PyError) -> String {
    let hint = match e.kind.as_str() {
        "SyntaxError" => "Python versteht die Schreibweise nicht. Prüfe Klammern, Anführungszeichen und den Doppelpunkt am Ende von if/for/while/def.",
        "IndentationError" | "TabError" => "Die Einrückung stimmt nicht. Alles, was zu einem Block gehört, braucht genau gleich viele Leerzeichen (meist 4).",
        "NameError" => "Python kennt diesen Namen nicht. Prüfe die Schreibweise, auch Groß-/Kleinschreibung, und ob die Variable vorher angelegt ist.",
        "TypeError" => "Datentypen passen nicht zusammen, zum Beispiel Text + Zahl. Wandle mit int(), float() oder str() um.",
        "ValueError" => "Der Wert passt nicht, zum Beispiel int(\"abc\"). Prüfe, was wirklich in der Variable steht.",
        "IndexError" => "Diesen Index gibt es in der Liste nicht. Die Zählung beginnt bei 0, der letzte Index ist len(liste) - 1.",
        "KeyError" => "Diesen Schlüssel gibt es im Wörterbuch (dict) nicht. Prüfe die Schreibweise oder nutze .get().",
        "ZeroDivisionError" => "Durch 0 kann man nicht teilen. Prüfe vorher mit if, ob der Teiler 0 ist.",
        "AttributeError" => "Diese Methode oder Eigenschaft gibt es für diesen Datentyp nicht. Prüfe den Namen nach dem Punkt auf Tippfehler.",
        "EOFError" => "Dein Programm fragt öfter mit input() nach Eingaben, als die Aufgabe vorsieht.",
        "RecursionError" => "Eine Funktion ruft sich endlos selbst auf.",
        "AssertionError" => "Eine Prüfung (assert) ist fehlgeschlagen.",
        _ => "Lies die Meldung von unten nach oben: Fehlertyp, Text und Zeilennummer zeigen, wo der Fehler liegt.",
    };
    let line = e.line.map(|l| format!(" in Zeile {}", l)).unwrap_or_default();
    format!("{}{}: {}\nHinweis: {}", e.kind, line, e.msg, hint)
}
