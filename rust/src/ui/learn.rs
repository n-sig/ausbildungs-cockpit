//! Lernen: Programmieren Schritt fuer Schritt (Python + Pseudocode fuer die AP1).
//!
//! Didaktik (PRIMM): erst Code lesen und vorhersagen, dann untersuchen, ordnen,
//! Luecken fuellen, Fehler finden - und erst zum Schluss selbst schreiben.

use crate::learn::{self, interval_days, Lesson, Progress, Step, Test, Unit};
use crate::runner::{self, Outcome};
use crate::state::*;
use crate::ui::icons::Icon;
use crate::ui::notes::ToReport;
use crate::ui::widgets::{CodeBlock, CodeEditor};
use crate::util::*;
use chrono::Duration;
use leptos::prelude::*;
use std::collections::HashSet;

const PLAY_KEY: &str = "cockpit2_playground";
const PLAY_STDIN_KEY: &str = "cockpit2_playground_stdin";
const NEW_PER_SESSION: usize = 10;
const DEFAULT_PLAY_STDIN: &str = "srv01";
const DEFAULT_PLAY: &str = "# Strg + Enter führt den Code aus.\n\nhost = input(\"Hostname: \")\nfor port in [22, 80, 443]:\n    print(host + \":\" + str(port))\n";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Sub {
    Pfad,
    Karten,
    Spick,
    Spielwiese,
}

#[derive(Clone, Copy)]
struct LearnCtx {
    sub: RwSignal<Sub>,
    lesson: RwSignal<Option<String>>,
    play: RwSignal<String>,
}

fn md(t: &str) -> String {
    crate::md::render(t, "")
}

fn inline_md(t: &str) -> String {
    let h = md(t);
    let s = h.trim();
    if s.starts_with("<p>") && s.ends_with("</p>") && s.matches("<p>").count() == 1 {
        s[3..s.len() - 4].to_string()
    } else {
        s.to_string()
    }
}

fn seed_of(s: &str) -> u64 {
    let mut h: u64 = 1469598103934665603;
    for b in s.bytes() {
        h ^= b as u64;
        h = h.wrapping_mul(1099511628211);
    }
    h
}

/// Feste, aber "zufaellig" wirkende Reihenfolge (gleich auf allen Geraeten).
fn shuffled(n: usize, mut seed: u64) -> Vec<usize> {
    let mut v: Vec<usize> = (0..n).collect();
    for i in (1..n).rev() {
        seed = seed.wrapping_mul(6364136223846793005).wrapping_add(1442695040888963407);
        let j = ((seed >> 33) as usize) % (i + 1);
        v.swap(i, j);
    }
    v
}

fn lesson_count() -> usize {
    learn::all_lessons().len()
}

fn done_count(p: &Progress) -> usize {
    learn::all_lessons().iter().filter(|(_, l)| p.done.contains_key(&l.id)).count()
}

// ---------------------------------------------------------------------------
// Karteikarten-Hilfen
// ---------------------------------------------------------------------------

#[derive(Clone, Debug, PartialEq)]
struct CardItem {
    key: String,
    q: String,
    a: String,
}

fn deck_cards(deck: &str, p: &Progress) -> Vec<CardItem> {
    if deck == "own" {
        return p.own.iter().map(|c| CardItem { key: format!("own:{}", c.id), q: c.q.clone(), a: c.a.clone() }).collect();
    }
    learn::decks()
        .iter()
        .find(|d| d.id == deck)
        .map(|d| {
            d.cards
                .iter()
                .enumerate()
                .map(|(i, c)| CardItem { key: format!("{}:{}", d.id, i), q: c.q.clone(), a: c.a.clone() })
                .collect()
        })
        .unwrap_or_default()
}

fn all_deck_ids() -> Vec<String> {
    let mut v: Vec<String> = learn::decks().iter().map(|d| d.id.clone()).collect();
    v.push("own".into());
    v
}

fn is_due(key: &str, p: &Progress, today_s: &str) -> bool {
    p.cards.get(key).map(|s| s.due.as_str() <= today_s).unwrap_or(false)
}

fn is_new(key: &str, p: &Progress) -> bool {
    !p.cards.contains_key(key)
}

fn due_total(p: &Progress) -> usize {
    let t = iso_date(today());
    all_deck_ids().iter().flat_map(|d| deck_cards(d, p)).filter(|c| is_due(&c.key, p, &t)).count()
}

// ---------------------------------------------------------------------------
// Hauptansicht
// ---------------------------------------------------------------------------

#[component]
pub fn LearnView() -> impl IntoView {
    let ctx = ctx();
    let lc = LearnCtx {
        sub: RwSignal::new(Sub::Pfad),
        lesson: RwSignal::new(None),
        play: RwSignal::new(ls_get(PLAY_KEY).unwrap_or_else(|| DEFAULT_PLAY.to_string())),
    };
    provide_context(lc);
    let progress = Memo::new(move |_| ctx.shared.with(|s| s.learn.clone()));
    let streak = move || progress.with(|p| p.streak(today()));
    let due = Memo::new(move |_| progress.with(due_total));

    let tab = move |s: Sub, label: &'static str| {
        view! {
            <button class="subtab" class:active=move || lc.sub.get() == s && lc.lesson.get().is_none()
                on:click=move |_| { lc.lesson.set(None); lc.sub.set(s); }>{label}</button>
        }
    };

    view! {
        <div class="learn">
            <div class="learn-head card">
                <div class="stats">
                    <div class="stat" title="Tage in Folge, an denen du gelernt hast">
                        <span class="stat-n">{move || streak().to_string()}</span>
                        <span class="stat-l">{move || if streak() == 1 { "Tag in Folge" } else { "Tage in Folge" }}</span>
                    </div>
                    <div class="stat">
                        <span class="stat-n">{move || format!("{}/{}", progress.with(done_count), lesson_count())}</span>
                        <span class="stat-l">"Lektionen"</span>
                    </div>
                    <div class="stat">
                        <span class="stat-n">{move || due.get()}</span>
                        <span class="stat-l">"Karten fällig"</span>
                    </div>
                </div>
                <nav class="subtabs">
                    {tab(Sub::Pfad, "Lernpfad")}
                    {tab(Sub::Karten, "Karteikarten")}
                    {tab(Sub::Spick, "Spickzettel")}
                    {tab(Sub::Spielwiese, "Spielwiese")}
                </nav>
            </div>
            {move || match lc.lesson.get() {
                Some(id) => view! { <LessonPlayer id=id/> }.into_any(),
                None => match lc.sub.get() {
                    Sub::Pfad => view! { <Path/> }.into_any(),
                    Sub::Karten => view! { <Cards/> }.into_any(),
                    Sub::Spick => view! { <Spick/> }.into_any(),
                    Sub::Spielwiese => view! { <Playground/> }.into_any(),
                },
            }}
        </div>
    }
}

// ---------------------------------------------------------------------------
// Lernpfad
// ---------------------------------------------------------------------------

#[component]
fn Path() -> impl IntoView {
    let ctx = ctx();
    let lc = expect_context::<LearnCtx>();
    let progress = Memo::new(move |_| ctx.shared.with(|s| s.learn.clone()));
    let open = move |id: String| {
        lc.lesson.set(Some(id));
        crate::util::window().scroll_to_with_x_and_y(0.0, 0.0);
    };

    view! {
        {move || {
            let p = progress.get();
            match p.next_lesson() {
                Some((u, l)) => {
                    let id = l.id.clone();
                    let first = p.done.is_empty();
                    view! {
                        <div class="card next-up">
                            <div>
                                <div class="muted small">{if first { "Erste Lektion" } else { "Als Nächstes" }}</div>
                                <h3>{l.title.clone()}</h3>
                                <div class="muted small">{format!("{} · ca. {} Minuten", u.title, l.minutes)}</div>
                            </div>
                            <button class="btn primary big" on:click=move |_| open(id.clone())>
                                {if first { "Starten" } else { "Weiterlernen" }}
                            </button>
                        </div>
                    }.into_any()
                }
                None => view! {
                    <div class="card next-up done">
                        <div>
                            <h3>"Alle Lektionen abgeschlossen"</h3>
                            <p class="muted">"Wiederhole mit den Karteikarten und probier eigene Ideen in der Spielwiese aus."</p>
                        </div>
                    </div>
                }.into_any(),
            }
        }}
        <div class="card tip">
            <strong>"Lernhinweis: "</strong>
            "Lieber jeden Tag 15 bis 20 Minuten üben als einmal pro Woche mehrere Stunden. "
            "Tippe Code selbst ab, statt ihn zu kopieren, und lies Fehlermeldungen von unten nach oben."
        </div>
        <div class="units">
            {learn::units().iter().enumerate().map(|(ui, u): (usize, &'static Unit)| {
                let total = u.lessons.len();
                view! {
                    <section class="card unit">
                        <header class="unit-head">
                            <div class="grow">
                                <div class="unit-no">{format!("Einheit {}", ui + 1)}</div>
                                <h3>{u.title.clone()}</h3>
                                <p class="muted small">{u.goal.clone()}</p>
                            </div>
                            <span class="pill">{move || format!("{}/{}", progress.with(|p| u.lessons.iter().filter(|l| p.done.contains_key(&l.id)).count()), total)}</span>
                        </header>
                        <ul class="lessons">
                            {u.lessons.iter().map(|l: &'static Lesson| {
                                let id = l.id.clone();
                                let id2 = l.id.clone();
                                view! {
                                    <li>
                                        <button class="lesson-item" on:click=move |_| open(id.clone())>
                                            <span class="check">{move || progress.with(|p| p.done.contains_key(&id2)).then(|| view! {
                                                <Icon name="check"/><span class="sr-only">"Erledigt: "</span>
                                            })}</span>
                                            <span class="grow">{l.title.clone()}</span>
                                            <span class="muted small">{format!("{} Min.", l.minutes)}</span>
                                        </button>
                                    </li>
                                }
                            }).collect_view()}
                        </ul>
                    </section>
                }
            }).collect_view()}
        </div>
    }
}

// ---------------------------------------------------------------------------
// Lektion
// ---------------------------------------------------------------------------

#[component]
fn LessonPlayer(id: String) -> impl IntoView {
    let ctx = ctx();
    let lc = expect_context::<LearnCtx>();
    let Some((unit, lesson)) = learn::find_lesson(&id) else {
        return view! { <div class="card">"Lektion nicht gefunden."</div> }.into_any();
    };
    if lesson.steps.iter().any(|s| matches!(s, Step::Write { .. })) {
        runner::warm_up();
    }
    let n = lesson.steps.len();
    let pos = RwSignal::new(0usize);
    let reached = RwSignal::new(0usize);
    let solved = RwSignal::new(false);
    let on_solved = Callback::new(move |_: ()| {
        solved.set(true);
        ctx.mark_learned_today();
    });
    let lesson_id = lesson.id.clone();

    let go = move |to: usize| {
        if to == n + 1 {
            let lid = lesson_id.clone();
            if !ctx.shared.with_untracked(|s| s.learn.done.contains_key(&lid)) {
                ctx.edit_shared(|s| {
                    s.learn.done.insert(lid, iso_date(today()));
                });
            }
            ctx.mark_learned_today();
        }
        solved.set(false);
        reached.update(|r| *r = (*r).max(to));
        pos.set(to);
        if let Ok(Some(el)) = crate::util::document().query_selector(".lesson") {
            el.scroll_into_view();
        }
    };
    let go2 = go.clone();
    let go3 = go.clone();
    let can_next = move || solved.get() || pos.get() < reached.get();
    let back = move |_| lc.lesson.set(None);

    let next_lesson = move || {
        let all = learn::all_lessons();
        let i = all.iter().position(|(_, l)| l.id == lesson.id)?;
        all.get(i + 1).map(|(_, l)| l.id.clone())
    };

    let hours = {
        let h = ((lesson.minutes as f64 / 60.0) * 4.0).ceil() / 4.0;
        fmt_h(h.max(0.25))
    };

    view! {
        <div class="card lesson">
            <div class="lesson-top">
                <button class="btn small" on:click=back><Icon name="chevron-left"/>"Lernpfad"</button>
                <span class="muted small">{format!("Einheit {} · {} · ca. {} Min.", learn::units().iter().position(|x| x.id == unit.id).map_or(0, |i| i + 1), unit.title, lesson.minutes)}</span>
            </div>
            <h2>{lesson.title.clone()}</h2>
            <div class="dots" aria-hidden="true">
                {(0..=n + 1).map(|i| view! {
                    <span class="dot" class:on=move || { reached.get() >= i } class:cur=move || { pos.get() == i }></span>
                }).collect_view()}
            </div>
            {move || {
                let p = pos.get();
                if p == 0 {
                    view! {
                        <div class="md intro" inner_html=md(&lesson.intro)></div>
                        {lesson.example.as_ref().map(|ex| view! {
                            <div class="example">
                                <h4>"Beispiel"</h4>
                                <TryIt code=ex.code.clone() lang=ex.lang.clone() stdin=ex.stdin.clone() output=ex.output.clone()/>
                                {(!ex.note.is_empty()).then(|| view! { <p class="muted small" inner_html=inline_md(&ex.note)></p> })}
                            </div>
                        })}
                    }.into_any()
                } else if p <= n {
                    let step: &'static Step = &lesson.steps[p - 1];
                    view! {
                        <div class="step">
                            <div class="step-label">{format!("Schritt {} von {} · {}", p, n, step.label())}</div>
                            <StepView step=step on_solved=on_solved skey=format!("{}_{}", lesson.id, p)/>
                        </div>
                    }.into_any()
                } else {
                    let nl = next_lesson();
                    view! {
                        <div class="summary">
                            <h3>"Lektion abgeschlossen"</h3>
                            <div class="merke"><strong>"Merke: "</strong><span inner_html=inline_md(&lesson.merke)></span></div>
                            <div class="fehler"><strong>"Typischer Fehler: "</strong><span inner_html=inline_md(&lesson.fehler)></span></div>
                            <div class="row gap wrap">
                                {nl.map(|id| view! {
                                    <button class="btn primary" on:click=move |_| { lc.lesson.set(Some(id.clone())); }>"Nächste Lektion"<Icon name="chevron-right"/></button>
                                })}
                                <button class="btn" on:click=move |_| lc.lesson.set(None)>"Zum Lernpfad"</button>
                                <ToReport text=format!("Lernzeit Programmieren (Python): {}", lesson.title) hours=hours.clone() label="Als Lernzeit ins Berichtsheft eintragen"/>
                            </div>
                        </div>
                    }.into_any()
                }
            }}
            {move || {
                let p = pos.get();
                let go = go2.clone();
                let go_b = go3.clone();
                (p <= n).then(|| view! {
                    <div class="lesson-nav">
                        {(p > 0).then(|| { let g = go_b.clone(); view! { <button class="btn" on:click=move |_| g(p - 1)><Icon name="chevron-left"/>"Zurück"</button> } })}
                        <span class="grow"></span>
                        {(p > 0 && !can_next()).then(|| { let g = go_b.clone(); view! {
                            <button class="linklike muted small" on:click=move |_| g(p + 1)>"Überspringen"</button>
                        } })}
                        <button class="btn primary" disabled=move || { p > 0 && !can_next() } on:click=move |_| go(p + 1)>
                            {if p == n && p > 0 {
                                view! { "Abschließen" }.into_any()
                            } else {
                                view! { "Weiter"<Icon name="chevron-right"/> }.into_any()
                            }}
                        </button>
                    </div>
                })
            }}
        </div>
    }
    .into_any()
}

#[component]
fn StepView(step: &'static Step, on_solved: Callback<()>, skey: String) -> impl IntoView {
    match step {
        Step::Predict { lang, code, question, choices, answer, explain, stdin } => view! {
            <CodeBlock code=code.clone() lang=lang.clone()/>
            {(!stdin.is_empty()).then(|| view! { <p class="muted small">{format!("{}: {}", if lang == "pseudo" { "Eingaben für INPUT" } else { "Eingabe für input()" }, stdin.join(", "))}</p> })}
            <div class="question md" inner_html=md(question)></div>
            <Choices choices=choices answer=*answer explain=explain on_solved=on_solved pre=true/>
        }
        .into_any(),
        Step::Quiz { question, choices, answer, explain } => view! {
            <div class="question md" inner_html=md(question)></div>
            <Choices choices=choices answer=*answer explain=explain on_solved=on_solved/>
        }
        .into_any(),
        Step::Parsons { lang, prompt, lines, distractors, output, explain, .. } => view! {
            <Parsons lang=lang prompt=prompt lines=lines distractors=distractors output=output explain=explain on_solved=on_solved/>
        }
        .into_any(),
        Step::Fill { lang, prompt, code, answers, output, explain } => view! {
            <Fill lang=lang prompt=prompt code=code answers=answers output=output explain=explain on_solved=on_solved/>
        }
        .into_any(),
        Step::Bug { lang, prompt, code, line, fix, output, explain } => view! {
            <Bug lang=lang prompt=prompt code=code line=*line fix=fix output=output explain=explain on_solved=on_solved/>
        }
        .into_any(),
        Step::Write { prompt, starter, solution, tests, hints, stdin, explain } => view! {
            <WriteTask prompt=prompt starter=starter solution=solution tests=tests hints=hints stdin=stdin explain=explain on_solved=on_solved skey=skey/>
        }
        .into_any(),
    }
}

fn feedback(ok: bool, revealed: bool, explain: &str) -> impl IntoView {
    let (cls, head) = if revealed {
        ("feedback info", "Lösung angezeigt.")
    } else if ok {
        ("feedback ok", "Richtig.")
    } else {
        ("feedback bad", "")
    };
    view! {
        <div class=cls>
            <strong>{head}</strong>
            <div class="md" inner_html=md(explain)></div>
        </div>
    }
}

#[component]
fn Choices(
    choices: &'static Vec<String>,
    answer: usize,
    explain: &'static String,
    on_solved: Callback<()>,
    #[prop(optional)] pre: bool,
) -> impl IntoView {
    let order = shuffled(choices.len(), seed_of(&choices.join("\u{1}")));
    let wrong = RwSignal::new(Vec::<usize>::new());
    let done = RwSignal::new(false);
    let revealed = RwSignal::new(false);
    let pick = move |i: usize| {
        if done.get_untracked() {
            return;
        }
        if i == answer {
            done.set(true);
            on_solved.run(());
        } else {
            wrong.update(|w| {
                if !w.contains(&i) {
                    w.push(i)
                }
            });
            if wrong.with_untracked(|w| w.len()) >= 2 || wrong.with_untracked(|w| w.len()) + 1 >= choices.len() {
                revealed.set(true);
                done.set(true);
                on_solved.run(());
            }
        }
    };
    view! {
        <div class="choices">
            {order.into_iter().map(|i| {
                let c = &choices[i];
                let pick = pick.clone();
                view! {
                    <button
                        class="choice"
                        class:correct=move || done.get() && i == answer
                        class:wrong=move || wrong.with(|w| w.contains(&i))
                        disabled=move || done.get() || wrong.with(|w| w.contains(&i))
                        on:click=move |_| pick(i)
                    >
                        {if pre {
                            view! { <pre class="choice-pre">{c.clone()}</pre> }.into_any()
                        } else {
                            view! { <span inner_html=inline_md(c)></span> }.into_any()
                        }}
                    </button>
                }
            }).collect_view()}
        </div>
        {move || {
            if done.get() {
                Some(feedback(!revealed.get(), revealed.get(), explain).into_any())
            } else if !wrong.with(|w| w.is_empty()) {
                Some(view! { <div class="feedback bad">"Stimmt nicht ganz. Du hast noch einen Versuch."</div> }.into_any())
            } else {
                None
            }
        }}
    }
}

#[component]
fn Parsons(
    lang: &'static String,
    prompt: &'static String,
    lines: &'static Vec<String>,
    distractors: &'static Vec<String>,
    output: &'static String,
    explain: &'static String,
    on_solved: Callback<()>,
) -> impl IntoView {
    let all: Vec<String> = lines.iter().chain(distractors.iter()).cloned().collect();
    let mut order = shuffled(all.len(), seed_of(prompt));
    if order.iter().take(lines.len()).copied().eq(0..lines.len()) && all.len() > 1 {
        order.rotate_left(1);
    }
    let all = StoredValue::new(all);
    let pool = RwSignal::new(order);
    let chosen = RwSignal::new(Vec::<usize>::new());
    let status = RwSignal::new(None::<bool>);
    let tries = RwSignal::new(0u32);
    let revealed = RwSignal::new(false);
    let first_wrong = RwSignal::new(None::<usize>);

    let take = move |i: usize| {
        if status.get_untracked() == Some(true) {
            return;
        }
        pool.update(|p| p.retain(|x| *x != i));
        chosen.update(|c| c.push(i));
        status.set(None);
        first_wrong.set(None);
    };
    let give_back = move |i: usize| {
        if status.get_untracked() == Some(true) {
            return;
        }
        chosen.update(|c| c.retain(|x| *x != i));
        pool.update(|p| p.push(i));
        status.set(None);
        first_wrong.set(None);
    };
    let check = move |_| {
        let got: Vec<String> = all.with_value(|a| chosen.get_untracked().iter().map(|i| a[*i].clone()).collect());
        if got == *lines {
            status.set(Some(true));
            on_solved.run(());
        } else {
            status.set(Some(false));
            tries.update(|t| *t += 1);
            let fw = got.iter().zip(lines.iter()).position(|(a, b)| a != b).unwrap_or(got.len().min(lines.len()));
            first_wrong.set(Some(fw));
        }
    };
    let reveal = move |_| {
        chosen.set((0..lines.len()).collect());
        pool.set((lines.len()..lines.len() + distractors.len()).collect());
        revealed.set(true);
        status.set(Some(true));
        on_solved.run(());
    };
    let line_view = move |i: usize| {
        let text = all.with_value(|a| a[i].clone());
        crate::md::highlight(&text, lang)
    };

    view! {
        <div class="question md" inner_html=md(prompt)></div>
        {(!output.is_empty()).then(|| view! { <div class="out-label">"So soll die Ausgabe aussehen:"</div><pre class="output">{output.clone()}</pre> })}
        {(!distractors.is_empty()).then(|| view! { <p class="muted small">"Eine Zeile gehört nicht zum Programm."</p> })}
        <div class="parsons">
            <div class="p-col">
                <div class="p-head">"Zeilen (antippen)"</div>
                <For each=move || pool.get() key=|i| *i children=move |i| view! {
                    <button class="pline" on:click=move |_| take(i)><code inner_html=line_view(i)></code></button>
                }/>
            </div>
            <div class="p-col answer">
                <div class="p-head">"Dein Programm"</div>
                {move || chosen.get().into_iter().enumerate().map(|(pos, i)| view! {
                    <button class="pline" class:bad=move || first_wrong.get() == Some(pos) class:good=move || status.get() == Some(true)
                        on:click=move |_| give_back(i)>
                        <span class="ln">{pos + 1}</span><code inner_html=line_view(i)></code>
                    </button>
                }).collect_view()}
                {move || chosen.with(|c| c.is_empty()).then(|| view! { <div class="muted small p-empty">"Tippe links die Zeilen in der richtigen Reihenfolge an."</div> })}
            </div>
        </div>
        <div class="row gap wrap">
            <button class="btn primary" disabled=move || status.get() == Some(true) || chosen.with(|c| c.is_empty()) on:click=check>"Prüfen"</button>
            <Show when=move || { tries.get() >= 2 && status.get() != Some(true) }>
                <button class="btn" on:click=reveal>"Lösung zeigen"</button>
            </Show>
        </div>
        {move || match status.get() {
            Some(true) => Some(feedback(true, revealed.get(), explain).into_any()),
            Some(false) => Some(view! {
                <div class="feedback bad">
                    {move || match first_wrong.get() {
                        Some(i) if i < chosen.with(|c| c.len()) => format!("Zeile {} passt an dieser Stelle noch nicht. Tippe sie an, um sie zurückzulegen.", i + 1),
                        _ => "Es fehlen noch Zeilen.".to_string(),
                    }}
                </div>
            }.into_any()),
            None => None,
        }}
    }
}

fn norm_answer(s: &str) -> String {
    s.trim().replace(['“', '”', '„'], "\"").replace(['‘', '’'], "'")
}

#[component]
fn Fill(
    lang: &'static String,
    prompt: &'static String,
    code: &'static String,
    answers: &'static Vec<Vec<String>>,
    output: &'static String,
    explain: &'static String,
    on_solved: Callback<()>,
) -> impl IntoView {
    let parts: Vec<String> = crate::md::highlight_parts(code, lang, "___");
    let blanks = parts.len().saturating_sub(1);
    let inputs = RwSignal::new(vec![String::new(); blanks]);
    let result = RwSignal::new(None::<Vec<bool>>);
    let tries = RwSignal::new(0u32);
    let revealed = RwSignal::new(false);
    let solved = move || result.with(|r| r.as_ref().map(|v| v.iter().all(|x| *x)).unwrap_or(false));

    let check = move || {
        let got = inputs.get_untracked();
        let ok: Vec<bool> = (0..blanks)
            .map(|i| {
                let g = norm_answer(&got[i]);
                let g2: String = g.chars().filter(|c| !c.is_whitespace()).collect();
                answers.get(i).map(|alts| {
                    alts.iter().any(|a| {
                        let a = norm_answer(a);
                        a == g || a.chars().filter(|c| !c.is_whitespace()).collect::<String>() == g2
                    })
                }).unwrap_or(false)
            })
            .collect();
        let all = ok.iter().all(|x| *x);
        result.set(Some(ok));
        if all {
            on_solved.run(());
        } else {
            tries.update(|t| *t += 1);
        }
    };
    let reveal = move |_| {
        inputs.set((0..blanks).map(|i| answers.get(i).and_then(|a| a.first()).cloned().unwrap_or_default()).collect());
        result.set(Some(vec![true; blanks]));
        revealed.set(true);
        on_solved.run(());
    };
    let width = move |i: usize| answers.get(i).map(|a| a.iter().map(|s| s.chars().count()).max().unwrap_or(3)).unwrap_or(3).max(3) + 2;

    view! {
        <div class="question md" inner_html=md(prompt)></div>
        {(!output.is_empty()).then(|| view! { <div class="out-label">"So soll die Ausgabe aussehen:"</div><pre class="output">{output.clone()}</pre> })}
        <div class="codewrap">
            <span class="lang-badge">{if lang == "pseudo" { "Pseudocode" } else { "Python" }}</span>
            <pre class="code fill"><code>
                {parts.iter().enumerate().map(|(i, part)| view! {
                    <span inner_html=part.clone()></span>
                    {(i < blanks).then(|| view! {
                        <input
                            class="blank"
                            class:ok=move || result.with(|r| r.as_ref().map(|v| v[i]).unwrap_or(false))
                            class:bad=move || result.with(|r| r.as_ref().map(|v| !v[i]).unwrap_or(false))
                            style:width=format!("{}ch", width(i))
                            spellcheck="false"
                            autocomplete="off"
                            autocapitalize="off"
                            prop:value=move || inputs.with(|v| v[i].clone())
                            disabled=solved
                            on:input=move |ev| { let v = event_target_value(&ev); inputs.update(|x| x[i] = v); result.set(None); }
                            on:keydown=move |ev: web_sys::KeyboardEvent| if ev.key() == "Enter" { check() }
                        />
                    })}
                }).collect_view()}
            </code></pre>
        </div>
        <div class="row gap wrap">
            <button class="btn primary" disabled=solved on:click=move |_| check()>"Prüfen"</button>
            <Show when=move || { tries.get() >= 2 && !solved() }>
                <button class="btn" on:click=reveal>"Lösung zeigen"</button>
            </Show>
        </div>
        {move || {
            if solved() {
                Some(feedback(true, revealed.get(), explain).into_any())
            } else if result.with(|r| r.is_some()) {
                Some(view! { <div class="feedback bad">"Die rot markierten Lücken stimmen noch nicht."</div> }.into_any())
            } else {
                None
            }
        }}
    }
}

#[component]
fn Bug(
    lang: &'static String,
    prompt: &'static String,
    code: &'static String,
    line: usize,
    fix: &'static String,
    output: &'static String,
    explain: &'static String,
    on_solved: Callback<()>,
) -> impl IntoView {
    let lines: Vec<&'static str> = code.lines().collect();
    let wrong = RwSignal::new(Vec::<usize>::new());
    let done = RwSignal::new(false);
    let revealed = RwSignal::new(false);
    let pick = move |n: usize| {
        if done.get_untracked() {
            return;
        }
        if n == line {
            done.set(true);
            on_solved.run(());
        } else {
            wrong.update(|w| {
                if !w.contains(&n) {
                    w.push(n)
                }
            });
            if wrong.with_untracked(|w| w.len()) >= 2 {
                revealed.set(true);
                done.set(true);
                on_solved.run(());
            }
        }
    };
    view! {
        <div class="question md" inner_html=md(prompt)></div>
        <p class="muted small">"Tippe auf die Zeile mit dem Fehler."</p>
        <div class="codewrap">
            <span class="lang-badge">{if lang == "pseudo" { "Pseudocode" } else { "Python" }}</span>
            <div class="code bug">
                {lines.iter().enumerate().map(|(i, l)| {
                    let n = i + 1;
                    let html = crate::md::highlight(l, lang);
                    let pick = pick.clone();
                    view! {
                        <button class="bline"
                            class:bad=move || wrong.with(|w| w.contains(&n))
                            class:good=move || done.get() && n == line
                            on:click=move |_| pick(n)>
                            <span class="ln">{n}</span><code inner_html=html></code>
                        </button>
                    }
                }).collect_view()}
            </div>
        </div>
        {move || {
            if done.get() {
                let old = lines.get(line.saturating_sub(1)).copied().unwrap_or("");
                Some(view! {
                    <div class="fix">
                        <div class="fix-old"><span class="ln">{line}</span><code>{old.to_string()}</code></div>
                        <div class="fix-new"><span class="ln">{line}</span><code inner_html=crate::md::highlight(fix, lang)></code></div>
                    </div>
                    {feedback(true, revealed.get(), explain)}
                    {(!output.is_empty()).then(|| view! { <div class="out-label">"Richtige Ausgabe:"</div><pre class="output">{output.clone()}</pre> })}
                }.into_any())
            } else if !wrong.with(|w| w.is_empty()) {
                Some(view! { <div class="feedback bad">"Diese Zeile ist in Ordnung. Lies in der Aufgabe nach, was herauskommen soll."</div> }.into_any())
            } else {
                None
            }
        }}
    }
}

// ---------------------------------------------------------------------------
// Code ausfuehren
// ---------------------------------------------------------------------------

#[component]
fn RunOutput(outcome: Outcome, #[prop(optional)] with_tests: bool, #[prop(optional)] explain: Option<&'static String>) -> impl IntoView {
    match outcome {
        Outcome::Failed(msg) => view! { <div class="alert error">{msg}</div> }.into_any(),
        Outcome::Done(r) => {
            let all_ok = with_tests && r.error.is_none() && !r.tests.is_empty() && r.tests.iter().all(|t| t.ok);
            view! {
                <div class="out-label">"Ausgabe:"</div>
                <pre class="output">{if r.out.is_empty() { "(keine Ausgabe)".to_string() } else { r.out.clone() }}</pre>
                {r.error.as_ref().map(|e| view! { <pre class="py-error">{runner::explain_error(e)}</pre> })}
                {(with_tests && !r.tests.is_empty()).then(|| view! {
                    <ul class="tests">
                        {r.tests.iter().map(|t| view! {
                            <li class=if t.ok { "t-ok" } else { "t-bad" }>
                                <Icon name=if t.ok { "check" } else { "x" }/>
                                <span class="sr-only">{if t.ok { "Bestanden: " } else { "Nicht bestanden: " }}</span>
                                {t.name.clone()}
                                {(!t.ok && !t.msg.is_empty()).then(|| view! { <div class="t-msg">{t.msg.clone()}</div> })}
                            </li>
                        }).collect_view()}
                    </ul>
                })}
                {all_ok.then(|| view! {
                    <div class="feedback ok">
                        <strong>"Alle Tests bestanden."</strong>
                        {explain.map(|e| view! { <div class="md" inner_html=md(e)></div> })}
                    </div>
                })}
            }
            .into_any()
        }
    }
}

/// Beispielcode: anzeigen und auf Wunsch selbst veraendern und ausfuehren.
#[component]
fn TryIt(code: String, lang: String, stdin: Vec<String>, output: String) -> impl IntoView {
    let editing = RwSignal::new(false);
    let src = RwSignal::new(code.clone());
    let running = RwSignal::new(false);
    let result = RwSignal::new(None::<Outcome>);
    let stdin = StoredValue::new(stdin);
    let original = StoredValue::new(code.clone());
    let run = move || {
        if running.get_untracked() {
            return;
        }
        running.set(true);
        result.set(None);
        let code = src.get_untracked();
        runner::run(&code, &stdin.get_value(), &[], move |o| {
            let _ = running.try_set(false);
            let _ = result.try_set(Some(o));
        });
    };
    let runnable = lang != "pseudo";
    let on_run = Callback::new(move |_: ()| run());
    view! {
        {move || if editing.get() {
            view! { <CodeEditor code=src on_run=on_run rows=6/> }.into_any()
        } else {
            view! { <CodeBlock code=src.get() lang=lang.clone()/> }.into_any()
        }}
        {move || (!editing.get() && !output.is_empty()).then(|| view! {
            <div class="out-label">"Ausgabe:"</div><pre class="output">{output.clone()}</pre>
        })}
        {runnable.then(|| view! {
            <div class="row gap">
                <Show when=move || !editing.get() fallback=move || view! {
                    <button class="btn small primary" disabled=move || running.get() on:click=move |_| run()>
                        {move || if running.get() {
                            view! { "Läuft …" }.into_any()
                        } else {
                            view! { <Icon name="play"/>"Ausführen" }.into_any()
                        }}
                    </button>
                    <button class="btn small" on:click=move |_| { src.set(original.get_value()); result.set(None); }>"Zurücksetzen"</button>
                }>
                    <button class="btn small" on:click=move |_| { editing.set(true); run(); }>"Selbst ausprobieren"</button>
                </Show>
            </div>
        })}
        {move || result.get().map(|o| view! { <RunOutput outcome=o/> })}
    }
}

#[component]
fn WriteTask(
    prompt: &'static String,
    starter: &'static String,
    solution: &'static String,
    tests: &'static Vec<Test>,
    hints: &'static Vec<String>,
    stdin: &'static Vec<String>,
    explain: &'static String,
    on_solved: Callback<()>,
    skey: String,
) -> impl IntoView {
    let store_key = format!("cockpit2_code:{}", skey);
    let code = RwSignal::new(ls_get(&store_key).unwrap_or_else(|| starter.clone()));
    let sk = store_key.clone();
    Effect::new(move |_| {
        let c = code.get();
        if c == *starter {
            ls_remove(&sk);
        } else {
            ls_set(&sk, &c);
        }
    });
    let running = RwSignal::new(false);
    let result = RwSignal::new(None::<(bool, Outcome)>);
    let hints_shown = RwSignal::new(0usize);
    let checks = RwSignal::new(0u32);
    let slow = RwSignal::new(false);

    let run = move |with_tests: bool| {
        if running.get_untracked() {
            return;
        }
        running.set(true);
        slow.set(false);
        if with_tests {
            checks.update(|c| *c += 1);
        }
        set_timeout(move || { let _ = slow.try_set(true); }, std::time::Duration::from_millis(1500));
        let src = code.get_untracked();
        let t: &[Test] = if with_tests { tests } else { &[] };
        runner::run(&src, stdin, t, move |o| {
            let ok = matches!(&o, Outcome::Done(r) if r.error.is_none() && !r.tests.is_empty() && r.tests.iter().all(|t| t.ok));
            let _ = running.try_set(false);
            let _ = result.try_set(Some((with_tests, o)));
            if with_tests && ok {
                // Lektion kann inzwischen verlassen sein: dann nichts mehr tun
                let _ = on_solved.try_run(());
            }
        });
    };
    let on_run = Callback::new(move |_: ()| run(false));
    let show_solution = move |_| {
        if confirm("Musterlösung in den Editor laden? Dein Code wird ersetzt.") {
            code.set(solution.clone());
            result.set(None);
        }
    };

    view! {
        <div class="question md" inner_html=md(prompt)></div>
        {(!stdin.is_empty()).then(|| view! {
            <p class="muted small">{format!("Dein Programm bekommt diese Eingaben für input(): {}", stdin.join(", "))}</p>
        })}
        <CodeEditor code=code on_run=on_run rows=9/>
        <div class="row gap wrap">
            <button class="btn" disabled=move || running.get() on:click=move |_| run(false) title="Strg + Enter"><Icon name="play"/>"Ausführen"</button>
            <button class="btn primary" disabled=move || running.get() on:click=move |_| run(true)><Icon name="check"/>"Prüfen"</button>
            <button class="btn" disabled=move || { hints_shown.get() >= hints.len() } on:click=move |_| hints_shown.update(|h| *h += 1)>
                {move || format!("Tipp ({}/{})", hints_shown.get(), hints.len())}
            </button>
            <Show when=move || { checks.get() >= 1 || hints_shown.get() >= hints.len() }>
                <button class="btn" on:click=show_solution>"Lösung zeigen"</button>
            </Show>
            <button class="linklike muted small" on:click=move |_| { code.set(starter.clone()); result.set(None); }>"Neu anfangen"</button>
        </div>
        {move || (hints_shown.get() > 0).then(|| view! {
            <ol class="hints">
                {hints.iter().take(hints_shown.get()).map(|h| view! { <li inner_html=inline_md(h)></li> }).collect_view()}
            </ol>
        })}
        {move || running.get().then(|| view! {
            <div class="muted small running">
                {move || if slow.get() { "Läuft … (Python wird beim ersten Mal geladen, ca. 10 MB)" } else { "Läuft …" }}
            </div>
        })}
        {move || result.get().map(|(t, o)| view! { <RunOutput outcome=o with_tests=t explain=explain/> })}
    }
}

// ---------------------------------------------------------------------------
// Spielwiese
// ---------------------------------------------------------------------------

#[component]
fn Playground() -> impl IntoView {
    let lc = expect_context::<LearnCtx>();
    let code = lc.play;
    Effect::new(move |_| {
        ls_set(PLAY_KEY, &code.get());
    });
    let stdin = RwSignal::new(ls_get(PLAY_STDIN_KEY).unwrap_or_else(|| DEFAULT_PLAY_STDIN.into()));
    let running = RwSignal::new(false);
    let result = RwSignal::new(None::<Outcome>);
    let run = move || {
        if running.get_untracked() {
            return;
        }
        running.set(true);
        let lines: Vec<String> = stdin.get_untracked().lines().map(|s| s.to_string()).collect();
        ls_set(PLAY_STDIN_KEY, &stdin.get_untracked());
        runner::run(&code.get_untracked(), &lines, &[], move |o| {
            let _ = running.try_set(false);
            let _ = result.try_set(Some(o));
        });
    };
    let on_run = Callback::new(move |_: ()| run());
    runner::warm_up();
    view! {
        <div class="card playground">
            <h3>"Spielwiese"</h3>
            <p class="muted small">"Python läuft abgeschottet im Browser. Probiere aus, was du gelernt hast."</p>
            <CodeEditor code=code on_run=on_run rows=14/>
            <label class="field">
                <span>"Eingaben für input(), eine pro Zeile"</span>
                <textarea rows="2" prop:value=move || stdin.get() on:input=move |ev| stdin.set(event_target_value(&ev))></textarea>
            </label>
            <div class="row gap wrap">
                <button class="btn primary" disabled=move || running.get() on:click=move |_| run()>
                    {move || if running.get() {
                        view! { "Läuft …" }.into_any()
                    } else {
                        view! { <Icon name="play"/>"Ausführen (Strg + Enter)" }.into_any()
                    }}
                </button>
                <button class="btn" on:click=move |_| {
                    if confirm("Spielwiese auf das Beispiel zurücksetzen?") {
                        code.set(DEFAULT_PLAY.to_string());
                        stdin.set(DEFAULT_PLAY_STDIN.into());
                        ls_set(PLAY_STDIN_KEY, DEFAULT_PLAY_STDIN);
                        result.set(None);
                    }
                }>"Zurücksetzen"</button>
            </div>
            {move || result.get().map(|o| view! { <RunOutput outcome=o/> })}
        </div>
    }
}

// ---------------------------------------------------------------------------
// Karteikarten (Leitner: 1, 2, 4, 8, 16 Tage)
// ---------------------------------------------------------------------------

#[component]
fn Cards() -> impl IntoView {
    let ctx = ctx();
    let progress = Memo::new(move |_| ctx.shared.with(|s| s.learn.clone()));
    let queue = RwSignal::new(Vec::<CardItem>::new());
    let idx = RwSignal::new(0usize);
    let show = RwSignal::new(false);
    let active = RwSignal::new(false);
    let known = RwSignal::new(0u32);
    let again = RwSignal::new(0u32);
    let requeued = StoredValue::new(HashSet::<String>::new());

    let start = move |deck: Option<String>, cram: bool| {
        let p = progress.get_untracked();
        let t = iso_date(today());
        let ids = match deck {
            Some(d) => vec![d],
            None => all_deck_ids(),
        };
        let mut due = vec![];
        let mut fresh = vec![];
        for d in ids {
            for c in deck_cards(&d, &p) {
                if cram || is_due(&c.key, &p, &t) {
                    due.push(c);
                } else if is_new(&c.key, &p) {
                    fresh.push(c);
                }
            }
        }
        if !cram {
            due.extend(fresh.into_iter().take(NEW_PER_SESSION));
        }
        if due.is_empty() {
            ctx.toast("info", "Gerade ist keine Karte fällig.");
            return;
        }
        let order = shuffled(due.len(), seed_of(&t));
        queue.set(order.into_iter().map(|i| due[i].clone()).collect());
        idx.set(0);
        show.set(false);
        known.set(0);
        again.set(0);
        requeued.set_value(HashSet::new());
        active.set(true);
    };

    let rate = move |ok: bool| {
        let Some(item) = queue.with_untracked(|q| q.get(idx.get_untracked()).cloned()) else { return };
        ctx.edit_shared(|s| {
            let st = s.learn.cards.entry(item.key.clone()).or_default();
            if ok {
                st.box_ = (st.box_ + 1).min(5);
                st.due = iso_date(today() + Duration::days(interval_days(st.box_)));
            } else {
                st.box_ = 1;
                st.due = iso_date(today());
            }
        });
        ctx.mark_learned_today();
        if ok {
            known.update(|k| *k += 1);
        } else {
            again.update(|k| *k += 1);
            let first = requeued.try_update_value(|r| r.insert(item.key.clone())).unwrap_or(false);
            if first {
                queue.update(|q| q.push(item));
            }
        }
        show.set(false);
        idx.update(|i| *i += 1);
    };

    // eigene Karten
    let new_q = RwSignal::new(String::new());
    let new_a = RwSignal::new(String::new());
    let add_own = move || {
        let q = new_q.get_untracked().trim().to_string();
        let a = new_a.get_untracked().trim().to_string();
        if q.is_empty() || a.is_empty() {
            ctx.toast("warn", "Frage und Antwort ausfüllen.");
            return;
        }
        ctx.edit_shared(|s| s.learn.own.push(learn::OwnCard { id: new_id(), q, a }));
        new_q.set(String::new());
        new_a.set(String::new());
        ctx.toast("success", "Karte angelegt.");
    };

    view! {
        {move || if active.get() {
            let total = queue.with(|q| q.len());
            let i = idx.get();
            if i >= total {
                view! {
                    <div class="card flash-done">
                        <h3>"Abfrage beendet"</h3>
                        <p>{format!("{} gewusst, {} zum Wiederholen.", known.get(), again.get())}</p>
                        <button class="btn primary" on:click=move |_| active.set(false)>"Zurück zu den Stapeln"</button>
                    </div>
                }.into_any()
            } else {
                let card = queue.with(|q| q[i].clone());
                view! {
                    <div class="card flash">
                        <div class="flash-top">
                            <span class="muted small">{format!("Karte {} von {}", i + 1, total)}</span>
                            <button class="linklike muted small" on:click=move |_| active.set(false)>"Beenden"</button>
                        </div>
                        <div class="flash-q md" inner_html=md(&card.q)></div>
                        {move || if show.get() {
                            view! {
                                <div class="flash-a md" inner_html=md(&card.a)></div>
                                <div class="row gap center">
                                    <button class="btn bad" on:click=move |_| rate(false)><Icon name="x"/>"Nochmal"</button>
                                    <button class="btn ok" on:click=move |_| rate(true)><Icon name="check"/>"Gewusst"</button>
                                </div>
                            }.into_any()
                        } else {
                            view! {
                                <div class="row center">
                                    <button class="btn primary" on:click=move |_| show.set(true)>"Antwort zeigen"</button>
                                </div>
                            }.into_any()
                        }}
                    </div>
                }.into_any()
            }
        } else {
            view! {
                <div class="card">
                    <div class="row gap wrap between">
                        <div>
                            <h3>"Karteikarten"</h3>
                            <p class="muted small">"Was du weißt, kommt seltener dran (nach 1, 2, 4, 8, 16 Tagen). Was du nicht weißt, sofort wieder."</p>
                        </div>
                        <button class="btn primary" on:click=move |_| start(None, false)>
                            {move || format!("Fällige lernen ({})", progress.with(due_total))}
                        </button>
                    </div>
                </div>
                <div class="decks">
                    {move || {
                        let p = progress.get();
                        let t = iso_date(today());
                        let mut decks: Vec<(String, String, usize, usize, usize)> = learn::decks().iter().map(|d| {
                            let cards = deck_cards(&d.id, &p);
                            (d.id.clone(), d.title.clone(), cards.len(), cards.iter().filter(|c| is_due(&c.key, &p, &t)).count(), cards.iter().filter(|c| is_new(&c.key, &p)).count())
                        }).collect();
                        let own = deck_cards("own", &p);
                        decks.push(("own".into(), "Meine Karten".into(), own.len(), own.iter().filter(|c| is_due(&c.key, &p, &t)).count(), own.iter().filter(|c| is_new(&c.key, &p)).count()));
                        decks.into_iter().map(|(id, title, n, due, fresh)| {
                            let id2 = id.clone();
                            view! {
                                <div class="card deck">
                                    <h4>{title}</h4>
                                    <p class="muted small">{format!("{} Karten · {} fällig · {} neu", n, due, fresh)}</p>
                                    <div class="row gap">
                                        <button class="btn small primary" disabled=n == 0 on:click=move |_| start(Some(id.clone()), false)>"Lernen"</button>
                                        <button class="btn small" disabled=n == 0 on:click=move |_| start(Some(id2.clone()), true)>"Alle durchgehen"</button>
                                    </div>
                                </div>
                            }
                        }).collect_view()
                    }}
                </div>
                <div class="card own-cards">
                    <h4>"Eigene Karte anlegen"</h4>
                    <p class="muted small">"Für eigene Fragen aus Schule oder Betrieb, zum Beispiel zu Subnetting, Ports oder Fachbegriffen."</p>
                    <form class="own-form" on:submit=move |ev| { ev.prevent_default(); add_own(); }>
                        <input type="text" placeholder="Frage, z. B. Welcher Port gehört zu SSH?" prop:value=move || new_q.get() on:input=move |ev| new_q.set(event_target_value(&ev))/>
                        <input type="text" placeholder="Antwort, z. B. 22" prop:value=move || new_a.get() on:input=move |ev| new_a.set(event_target_value(&ev))/>
                        <button class="btn primary" type="submit">"Anlegen"</button>
                    </form>
                    <ul class="own-list">
                        {move || progress.get().own.into_iter().map(|c| {
                            let id = c.id.clone();
                            view! {
                                <li>
                                    <span class="grow"><strong>{c.q.clone()}</strong>" – "{c.a.clone()}</span>
                                    <button type="button" class="icon-btn tiny danger" title="Karte löschen" aria-label=format!("Karte löschen: {}", c.q) on:click=move |_| {
                                        if confirm("Karte löschen?") {
                                            let id = id.clone();
                                            ctx.edit_shared(|s| {
                                                s.learn.own.retain(|o| o.id != id);
                                                s.learn.cards.remove(&format!("own:{}", id));
                                            });
                                        }
                                    }><Icon name="trash"/></button>
                                </li>
                            }
                        }).collect_view()}
                    </ul>
                </div>
            }.into_any()
        }}
    }
}

// ---------------------------------------------------------------------------
// Spickzettel
// ---------------------------------------------------------------------------

#[component]
fn Spick() -> impl IntoView {
    let q = RwSignal::new(String::new());
    view! {
        <div class="card">
            <div class="row gap wrap between">
                <h3>"Spickzettel: Python und Pseudocode"</h3>
                <input class="search" type="search" placeholder="Suchen, z. B. Schleife" prop:value=move || q.get() on:input=move |ev| q.set(event_target_value(&ev))/>
            </div>
            <p class="muted small">"Zum Nachschlagen beim Üben und für die Prüfung. Drucken mit Strg + P."</p>
        </div>
        {move || {
            let needle = q.get().trim().to_lowercase();
            learn::spick().iter().filter_map(|s| {
                let hit = |t: &str| needle.is_empty() || t.to_lowercase().contains(&needle);
                let title_hit = hit(&s.title);
                if !s.rows.is_empty() {
                    let header = s.rows[0].clone();
                    let body: Vec<&Vec<String>> = s.rows.iter().skip(1).filter(|r| title_hit || r.iter().any(|c| hit(c))).collect();
                    if body.is_empty() {
                        return None;
                    }
                    let code_col: Vec<Option<&'static str>> = header.iter().map(|h| {
                        let l = h.to_lowercase();
                        if l.contains("python") { Some("python") } else if l.contains("pseudo") { Some("pseudo") } else { None }
                    }).collect();
                    Some(view! {
                        <section class="card spick">
                            <h4>{s.title.clone()}</h4>
                            <div class="table-wrap">
                                <table>
                                    <thead><tr>{header.iter().map(|h| view! { <th>{h.clone()}</th> }).collect_view()}</tr></thead>
                                    <tbody>
                                        {body.into_iter().map(|r| view! {
                                            <tr>{r.iter().enumerate().map(|(i, c)| match code_col.get(i).copied().flatten() {
                                                Some(lang) => view! { <td><code class="nowrap" inner_html=crate::md::highlight(c, lang)></code></td> }.into_any(),
                                                None => view! { <td inner_html=inline_md(c)></td> }.into_any(),
                                            }).collect_view()}</tr>
                                        }).collect_view()}
                                    </tbody>
                                </table>
                            </div>
                        </section>
                    }.into_any())
                } else if title_hit || hit(&s.text) {
                    Some(view! {
                        <section class="card spick">
                            <h4>{s.title.clone()}</h4>
                            <div class="md" inner_html=md(&s.text)></div>
                        </section>
                    }.into_any())
                } else {
                    None
                }
            }).collect_view()
        }}
    }
}
