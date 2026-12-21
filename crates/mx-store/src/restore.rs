use std::path::Path;

use mx_core::model::{Doc, Restored};
use mx_core::text::Time;
use mx_core::persist::{
    Config, Layout, LoadOutcome, PaneEntry, PaneKind, TreeRestore, load, restore_tree,
};

use crate::changes::Areas;
use crate::prefs::Prefs;
use crate::store::Store;
use crate::tabs_open::ClaudeSpec;

pub(crate) fn is_dir(path: &str) -> bool {
    Path::new(path).is_dir()
}

impl Store {
    pub fn load(&mut self) -> bool {
        self.config_seen = config_mtime(&self.opts.config_path());
        let loaded = match load(&self.opts.config_path()) {
            LoadOutcome::Loaded { config, .. } => {
                self.apply_config(*config);
                true
            }
            LoadOutcome::Missing | LoadOutcome::Unreadable { .. } => false,
        };
        self.refresh_git();
        self.mark(Areas::ALL);
        loaded
    }

    fn apply_config(&mut self, c: Config) {
        self.folders = c.folders;
        self.workspaces = c.workspaces;
        self.root_order = c.root_order;
        self.features = c.features_or_hotfixes;
        self.groups = c.groups;
        self.launchers = c.launchers;
        self.prefs = Prefs {
            theme: c.theme.filter(|t| !t.is_empty()).unwrap_or_else(|| mx_theme::DEFAULT_THEME_ID.to_owned()),
            typography: c.typography,
            cursor_shape: c.cursor_shape,
            pane_open: c.pane_open,
            hidden_shell_peek: c.hidden_shell_peek,
            equalize_shape: c.equalize_shape,
            focus_follows_mouse: c.focus_follows_mouse,
            sidebar_width: c.sidebar_width,
            sidebar_hidden: c.sidebar_hidden,
            sidebar_flat: c.sidebar_flat,
            sidebar_auto_hide: c.sidebar_auto_hide,
            status_bar_top: c.status_bar_top,
            rail_order: c.rail_order,
            sidebar_view: c.sidebar_view,
            do_not_disturb: c.do_not_disturb,
            suggestions_to_plugin: c.suggestions_to_plugin,
            end_sessions_on_quit: c.end_sessions_on_quit,
            groups_collapsed: c.groups_collapsed,
            active_tray: c.active_tray,
            active_tray_collapsed: c.active_tray_collapsed,
            hibernate_minutes: c.hibernate_minutes,
            shortcuts: c.shortcuts,
            plugins: c.plugins,
            floats: c.floats,
        };
        self.updates.app.load_active(c.auto_update);
        self.plugin.floats.read_json(&serde_json::Value::Object(self.prefs.floats.clone()));
        if let Some(r) = &self.plugin.registry {
            r.load(&serde_json::Value::Object(self.prefs.plugins.clone()));
        }
        self.settle_theme();
        self.plugin.screens.scoped_sessions = c.scoped_sessions;
        let layout = c.layout.unwrap_or_default();
        let restored = self.restore_panes(&layout);
        self.restore_free_screens(&c.screens, &restored);
        self.restore_sessions_tree(&layout, &restored);
        self.own_every_tree();
        self.enter_saved_screen(c.current_screen);
    }

    pub(crate) fn theme_known(&self, id: &str) -> bool {
        mx_theme::built_in(id).is_some()
            || self.plugin.registry.as_ref().is_some_and(|r| r.themes().extra().iter().any(|p| p.id == id))
    }

    pub(crate) fn settle_theme(&mut self) {
        if self.theme_known(&self.prefs.theme) {
            return;
        }
        if let Some(to) = mx_theme::retired_alias(&self.prefs.theme).filter(|to| self.theme_known(to)) {
            self.prefs.theme = to.to_owned();
            self.mark(Areas::PREFS);
        }
    }

    pub fn restore_layout(&mut self, layout: &Layout) {
        let restored = self.restore_panes(layout);
        self.restore_sessions_tree(layout, &restored);
    }

    fn restore_panes(&mut self, layout: &Layout) -> Vec<Option<String>> {
        let now = self.now();
        self.restoring = true;
        let mut restored = Vec::with_capacity(layout.panes.len());
        for pane in &layout.panes {
            let entry = PaneEntry::parse(pane, now);
            let id = self.open_pane(&entry);
            if let Some(id) = &id {
                let known_group = entry
                    .group
                    .clone()
                    .filter(|g| self.groups.iter().any(|x| &x.id == g));
                if let Some(tab) = self.tab_mut(id) {
                    tab.hooks.touched.extend(entry.touched);
                    tab.hooks.plans.extend(entry.plans);
                    tab.hooks.suggestions.extend(entry.suggestions);
                    tab.done = entry.done;
                    tab.in_active_tray = entry.in_active_tray;
                    tab.hotkey = entry.hotkey.as_deref().and_then(crate::tabs_ops::valid_hotkey);
                    if entry.shell_of.is_none() {
                        tab.memberships = entry.memberships.clone();
                    }
                    if known_group.is_some() {
                        tab.group_id = known_group;
                    }
                }
            }
            restored.push(id);
        }
        self.relink_hidden_shells(layout, &mut restored);
        self.restoring = false;
        restored
    }

    fn relink_hidden_shells(&mut self, layout: &Layout, restored: &mut [Option<String>]) {
        let now = self.now();
        let entries: Vec<PaneEntry> = layout.panes.iter().map(|p| PaneEntry::parse(p, now)).collect();
        let mut hidden = Vec::new();
        for (i, e) in entries.iter().enumerate() {
            if let Some(owner) = &e.shell_of
                && let Some(shell) = restored[i].take()
            {
                hidden.push((shell, owner.clone()));
            }
        }
        for (shell, old_owner) in hidden {
            let owner = entries
                .iter()
                .zip(restored.iter())
                .find(|(e, _)| e.shell_of.is_none() && [&e.tab_id, &e.shell_owner_id].iter().any(|id| id.as_deref() == Some(old_owner.as_str())))
                .and_then(|(_, id)| id.clone());
            match owner {
                Some(owner) => {
                    if let Some(tab) = self.tab_mut(&shell) {
                        tab.shell_of = Some(owner);
                    }
                }
                None => {
                    self.close_tab(&shell);
                }
            }
        }
    }

    fn restore_sessions_tree(&mut self, layout: &Layout, restored: &[Option<String>]) {
        if layout.panes.is_empty() {
            return;
        }
        let Some(r) = restore_tree(layout, restored) else {
            return;
        };
        if let TreeRestore::Replace(tree) = r.tree {
            self.panes = tree;
        }
        self.focused = r.focused.or_else(|| self.order().into_iter().next());
        self.forget_layout_history();
        self.save();
        self.mark(Areas::ALL);
    }

    fn adoptable(&self, e: &PaneEntry) -> Option<(String, Box<dyn mx_core::ports::Term>)> {
        if !matches!(e.kind, PaneKind::Claude | PaneKind::Shell) || e.asleep() {
            return None;
        }
        let id = e.tab_id.as_deref().filter(|id| self.tab(id).is_none())?;
        let term = self.p.terms.adopt(id)?;
        Some((id.to_owned(), term))
    }

    fn restored_of(&self, e: &PaneEntry) -> Option<Restored> {
        let sid = e.session_id.as_deref()?;
        let died = e.kind == PaneKind::Claude
            && self.p.terms.keeps_sessions()
            && !e.asleep()
            && e.tab_id.is_some()
            && self.adopting.is_none()
            && self.background_job(sid).is_none();
        if died {
            return Some(Restored::judge(self.opts.boot_time, self.config_seen, self.now()));
        }
        e.restored.clone().filter(|_| e.asleep() || self.adopting.is_some())
    }

    pub(crate) fn open_pane(&mut self, e: &PaneEntry) -> Option<String> {
        let folder = if e.loose {
            self.loose.clone()
        } else {
            self.find_folder(e.folder_root.as_deref()?)?.clone()
        };
        let cwd = e.cwd.clone()?;
        if !is_dir(&cwd) {
            return None;
        }
        let feature = e
            .feature_or_hotfix_id
            .clone()
            .filter(|id| self.feature_by_id(id).is_some());
        self.adopting = self.adoptable(e);
        if e.kind == PaneKind::Shell && e.shell_of.is_some() && self.adopting.is_none() {
            return None;
        }
        let id = match e.kind {
            PaneKind::Browser => return None,
            PaneKind::Reader => {
                let doc: Doc = e.doc.clone()?;
                self.new_reader(doc, &folder, Some(&cwd), feature.as_deref())
            }
            PaneKind::Setup => {
                let setup = e.setup.clone()?;
                if !is_dir(&setup.root) {
                    return None;
                }
                self.new_setup(setup, &folder, Some(&cwd), feature.as_deref())
            }
            PaneKind::Claude => {
                let restored = self.restored_of(e);
                self.open_claude(ClaudeSpec {
                    folder,
                    cwd: cwd.clone(),
                    label: e.label.clone(),
                    resume_id: e.session_id.clone(),
                    feature,
                    prompt: None,
                    start: !e.asleep() && restored.is_none(),
                    restored,
                })
            }
            PaneKind::Shell => {
                let launcher = e
                    .launcher
                    .clone()
                    .filter(|l| self.launcher_by_id(l).is_some());
                let hidden = e.shell_of.is_some();
                let id = self.open_shell_with(&folder, Some(&cwd), None, feature.as_deref(), launcher.as_deref(), !hidden);
                if hidden && let Some(tab) = self.tab_mut(&id) {
                    tab.embedded = true;
                    tab.shell_of = e.shell_of.clone();
                }
                id
            }
        };
        self.adopting = None;
        let zoom = self.prefs.typography.clamp_zoom(e.zoom) as i32;
        if let Some(tab) = self.tab_mut(&id) {
            if let Some(label) = &e.label {
                tab.custom_label = Some(label.clone());
            }
            tab.tint = e.tint;
            tab.zoom = zoom;
        }
        Some(id)
    }
}

fn config_mtime(path: &Path) -> Option<Time> {
    let modified = std::fs::metadata(path).ok()?.modified().ok()?;
    Some(modified.into())
}
