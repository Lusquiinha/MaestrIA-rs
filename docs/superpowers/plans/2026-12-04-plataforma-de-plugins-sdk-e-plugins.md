# Plataforma de plugins — SDK Rust e plugins desktops/control Implementation Plan

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** Um SDK Rust para plugins da Maestria e, com ele, os plugins `desktops` (áreas de trabalho estilo Hyprland) e `control` (MCP que controla o app).

**Architecture:** Repositório `/home/lucas/maestria/maestria-plugins`, branch `feature/rust-plugins` a partir de `origin/main`. Um workspace Cargo na raiz com `sdk/rust` (crate `maestria-plugin`), `desktops/` e `control/`. Plugins são processos que falam JSON-RPC 2.0, uma mensagem por linha no stdin/stdout (o mesmo protocolo do `maestria.js`). A lógica de cada plugin é pura e testada contra o `FakeHost` do SDK.

**Tech Stack:** Rust 2024 (toolchain 1.93), tokio (`rt`, `io-std`, `io-util`, `macros`, `sync`), serde, serde_json, anyhow.

**Spec:** `/home/lucas/maestria/maestria-rs/docs/superpowers/specs/2026-12-04-plataforma-de-plugins-design.md` (Partes 2–4). Protocolo: `/home/lucas/maestria/maestria-rs/docs/spec/04-plugins.md` e o plano do núcleo `/home/lucas/maestria/maestria-rs/docs/superpowers/plans/2026-12-04-plataforma-de-plugins-nucleo.md` (nomes exatos dos métodos e eventos novos).

## Global Constraints

- Nada muda nos plugins existentes nem no `maestria.js`.
- Sem comentários no código, salvo gotcha externo de uma linha. Texto ao usuário em português.
- Manifestos dos plugins novos: `"maestria": "3.10.0"` (versão mínima que traz a API nova), `main` objeto por plataforma: chaves `linux-x64`, `linux-arm64`, `darwin-x64`, `darwin-arm64`, `windows-x64`, cada uma `["bin/<chave>/<binário>"]` (`.exe` no Windows).
- Ids: `maestria.desktops` (telas `maestria.desktops/2`…`/9`) e `maestria.control` (ferramentas `control_*`).
- `target/` e `bin/` no `.gitignore`; o zip de release leva `bin/` e não leva `src/`, `target/`, `Cargo.*`.
- Commits em inglês com `Co-Authored-By: Claude Opus 5.5 <noreply@anthropic.com>`. Sem bump de outros plugins.

## Review Focus

- Maestria antiga (sem as capabilities novas): os plugins sobem e dizem claramente que precisam de Maestria nova, sem travar nem inundar o log. (teste nas Tasks 2 e 3)
- Ir para o desktop em que já se está, ou mandar a aba para o desktop atual: nada acontece, sem erro. (teste na Task 2)
- Sair de um desktop vazio que não é o 1 o apaga; o 1 nunca é apagado. (teste na Task 2)
- `control_close_tab` com a aba do próprio claude: recusado com mensagem clara. (teste na Task 3)
- Host respondendo erro a um método (permissão negada, aba sumiu): a ferramenta MCP devolve `isError: true` com a mensagem, sem derrubar o plugin. (teste na Task 3)

---

### Task 1: SDK `maestria-plugin`

**Files:**
- Create: `Cargo.toml` (workspace, `resolver = "2"`, members `sdk/rust`, `desktops`, `control`), `.gitignore` (+ `target/`, `*/bin/`), `sdk/rust/Cargo.toml`, `sdk/rust/src/{lib.rs, rpc.rs, host.rs, types.rs, events.rs, testing.rs}`, `sdk/rust/examples/hello.rs`, `sdk/rust/README.md`
- Test: `sdk/rust/tests/protocol.rs`

**Interfaces (produz):**
- `pub struct PluginBuilder` via `maestria_plugin::plugin()`:
  - `.on_initialize(|InitInfo| async {...})` — `InitInfo { api_version: i64, maestria_version: String, capabilities: HashMap<String, i64>, plugin_dir, data_dir }` (campos como o `initialize` manda; desconhecidos ignorados).
  - `.on_command(id, |Host, CommandCtx| async -> anyhow::Result<()>)`; `CommandCtx { command, args: Option<Value>, tab_id, cwd, folder, session_id, title }`.
  - `.on_tool(name, |Host, ToolCall| async -> anyhow::Result<ToolResult>)`; `ToolCall { tool, args: Value, tab_id: Option<String>, cwd: Option<String> }`; `ToolResult::text(s)`, `ToolResult::json(&v)`, `ToolResult::error(s)` → `{content:[{type:"text",text}], isError?}`; um `Err` do handler vira `ToolResult::error(msg)`.
  - `.on_event(|Host, Event| async)`; `pub enum Event { ScreenChanged{from,to}, TabScreenChanged{tab_id,from,to}, FocusChanged{tab_id,screen}, LayoutChanged{screen}, SessionStatus(Value), SessionOpened(Value), SessionClosed(Value), SessionExited(Value), SessionRenamed(Value), SessionContext(Value), SidebarShown, SidebarHidden, ViewClosed{view_id}, Hook(Value), Other{kind: String, data: Value} }` (o `type` do `event`).
  - `.on_view_action(|Host, ViewAction{view_id, action, values}| async)`; `.on_settings_changed(...)`.
  - `.run().await` (stdin/stdout) e `.run_on(reader, writer).await` (genérico `AsyncRead + AsyncWrite`, para testes).
  - Handlers rodam em tarefas próprias (uma chamada lenta não bloqueia a leitura); `shutdown` encerra `run` com `Ok`.
- `#[derive(Clone)] pub struct Host`: `request(method, params: Value) -> Result<Value, HostError>`, `notify(method, params)`, `log(msg)`, `capability(name) -> i64` (0 se ausente), e helpers tipados finos para todos os métodos antigos e novos (`sessions_list() -> Vec<Session>`, `screen_create(name, title, scoped) -> String`, `screen_enter(Option<&str>)`, `screen_list() -> Vec<ScreenInfo>`, `screen_delete`, `screen_configure(Option<&str>, bool)`, `tab_move_to_screen(tab, Option<&str>, follow)`, `layout_get/set`, `pane_*`, `sidebar_show/toggle`, `strip_set(Vec<StripItem>)`, `strip_clear`, `terminal_read(tab, scrollback) -> TermText`, `terminal_send_text`, `terminal_send_keys`, `app_actions`, `app_run(id, args)`, `settings_app_get/set`, `settings_plugin_get/set`, `tab_close(tab, caller)`, `reader_open_file`, `folders_add/remove`, `open_claude`, `open_shell`, `session_focus`, `session_rename`, `sidebar_update(Value)`). Os tipos (`Session`, `ScreenInfo`, `StripItem{id,label,active,badge:Option<Badge>,tooltip}`, `Badge::{Waiting,Working}`, `TermText`) com `#[serde(rename_all = "camelCase")]`, campos desconhecidos tolerados, opcionais `Option`.
- `HostError { code: i64, message: String }` implementando `std::error::Error`.
- `maestria_plugin::testing::FakeHost` (feature `testing`): sobe o plugin com `run_on` em duplex, `initialize(capabilities)`, `invoke_command(id, args)`, `call_tool(name, args, tab_id) -> Value`, `event(type, data)`, `view_action(...)`, `respond(method, |params| Result<Value, HostError>)` para roteirizar respostas, `requests() -> Vec<(String, Value)>` com o que o plugin pediu, `shutdown()`.

- [ ] Step 1: testes em `tests/protocol.rs` com `FakeHost`: `initialize_reports_capabilities`; `command_invoke_gets_args`; `tool_call_returns_mcp_content`; `tool_error_becomes_is_error`; `host_error_surfaces_code_and_message`; `unknown_request_gets_method_not_found` (-32601); `events_are_typed_and_unknown_kept_as_other`; `slow_handler_does_not_block_others`; `shutdown_ends_run`.
- [ ] Step 2: `cargo test -p maestria-plugin --features testing` → falham.
- [ ] Step 3: implementar. Ids de requisição do plugin `"r<n>"`. Linha que não é JSON → `log` e segue.
- [ ] Step 4: exemplo `hello` (um comando que mostra banner); README curto do SDK (como depender por git, o exemplo, a tabela de métodos apontando para a spec).
- [ ] Step 5: `cargo test -p maestria-plugin --features testing && cargo clippy --workspace --all-targets -- -D warnings` → PASS.
- [ ] Step 6: commit `sdk: add the maestria-plugin Rust SDK`.

### Task 2: Plugin `desktops`

**Files:**
- Create: `desktops/{Cargo.toml, maestria-plugin.json, src/main.rs, src/state.rs, src/sidebar.rs, icons/desktops.svg}`
- Test: `desktops/tests/desktops.rs` (com `FakeHost`) e testes unitários em `src/state.rs`

**Interfaces:**
- Consumes: SDK da Task 1.
- Manifesto: `id maestria.desktops`, nome `Desktops`, `permissions: ["layout"]`, `activationEvents: ["onStartup"]`, `contributes.sidebar: true`, comandos `goto`, `send`, `next`, `prev`, `last` (títulos `desktops: ir para o desktop`, `desktops: mandar a aba para o desktop`, `desktops: próximo desktop`, `desktops: desktop anterior`, `desktops: voltar ao desktop anterior`), e `keybindings`:
  - `ctrl+alt+1`…`ctrl+alt+9` → `goto` com `{"n": N}`
  - `ctrl+alt+shift+1`…`ctrl+alt+shift+9` → `send` com `{"n": N}`
  - `ctrl+alt+pagedown` → `next`, `ctrl+alt+pageup` → `prev`, ``ctrl+alt+` `` → `last` (use o nome de tecla que o `Chord::parse` aceita para crase; confira em `maestria-rs/crates/mx-plugins/src/chord.rs`).
- `state.rs` (puro, sem IO): `fn screen_id(n: u8) -> Option<String>` (1 → `None`, N → `Some("maestria.desktops/N")`); `fn desktop_of(screen: Option<&str>) -> Option<u8>`; `struct Desktops { current: u8, previous: Option<u8> }`; `fn plan_goto(cur, target, existing: &[u8]) -> Vec<Op>`, `fn plan_send(...)`, `fn neighbour(existing, cur, forward) -> u8`, `fn strip(existing: &[u8], current: u8, status: &HashMap<u8, Badge>) -> Vec<StripItem>`; `enum Op { Create(u8), Enter(u8), Delete(u8), Move{tab, to: u8} }`.
- Regras (Hyprland): só existem o 1, os que têm abas e o atual. `goto` para o atual → nada. Sair de um desktop ≠1 sem abas → `Delete`. `send` da aba em foco (`sessions.focused`) para N: cria N se preciso, move sem seguir; para o atual → nada. `last` alterna com `previous`. Strip: um item por desktop existente, rótulo `"N"`, `active` no atual, badge `Waiting` se alguma aba claude dele está esperando o usuário (status de `sessions.list`, campo de espera que o `SessionJson` já tem) senão `Working` se alguma está trabalhando.
- Ao iniciar: se `capability("screens") == 0` → `log("precisa da Maestria 3.10 ou mais nova")`, banner uma vez, e não registra nada mais. Senão: `screen_configure(None, true)`; para cada tela `maestria.desktops/N` existente, `screen_create(N, "desktop N", true)`; monta a strip e a lateral.
- Atualiza strip e lateral em `ScreenChanged`, `TabScreenChanged`, `SessionStatus`, `SessionOpened`, `SessionClosed`, `LayoutChanged`, com coalescência de 100 ms. Clique na strip (`view_action` `viewId: "strip"`, `action: "N"`) → `goto N`. Lateral (`sidebar.update` com blocos — ver como `~/.maestria-rs/plugins/maestria.sessions/main.js` monta a dele): um título por desktop existente com suas abas (título e status), o atual destacado; clicar num desktop vai até ele, clicar numa aba a foca (`session_focus`).

- [ ] Step 1: testes unitários de `state.rs`: `goto_creates_and_enters`, `goto_current_is_a_noop`, `leaving_an_empty_desktop_deletes_it`, `desktop_one_is_never_deleted`, `send_to_current_is_a_noop`, `send_creates_target_without_following`, `next_and_prev_wrap_over_existing`, `last_toggles`, `strip_marks_active_and_waiting`.
- [ ] Step 2: testes com `FakeHost`: `startup_scopes_sessions_and_sets_strip` (pede `screen.configure` com `id: null, scoped: true` e `sidebar.strip.set`); `old_maestria_logs_and_stays_quiet` (capabilities sem `screens` → nenhum `screen.*` pedido); `keybinding_goto_3_enters_desktop_3` (`command.invoke goto {"n":3}` → `screen.create {name:"3"}` e `screen.enter {id:"maestria.desktops/3"}`); `strip_click_goes_to_desktop`.
- [ ] Step 3: rodar → falham. Step 4: implementar. Step 5: `cargo test -p desktops && cargo clippy --workspace --all-targets -- -D warnings` → PASS.
- [ ] Step 6: commit `desktops: add Hyprland-style desktops plugin`.

### Task 3: Plugin `control`

**Files:**
- Create: `control/{Cargo.toml, maestria-plugin.json, src/main.rs, src/tools.rs, icons/control.svg}`
- Test: `control/tests/control.rs`

**Interfaces:**
- Manifesto: `id maestria.control`, nome `Control`, `permissions: ["layout", "terminal.read", "terminal.write", "sessions.create", "app.control"]`, `activationEvents` `onTool:` de cada ferramenta, `contributes.tools` com `inputSchema` `type: object` e `additionalProperties: false`:

| ferramenta | `ask` | args | faz |
|---|---|---|---|
| `control_state` | não | — | `screen.list` + `layout.get` da atual + `sessions.list` + foco, num JSON compacto |
| `control_tabs` | não | `action: open_claude\|open_shell\|open_file\|focus\|rename\|move_to_screen`, `tabId?`, `cwd?`, `prompt?`, `command?`, `path?`, `title?`, `screen?`, `follow?` | `session.openClaude`/`openShell`/`reader.openFile`/`pane.focus`/`session.rename`/`tab.moveToScreen` |
| `control_close_tab` | sim | `tabId` | `tab.close {tabId, callerTabId}` |
| `control_layout` | não | `action: get\|set\|place\|unplace\|swap\|focus_toward\|zoom\|equalize\|undo`, `tabId?`, `how?`, `dir?`, `tree?`, `screen?` | `layout.*`/`pane.*` |
| `control_screens` | não | `action: list\|enter\|create\|delete`, `id?`, `name?`, `title?` | `screen.*` |
| `control_terminal` | não | `action: read\|send_text\|send_keys`, `tabId?`, `text?`, `keys?`, `submit?`, `scrollback?` | `terminal.read`/`sendText`/`sendKeys` |
| `control_app` | não | `action: actions\|run\|settings_get\|sidebar`, `id?`, `args?`, `key?`, `plugin?`, `view?` | `app.actions`/`app.run`/`settings.app.get`/`settings.plugin.get`/`sidebar.show` |
| `control_set_setting` | sim | `key, value, plugin?` | `settings.app.set` ou `settings.plugin.set` |

- Descrições das ferramentas em inglês, curtas, dizendo o que cada `action` faz e o que volta (é o que o claude lê). Resultado: `ToolResult::json` do que o host devolveu; erro do host → `ToolResult::error("<método>: <mensagem>")`.
- `control_close_tab` com `tabId` igual ao `tool_call.tab_id` → `ToolResult::error("não dá pra fechar a própria aba")` sem chamar o host.
- Sem `capability("appControl")` etc.: a ferramenta responde `ToolResult::error("precisa da Maestria 3.10 ou mais nova")`.

- [ ] Step 1: testes com `FakeHost`: um por ferramenta mapeando `action` → método e params certos; `close_own_tab_is_refused`; `host_error_becomes_is_error`; `old_maestria_answers_clearly`; `unknown_action_is_an_error`.
- [ ] Step 2: rodar → falham. Step 3: implementar. Step 4: `cargo test -p control && cargo clippy --workspace --all-targets -- -D warnings` → PASS.
- [ ] Step 5: commit `control: add MCP plugin that drives the Maestria`.

### Task 4: Build por plataforma no catálogo e README

**Files:**
- Modify: `.github/workflows/release.yml`, `scripts/release.mjs`, `README.md`
- Create: `scripts/build-rust.sh`

**Interfaces:**
- `scripts/build-rust.sh <plat>`: compila os membros do workspace que têm `maestria-plugin.json` em `--release` para o alvo da `<plat>` (`linux-x64` → `x86_64-unknown-linux-gnu`, `linux-arm64` → `aarch64-unknown-linux-gnu`, `darwin-x64` → `x86_64-apple-darwin`, `darwin-arm64` → `aarch64-apple-darwin`, `windows-x64` → `x86_64-pc-windows-msvc`) e copia o binário para `<plugin>/bin/<plat>/`. Sem argumento: a plataforma da máquina.
- Workflow: job `rust` em matriz (`ubuntu-latest` x64, `ubuntu-24.04-arm`, `macos-13`, `macos-14`, `windows-latest`) roda `build-rust.sh` e sobe `*/bin/<plat>` como artefato; o job `release` (`needs: rust`) baixa os artefatos para as pastas e roda `release.mjs` como hoje. O gatilho `paths` ganha `*/src/**`, `*/Cargo.toml`, `sdk/**`.
- `release.mjs`: no zip de um plugin com `Cargo.toml`, exclui `src/`, `target/`, `Cargo.toml`, `Cargo.lock`, `tests/`; plugin com `main` objeto sem algum `bin/<plat>/` esperado → falha o release dele com mensagem.
- README: linhas da tabela para `desktops` e `control`, com o que fazem e as teclas; seção curta "Plugin em Rust" apontando para `sdk/rust`; instalação de desenvolvimento: `./scripts/build-rust.sh && ln -s "$PWD/desktops" ~/.maestria-rs/plugins/maestria.desktops` (e o mesmo para `control`) — **não** criar esses links nesta máquina.

- [ ] Step 1: `./scripts/build-rust.sh` local → `desktops/bin/linux-x64/desktops` e `control/bin/linux-x64/control` existem e respondem a um `initialize` (teste rápido: `printf '%s\n' '{"jsonrpc":"2.0","id":1,"method":"initialize","params":{}}' | desktops/bin/linux-x64/desktops` imprime uma resposta com `"id":1`).
- [ ] Step 2: `node scripts/release.mjs --dry-run` → zips em `dist/` sem `src/`/`target/` e com `bin/linux-x64/`; avisos claros para as plataformas que faltam localmente (o dry-run não falha por isso).
- [ ] Step 3: commit `Build Rust plugins per platform in the catalog release`.
