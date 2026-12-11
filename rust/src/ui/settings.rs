//! Einstellungen: Profil (fuer alle Geraete), Aussehen, Verbindung, Update.

use crate::state::*;
use crate::update;
use crate::util::*;
use crate::week::DAY_NAMES;
use crate::ui::modal::{Modal, ModalHead};
use leptos::prelude::*;
use leptos::task::spawn_local;

const PROFESSIONS: [&str; 6] = [
    "Fachinformatiker/-in für Systemintegration",
    "Fachinformatiker/-in für Anwendungsentwicklung",
    "Fachinformatiker/-in für Daten- und Prozessanalyse",
    "Fachinformatiker/-in für digitale Vernetzung",
    "IT-System-Elektroniker/-in",
    "Kaufmann/-frau für Digitalisierungsmanagement",
];

#[component]
pub fn Settings() -> impl IntoView {
    let ctx = ctx();
    let close = move || ctx.settings_open.set(false);
    let s0 = ctx.shared.get_untracked();

    let text_field = move |label: &'static str, value: String, list: Option<&'static str>, set: fn(&mut Shared, String)| {
        view! {
            <label class="field">
                <span>{label}</span>
                <input type="text" prop:value=value list=list.unwrap_or("")
                    on:change=move |ev| { let v = event_target_value(&ev); ctx.edit_shared(|s| set(s, v.trim().to_string())); }/>
            </label>
        }
    };

    let theme = RwSignal::new(ls_get(THEME_KEY).unwrap_or_else(|| "auto".into()));
    let set_theme = move |ev| {
        let v = event_target_value(&ev);
        ls_set(THEME_KEY, &v);
        theme.set(v);
        super::apply_theme();
    };

    // Update
    let checking = RwSignal::new(false);
    let updating = RwSignal::new(false);
    let update_msg = RwSignal::new(String::new());
    let check = move |_| {
        checking.set(true);
        update_msg.set(String::new());
        spawn_local(async move {
            match update::check(ctx).await {
                Ok(Some(t)) => update_msg.set(format!("Neue Version {} verfügbar.", t.trim_start_matches('v'))),
                Ok(None) => update_msg.set(format!("Du hast die neueste Version ({}).", APP_VERSION)),
                Err(e) => update_msg.set(format!("Prüfen fehlgeschlagen: {}", e.text())),
            }
            checking.set(false);
        });
    };
    let run_update = move |_| {
        let Some(tag) = ctx.update_tag.get_untracked() else { return };
        if !confirm(&format!(
            "Cockpit auf Version {} aktualisieren?\n\nDabei werden nur die App-Dateien im Hauptordner deiner Kopie ersetzt. Berichtsheft, Notizen und Bilder bleiben unberührt.",
            tag.trim_start_matches('v')
        )) {
            return;
        }
        updating.set(true);
        spawn_local(async move {
            match update::run(ctx, tag).await {
                Ok(m) => update_msg.set(m),
                Err(e) => update_msg.set(format!("Update fehlgeschlagen: {}", e)),
            }
            updating.set(false);
        });
    };
    let source = update::is_source_repo(&ctx.repo.get_untracked());
    let on_close = Callback::new(move |_: ()| close());

    // Esc schliesst ueber das native Fenster, auch ohne Fokus darin (der Fokus liegt beim Oeffnen
    // auf dem Fenster selbst, damit am Handy keine Tastatur aufspringt)
    view! {
        <Modal class="set" labelledby="set-title" on_close=on_close focus_self=true>
            <ModalHead id="set-title" title="Einstellungen" on_close=on_close/>
            <div class="dlg-body">
                <section>
                    <h3>"Profil" <span class="muted small">" (gilt auf allen Geräten)"</span></h3>
                    {text_field("Name", s0.name.clone(), None, |s, v| s.name = v)}
                    {text_field("Ausbildungsberuf", s0.profession.clone(), Some("professions"), |s, v| s.profession = v)}
                    <datalist id="professions">
                        {PROFESSIONS.iter().map(|p| view! { <option value=*p></option> }).collect_view()}
                    </datalist>
                    {text_field("Ausbildungsbetrieb", s0.company.clone(), None, |s, v| s.company = v)}
                    <label class="field">
                        <span>"Ausbildungsbeginn"</span>
                        <input type="date" prop:value=s0.start.clone()
                            on:change=move |ev| {
                                let v = event_target_value(&ev);
                                if parse_iso_date(&v).is_some() { ctx.edit_shared(|s| s.start = v); }
                            }/>
                    </label>
                    <div class="field">
                        <span>"Sollstunden pro Tag"</span>
                        <div class="targets">
                            {(0..5).map(|i| view! {
                                <label class="target">
                                    <small>{&DAY_NAMES[i][..2]}</small>
                                    <input type="text" inputmode="decimal" prop:value=fmt_h(s0.targets[i])
                                        on:change=move |ev| {
                                            if let Some(h) = parse_hours(&event_target_value(&ev)) {
                                                if (0.0..=24.0).contains(&h) { ctx.edit_shared(|s| s.targets[i] = h); }
                                            }
                                        }/>
                                </label>
                            }).collect_view()}
                        </div>
                        <small class="muted">"Gilt für neue Wochen. Urlaub, Feiertag und Krank zählen automatisch mit dem Soll."</small>
                    </div>
                </section>

                <section>
                    <h3>"Aussehen"</h3>
                    <div class="seg">
                        {[("auto", "Automatisch"), ("light", "Hell"), ("dark", "Dunkel")].into_iter().map(|(k, l)| view! {
                            <label class="seg-item" class:active=move || theme.get() == k>
                                <input type="radio" name="theme" value=k prop:checked=move || theme.get() == k on:change=set_theme/>
                                {l}
                            </label>
                        }).collect_view()}
                    </div>
                </section>

                <section>
                    <h3>"Update"</h3>
                    <p>"Installiert: Version " <strong>{APP_VERSION}</strong></p>
                    {if source {
                        view! { <p class="muted small">"Das hier ist die Vorlage selbst. Updates kommen über neue Releases."</p> }.into_any()
                    } else {
                        view! {
                            <div class="row gap wrap">
                                <button class="btn" disabled=move || checking.get() || ctx.demo.get() on:click=check>
                                    {move || if checking.get() { "Prüfe …" } else { "Nach Updates suchen" }}
                                </button>
                                {move || ctx.update_tag.get().map(|t| view! {
                                    <button class="btn primary" disabled=move || updating.get() on:click=run_update>
                                        {move || if updating.get() { "Aktualisiere …".to_string() } else { format!("Auf {} aktualisieren", t.trim_start_matches('v')) }}
                                    </button>
                                })}
                            </div>
                        }.into_any()
                    }}
                    <Show when=move || !update_msg.get().is_empty()>
                        <p class="alert info">{move || update_msg.get()}</p>
                    </Show>
                    {move || ctx.update_tag.get().map(|_| {
                        let notes = update::release_notes();
                        (!notes.trim().is_empty()).then(|| view! {
                            <details class="release-notes">
                                <summary>"Was ist neu?"</summary>
                                <crate::ui::widgets::Markdown text=notes web_only=true/>
                            </details>
                        })
                    })}
                </section>

                <section>
                    <h3>"Verbindung"</h3>
                    {move || if ctx.demo.get() {
                        view! {
                            <p>"Du siehst gerade die Demo. Nichts davon landet auf GitHub."</p>
                            <button class="btn primary" on:click=move |_| {
                                ctx.demo.set(false);
                                ctx.backend.set_value(None);
                                ctx.settings_open.set(false);
                                ctx.phase.set(Phase::Setup(String::new()));
                            }>"Eigenes Cockpit verbinden"</button>
                        }.into_any()
                    } else {
                        let repo = ctx.repo.get();
                        let url = format!("https://github.com/{}", repo);
                        view! {
                            <p>"Repository: " <a href=url target="_blank" rel="noopener">{repo.clone()}</a></p>
                            <p class="muted small">"Wochenberichte, Notizen und Lernstand liegen dort als normale Dateien und bleiben auch ohne Cockpit lesbar."</p>
                            <div class="row gap wrap">
                                <button class="btn" on:click=move |_| {
                                    ctx.settings_open.set(false);
                                    ctx.phase.set(Phase::Setup("Neuen Token eintragen oder anderes Repository wählen.".into()));
                                }>"Token ändern"</button>
                                <button class="btn danger" on:click=move |_| {
                                    if confirm("Token aus diesem Browser entfernen? Deine Daten auf GitHub bleiben erhalten.") {
                                        ctx.settings_open.set(false);
                                        ctx.logout();
                                    }
                                }>"Abmelden"</button>
                            </div>
                        }.into_any()
                    }}
                </section>

                <section>
                    <h3>"Tastenkürzel"</h3>
                    <ul class="keys">
                        <li><kbd>"Strg"</kbd>" + "<kbd>"V"</kbd>" Screenshot hochladen (außerhalb von Textfeldern)"</li>
                        <li><kbd>"Strg"</kbd>" + "<kbd>"Enter"</kbd>" Code ausführen, im Import ergänzen, übernehmen oder zur passenden KW wechseln"</li>
                        <li><kbd>"Strg"</kbd>" + "<kbd>"S"</kbd>" Notiz speichern"</li>
                        <li><kbd>"Enter"</kbd>" Eintrag im Berichtsheft hinzufügen"</li>
                        <li><kbd>"Enter"</kbd>" oder "<kbd>"F2"</kbd>" Eintrag bearbeiten, "<kbd>"Esc"</kbd>" verwirft"</li>
                        <li><kbd>"↑"</kbd>" "<kbd>"↓"</kbd>" Vorschläge beim Tippen auswählen"</li>
                        <li><kbd>"←"</kbd>" "<kbd>"→"</kbd>" Vorige / nächste Woche (außerhalb von Textfeldern)"</li>
                        <li><kbd>"Strg"</kbd>" + "<kbd>"Z"</kbd>" Letzte Aktion mit „Rückgängig“ zurücknehmen, z. B. Löschen, Verschieben oder Import (außerhalb von Textfeldern)"</li>
                        <li><kbd>"Esc"</kbd>" Fenster schließen"</li>
                    </ul>
                </section>
            </div>
        </Modal>
    }
}
