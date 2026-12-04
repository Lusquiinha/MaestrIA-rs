# Plataforma de plugins — núcleo (maestria-rs) Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Expor no protocolo de plugins telas livres, layout, leitura de terminal, controle do app e atalhos com argumento, sem mudar nada para plugins existentes.

**Architecture:** Todo método novo segue o caminho existente: arm em `crates/mx-plugins/src/rpc/dispatch*.rs` → método em `PluginHostApi` (`crates/mx-plugins/src/rpc/api.rs`) → implementação em `PluginHost` (`crates/mx-store/src/plugins/host.rs`) chamando um método público do `Store`. A lógica fica no `Store` (testável com o `Rig` de `crates/mx-store/src/tests`); o dispatcher só valida parâmetros e permissão.

**Tech Stack:** Rust 2024, gpui 0.2, tokio, serde_json. Testes: `cargo test -p <crate>`; gate final `make clippy` e `make test`.

**Spec:** `docs/superpowers/specs/2026-12-04-plataforma-de-plugins-design.md` (Parte 1).

## Global Constraints

- Nenhum manifesto, método, evento ou campo existente muda de forma ou de significado; só se acrescenta.
- Sem plugin que use as novidades, o comportamento do app é idêntico ao de hoje (inclusive `config.json` lido por versão antiga: campos novos são opcionais).
- Mensagens de erro/rótulos ao usuário em português, no tom das existentes.
- Sem comentários no código (regra do Lucas): só um gotcha externo de uma linha, se inevitável.
- Nunca rodar o binário instalado do Maestria (`/opt/maestria-rs/...`). Testar só com `cargo test`.
- Cada worktree com seu próprio `target/`; não configurar `target-dir` compartilhado.
- Sem bump de versão. Commits em inglês, terminando com `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`.
- Permissões novas exatas: `layout`, `terminal.read`, `app.control`.
- Ids de tela: `None` = sessões; `"<pluginId>"` = tela própria (`contributes.screen`); `"<pluginId>/<nome>"` = tela livre.

## Review Focus

- Plugin de telas livres desativado/desinstalado com abas nelas: as abas voltam para sessões, nada fecha, nada some da lateral. (teste na Task 2)
- `config.json` com telas livres aberto depois que o plugin sumiu, ou `config.json` antigo sem os campos: restaura sem erro. (teste na Task 2)
- Estar numa tela livre e abrir a lateral do git ou da sessões não troca de tela; entrar e sair da tela do wiboor volta à tela livre. (teste na Task 2)
- `tab.close` vindo de `tool.call` contra a aba do próprio claude chamador é recusado. (teste na Task 6)
- Atalho de plugin `ctrl+alt+shift+1` dispara em teclado ABNT2 (tecla física), e um atalho de plugin igual a uma ação do app gera aviso e não dispara. (teste na Task 7)

---

### Task 1: Permissões, capabilities e manifesto (`main` por plataforma, `tools[].ask`)

**Files:**
- Modify: `crates/mx-plugins/src/permission.rs`, `crates/mx-plugins/src/manifest/mod.rs` (`parse_main`), `crates/mx-plugins/src/manifest/tools.rs`, `crates/mx-plugins/src/registry/lifecycle.rs` (`CAPABILITIES`), `crates/mx-claude/src/server.rs` (`settings_for`)
- Test: `crates/mx-plugins/tests/manifest.rs`, `crates/mx-claude` (teste existente de `settings_for`, ou novo no mesmo módulo)

**Interfaces:**
- Produces: `Permission::{Layout, TerminalRead, AppControl}` com ids `"layout"`, `"terminal.read"`, `"app.control"` e rótulos em português; `PluginTool.ask: bool`; `PluginManifest.main` continua `Option<Vec<String>>`, já resolvido para a plataforma atual; capabilities novas `("screens",1)`, `("layout",1)`, `("terminalRead",1)`, `("appControl",1)`, `("keybindings",1)`, `("strip",1)` (ligar cada uma como `landed` só na task que a entrega).

- [ ] Step 1: testes em `tests/manifest.rs`:
  - `main_object_picks_the_platform`: `{"main": {"<plataforma atual>": ["bin/x"], "default": ["node","main.js"]}}` → `main == Some(["bin/x"])`; sem a chave da plataforma → `["node","main.js"]`; sem as duas → erro `"não tem binário para este sistema"`.
  - A chave de plataforma é `format!("{os}-{arch}")` com `os ∈ {linux, darwin, windows}` e `arch ∈ {x64, arm64}`; exponha `pub fn platform_key() -> String`.
  - `main_list_still_works`: `["node","main.js"]` inalterado.
  - `tool_ask_flag`: `tools[0].ask == true` quando `"ask": true`, `false` por padrão.
  - `new_permissions_parse`: `permissions: ["layout","terminal.read","app.control"]` → `allows(...)` verdadeiro para cada.
- [ ] Step 2: `cargo test -p mx-plugins --test manifest` → falham.
- [ ] Step 3: implementar. `parse_main` aceita `Value::Object`.
- [ ] Step 4: teste em `mx-claude`: ferramenta com `ask: true` não entra em `permissions.allow` de `settings_for`; sem `ask` entra como hoje. Implementar (o `PluginTools::list()` precisa carregar o `ask`; siga o tipo que `settings_for` recebe).
- [ ] Step 5: `cargo test -p mx-plugins -p mx-claude` → PASS.
- [ ] Step 6: commit `Add layout, terminal.read and app.control permissions, per-platform main and ask tools`.

### Task 2: Telas livres no Store

**Files:**
- Modify: `crates/mx-core/src/model/tab.rs` (`Tab.screen: Option<String>`), `crates/mx-core/src/persist/*` (persistir `screen` da aba, as telas livres e a tela atual), `crates/mx-store/src/plugins/screen.rs`, `crates/mx-store/src/placement.rs` (`place_now`), `crates/mx-store/src/save.rs`, `crates/mx-store/src/restore.rs`, `crates/mx-store/src/plugins/mod.rs` (`show_sidebar_view`/`sync_screen`)
- Test: `crates/mx-store/src/tests/free_screens.rs` (novo, registrar em `tests/mod.rs`), reaproveitando o `Rig` e o padrão de `tests/plugin_screen.rs`

**Interfaces:**
- Produces (em `Store`, `pub`):
  - `fn create_screen(&mut self, plugin: &str, name: &str, title: Option<String>, scoped: bool) -> Result<String, String>` → id `"<plugin>/<name>"`; idempotente (atualiza título/scoped). `name` casa `^[A-Za-z0-9._-]{1,32}$`.
  - `fn delete_screen(&mut self, plugin: &str, id: &str) -> Result<(), String>` — só telas `"<plugin>/…"`; abas dela ganham `screen = None` e vão para a árvore de sessões (`place` como `auto`); se era a atual, entra em sessões.
  - `fn configure_screen(&mut self, plugin: &str, id: Option<&str>, scoped: bool) -> Result<(), String>` — `None` = sessões; marca vale enquanto o plugin estiver ativo (guarde o plugin que marcou).
  - `fn screens(&self) -> Vec<ScreenInfo>`; `pub struct ScreenInfo { id: Option<String>, title: String, owner: Option<String>, current: bool, scoped: bool, tabs: Vec<String>, focused: Option<String> }` (inclui sessões, telas próprias ativas e telas livres).
  - `fn enter_screen(&mut self, id: Option<String>) -> Result<(), String>` — erro se a tela não existe.
  - `fn move_to_screen(&mut self, tab: &str, screen: Option<String>, follow: bool) -> Result<(), String>`.
  - `fn screen_scoped(&self) -> bool` — a tela atual está `scoped` (usado pela lateral, Task 3).
  - Notificações aos plugins (todos os ativos que tenham `layout`): `screen.changed {from, to}` dentro de `enter`, `tab.screenChanged {tabId, from, to}` em `move_to_screen`/`delete_screen`.
- Modelo: `Screens` ganha `free: Vec<FreeScreen { id, plugin, title, scoped }>`, `scoped_sessions: Option<String>` (plugin que marcou) e `last_free: Option<String>` (a última tela livre ou sessões, para voltar). `parked` passa a ser `HashMap<Option<String>, Parked>` com os ids novos — a chave já é `Option<String>`.
- `screen_of(t)`: se `t.screen` é `Some(id)` e a tela livre existe e o plugin dono está ativo → `Some(id)`; senão a regra de hoje.
- Desacoplar da lateral: `enter` só escreve `prefs.sidebar_view` quando o destino é tela **própria** de plugin (como hoje); `sync_screen` só força troca quando a lateral mostrada é de um plugin com tela própria (entrar) ou quando se está numa tela própria e a lateral mostrada deixou de ser a dela (sair → volta para `last_free`, não para `None`). Estando em tela livre ou sessões, abrir qualquer outra lateral não troca.
- `place_now`: se a tela atual é livre e a aba nova não tem dono/tela própria, carimba `tab.screen = current`.
- Persistência: `Config` ganha `screens: Vec<{id, plugin, title, scoped, tree, focused}>` e `currentScreen`; `saved_tabs` grava `screen`. Restore: telas cujo plugin não está ativo → abas para sessões.
- "Plugin ativo" aqui é `PluginInfo::active()` (habilitado), não "processo rodando": plugins sobem sob demanda, e as telas livres de um plugin habilitado existem e restauram mesmo com o processo parado. Plugin desativado/desinstalado (o mesmo lugar onde `sync_screen` limpa `parked` de plugins que perderam a tela): telas livres dele são desfeitas como em `delete_screen` e saem do config.

- [ ] Step 1: testes (cada um um `#[test]`):
  - `free_screen_starts_empty_and_new_tabs_land_on_it`: cria `"desk/2"`, `enter_screen(Some("desk/2"))`, `rig.panel("a")` + `select` → `screen_of("a") == Some("desk/2")`, `order() == ["a"]`; `enter_screen(None)` → `order()` volta ao de antes.
  - `claude_tab_can_live_on_a_free_screen`: `move_to_screen(claude, Some("desk/2"), false)` → some da árvore de sessões, aparece na de `desk/2`.
  - `opening_another_sidebar_keeps_the_free_screen`: em `desk/2`, `show_sidebar_view(Some("git"))` e `show_sidebar_view(None)` → `screen() == Some("desk/2")`.
  - `leaving_a_plugin_screen_returns_to_the_last_free_screen`: em `desk/2`, abre a tela do wiboor (fixture de `plugin_screen.rs`), depois `show_sidebar_view(Some("git"))` → `screen() == Some("desk/2")`.
  - `deleting_a_screen_returns_its_tabs_to_sessions` e `disabling_the_plugin_returns_its_tabs_to_sessions`: nenhuma aba fechada; `screen_of == None`; todas em `order()` de sessões.
  - `free_screens_survive_restart`: `rig.s.config()` → novo `Rig` restaurado desse config → mesma tela atual, mesmas árvores (siga o padrão dos testes de restore existentes em `tests/`).
  - `old_config_without_screens_restores`: config sem os campos → sem erro, tudo em sessões.
  - `configure_sessions_scoped`: `configure_screen(plugin, None, true)` → `screen_scoped()` verdadeiro em sessões; plugin desativado → falso.
  - `screen_events_reach_layout_plugins`: plugin com `layout` recebe `screen.changed` ao trocar (use o mecanismo de captura de `tell` já usado em testes do mx-store; se não houver, um plugin de teste com `main` que grava stdin — ver `tests/plugins.rs`).
- [ ] Step 2: `cargo test -p mx-store free_screens` → falham.
- [ ] Step 3: implementar conforme Interfaces.
- [ ] Step 4: `cargo test -p mx-store` inteiro → PASS (os de `plugin_screen.rs` provam que telas próprias seguem iguais).
- [ ] Step 5: commit `Let plugins create free screens that hold any tab`.

### Task 3: Lateral por tela e faixa no topo (mx-app)

**Files:**
- Modify: `crates/mx-app/src/sidebar/tree.rs` (filtro), arquivo do topo da lateral de sessões em `crates/mx-app/src/sidebar/` (faixa), `crates/mx-store/src/sidebar.rs` (estado da faixa)
- Test: testes gpui/unitários existentes da lateral em `crates/mx-app/src/sidebar/` (siga o padrão do diretório) e `crates/mx-store/src/tests/free_screens.rs`

**Interfaces:**
- Consumes: `Store::screen_scoped()`, `Store::screen_of`.
- Produces (`Store`): `fn set_strip(&mut self, plugin: &str, items: Vec<StripItem>) -> Result<(), String>` (erro `"a faixa da lateral já é do plugin <x>"` se outro plugin ativo a tem), `fn clear_strip(&mut self, plugin: &str)`, `fn strip(&self) -> Option<(&str, &[StripItem])>`; `pub struct StripItem { id: String, label: String, active: bool, badge: Option<StripBadge>, tooltip: Option<String> }`, `pub enum StripBadge { Waiting, Working }`; `fn strip_clicked(&mut self, item: &str)` → `view.action {viewId: "strip", action: item, values: {}}` ao plugin dono. Plugin desativado → faixa some.
- Filtro: com `screen_scoped()`, a lista de sessões mostra só abas cuja `screen_of` é a tela atual; sem, como hoje.
- Desenho da faixa: uma linha acima da lista, itens como pílulas com o rótulo; o ativo com fundo de destaque do tema; badge = bolinha (amarela `Waiting`, verde `Working`) no canto, usando as cores de status já existentes da lateral.

- [ ] Step 1: testes de store: `strip_belongs_to_one_plugin`, `strip_click_reaches_owner`, `strip_disappears_with_plugin`; teste de filtro da lista (no nível em que `tree.rs` monta as linhas): com `scoped`, abas de outra tela não aparecem.
- [ ] Step 2: rodar → falham.
- [ ] Step 3: implementar; ligar capability `strip`.
- [ ] Step 4: `cargo test -p mx-store -p mx-app` → PASS.
- [ ] Step 5: commit `Scope the sessions sidebar to the current screen and add a plugin strip`.

### Task 4: RPC de telas, layout e eventos

**Files:**
- Create: `crates/mx-plugins/src/rpc/dispatch_layout.rs` (arms novos; registrar no fallback de `dispatch`)
- Modify: `crates/mx-plugins/src/rpc/api.rs`, `crates/mx-store/src/plugins/host.rs`, `crates/mx-plugins/src/host_json.rs` (`SessionJson` + `screen`, `kind`), `crates/mx-store/src/plugins/sessions.rs`
- Test: `crates/mx-plugins/tests/layout.rs` (novo, com o host falso de `tests/common/host.rs`), `crates/mx-store/src/tests/plugin_layout.rs` (novo)

**Interfaces:**
- Consumes: Task 2 e 3.
- Métodos (todos exigem `Permission::Layout`; sem ela `RpcError::forbidden` com a mensagem no padrão de `need`):

| método | params | retorno | Store |
|---|---|---|---|
| `screen.create` | `name, title?, scoped?` | `{id}` | `create_screen` |
| `screen.delete` | `id` | null | `delete_screen` |
| `screen.configure` | `id: string\|null, scoped` | null | `configure_screen` |
| `screen.list` | — | `[ScreenInfo json camelCase]` | `screens` |
| `screen.enter` | `id: string\|null` | null | `enter_screen` |
| `tab.moveToScreen` | `tabId, screen: string\|null, follow?` | null | `move_to_screen` |
| `layout.get` | `screen?` | `{tree, focused, zoomed}` (tree no formato de `mx-core/src/layout/json.rs`) | `tree_of` |
| `layout.set` | `screen?, tree` | null | `set_panes` na tela; id desconhecido → `invalid` |
| `pane.focus` | `tabId` | null | `select_with(..., How::FromSetting)` + foco |
| `pane.focusToward` / `pane.swapToward` | `dir: left\|right\|up\|down` | null | `focus_toward` / `swap_toward` |
| `pane.place` | `tabId, how: replace\|beside\|below\|auto, target?` | null | `select_with` + `How` |
| `pane.unplace` | `tabId` | null | `drop_from_tree` sem fechar |
| `pane.dropAtEdge` | `tabId, edge: left\|right\|top\|bottom` | null | `drop_at_edge` |
| `pane.zoom` | `tabId?` | null | `toggle_zoom_of` |
| `pane.equalize` / `pane.undo` | — | null | `equalize_panes` / undo de painéis |
| `pane.pin` | `tabId` | null | `toggle_pin` |
| `sidebar.show` | `view: pluginId\|"sessions"` | null | `show_sidebar_view` |
| `sidebar.toggle` | — | null | o mesmo da ação `sidebar` |
| `sidebar.strip.set` / `sidebar.strip.clear` | `items` / — | null | `set_strip` / `clear_strip` |

- Eventos novos (só para plugins com `layout`): `focus.changed {tabId, screen}` quando `focused` muda; `layout.changed {screen}` no máximo um por mudança de árvore, coalescido no fim do processamento da `StoreMsg` (use o `mark(Areas::PANES)` como gatilho).
- `SessionJson` ganha `screen: Option<String>` e `kind: "claude"|"shell"|"reader"|"plugin"|"setup"`, sempre presentes no JSON.

- [ ] Step 1: `tests/layout.rs`: cada método sem `layout` → forbidden; com `layout`, parâmetros chegam ao host falso corretos (`dir` inválido → invalid). Store: `layout_set_rejects_unknown_ids`, `focus_changed_event_fires_once`, `layout_changed_is_coalesced`, `sessions_list_has_screen_and_kind`.
- [ ] Step 2: rodar → falham.
- [ ] Step 3: implementar; ligar capabilities `screens` e `layout`.
- [ ] Step 4: `cargo test -p mx-plugins -p mx-store` → PASS.
- [ ] Step 5: commit `Expose screens, layout and focus to plugins`.

### Task 5: Leitura de terminal

**Files:**
- Modify: `crates/mx-core/src/ports.rs` (`Term`), `crates/mx-term/src/...` (impl, usando `TerminalSession::screen_text` em `crates/mx-term/src/session_api.rs`), fakes de `Term` em `crates/mx-store/src/testing.rs`, `api.rs`, `host.rs`, `dispatch_sessions.rs`
- Test: `crates/mx-term` (teste no padrão existente do crate), `crates/mx-plugins/tests/sessions.rs`, `crates/mx-store/src/tests/session_api.rs`

**Interfaces:**
- Produces: `Term::read_text(&self, scrollback: usize) -> TermText` com default vazio; `pub struct TermText { text: String, cursor: (u16, u16), rows: u16, cols: u16 }` em `mx-core`. RPC `terminal.read {tabId?, scrollback?: n (máx 10000)}` → `{text, cursor: {row, col}, rows, cols}`; `tabId` ausente = aba em foco; exige `terminal.read`; aba de plugin/reader → `invalid("a aba não é um terminal")`.

- [ ] Step 1: teste no mx-term: escrever `"hello\r\nworld"` numa sessão de teste → `read_text(0).text` contém as duas linhas; com scrollback, linhas que rolaram aparecem antes. Teste de dispatch: sem permissão → forbidden.
- [ ] Step 2: rodar → falham. Step 3: implementar; ligar capability `terminalRead`. Step 4: `cargo test -p mx-term -p mx-plugins -p mx-store` → PASS.
- [ ] Step 5: commit `Let plugins read terminal text`.

### Task 6: Controle do app

**Files:**
- Create: `crates/mx-plugins/src/rpc/dispatch_app.rs`, `crates/mx-store/src/plugins/app_control.rs`
- Modify: `api.rs`, `host.rs`, `crates/mx-app/src/app/host.rs` (instalar o executor de ações), `crates/mx-app/src/keymap/action.rs` (ids/rótulos expostos)
- Test: `crates/mx-plugins/tests/app_control.rs`, `crates/mx-store/src/tests/app_control.rs`

**Interfaces:**
- `run_action` vive em `mx-app` e o `Store` não o enxerga: o `Store` ganha `pub fn set_app_actions(&mut self, a: Arc<dyn AppActions>)` com `pub trait AppActions: Send + Sync { fn list(&self) -> Vec<AppActionInfo>; fn run(&self, store: &mut Store, id: &str) -> Result<(), String>; }` e `AppActionInfo { id, label, key: Option<String>, ui: bool }`. `mx-app` implementa com o enum `Action` (ids = os de `prefs.shortcuts`), marcando `ui: true` as que abrem diálogo/janela (`settings`, `task`, `rename`, `find`, `search`); `run` recusa as `ui`.
- Métodos (todos exigem `app.control`):

| método | params | retorno |
|---|---|---|
| `app.actions` | — | `[{id, label, key, ui, source: "app"\|"<pluginId>"}]` (ações do app + comandos de plugins) |
| `app.run` | `id, args?` | null — ação do app, ou `"<plugin>/<cmd>"` via `run_plugin_command` (com `args`, Task 7) |
| `settings.app.get` | `key?` | valor ou objeto com todas as prefs expostas |
| `settings.app.set` | `key, value` | null |
| `settings.plugin.get` / `settings.plugin.set` | `plugin, key, value?` | valor / null (`set_plugin_setting`) |
| `tab.close` | `tabId, callerTabId?` | null — recusa (`invalid("não dá pra fechar a própria aba")`) quando `tabId == callerTabId`, resolvendo aliases com `canonical_tab` |
| `reader.openFile` | `path` | `{tabId}` |
| `folders.add` / `folders.remove` | `path` | null |

- `settings.app.*` expõe só uma lista fechada de chaves de `prefs` que a tela de configurações já edita (tema, fonte, tamanho, `paneOpen`, `sidebarHidden` e as demais do `crates/mx-store/src/prefs.rs` que a UI de configurações grava); escrita passa pelo mesmo setter que a UI usa. Chave fora da lista → `invalid`.
- O plugin que atende um `tool.call` repassa o `tabId` do chamador como `callerTabId`.
- Fora de alcance (sem método): permissões, instalar/remover/ativar plugins, sair do app.

- [ ] Step 1: testes: forbidden sem `app.control`; `app_run_refuses_ui_actions`; `app_run_runs_plugin_command`; `settings_app_set_rejects_unknown_key`; `tab_close_refuses_callers_own_tab`; `reader_open_file_opens_a_reader`; `folders_add_then_remove`.
- [ ] Step 2: rodar → falham. Step 3: implementar; ligar capability `appControl`. Step 4: `cargo test --workspace` → PASS.
- [ ] Step 5: commit `Let plugins with app.control drive actions, settings, tabs and folders`.

### Task 7: Atalhos de plugin com argumento, Super e regravação

**Files:**
- Modify: `crates/mx-plugins/src/chord.rs` (`super`), `crates/mx-plugins/src/manifest/contributes.rs` (`keybindings` em `KNOWN`), `crates/mx-plugins/src/manifest/mod.rs`, `crates/mx-plugins/src/registry/delivery.rs` (`command.invoke` com `args`), `crates/mx-store/src/plugins/commands.rs` (`run_plugin_command` recebe `args: Option<Value>`), `crates/mx-app/src/keymap/dispatch.rs` (`plugin_hit` devolve também os args), `crates/mx-app/src/chrome/settings/shortcuts.rs` (seção por plugin), `crates/mx-store/src/prefs.rs`
- Test: `crates/mx-plugins/tests/manifest.rs`, testes de `chord.rs`, testes do keymap em `crates/mx-app/src/keymap/`

**Interfaces:**
- `Chord` ganha `sup: bool`; `parse("super+1")`; `for_host` não reescreve `super`; no macOS `super` = `meta`. `label(linux)` mostra `Super`.
- Manifesto: `contributes.keybindings: [{command, key, args?, title?}]` → `PluginKeybinding { plugin_id, command, key: Chord, args: Option<Value>, title: Option<String>, index: usize }`, com `binding_id() = "<plugin>:<command>#<index>"`. `command` precisa existir em `commands` (erro no padrão dos outros). `commands[].key` vira internamente um keybinding sem args (o comportamento atual não muda).
- `Plugins::keybindings() -> Vec<PluginKeybinding>`; o casamento usa `prefs.shortcuts[binding_id]` quando o usuário regravou, senão `key`.
- `command.invoke` passa a enviar `args` quando houver (campo ausente quando `None`).
- Conflito com ação do app: o keybinding não dispara (como hoje, a ação vence) e o plugin ganha um aviso na tela de plugins: `"a tecla <label> já é de \"<ação>\""`.
- Tela de atalhos: abaixo das ações do app, uma seção por plugin com seus keybindings, mesma UI de gravar/limpar.

- [ ] Step 1: testes: `super_is_not_rewritten_on_linux`; `keybinding_args_reach_command_invoke` (host falso recebe `args: {"n": 3}`); `keybinding_to_unknown_command_is_an_error`; `user_override_replaces_plugin_key`; `abnt2_shift_digit_hits_by_physical_key` (KeyPress com `key: '!'`, `physical: 0x1e`, `shift+ctrl+alt` casa `ctrl+alt+shift+1`); `keybinding_clashing_with_app_action_warns_and_does_not_fire`.
- [ ] Step 2: rodar → falham. Step 3: implementar; ligar capability `keybindings`. Step 4: `cargo test --workspace` → PASS.
- [ ] Step 5: commit `Add plugin keybindings with args, the Super modifier and user rebinding`.

### Task 8: Documentação e gate final

**Files:**
- Modify: `docs/spec/04-plugins.md`, `crates/mx-plugins/API.md`, `/home/lucas/maestria/repo/docs/plugins.md` **não** (repo Flutter); no maestria-rs, se existir `docs/criando-um-plugin.md` atualize, senão acrescente a seção "Plugin em Rust" no `04-plugins.md` apontando para `maestria-plugins/sdk/rust`.

- [ ] Step 1: atualizar a spec: permissões (§1.8, incluindo `sessions.close` que faltava), manifesto (`main` objeto, `keybindings`, `super`, `tools[].ask`), métodos novos com params/retorno exatamente como implementados, eventos novos e os que faltavam (`session.context`, `session.renamed`), capabilities.
- [ ] Step 2: `make clippy` → sem warnings; `make test` → PASS.
- [ ] Step 3: commit `Document the new plugin API`.
