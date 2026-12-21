use std::path::Path;
use std::sync::Arc;

use chrono::TimeDelta;
use mx_core::model::{AgentInfo, ClaudeStatus, ContextUsage, Doc, DocSource, TabKind, Tint};
use mx_core::ports::{TermKey, TermScreen, TermText};
use mx_plugins::{HostDispatcher, PluginInfo, PluginManifest, PluginState, RpcError};
use serde_json::{Value, json};

use super::Rig;
use crate::Effect;

fn plugin(id: &str, perms: &[&str], dir: &Path, data: &Path) -> PluginInfo {
    let m = json!({"id": id, "version": "1", "main": ["x"], "permissions": perms});
    let manifest = PluginManifest::parse(m.as_object().unwrap()).unwrap();
    PluginInfo {
        id: id.into(),
        dir: dir.into(),
        data_dir: data.into(),
        manifest: Some(Arc::new(manifest)),
        problem: None,
        linked: false,
        enabled: true,
        crash: None,
        state: PluginState::Idle,
        palettes: Vec::new(),
    }
}

pub(super) fn with(perms: &[&str]) -> PluginInfo {
    plugin("q", perms, Path::new("/nao/existe"), Path::new("/nao/existe-dados"))
}

pub(super) async fn rpc(rig: &mut Rig, p: &PluginInfo, method: &str, params: Value) -> Result<Value, RpcError> {
    let d = HostDispatcher::new(rig.s.plugin_host());
    let (p, method) = (p.clone(), method.to_owned());
    let params = params.as_object().unwrap().clone();
    let call = tokio::spawn(async move { d.dispatch(&p, &method, &params).await });
    while !call.is_finished() {
        rig.s.pump();
        tokio::task::yield_now().await;
    }
    call.await.unwrap()
}

fn claude(rig: &mut Rig, id: &str) -> String {
    rig.add_tab(id, "/repo", TabKind::Claude, "/repo", Some(id));
    rig.tm(id).session_id = Some(format!("sess-{id}"));
    id.to_owned()
}

fn events(rig: &Rig, name: &str) -> Vec<Value> {
    rig.bus.events.lock().unwrap().iter().filter(|(n, _)| n == name).map(|(_, d)| d.clone()).collect()
}

fn sleeping(rig: &mut Rig) -> String {
    rig.s1();
    let id = claude(rig, "c1");
    rig.hook(&id, "Stop", json!({}));
    rig.s.hibernate(&id);
    id
}

#[tokio::test]
async fn wake_needs_sessions_create_and_the_tab_id_and_wakes_once() {
    let mut rig = Rig::new();
    let id = sleeping(&mut rig);
    assert!(rpc(&mut rig, &with(&[]), "session.wake", json!({"tabId": id})).await.is_err());
    let create = with(&["sessions.create"]);
    assert!(rpc(&mut rig, &create, "session.wake", json!({})).await.is_err());
    assert!(rig.t(&id).hibernated);
    assert_eq!(rpc(&mut rig, &create, "session.wake", json!({"tabId": id})).await.unwrap(), json!({"woke": true}));
    assert!(!rig.t(&id).hibernated);
    assert_eq!(rig.t(&id).status(), ClaudeStatus::Starting);
    assert_eq!(rpc(&mut rig, &create, "session.wake", json!({"tabId": id})).await.unwrap(), json!({"woke": false}));
}

#[tokio::test]
async fn hibernate_needs_sessions_close_and_a_session_at_rest() {
    let mut rig = Rig::new();
    rig.s1();
    let id = claude(&mut rig, "c1");
    let create = with(&["sessions.create"]);
    assert!(rpc(&mut rig, &create, "session.hibernate", json!({"tabId": id})).await.is_err());
    let close = with(&["sessions.close"]);
    assert!(rpc(&mut rig, &close, "session.hibernate", json!({})).await.is_err());
    rig.hook(&id, "UserPromptSubmit", json!({}));
    let busy = rpc(&mut rig, &close, "session.hibernate", json!({"tabId": id})).await.unwrap_err();
    assert_eq!(busy.message, "\"c1\" está trabalhando: hiberne quando ele parar");
    assert!(!rig.t(&id).hibernated);
    rig.hook(&id, "Stop", json!({}));
    let out = rpc(&mut rig, &close, "session.hibernate", json!({"tabId": id})).await.unwrap();
    assert_eq!(out, json!({"hibernated": true}));
    assert!(rig.t(&id).hibernated);
    let again = rpc(&mut rig, &close, "session.hibernate", json!({"tabId": id})).await.unwrap();
    assert_eq!(again, json!({"hibernated": false}));
}

#[tokio::test]
async fn hibernate_explains_why_a_tab_cannot_sleep() {
    let mut rig = Rig::new();
    rig.s1();
    rig.shell("um shell");
    claude(&mut rig, "novo");
    rig.tm("novo").session_id = None;
    let close = with(&["sessions.close"]);
    let shell = rpc(&mut rig, &close, "session.hibernate", json!({"tabId": "um shell"})).await.unwrap_err();
    assert_eq!(shell.message, "\"um shell\" não é uma sessão do claude rodando");
    let fresh = rpc(&mut rig, &close, "session.hibernate", json!({"tabId": "novo"})).await.unwrap_err();
    assert_eq!(fresh.message, "\"novo\" ainda não tem conversa pra retomar");
}

#[tokio::test]
async fn nothing_is_typed_into_a_claude_asking_to_trust_the_folder() {
    let mut rig = Rig::new();
    rig.s1();
    let id = claude(&mut rig, "c1");
    rig.terms.edit(&id, |l| l.trust = true);
    let w = with(&["terminal.write"]);
    let text = rpc(&mut rig, &w, "terminal.sendText", json!({"tabId": id, "text": "oi", "submit": true})).await;
    assert!(text.unwrap_err().message.contains("confia na pasta"));
    let keys = rpc(&mut rig, &w, "terminal.sendKeys", json!({"tabId": id, "keys": ["enter"]})).await;
    assert_eq!(keys.unwrap_err().message, "\"c1\" está perguntando se você confia na pasta: responda no terminal dele");
    let paste = rpc(&mut rig, &w, "terminal.pasteClipboard", json!({"tabId": id})).await;
    assert!(paste.unwrap_err().message.contains("confia na pasta"));
    assert!(rig.terms.log(&id).submitted.is_empty());
    rig.terms.edit(&id, |l| l.trust = false);
    rpc(&mut rig, &w, "terminal.sendKeys", json!({"tabId": id, "keys": ["down", {"text": "sim"}, "enter"]}))
        .await
        .unwrap();
    assert_eq!(rig.terms.log(&id).keys, [TermKey::Down, TermKey::Text("sim".into()), TermKey::Enter]);
}

#[tokio::test]
async fn send_keys_refuses_dead_tabs_before_checking_the_list() {
    let mut rig = Rig::new();
    rig.s1();
    let id = claude(&mut rig, "c1");
    let w = with(&["terminal.write"]);
    let bad = rpc(&mut rig, &w, "terminal.sendKeys", json!({"tabId": id, "keys": ["pgup"]})).await.unwrap_err();
    assert!(bad.message.starts_with("`keys`: uma lista de up, down"));
    rig.tm(&id).hibernated = true;
    let dead = rpc(&mut rig, &w, "terminal.sendKeys", json!({"tabId": id, "keys": ["pgup"]})).await.unwrap_err();
    assert_eq!(dead.message, "\"c1\" não tem processo pra receber teclas");
    let paste = rpc(&mut rig, &w, "terminal.pasteClipboard", json!({"tabId": id})).await.unwrap_err();
    assert_eq!(paste.message, "\"c1\" não tem processo pra receber a colagem");
}

#[tokio::test]
async fn paste_clipboard_and_an_empty_submit_reach_a_claude_terminal() {
    let mut rig = Rig::new();
    rig.s1();
    let id = claude(&mut rig, "c1");
    rig.s.look(&id);
    let w = with(&["terminal.write"]);
    rpc(&mut rig, &w, "terminal.pasteClipboard", json!({})).await.unwrap();
    assert_eq!(rig.s.take_effects(), [Effect::PasteClipboard { tab_id: id.clone(), images_via_ctrl_v: true }]);
    rpc(&mut rig, &w, "terminal.sendText", json!({"text": "", "submit": true})).await.unwrap();
    assert_eq!(rig.terms.log(&id).enters, 1);
    assert!(rig.terms.log(&id).submitted.is_empty());
    let none = rpc(&mut rig, &with(&[]), "terminal.pasteClipboard", json!({})).await.unwrap_err();
    assert_eq!(none.code, RpcError::FORBIDDEN);
    rig.shell("sh");
    rpc(&mut rig, &w, "terminal.pasteClipboard", json!({"tabId": "sh"})).await.unwrap();
    assert_eq!(rig.s.take_effects(), [Effect::PasteClipboard { tab_id: "sh".into(), images_via_ctrl_v: false }]);
}

#[tokio::test]
async fn a_portrait_must_be_a_png_of_the_plugin_or_its_data() {
    let mut rig = Rig::new();
    rig.s1();
    let id = claude(&mut rig, "c1");
    let dir = tempfile::tempdir().unwrap();
    let data = dir.path().join("dados");
    std::fs::write(dir.path().join("rosto.png"), b"png").unwrap();
    let elsewhere = tempfile::tempdir().unwrap();
    std::fs::write(elsewhere.path().join("outro.png"), b"png").unwrap();
    let p = plugin("escritorio", &[], dir.path(), &data);
    let rosto = dir.path().join("rosto.png");
    rpc(&mut rig, &p, "session.portrait", json!({"tabId": id, "image": rosto})).await.unwrap();
    let real = mx_core::paths::plain(std::fs::canonicalize(&rosto).unwrap());
    assert_eq!(rig.s.portrait_of(&id), Some(real.to_str().unwrap()));
    let outro = elsewhere.path().join("outro.png");
    let foreign = rpc(&mut rig, &p, "session.portrait", json!({"tabId": id, "image": outro})).await.unwrap_err();
    assert_eq!(foreign, RpcError::forbidden("\"image\" tem que estar na pasta do plugin ou na de dados dele"));
    let nada = dir.path().join("nada.png");
    let missing = rpc(&mut rig, &p, "session.portrait", json!({"tabId": id, "image": nada})).await.unwrap_err();
    assert_eq!(missing, RpcError::invalid("\"image\": o caminho de um .png que existe"));
    rpc(&mut rig, &p, "session.portrait", json!({"tabId": id, "image": null})).await.unwrap();
    assert_eq!(rig.s.portrait_of(&id), None);
    rig.shell("sh");
    let shell = rpc(&mut rig, &p, "session.portrait", json!({"tabId": "sh", "image": null})).await.unwrap_err();
    assert_eq!(shell.message, "só uma sessão do claude tem retrato");
}

#[tokio::test]
async fn rename_trims_clips_and_empty_goes_back_to_the_default_name() {
    let mut rig = Rig::new();
    rig.s1();
    let id = claude(&mut rig, "c1");
    assert!(rpc(&mut rig, &with(&[]), "session.rename", json!({"tabId": id, "title": "x"})).await.is_err());
    let create = with(&["sessions.create"]);
    assert!(rpc(&mut rig, &create, "session.rename", json!({"title": "x"})).await.is_err());
    let out = rpc(&mut rig, &create, "session.rename", json!({"tabId": id, "title": "  login do google  "})).await;
    assert_eq!(out.unwrap(), json!({"title": "login do google"}));
    assert_eq!(rig.s.title(rig.t(&id)), "login do google");
    assert_eq!(events(&rig, "session.renamed"), [json!({"tabId": id, "title": "login do google"})]);
    let back = rpc(&mut rig, &create, "session.rename", json!({"tabId": id, "title": ""})).await.unwrap();
    assert_ne!(back["title"], json!("login do google"));
    let long = "x".repeat(100);
    let clipped = rpc(&mut rig, &create, "session.rename", json!({"tabId": id, "title": long})).await.unwrap();
    assert_eq!(clipped["title"].as_str().unwrap().len(), 80);
}

#[tokio::test]
async fn open_claude_in_background_registers_without_placing() {
    let mut rig = Rig::new();
    rig.s1();
    let create = with(&["sessions.create"]);
    let out = rpc(&mut rig, &create, "session.openClaude", json!({"cwd": "/repo", "background": true})).await.unwrap();
    let id = out["tabId"].as_str().unwrap().to_owned();
    assert!(rig.s.has_tab(&id));
    assert!(!rig.s.is_open(&id));
    assert_eq!(events(&rig, "session.opened").len(), 1);
    let out = rpc(&mut rig, &create, "session.openClaude", json!({"cwd": "/repo"})).await.unwrap();
    assert!(rig.s.is_open(out["tabId"].as_str().unwrap()));
}

#[tokio::test]
async fn open_claude_with_resume_reopens_the_conversation_or_returns_the_tab_holding_it() {
    let mut rig = Rig::new();
    rig.s1();
    let create = with(&["sessions.create"]);
    let out = rpc(&mut rig, &create, "session.openClaude", json!({"cwd": "/repo", "resume": "conversa", "background": true})).await.unwrap();
    assert_eq!(out["resumed"], json!(true));
    let id = out["tabId"].as_str().unwrap().to_owned();
    assert_eq!(rig.t(&id).resume_id(), Some("conversa"));
    let again = rpc(&mut rig, &create, "session.openClaude", json!({"cwd": "/repo", "resume": "conversa"})).await.unwrap();
    assert_eq!(again["tabId"].as_str(), Some(id.as_str()));
    assert!(rig.s.is_open(&id));
    rig.tm(&id).exited = true;
    let fresh = rpc(&mut rig, &create, "session.openClaude", json!({"cwd": "/repo", "resume": "conversa"})).await.unwrap();
    let fresh = fresh["tabId"].as_str().unwrap().to_owned();
    assert_ne!(fresh, id);
    assert_eq!(rig.t(&fresh).resume_id(), Some("conversa"));
}

#[tokio::test]
async fn session_close_takes_a_user_claude_only_with_sessions_close() {
    let mut rig = Rig::new();
    rig.s1();
    let c1 = claude(&mut rig, "c1");
    rig.shell("s1");
    let q = with(&[]);
    let escritorio = plugin("escritorio", &["sessions.close"], Path::new("/p"), Path::new("/d"));
    assert!(rpc(&mut rig, &q, "session.close", json!({"tabId": c1})).await.is_err());
    assert!(rpc(&mut rig, &escritorio, "session.close", json!({"tabId": "s1"})).await.is_err());
    assert!(rpc(&mut rig, &escritorio, "session.close", json!({})).await.is_err());
    assert!(rig.s.has_tab(&c1));
    rpc(&mut rig, &escritorio, "session.close", json!({"tabId": c1})).await.unwrap();
    assert!(!rig.s.has_tab(&c1));
    assert!(rig.s.has_tab("s1"));
}

#[test]
fn session_json_carries_the_context_usage() {
    let mut rig = Rig::new();
    rig.s1();
    claude(&mut rig, "c1");
    let j = rig.s.session_list()[0].to_json("q", false);
    assert_eq!(j["context"], Value::Null);
    rig.tm("c1").context = Some(ContextUsage { percent: 71, tokens: 142000, window: 200000 });
    let j = rig.s.session_list()[0].to_json("q", false);
    assert_eq!(j["context"], json!({"percent": 71, "tokens": 142000, "window": 200000}));
    let keys: Vec<&String> = j.as_object().unwrap().keys().collect();
    let at = |k: &str| keys.iter().position(|x| *x == k).unwrap();
    assert_eq!(at("context") + 1, at("owner"));
}

#[test]
fn a_changed_context_is_announced_once() {
    let mut rig = Rig::new();
    rig.s1();
    claude(&mut rig, "c1");
    let body = json!({"context_window": {"used_percentage": 58.4, "context_window_size": 200000,
        "current_usage": {"input_tokens": 10, "cache_creation_input_tokens": 1000, "cache_read_input_tokens": 115000}}});
    rig.s.apply_status("c1", &body);
    rig.s.apply_status("c1", &body);
    let seen = events(&rig, "session.context");
    assert_eq!(seen.len(), 1);
    assert_eq!(seen[0], json!({"tabId": "c1", "context": {"percent": 58, "tokens": 116010, "window": 200000}}));
    rig.s.apply_status("c1", &json!({"context_window": {"used_percentage": null}}));
    assert_eq!(events(&rig, "session.context")[1], json!({"tabId": "c1", "context": null}));
}

#[test]
fn compaction_hooks_leave_the_status_alone() {
    let mut rig = Rig::new();
    rig.s1();
    claude(&mut rig, "c1");
    rig.turn("c1");
    assert_eq!(rig.t("c1").status(), ClaudeStatus::Idle);
    let notices = rig.s.notices().len();
    rig.hook("c1", "PreCompact", json!({"trigger": "manual"}));
    assert_eq!(rig.t("c1").status(), ClaudeStatus::Idle);
    rig.hook("c1", "PostCompact", json!({"trigger": "manual"}));
    assert_eq!(rig.t("c1").status(), ClaudeStatus::Idle);
    assert_eq!(rig.s.notices().len(), notices);
    let hooks: Vec<String> = events(&rig, "hook").iter().map(|e| e["name"].as_str().unwrap().to_owned()).collect();
    assert!(hooks.ends_with(&["PreCompact".to_owned(), "PostCompact".to_owned()]));
}

#[test]
fn sleeping_and_waking_tell_the_plugins() {
    let mut rig = Rig::new();
    let id = sleeping(&mut rig);
    assert_eq!(
        events(&rig, "session.status").last().unwrap(),
        &json!({"tabId": id, "status": "ended", "previous": "idle", "hibernated": true})
    );
    rig.s.wake(&id);
    assert_eq!(
        events(&rig, "session.status").last().unwrap(),
        &json!({"tabId": id, "status": "starting", "previous": "ended", "hibernated": false})
    );
}

#[test]
fn the_launch_settles_to_ready_only_after_the_trust_prompt_is_answered() {
    let mut rig = Rig::new();
    let folder = rig.s1();
    let id = rig.s.open_claude(crate::ClaudeSpec::new(&folder, "/repo"));
    rig.terms.edit(&id, |l| l.trust = true);
    rig.advance(TimeDelta::seconds(3));
    assert_eq!(rig.t(&id).status(), ClaudeStatus::Starting);
    rig.advance(TimeDelta::seconds(2));
    rig.advance(TimeDelta::seconds(2));
    assert_eq!(rig.t(&id).status(), ClaudeStatus::Starting);
    rig.terms.edit(&id, |l| l.trust = false);
    rig.advance(TimeDelta::seconds(2));
    assert_eq!(rig.t(&id).status(), ClaudeStatus::Ready);
    assert_eq!(
        events(&rig, "session.status").last().unwrap(),
        &json!({"tabId": id, "status": "ready", "previous": "starting"})
    );
}

#[test]
fn the_trust_wait_gives_up_after_three_hundred_retries() {
    let mut rig = Rig::new();
    let folder = rig.s1();
    let id = rig.s.open_claude(crate::ClaudeSpec::new(&folder, "/repo"));
    rig.terms.edit(&id, |l| l.trust = true);
    rig.advance(TimeDelta::seconds(3));
    for _ in 0..300 {
        rig.advance(TimeDelta::seconds(2));
    }
    rig.terms.edit(&id, |l| l.trust = false);
    rig.advance(TimeDelta::seconds(2));
    assert_eq!(rig.t(&id).status(), ClaudeStatus::Starting);
}

#[test]
fn a_waiting_session_with_a_portrait_notifies_with_its_name_and_question() {
    let mut rig = Rig::new();
    rig.s1();
    let id = claude(&mut rig, "login");
    let dir = tempfile::tempdir().unwrap();
    let png = dir.path().join("rosto.png");
    std::fs::write(&png, b"png").unwrap();
    let real = mx_core::paths::plain(std::fs::canonicalize(&png).unwrap()).to_string_lossy().into_owned();
    let p = plugin("escritorio", &[], dir.path(), dir.path());
    rig.s.plugin_portrait(&p, id.clone(), Some(json!(png))).unwrap();
    rig.hook(&id, "UserPromptSubmit", json!({}));
    rig.hook(
        &id,
        "PreToolUse",
        json!({"tool_name": "AskUserQuestion", "tool_input": {"questions": [{"question": "Qual banco?"}]}}),
    );
    let sent = rig.notifier.portraits.lock().unwrap().clone();
    assert_eq!(sent.len(), 1);
    assert_eq!(sent[0].0, "login");
    assert!(sent[0].1.starts_with("pergunta: "), "{}", sent[0].1);
    assert_eq!(sent[0].2, real);
    assert!(rig.notifier.alerts.lock().unwrap().is_empty());
}

#[test]
fn a_hook_reported_session_id_survives_the_agents_poll() {
    let mut rig = Rig::new();
    rig.s1();
    claude(&mut rig, "c1");
    rig.tm("c1").session_id = None;
    let pid = rig.terms.give_pid("c1");
    let agent = |sid: &str| AgentInfo {
        id: None,
        pid: Some(i64::from(pid)),
        cwd: "/repo".into(),
        kind: "interactive".into(),
        session_id: Some(sid.into()),
        name: None,
        status: None,
        waiting_for: None,
        state: None,
        started_at: None,
    };
    rig.transcript("velho");
    rig.transcript("novo");
    rig.s.apply_agents(vec![agent("velho")]);
    assert_eq!(rig.t("c1").resume_id(), Some("velho"));
    rig.hook("c1", "SessionStart", json!({"session_id": "novo"}));
    rig.s.apply_agents(vec![agent("velho")]);
    assert_eq!(rig.t("c1").resume_id(), Some("novo"));
}

#[test]
fn an_announced_session_without_a_saved_conversation_never_replaces_the_real_one() {
    let mut rig = Rig::new();
    rig.s1();
    claude(&mut rig, "c1");
    rig.transcript("real");
    rig.hook("c1", "UserPromptSubmit", json!({"session_id": "real"}));
    assert_eq!(rig.t("c1").session_id.as_deref(), Some("real"));
    rig.hook("c1", "SessionStart", json!({"session_id": "vazia", "source": "startup"}));
    assert_eq!(rig.t("c1").session_id.as_deref(), Some("real"));
    rig.s.hibernate("c1");
    rig.s.wake("c1");
    rig.s.woken_after_kill("c1");
    let last = rig.terms.log("c1").commands.last().cloned().unwrap();
    assert!(last.contains("real") && !last.contains("vazia"), "{last}");
}

#[test]
fn the_announced_session_is_adopted_once_its_conversation_is_saved() {
    let mut rig = Rig::new();
    rig.s1();
    claude(&mut rig, "c1");
    rig.tm("c1").session_id = None;
    rig.hook("c1", "SessionStart", json!({"session_id": "nova", "source": "startup"}));
    assert_eq!(rig.t("c1").session_id, None);
    assert!(!rig.t("c1").can_hibernate());
    rig.transcript("nova");
    rig.hook("c1", "Stop", json!({"session_id": "nova"}));
    assert_eq!(rig.t("c1").session_id.as_deref(), Some("nova"));
}

#[test]
fn the_hook_transcript_path_is_enough_to_trust_the_session() {
    let mut rig = Rig::new();
    rig.s1();
    claude(&mut rig, "c1");
    rig.tm("c1").session_id = None;
    let file = rig.dir.path().join("em-outro-lugar.jsonl");
    std::fs::write(&file, "{}\n").unwrap();
    rig.hook("c1", "UserPromptSubmit", json!({"session_id": "x", "transcript_path": file}));
    assert_eq!(rig.t("c1").session_id.as_deref(), Some("x"));
}

#[tokio::test]
async fn tint_colors_the_tab_shows_in_the_list_and_null_clears_it() {
    let mut rig = Rig::new();
    rig.s1();
    let id = claude(&mut rig, "c1");
    let create = with(&["sessions.create"]);
    assert!(rpc(&mut rig, &with(&[]), "session.tint", json!({"tabId": id, "tint": "cyan"})).await.is_err());
    assert!(rpc(&mut rig, &create, "session.tint", json!({"tabId": "nope", "tint": "cyan"})).await.is_err());
    let out = rpc(&mut rig, &create, "session.tint", json!({"tabId": id, "tint": "cyan"})).await.unwrap();
    assert_eq!(out, json!({"tint": "cyan"}));
    assert_eq!(rig.t(&id).tint, Some(Tint::Cyan));
    let listed = rpc(&mut rig, &create, "sessions.list", json!({})).await.unwrap();
    let row = listed.as_array().unwrap().iter().find(|s| s["id"] == json!(id)).unwrap();
    assert_eq!(row["tint"], json!("cyan"));
    rpc(&mut rig, &create, "session.tint", json!({"tabId": id, "tint": null})).await.unwrap();
    assert_eq!(rig.t(&id).tint, None);
}

#[tokio::test]
async fn an_idle_claude_lists_its_prompt_suggestion_and_its_background_work() {
    let mut rig = Rig::new();
    rig.s1();
    let id = claude(&mut rig, "c1");
    rig.terms.edit(&id, |l| l.prompt_suggestion = Some("roda os testes".into()));
    let p = with(&[]);
    let row = |v: Value| v.as_array().unwrap().iter().find(|s| s["id"] == json!("c1")).unwrap().clone();
    rig.tm(&id).hooks.status = ClaudeStatus::Ready;
    let fresh = row(rpc(&mut rig, &p, "sessions.list", json!({})).await.unwrap());
    assert_eq!(fresh["promptSuggestion"], Value::Null);
    rig.tm(&id).hooks.status = ClaudeStatus::Idle;
    rig.tm(&id).hooks.forks_out = 2;
    let resting = row(rpc(&mut rig, &p, "sessions.list", json!({})).await.unwrap());
    assert_eq!(resting["promptSuggestion"], json!("roda os testes"));
    assert_eq!(resting["backgroundAgents"], json!(2));
    assert_eq!(resting["backgroundCommands"], json!(false));
    rig.terms.edit(&id, |l| l.bash_tool = true);
    let waiting = row(rpc(&mut rig, &p, "sessions.list", json!({})).await.unwrap());
    assert_eq!(waiting["backgroundCommands"], json!(true));
    rig.tm(&id).hooks.status = ClaudeStatus::Working;
    let busy = row(rpc(&mut rig, &p, "sessions.list", json!({})).await.unwrap());
    assert_eq!(busy["promptSuggestion"], Value::Null);
}

#[tokio::test]
async fn terminal_read_returns_the_screen_of_the_given_or_focused_tab() {
    let mut rig = Rig::new();
    rig.s1();
    let id = claude(&mut rig, "c1");
    rig.terms.edit(&id, |l| l.screen = TermText { text: "oi".into(), cursor: (3, 4), rows: 24, cols: 80 });
    let r = with(&["terminal.read"]);
    let by_id = rpc(&mut rig, &r, "terminal.read", json!({"tabId": id, "scrollback": 50000})).await.unwrap();
    assert_eq!(by_id, json!({"text": "oi", "cursor": {"row": 3, "col": 4}, "rows": 24, "cols": 80}));
    assert_eq!(rig.terms.log(&id).read_scrollbacks, [10_000]);
    rig.s.look(&id);
    let focused = rpc(&mut rig, &r, "terminal.read", json!({})).await.unwrap();
    assert_eq!(focused["text"], "oi");
    assert_eq!(rig.terms.log(&id).read_scrollbacks, [10_000, 0]);
}

#[tokio::test]
async fn a_mirror_reads_the_colored_screen_and_types_even_on_the_trust_question() {
    let mut rig = Rig::new();
    rig.s1();
    let id = claude(&mut rig, "c1");
    let lines = vec!["\x1b[0;1mok\x1b[0m".to_owned()];
    rig.terms.edit(&id, |l| {
        l.styled = TermScreen { lines: lines.clone(), cursor: (0, 2), cursor_visible: true, rows: 1, cols: 80, ..Default::default() };
        l.trust = true;
    });
    let p = with(&["terminal.read", "terminal.write"]);
    let screen = rpc(&mut rig, &p, "terminal.screen", json!({"tabId": id})).await.unwrap();
    assert_eq!(screen["lines"], json!(lines));
    assert_eq!(screen["cursor"], json!({"row": 0, "col": 2, "visible": true}));
    rpc(&mut rig, &p, "terminal.write", json!({"tabId": id, "data": "1\r"})).await.unwrap();
    assert_eq!(rig.terms.log(&id).raw, ["1\r"]);
    rig.tm(&id).exited = true;
    let dead = rpc(&mut rig, &p, "terminal.write", json!({"tabId": id, "data": "x"})).await;
    assert!(dead.is_err());
}

#[tokio::test]
async fn terminal_read_needs_the_permission_and_refuses_non_terminal_tabs() {
    let mut rig = Rig::new();
    rig.s1();
    let id = claude(&mut rig, "c1");
    let denied = rpc(&mut rig, &with(&["terminal.write"]), "terminal.read", json!({"tabId": id})).await;
    assert_eq!(denied.unwrap_err().message, "o manifesto não declara a permissão \"terminal.read\"");
    rig.add_tab("leitor", "/repo", TabKind::Reader, "/repo", Some("leitor"));
    rig.tm("leitor").doc = Some(Doc {
        source: DocSource::File,
        title: "t".into(),
        text: String::new(),
        path: None,
        origin: None,
        at: rig.now(),
    });
    let reader = rpc(&mut rig, &with(&["terminal.read"]), "terminal.read", json!({"tabId": "leitor"})).await;
    assert_eq!(reader.unwrap_err().message, "a aba não é um terminal");
}
