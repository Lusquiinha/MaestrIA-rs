# mx-plugins — API pública

Host de plugins sem UI (spec 04 §0–§7). Tokio. RFW fica opaco em `PluginView`; a UI o entrega ao `mx-rfw`.

## Constantes (raiz)
`PLUGIN_API=1`, `BLOCKS_VERSION=2`, `MANIFEST_NAME`, `SIDEBAR_VIEW_ID="sidebar"`, `LOG_CAP=400`,
`MAX_SIDEBAR_COMMANDS=3`. `MAESTRIA_VERSION` (a versão deste app; um `"maestria": "3.6.2"` em texto no manifesto ou no catálogo é a
MaestrIA mínima, e um plugin que pede uma mais nova é recusado ao carregar e marcado no catálogo). `CAPABILITIES: [(chave, valor, landed)]` = as flags do
`initialize` na ordem do 2.7; só as `landed` vão no fio — quem entrega um widget liga a dele aqui.

## Manifesto (`manifest`)
- `main` aceita texto, lista ou objeto por plataforma (`platform_key()` = `<os>-<arch>`, ex. `linux-x64`, `darwin-arm64`; cai em `"default"`).
- `PluginManifest::parse(&Obj)` / `parse_for(&Obj, linux)` / `read(dir)` → `Result<_, ManifestError(String)>`
  com as mensagens verbatim e a ordem de erro do Dart. `has_process()`, `activates_on(ev)`, `allows(perm)`.
- `PluginCommand { plugin_id, id, title, target, run, send, key: Option<Chord>, icon, sidebar }`,
  `full_id()`, `short_title(plugin_name)`. `CommandTarget { Plugin, Terminal, Background, Session }`.
- `PluginSetting { id, title, kind: SettingType, description, default, options, group }`, `resolve(saved)`;
  `SettingType::Folders` = lista de `root`s (`[]` quando o salvo não é lista de textos); com `all` (rótulo de "todas") o valor pode ser `null` = todas, o padrão.
- `PluginKeybinding { plugin_id, command, key: Option<Chord>, args, title, index }` (`contributes.keybindings`, mais o `key` de cada comando como `#0`):
  `binding_id()` = `<plugin>:<comando>#<n>` (n = posição no manifesto, tecla recusada também conta), `full_command()`,
  `chord_in(overrides)` (override de `prefs.shortcuts`: `""` = limpo). `PluginManifest.keybindings`, `Plugins::keybindings()`.
- `PluginTool { name, description, input_schema, ask }` (`ask: true` tira a ferramenta de `permissions.allow` via `PluginTools::asking()`; `contributes.tools`, nome `<último segmento do id, com - virando _>_…`,
  fora de `RESERVED_TOOLS = ["suggest_task", "dismiss_task"]`); `trust_facts` lista as ferramentas.
- `Permission { Hooks, TerminalWrite, SessionsCreate, SessionsClose, Notifications, Layout, TerminalRead, AppControl }`: `id()`, `label()`, `by_id()`.

## Teclas (`chord`)
`Key`, `Chord { key, meta, sup, control, alt, shift }`: `parse("meta+alt+g")` (aceita `super`), `for_host(linux)` (meta→Ctrl+Shift; `super` fica Super no Linux e vira `meta` no mac), `normalized()`,
`label(linux)`, `rejection(linux)`, `accepts(&KeyPress)`, `hits(&KeyPress)` (fallback físico a–z/0–9).
`KeyPress { key, physical: Option<u32> /* USB HID usage, página 7: a=0x04 */, meta, control, alt, shift }`.

## Registro (`Plugins`, handle `Clone`)
- `Plugins::new(state_dir)` → `<state_dir>/plugins` e `<state_dir>/plugin-data/<id>`; `with_dirs(root, data)`.
  `set_calls(Arc<dyn PluginCalls>)` (normalmente `HostDispatcher`), `set_listener(Arc<dyn PluginListener>)`
  (`changed`, `ready(id)` — mande `sidebar.shown` daí —, `logged(id)`), `set_env(vars)` (PATH aumentado),
  `set_runtime(Handle)` fora do tokio.
- Leitura: `scan()`, `all()/get(id) -> PluginInfo`, `log_of(id)`, `note(id, line)`, `themes() -> mx_theme::Themes`,
  `commands()`, `sidebar_commands()`, `command_by_id(full)`, `command_for(&KeyPress, app_keymap_hit)`,
  `busy()/plugin_busy(id)/set_busy`, `suggestion_takers()`, `is_up(id)`, `disabled()`.
- Persistência (chave `plugins` do config): `load(&Value)`, `to_json()`, `settings_of(id)`,
  `set_setting(id, key, Option<Value>)` (manda `settings.changed`).
- Processo: `startup()`, `start(id).await`, `stop(id)`, `stop_all()`, `kill_all()`, `restart(id)`,
  `set_enabled(id, on)`, `wake(id)`, `tell(id, type, data)`, `emit(type, data, activations, needs)`
  (também `mx_core::ports::PluginBus`), `view_action(plugin, view, action, values)`,
  `invoke(&cmd, context)` / `invoke_with(&cmd, context, args: Option<Value>)` (`args` vai em `command.invoke`) `-> Result<Value, RpcError>`, `offer_suggestion(id, params)`,
  `tools() -> Vec<PluginTool>` (plugins ligados; nome repetido: vale o primeiro, o outro fica no log),
  `call_tool(tab, cwd, name, args) -> Result<Value, RpcError>` (`tool.call`, `TOOL_TIMEOUT` = 120 s, mais o `timeoutSec` dos args até `MAX_WAIT`).
  Regras: só `onStartup`/enable/install/link sobem sozinhos; eventos nunca revivem um crash; comandos,
  `suggestion.start`, `wake` e `restart` revivem. Timeouts 10 s/30 s; shutdown 0,8 s + SIGTERM 0,8 s + SIGKILL.
  `view_closed(plugin, view)` = evento `view.closed` só pro dono, só se ele está rodando (também em
  `PluginBus::view_closed`, que é o que a store chama ao fechar o modal).
- Instalação: `stage(src) -> StagedPlugin`, `commit(&staged)`, `discard(&staged)`, `link(path)`, `uninstall(id)`;
  `InstallError(String)`; textos `registry::{trust_headline, trust_facts, installed_banner}`.
- `PluginInfo { id, dir, data_dir, manifest, problem, linked, enabled, crash, state, palettes }`, `PluginState`.

## RPC (`rpc`)
- `RpcError { code, message }` com construtores das mensagens verbatim (`no_tab`, `no_focused_tab`,
  `no_session_on_screen`, `no_process(title)`, `no_window`, …). `rpc::wire` = enquadramento compacto.
- `PluginHostApi` (a store implementa; todos `HostResult<'_, T>` = BoxFuture; os métodos novos abaixo vêm de `dispatch_layout.rs`, `dispatch_app.rs` e `dispatch_sessions.rs`): banner, notify,
  open_url, pick, input, form, clipboard_write, sessions, focused_session, focus_session, folders,
  features_or_hotfixes, workspaces, chats, open_in_editor, send_text, read_terminal, send_keys, paste_clipboard,
  open_claude, open_shell, rename_session, tint_session, wake_session, hibernate_session, set_portrait, tab_owner(id),
  close_tab, suggestion_created, open_markdown, view_open/update/append_lines/clear_lines/close,
  sidebar_update, float_show/update/hide, e (com `app.control`) app_actions, app_run, app_settings_get/set,
  plugin_settings_get/set, app_close_tab, reader_open_file, folder_add/remove. Params tipados: `SendText`, `SendKeys { keys: None = lista
  inválida }`, `OpenClaude { background }`, `OpenShell`, `ViewOpen { from, width, height }`, `ViewUpdate`,
  `SidebarUpdate { badge: BadgeUpdate }`, `FloatContent`, `SuggestionCreated`, `RfwUpdate`,
  `TabOwner { tab_id, kind, owner }`.
- Com `layout` (`dispatch_layout`): screen_create/delete/configure, screen_set_folders (`screen.folders.set {id, folders: [root] | null}`), screens, screen_enter, move_to_screen, add_to_screen, remove_from_screen (`tab.addToScreen`/`tab.removeFromScreen {tabId, screen}`), layout_get/set (folhas = id de aba, splits `{axis, weights, children}`; `screen` ausente = atual, `null` = sessões; `layout.set` recusa aba que não está naquela tela),
  pane_focus/focus_toward/swap_toward/place/unplace/drop_at_edge/zoom/equalize/undo/pin, sidebar_show (idempotente)/toggle, strip_set/clear.
  Tipos: `Dir`, `Edge`, `PlaceHow`, `PanePlace`, `StripEntry`, `ScreenCreate`. Ids de tela: `None` = sessões, `"<plugin>"` = tela própria, `"<plugin>/<nome>"` = tela livre.
- Com `terminal.read`: `read_terminal(ReadTerminal { tab_id, scrollback })` → `{text, cursor, rows, cols}` (scrollback 0..10000);
  `terminal_output(tab_id)` → `Arc<dyn mx_core::ports::OutputTap>` (texto puro que a aba imprimiu, com offsets e marcas OSC 133),
  usado por `terminal.wait` (`rpc::wait::{Until, WaitSpec, wait_for}`) e pelo `{since}` de `terminal.sendText`;
  `subscribe(Subscribe { tab_id, caller_tab_id, until, spec })` → `Subscribed { id, url }` e `unsubscribe(id)` → `bool` (`terminal.subscribe`/`unsubscribe`).
- Com `app.control` (`dispatch_app`): `app.run` lista tudo mas recusa ações `ui` e `destructive` (e as que abrem sessão sem `sessions.create`, decidido no host); `tab.close {tabId, callerTabId?}` recusa a aba do próprio chamador, e claude/terminal alheio pede `sessions.close` (no host); `settings.*.get` recusa `key` que não seja texto; `ScreenCreate.scoped` é `Option<bool>` (ausente = não muda); `AppActionJson { id, label, key, ui, destructive, source }`.
- Eventos novos (`PluginBus::emit`): `session.context`, `session.renamed` (`onSession`); `screen.changed`, `tab.screenChanged`, `tab.screensChanged`, `layout.changed`, `focus.changed` (só plugins já rodando com `layout`).
  `SessionJson` ganha `screen` (primária) e `screens` (todas). `CAPABILITIES` ganha `screens`, `layout`, `terminalRead`, `appControl`, `keybindings`, `strip`, `replicate` (todas `landed`).
  `SessionJson.shell_of` (`shellOf`, a aba do Claude dona de uma shell escondida), `OpenShell.shell_of`, `PluginManifest.instructions` (`contributes.instructions`, ≤1500, aparado) e `Plugins::instructions()` (dos plugins ligados); capabilities `hiddenShells` e `instructions`.
  `SessionJson.restored: Option<mx_core::model::Restored>` (`{cause, at, seenAt}` ou `null`) e a capability `restoreCause`: a aba restaurada cujo processo morreu longe do app; `wake_session` também relança no lugar uma aba claude encerrada com sessionId.
- `rpc::keys::{parse_keys, bad_keys, MAX_KEYS}` (nomes ↔ `mx_core::ports::TermKey`);
  `rpc::portrait::{resolve_portrait, not_claude}` (realpath dentro de pluginDir/dataDir, senão -32001).
- `HostDispatcher::new(api)` (+`with_window_probe`) valida params/permissões e monta os resultados
  (`{tabId}`, `{open}`, `{shown}`…). `log`, `settings.get` e `command.busy` são atendidos pelo registro.
- `host_json::{SessionJson, FolderJson, FeatureJson, WorkspaceJson, ChatJson, AppActionJson}` → `to_json` no formato §2.5
  (+ `context` antes de `owner`); `context_json(Option<&ContextUsage>)` é o mesmo formato do evento.

## Modelos de UI (`ui`, `floats`, `rail`, `commands`, `suggestions`)
- `ui::view::PluginView` (blocos + RFW opaco, `set_rfw` merge raso, `apply_open` não limpa a lib,
  `apply_update` com blocos limpa, consoles adotados, `terminal_tabs()`); `ui::console::PluginConsole`.
- `ui::blocks::Block::parse` (todos os tipos §3.1, `Unknown`/`Broken`), `ui::menu`, `ui::fields::FieldState`
  (§3.2 `sync`/`values`), `ui::icons` (`material_icon`, `glyph`, `svg_of`, `Tone`, `plugin_color`),
  `ui::calendar` (`Calendar`, textos pt-BR), `ui::form::PluginForm` (`parse`, `rows`, `press`, `enter_button`),
  `ui::dialogs::{PickRequest, InputRequest, FormAnswer, cycle_highlight}`.
- `floats::PluginFloats` (show/update/hide, clamps, `FloatSpot::dropped/origin`, `to_json/read_json`).
- `rail::{rail_plugins, move_rail_plugin, footer_commands, rail_badge, rail_tooltip, sidebar_placeholder}`.
- `commands::{CommandValues, expand, sh_quote, plan -> CommandRun, background_banner, no_session_banner}`.
- `suggestions::{start_params, suggestion_prompt, worktree_branch, worktree_dir, gone_banner, SuggestionTracker}`.
