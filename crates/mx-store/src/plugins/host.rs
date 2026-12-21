use chrono::NaiveDate;
use mx_plugins::host_json::{AppActionJson, ChatJson, FeatureJson, FolderJson, ScreenJson, SessionJson, WorkspaceJson};
use mx_plugins::rpc::{
    CreatedSession, Dir, Edge, FloatContent, HostResult, OpenClaude, OpenShell, PanePlace, PluginHostApi, ReadTerminal, RpcError,
    ScreenCreate, SendKeys, SendText, SidebarUpdate, StripEntry, Subscribe, Subscribed, SuggestionCreated, TabOwner, ViewOpen, ViewUpdate,
};
use mx_plugins::ui::dialogs::{FormAnswer, InputRequest, PickRequest};
use mx_plugins::ui::form::PluginForm;
use mx_core::model::Tint;
use std::sync::Arc;

use mx_core::ports::{OutputTap, TermScreen, TermText};
use mx_plugins::{Permission, PluginInfo};
use serde_json::Value;
use tokio::sync::oneshot;

use super::{DialogAsk, Reply, StripBadge, StripItem};
use crate::msg::{StoreMsg, StoreSender};
use crate::store::Store;

pub struct PluginHost {
    sender: StoreSender,
}

impl PluginHost {
    pub fn new(sender: StoreSender) -> PluginHost {
        PluginHost { sender }
    }

    fn ask<T, F>(&self, job: F) -> HostResult<'_, T>
    where
        T: Send + 'static,
        F: FnOnce(&mut Store, Reply<T>) + Send + 'static,
    {
        let (reply, answer) = oneshot::channel();
        self.sender.send(StoreMsg::Run(Box::new(move |s: &mut Store| job(s, reply))));
        Box::pin(async move { answer.await.unwrap_or_else(|_| Err(RpcError::window_not_ready())) })
    }

    fn run<T, F>(&self, job: F) -> HostResult<'_, T>
    where
        T: Send + 'static,
        F: FnOnce(&mut Store) -> Result<T, RpcError> + Send + 'static,
    {
        self.ask(move |s, reply| {
            let _ = reply.send(job(s));
        })
    }
}

impl PluginHostApi for PluginHost {
    fn show_banner(&self, _: &PluginInfo, text: String, sticky: bool) -> HostResult<'_, ()> {
        self.run(move |s| {
            s.show_banner_with(&text, sticky);
            Ok(())
        })
    }

    fn notify(&self, _: &PluginInfo, title: String, body: String) -> HostResult<'_, ()> {
        self.run(move |s| {
            s.p.notifier.alert(&title, &body);
            Ok(())
        })
    }

    fn open_url(&self, _: &PluginInfo, url: String) -> HostResult<'_, ()> {
        self.run(move |s| {
            s.p.notifier.open_link(&url);
            Ok(())
        })
    }

    fn pick(&self, plugin: &PluginInfo, request: PickRequest) -> HostResult<'_, Option<String>> {
        let p = plugin.clone();
        self.ask(move |s, reply| s.ask_text(p, DialogAsk::Pick(request), reply))
    }

    fn input(&self, plugin: &PluginInfo, request: InputRequest) -> HostResult<'_, Option<String>> {
        let p = plugin.clone();
        self.ask(move |s, reply| s.ask_text(p, DialogAsk::Input(request), reply))
    }

    fn form(&self, plugin: &PluginInfo, form: PluginForm) -> HostResult<'_, Option<FormAnswer>> {
        let p = plugin.clone();
        self.ask(move |s, reply| s.ask_form(p, form, reply))
    }

    fn clipboard_write(&self, _: &PluginInfo, text: String) -> HostResult<'_, ()> {
        self.run(move |s| {
            s.plugin.effects.push(super::Effect::Clipboard(text));
            Ok(())
        })
    }

    fn sessions(&self, _: &PluginInfo) -> HostResult<'_, Vec<SessionJson>> {
        self.run(|s| Ok(s.session_list()))
    }

    fn focused_session(&self, _: &PluginInfo) -> HostResult<'_, Option<SessionJson>> {
        self.run(|s| Ok(s.focused_tab_id().and_then(|id| s.tab(&id).map(|t| s.session_json(t)))))
    }

    fn focus_session(&self, _: &PluginInfo, tab_id: Option<String>) -> HostResult<'_, ()> {
        self.run(move |s| s.plugin_focus(tab_id))
    }

    fn folders(&self, _: &PluginInfo) -> HostResult<'_, Vec<FolderJson>> {
        self.run(|s| Ok(s.folder_list()))
    }

    fn features_or_hotfixes(&self, _: &PluginInfo) -> HostResult<'_, Vec<FeatureJson>> {
        self.run(|s| Ok(s.feature_list()))
    }

    fn workspaces(&self, _: &PluginInfo) -> HostResult<'_, Vec<WorkspaceJson>> {
        self.run(|s| Ok(s.workspace_list()))
    }

    fn chats(&self, _: &PluginInfo, day: NaiveDate) -> HostResult<'_, Vec<ChatJson>> {
        let (reply, answer) = oneshot::channel();
        self.sender.send(StoreMsg::Run(Box::new(move |s: &mut Store| {
            let _ = reply.send(s.chat_lister());
        })));
        Box::pin(async move {
            let lister = answer.await.map_err(|_| RpcError::window_not_ready())?;
            Ok(lister.list(day).await)
        })
    }

    fn open_in_editor(&self, _: &PluginInfo, path: String, line: Option<i64>) -> HostResult<'_, ()> {
        self.run(move |s| {
            s.plugin_editor(&path, line);
            Ok(())
        })
    }

    fn send_text(&self, _: &PluginInfo, request: SendText) -> HostResult<'_, ()> {
        self.run(move |s| s.plugin_send_text(request))
    }

    fn read_terminal(&self, _: &PluginInfo, request: ReadTerminal) -> HostResult<'_, TermText> {
        self.run(move |s| s.plugin_read_terminal(request))
    }

    fn read_screen(&self, _: &PluginInfo, tab_id: Option<String>) -> HostResult<'_, TermScreen> {
        self.run(move |s| s.plugin_read_screen(tab_id))
    }

    fn terminal_output(&self, _: &PluginInfo, tab_id: Option<String>) -> HostResult<'_, Arc<dyn OutputTap>> {
        self.run(move |s| s.plugin_terminal_output(tab_id))
    }

    fn subscribe(&self, _: &PluginInfo, request: Subscribe) -> HostResult<'_, Subscribed> {
        self.run(move |s| s.plugin_subscribe(request))
    }

    fn unsubscribe(&self, _: &PluginInfo, id: String) -> HostResult<'_, bool> {
        self.run(move |s| Ok(s.plugin_unsubscribe(&id)))
    }

    fn write_terminal(&self, _: &PluginInfo, tab_id: Option<String>, data: String) -> HostResult<'_, ()> {
        self.run(move |s| s.plugin_write_terminal(tab_id, &data))
    }

    fn open_claude(&self, _: &PluginInfo, request: OpenClaude) -> HostResult<'_, String> {
        self.run(move |s| Ok(s.plugin_open_claude(request)))
    }

    fn open_shell(&self, plugin: &PluginInfo, request: OpenShell) -> HostResult<'_, String> {
        let p = plugin.id.clone();
        self.run(move |s| Ok(s.plugin_open_shell(&p, request)))
    }

    fn send_keys(&self, _: &PluginInfo, request: SendKeys) -> HostResult<'_, ()> {
        let (reply, answer) = oneshot::channel();
        self.sender.send(StoreMsg::Run(Box::new(move |s: &mut Store| {
            let _ = reply.send(s.plugin_send_keys(request));
        })));
        Box::pin(async move {
            let typing = answer.await.map_err(|_| RpcError::window_not_ready())??;
            typing.await;
            Ok(())
        })
    }

    fn paste_clipboard(&self, _: &PluginInfo, tab_id: Option<String>) -> HostResult<'_, ()> {
        self.run(move |s| s.plugin_paste_clipboard(tab_id))
    }

    fn rename_session(&self, _: &PluginInfo, tab_id: String, title: String) -> HostResult<'_, String> {
        self.run(move |s| s.plugin_rename(tab_id, &title))
    }

    fn tint_session(&self, _: &PluginInfo, tab_id: String, tint: Option<Tint>) -> HostResult<'_, ()> {
        self.run(move |s| s.plugin_tint(tab_id, tint))
    }

    fn wake_session(&self, _: &PluginInfo, tab_id: String) -> HostResult<'_, bool> {
        self.run(move |s| s.plugin_wake(tab_id))
    }

    fn hibernate_session(&self, _: &PluginInfo, tab_id: String) -> HostResult<'_, bool> {
        self.run(move |s| s.plugin_hibernate(tab_id))
    }

    fn set_portrait(&self, plugin: &PluginInfo, tab_id: String, image: Option<Value>) -> HostResult<'_, ()> {
        let p = plugin.clone();
        self.run(move |s| s.plugin_portrait(&p, tab_id, image))
    }

    fn tab_owner(&self, _: &PluginInfo, tab_id: String) -> HostResult<'_, TabOwner> {
        self.run(move |s| s.plugin_tab_owner(tab_id))
    }

    fn close_tab(&self, _: &PluginInfo, tab_id: String) -> HostResult<'_, ()> {
        self.run(move |s| {
            s.close_tab(&tab_id);
            Ok(())
        })
    }

    fn suggestion_created(&self, plugin: &PluginInfo, request: SuggestionCreated) -> HostResult<'_, Option<CreatedSession>> {
        let p = plugin.id.clone();
        self.ask(move |s, reply| s.plugin_suggestion_created(&p, request, reply))
    }

    fn open_markdown(&self, plugin: &PluginInfo, title: String, markdown: String) -> HostResult<'_, String> {
        let name = plugin.name().to_owned();
        self.run(move |s| Ok(s.plugin_markdown(&name, title, markdown)))
    }

    fn view_open(&self, plugin: &PluginInfo, request: ViewOpen) -> HostResult<'_, String> {
        let p = plugin.clone();
        self.run(move |s| Ok(s.view_open(&p, request)))
    }

    fn view_update(&self, plugin: &PluginInfo, request: ViewUpdate) -> HostResult<'_, bool> {
        let p = plugin.id.clone();
        self.run(move |s| Ok(s.view_update(&p, request)))
    }

    fn view_append_lines(&self, plugin: &PluginInfo, view_id: String, console_id: String, lines: Value) -> HostResult<'_, bool> {
        let p = plugin.id.clone();
        self.run(move |s| Ok(s.view_lines(&p, &view_id, &console_id, Some(&lines))))
    }

    fn view_clear_lines(&self, plugin: &PluginInfo, view_id: String, console_id: String) -> HostResult<'_, ()> {
        let p = plugin.id.clone();
        self.run(move |s| {
            s.view_lines(&p, &view_id, &console_id, None);
            Ok(())
        })
    }

    fn view_close(&self, plugin: &PluginInfo, view_id: String) -> HostResult<'_, ()> {
        let p = plugin.id.clone();
        self.run(move |s| {
            s.view_close(&p, &view_id);
            Ok(())
        })
    }

    fn sidebar_update(&self, plugin: &PluginInfo, request: SidebarUpdate) -> HostResult<'_, bool> {
        let p = plugin.clone();
        self.run(move |s| Ok(s.sidebar_update(&p, request)))
    }

    fn float_show(&self, plugin: &PluginInfo, request: FloatContent) -> HostResult<'_, ()> {
        let p = plugin.clone();
        self.run(move |s| {
            s.float_show(&p, &request);
            Ok(())
        })
    }

    fn float_update(&self, plugin: &PluginInfo, request: FloatContent) -> HostResult<'_, bool> {
        let p = plugin.id.clone();
        self.run(move |s| Ok(s.float_update(&p, &request)))
    }

    fn float_hide(&self, plugin: &PluginInfo, id: String) -> HostResult<'_, ()> {
        let p = plugin.id.clone();
        self.run(move |s| {
            s.float_hide(&p, &id);
            Ok(())
        })
    }

    fn screen_create(&self, plugin: &PluginInfo, request: ScreenCreate) -> HostResult<'_, String> {
        let p = plugin.id.clone();
        self.run(move |s| s.create_screen(&p, &request.name, request.title, request.scoped).map_err(RpcError::invalid))
    }

    fn screen_delete(&self, plugin: &PluginInfo, id: String) -> HostResult<'_, ()> {
        let p = plugin.id.clone();
        self.run(move |s| s.delete_screen(&p, &id).map_err(RpcError::invalid))
    }

    fn screen_configure(&self, plugin: &PluginInfo, id: Option<String>, scoped: bool) -> HostResult<'_, ()> {
        let p = plugin.id.clone();
        self.run(move |s| s.configure_screen(&p, id.as_deref(), scoped).map_err(RpcError::invalid))
    }

    fn screen_set_folders(&self, plugin: &PluginInfo, id: Option<String>, folders: Option<Vec<String>>) -> HostResult<'_, ()> {
        let p = plugin.id.clone();
        self.run(move |s| s.set_screen_folders(&p, id.as_deref(), folders).map_err(RpcError::invalid))
    }

    fn screens(&self, _: &PluginInfo) -> HostResult<'_, Vec<ScreenJson>> {
        self.run(|s| {
            Ok(s.screens()
                .into_iter()
                .map(|i| ScreenJson {
                    id: i.id,
                    title: i.title,
                    owner: i.owner,
                    current: i.current,
                    scoped: i.scoped,
                    folders: i.folders,
                    tabs: i.tabs,
                    focused: i.focused,
                })
                .collect())
        })
    }

    fn screen_enter(&self, _: &PluginInfo, id: Option<String>) -> HostResult<'_, ()> {
        self.run(move |s| s.enter_screen(id).map_err(RpcError::invalid))
    }

    fn move_to_screen(&self, _: &PluginInfo, tab_id: String, screen: Option<String>, follow: bool) -> HostResult<'_, ()> {
        self.run(move |s| s.move_to_screen(&tab_id, screen, follow).map_err(RpcError::invalid))
    }

    fn add_to_screen(&self, _: &PluginInfo, tab_id: String, screen: Option<String>) -> HostResult<'_, ()> {
        self.run(move |s| s.add_to_screen(&tab_id, screen).map_err(RpcError::invalid))
    }

    fn remove_from_screen(&self, _: &PluginInfo, tab_id: String, screen: Option<String>) -> HostResult<'_, ()> {
        self.run(move |s| s.remove_from_screen(&tab_id, screen).map_err(RpcError::invalid))
    }

    fn layout_get(&self, _: &PluginInfo, screen: Option<Option<String>>) -> HostResult<'_, Value> {
        self.run(move |s| s.plugin_layout_get(screen))
    }

    fn layout_set(&self, _: &PluginInfo, screen: Option<Option<String>>, tree: Value) -> HostResult<'_, ()> {
        self.run(move |s| s.plugin_layout_set(screen, &tree))
    }

    fn pane_focus(&self, _: &PluginInfo, tab_id: String) -> HostResult<'_, ()> {
        self.run(move |s| s.plugin_pane_focus(tab_id))
    }

    fn pane_focus_toward(&self, _: &PluginInfo, dir: Dir) -> HostResult<'_, ()> {
        self.run(move |s| {
            s.plugin_pane_toward(dir, false);
            Ok(())
        })
    }

    fn pane_swap_toward(&self, _: &PluginInfo, dir: Dir) -> HostResult<'_, ()> {
        self.run(move |s| {
            s.plugin_pane_toward(dir, true);
            Ok(())
        })
    }

    fn pane_place(&self, _: &PluginInfo, request: PanePlace) -> HostResult<'_, ()> {
        self.run(move |s| s.plugin_pane_place(request))
    }

    fn pane_unplace(&self, _: &PluginInfo, tab_id: String) -> HostResult<'_, ()> {
        self.run(move |s| s.plugin_pane_unplace(&tab_id))
    }

    fn pane_drop_at_edge(&self, _: &PluginInfo, tab_id: String, edge: Edge) -> HostResult<'_, ()> {
        self.run(move |s| s.plugin_pane_drop_at_edge(&tab_id, edge))
    }

    fn pane_zoom(&self, _: &PluginInfo, tab_id: Option<String>) -> HostResult<'_, ()> {
        self.run(move |s| s.plugin_pane_zoom(tab_id.as_deref()))
    }

    fn pane_equalize(&self, _: &PluginInfo) -> HostResult<'_, ()> {
        self.run(|s| {
            s.equalize_panes();
            Ok(())
        })
    }

    fn pane_undo(&self, _: &PluginInfo) -> HostResult<'_, ()> {
        self.run(|s| {
            s.undo_panes();
            Ok(())
        })
    }

    fn pane_pin(&self, _: &PluginInfo, tab_id: String) -> HostResult<'_, ()> {
        self.run(move |s| s.plugin_pane_pin(&tab_id))
    }

    fn sidebar_show(&self, _: &PluginInfo, view: String) -> HostResult<'_, ()> {
        self.run(move |s| s.plugin_sidebar_show(&view))
    }

    fn sidebar_toggle(&self, _: &PluginInfo) -> HostResult<'_, ()> {
        self.run(|s| {
            s.toggle_sidebar();
            Ok(())
        })
    }

    fn strip_set(&self, plugin: &PluginInfo, items: Vec<StripEntry>) -> HostResult<'_, ()> {
        let p = plugin.id.clone();
        let items = items
            .into_iter()
            .map(|e| StripItem {
                id: e.id,
                label: e.label,
                active: e.active,
                badge: e.badge.as_deref().and_then(StripBadge::parse),
                tooltip: e.tooltip,
                dim: e.dim,
            })
            .collect();
        self.run(move |s| s.set_strip(&p, items).map_err(RpcError::invalid))
    }

    fn strip_clear(&self, plugin: &PluginInfo) -> HostResult<'_, ()> {
        let p = plugin.id.clone();
        self.run(move |s| {
            s.clear_strip(&p);
            Ok(())
        })
    }

    fn app_actions(&self, _: &PluginInfo) -> HostResult<'_, Vec<AppActionJson>> {
        self.run(|s| Ok(s.plugin_app_actions()))
    }

    fn app_run(&self, plugin: &PluginInfo, id: String, args: Option<Value>) -> HostResult<'_, ()> {
        let may_open = plugin.allows(Permission::SessionsCreate);
        self.run(move |s| s.plugin_app_run(&id, args, may_open))
    }

    fn app_settings_get(&self, _: &PluginInfo, key: Option<String>) -> HostResult<'_, Value> {
        self.run(move |s| s.plugin_app_settings_get(key.as_deref()))
    }

    fn app_settings_set(&self, _: &PluginInfo, key: String, value: Value) -> HostResult<'_, ()> {
        self.run(move |s| s.plugin_app_settings_set(&key, &value))
    }

    fn plugin_settings_get(&self, _: &PluginInfo, target: String, key: Option<String>) -> HostResult<'_, Value> {
        self.run(move |s| s.plugin_settings_get(&target, key.as_deref()))
    }

    fn plugin_settings_set(&self, _: &PluginInfo, target: String, key: String, value: Option<Value>) -> HostResult<'_, ()> {
        self.run(move |s| s.plugin_settings_set(&target, &key, value))
    }

    fn app_close_tab(&self, plugin: &PluginInfo, tab_id: String, caller: Option<String>) -> HostResult<'_, ()> {
        let (p, may_close) = (plugin.id.clone(), plugin.allows(Permission::SessionsClose));
        self.run(move |s| s.plugin_close_any_tab(&p, may_close, &tab_id, caller.as_deref()))
    }

    fn reader_open_file(&self, _: &PluginInfo, path: String) -> HostResult<'_, String> {
        self.run(move |s| s.plugin_open_file(&path))
    }

    fn folder_add(&self, _: &PluginInfo, path: String) -> HostResult<'_, ()> {
        self.run(move |s| s.plugin_add_folder(&path))
    }

    fn folder_remove(&self, _: &PluginInfo, path: String) -> HostResult<'_, ()> {
        self.ask(move |s, reply| s.plugin_remove_folder(&path, reply))
    }
}
