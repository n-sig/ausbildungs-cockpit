//! Lerninhalte (eingebettet) und Lernfortschritt.

use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::OnceLock;

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Unit {
    pub id: String,
    pub title: String,
    pub icon: String,
    pub goal: String,
    pub lessons: Vec<Lesson>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Example {
    #[serde(default = "py")]
    pub lang: String,
    pub code: String,
    #[serde(default)]
    pub output: String,
    #[serde(default)]
    pub note: String,
    #[serde(default)]
    pub stdin: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Lesson {
    pub id: String,
    pub title: String,
    pub minutes: u32,
    pub intro: String,
    #[serde(default)]
    pub example: Option<Example>,
    pub steps: Vec<Step>,
    pub merke: String,
    pub fehler: String,
}

fn py() -> String {
    "python".into()
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq)]
pub struct Test {
    pub name: String,
    pub code: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
#[serde(tag = "type", rename_all = "lowercase")]
pub enum Step {
    Predict {
        #[serde(default = "py")]
        lang: String,
        code: String,
        question: String,
        choices: Vec<String>,
        answer: usize,
        explain: String,
        #[serde(default)]
        stdin: Vec<String>,
    },
    Quiz {
        question: String,
        choices: Vec<String>,
        answer: usize,
        explain: String,
    },
    Parsons {
        #[serde(default = "py")]
        lang: String,
        prompt: String,
        lines: Vec<String>,
        #[serde(default)]
        distractors: Vec<String>,
        #[serde(default)]
        output: String,
        explain: String,
        #[serde(default)]
        stdin: Vec<String>,
    },
    Fill {
        #[serde(default = "py")]
        lang: String,
        prompt: String,
        code: String,
        answers: Vec<Vec<String>>,
        #[serde(default)]
        output: String,
        explain: String,
    },
    Bug {
        #[serde(default = "py")]
        lang: String,
        prompt: String,
        code: String,
        line: usize,
        fix: String,
        #[serde(default)]
        output: String,
        explain: String,
    },
    Write {
        prompt: String,
        starter: String,
        solution: String,
        tests: Vec<Test>,
        hints: Vec<String>,
        #[serde(default)]
        stdin: Vec<String>,
        explain: String,
    },
}

impl Step {
    pub fn label(&self) -> &'static str {
        match self {
            Step::Predict { .. } => "Vorhersagen",
            Step::Quiz { .. } => "Verstehen",
            Step::Parsons { .. } => "Ordnen",
            Step::Fill { .. } => "Lücken füllen",
            Step::Bug { .. } => "Fehler finden",
            Step::Write { .. } => "Selbst schreiben",
        }
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Card {
    pub q: String,
    pub a: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct Deck {
    pub id: String,
    pub title: String,
    pub cards: Vec<Card>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
struct Decks {
    decks: Vec<Deck>,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
pub struct SpickSection {
    pub title: String,
    #[serde(default)]
    pub rows: Vec<Vec<String>>,
    #[serde(default)]
    pub text: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq)]
struct Spick {
    sections: Vec<SpickSection>,
}

const UNIT_SRC: [&str; 11] = [
    include_str!("../content/u01.json"),
    include_str!("../content/u02.json"),
    include_str!("../content/u03.json"),
    include_str!("../content/u04.json"),
    include_str!("../content/u05.json"),
    include_str!("../content/u06.json"),
    include_str!("../content/u07.json"),
    include_str!("../content/u08.json"),
    include_str!("../content/u09.json"),
    include_str!("../content/u10.json"),
    include_str!("../content/u11.json"),
];

pub fn units() -> &'static Vec<Unit> {
    static U: OnceLock<Vec<Unit>> = OnceLock::new();
    U.get_or_init(|| UNIT_SRC.iter().filter_map(|s| serde_json::from_str::<Unit>(s).ok()).collect())
}

pub fn decks() -> &'static Vec<Deck> {
    static D: OnceLock<Vec<Deck>> = OnceLock::new();
    D.get_or_init(|| {
        serde_json::from_str::<Decks>(include_str!("../content/karten.json")).map(|d| d.decks).unwrap_or_default()
    })
}

pub fn spick() -> &'static Vec<SpickSection> {
    static S: OnceLock<Vec<SpickSection>> = OnceLock::new();
    S.get_or_init(|| {
        serde_json::from_str::<Spick>(include_str!("../content/spick.json")).map(|s| s.sections).unwrap_or_default()
    })
}

pub fn all_lessons() -> Vec<(&'static Unit, &'static Lesson)> {
    units().iter().flat_map(|u| u.lessons.iter().map(move |l| (u, l))).collect()
}

pub fn find_lesson(id: &str) -> Option<(&'static Unit, &'static Lesson)> {
    all_lessons().into_iter().find(|(_, l)| l.id == id)
}

// ---------------------------------------------------------------------------
// Fortschritt (liegt in 01_Berichtsheft/.cockpit.json, damit alle Geraete ihn sehen)
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct CardState {
    #[serde(rename = "b")]
    pub box_: u8,
    #[serde(rename = "d")]
    pub due: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct OwnCard {
    pub id: String,
    pub q: String,
    pub a: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize, PartialEq)]
pub struct Progress {
    /// Lektion -> Datum, an dem sie abgeschlossen wurde
    #[serde(default)]
    pub done: BTreeMap<String, String>,
    /// Tage mit Lernaktivitaet (fuer die Serie)
    #[serde(default)]
    pub days: BTreeSet<String>,
    /// Karteikarte "deck:index" bzw. "own:id" -> Box und naechste Faelligkeit
    #[serde(default)]
    pub cards: BTreeMap<String, CardState>,
    #[serde(default)]
    pub own: Vec<OwnCard>,
    /// Zuletzt geoeffnete Lektion
    #[serde(default)]
    pub last: String,
}

impl Progress {
    pub fn merge_from(&mut self, other: &Progress) {
        for (k, v) in &other.done {
            self.done.entry(k.clone()).or_insert_with(|| v.clone());
        }
        self.days.extend(other.days.iter().cloned());
        for (k, v) in &other.cards {
            match self.cards.get(k) {
                Some(mine) if mine.due >= v.due => {}
                _ => {
                    self.cards.insert(k.clone(), v.clone());
                }
            }
        }
        for c in &other.own {
            if !self.own.iter().any(|m| m.id == c.id) {
                self.own.push(c.clone());
            }
        }
        if self.last.is_empty() {
            self.last = other.last.clone();
        }
    }

    /// Tage in Folge mit Lernaktivitaet bis heute (oder gestern).
    pub fn streak(&self, today: chrono::NaiveDate) -> u32 {
        let mut d = today;
        if !self.days.contains(&crate::util::iso_date(d)) {
            d -= chrono::Duration::days(1);
        }
        let mut n = 0;
        while self.days.contains(&crate::util::iso_date(d)) {
            n += 1;
            d -= chrono::Duration::days(1);
        }
        n
    }

    pub fn next_lesson(&self) -> Option<(&'static Unit, &'static Lesson)> {
        all_lessons().into_iter().find(|(_, l)| !self.done.contains_key(&l.id))
    }
}

/// Leitner-Intervalle in Tagen je Box (1..=5)
pub fn interval_days(b: u8) -> i64 {
    match b {
        0 | 1 => 1,
        2 => 2,
        3 => 4,
        4 => 8,
        _ => 16,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn content_parses() {
        assert_eq!(units().len(), UNIT_SRC.len(), "alle Einheiten muessen sich parsen lassen");
        assert_eq!(all_lessons().len(), 3 * UNIT_SRC.len());
        assert!(decks().len() >= 4);
        assert!(spick().len() >= 10);
        for (_, l) in all_lessons() {
            for s in &l.steps {
                if let Step::Fill { code, answers, .. } = s {
                    assert_eq!(code.matches("___").count(), answers.len(), "{}", l.id);
                }
            }
        }
    }
}
