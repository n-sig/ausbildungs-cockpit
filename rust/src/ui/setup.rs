//! Erster Start: Repository und Token eintragen - oder erst mal die Demo ansehen.

use crate::gh::{normalize_repo, valid_repo, valid_token};
use crate::state::*;
use leptos::prelude::*;
use leptos::task::spawn_local;

#[component]
pub fn Setup(msg: String) -> impl IntoView {
    let ctx = ctx();
    let prev = load_auth();
    let repo = RwSignal::new(prev.as_ref().map(|a| a.repo.clone()).unwrap_or_default());
    let token = RwSignal::new(String::new());
    let busy = RwSignal::new(false);
    let err = RwSignal::new(msg.clone());
    let had_token = prev.is_some();

    let connect = move || {
        let r = normalize_repo(&repo.get_untracked());
        let mut t = token.get_untracked().trim().to_string();
        if t.is_empty() {
            if let Some(p) = load_auth() {
                if p.repo.eq_ignore_ascii_case(&r) {
                    t = p.token;
                }
            }
        }
        if !valid_repo(&r) {
            err.set("Repository bitte als benutzername/repository eintragen, z. B. maxmuster/ausbildung.".into());
            return;
        }
        if !valid_token(&t) {
            err.set("Bitte einen gültigen Token eintragen (beginnt meist mit github_pat_).".into());
            return;
        }
        busy.set(true);
        err.set(String::new());
        spawn_local(async move {
            ctx.connect(Auth { repo: r, token: t }, true).await;
            busy.set(false);
            if let Phase::Setup(m) = ctx.phase.get_untracked() {
                err.set(m);
            }
        });
    };

    view! {
        <div class="setup">
            <div class="setup-card">
                <div class="setup-head">
                    <img src="app.ico" alt="" class="logo big"/>
                    <div>
                        <h1>"Ausbildungs-Cockpit"</h1>
                        <p class="muted">"Berichtsheft · Notizen · Programmieren lernen"</p>
                    </div>
                </div>
                <p>
                    "Deine Daten liegen in deinem eigenen, privaten GitHub-Repository. "
                    "Das Cockpit braucht dafür einen Token mit "<strong>"Contents: Read and write"</strong>"."
                </p>
                <label class="field">
                    <span>"Repository"</span>
                    <input
                        type="text"
                        placeholder="benutzername/ausbildung"
                        prop:value=move || repo.get()
                        on:input=move |ev| repo.set(event_target_value(&ev))
                    />
                </label>
                <label class="field">
                    <span>"Token"</span>
                    <input
                        type="password"
                        autocomplete="off"
                        placeholder=if had_token { "neuen Token eintragen (alter ist ungültig?)" } else { "github_pat_…" }
                        prop:value=move || token.get()
                        on:input=move |ev| token.set(event_target_value(&ev))
                        on:keydown=move |ev| if ev.key() == "Enter" { connect() }
                    />
                </label>
                <p class="hint">
                    "Token erstellen: GitHub → Settings → Developer settings → Fine-grained tokens → "
                    <a href="https://github.com/settings/personal-access-tokens/new" target="_blank" rel="noopener">"Generate new token"</a>
                    ". Nur dein Repository auswählen, Contents auf „Read and write“, Ablauf z. B. 1 Jahr."
                </p>
                <Show when=move || !err.get().is_empty()>
                    <div class="alert error">{move || err.get()}</div>
                </Show>
                <div class="row gap">
                    <button class="btn primary" disabled=move || busy.get() on:click=move |_| connect()>
                        {move || if busy.get() { "Verbinde …" } else { "Verbinden" }}
                    </button>
                    <button class="btn" on:click=move |_| ctx.start_demo(false)>"Erst mal die Demo ansehen"</button>
                </div>
                <p class="hint small">
                    "Der Token bleibt in diesem Browser und geht nur an api.github.com. "
                    "Neu hier? Die Anleitung steht in der "
                    <a href="https://github.com/n-sig/ausbildungs-cockpit#readme" target="_blank" rel="noopener">"README"</a>"."
                </p>
            </div>
        </div>
    }
}
