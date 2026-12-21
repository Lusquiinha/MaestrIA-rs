# Shells escondidas — plano de implementação

> **For agentic workers:** REQUIRED SUB-SKILL: Use superpowers:subagent-driven-development (recommended) or superpowers:executing-plans to implement this plan task-by-task. Steps use checkbox (`- [ ]`) syntax for tracking.

**Goal:** um Claude abre shells escondidas ligadas à sessão dele, que o Lucas espia pelo cabeçalho do Claude e que o Claude traz para a frente; elas fecham com a sessão e seguram a hibernação enquanto ele as espera.

**Architecture:** o vínculo é um campo novo `Tab::shell_of` (id da aba do Claude dona). Shell escondida = `embedded && shell_of.is_some()`; o store cuida de abrir, persistir, restaurar (só se o ptyd tem o processo), fechar em cascata, hibernação e do espiar (`Store::peek`). O mx-app desenha o chip no cabeçalho do Claude, a janela de espiar e a pergunta de fechar. Plugins pedem uma shell escondida com `session.openShell {shellOf}` e entregam instruções às sessões com `contributes.instructions`; o plugin `control` usa os dois.

**Tech Stack:** Rust (gpui, alacritty_terminal, tokio), JSON-RPC de plugins, MCP HTTP do hook server.

**Spec:** `docs/superpowers/specs/2026-12-21-shells-escondidas-design.md`

## Global Constraints

- Build/test sempre com `nice -n 19 cargo <cmd> -j 4` (testes com `-- --test-threads=4`); só os crates afetados, nunca `--workspace` sem limite.
- Nunca rodar o binário instalado do Maestria.
- Código sem comentários, salvo gotcha externo de uma linha.
- Textos de UI e erros em português, como o resto do app.
- Maestria 3.12.0 (bump minor + `packaging/changelog/v3.12.0.md`); capabilities novas `hiddenShells: 1` e `instructions: 1`.
- `control` 1.2.0, manifesto continua `"maestria": "3.10.0"`; ações novas recusam com `precisa da Maestria 3.12 ou mais nova` sem a capability.
- Nada do ambiente do Lucas no `maestria-plugins` (repo público).
- Commits com subject em inglês; subagentes commitam e não abrem PR.

## Correção do spec (escolha minha, registrar no spec ao fim)

O `control_close_tab` "pergunta antes" pela permissão do próprio Claude Code (a ferramenta é `ask`), não por um diálogo da Maestria: o host não tem onde pôr os nomes das shells. Ele fecha como o `session.close` de plugin, sem pergunta extra. Só os fechamentos pela interface perguntam.

## Review Focus

1. A shell escondida nunca vira painel por acidente: `select`, `place`, `undo` de layout, troca de tela/desktop e `focus_pane` não a colocam na grade nem a fazem sumir do chip.
2. Fechar o painel (×) de uma shell que foi colocada na grade esconde de novo; não mata o processo nem o vínculo.
3. Reiniciar o app sem ptyd (ou com o processo morto) não deixa shell escondida vazia nem chip apontando para aba inexistente; com ptyd, o vínculo volta mesmo que o id da aba do Claude mude.
4. A hibernação do app fechado (`hibernatable_away`) nunca mata uma shell escondida.
5. `focus` numa shell escondida cuja sessão dona está hibernada abre o espiar sem acordar a sessão.

---

### Task 1: vínculo shell→sessão no modelo, persistência e restauração

**Files:**
- Modify: `crates/mx-core/src/model/tab.rs` (campo, `recipe`/`to_json`, `is_hidden_shell`)
- Modify: `crates/mx-core/src/persist/pane.rs` (`PaneEntry.shell_of`)
- Modify: `crates/mx-store/src/restore.rs`
- Create: `crates/mx-store/src/hidden_shells.rs` (consultas)
- Modify: `crates/mx-plugins/src/host_json.rs` (`SessionJson.shell_of` → `"shellOf"`) e quem monta o `SessionJson` no store
- Test: `crates/mx-store/src/tests/hidden_shells.rs` (novo; registrar em `tests/mod.rs`), `crates/mx-core` teste de `PaneEntry`

**Interfaces:**
- Produces:
  - `Tab::shell_of: Option<String>`; `Tab::is_hidden_shell(&self) -> bool` = `self.shell_of.is_some() && self.embedded`.
  - JSON da aba: `"shellOf": "<id>"` só quando `Some`; `PaneEntry::shell_of: Option<String>` lido de `"shellOf"`.
  - `Store::shells_of(&self, claude: &str) -> Vec<&Tab>` (todas as abas com `shell_of == claude` e `!exited`, na ordem de `self.tabs`).
  - `SessionJson.shell_of: Option<String>` serializado como `"shellOf"` (omitido quando `None`).

- [ ] **Step 1: testes que falham**
  - `pane_entry_reads_shell_of` (mx-core): `PaneEntry::parse` de `{"kind":"shell","shellOf":"c1",...}` → `shell_of == Some("c1")`; sem a chave → `None`.
  - `a_hidden_shell_round_trips_through_the_config` (mx-store): rig com Claude `c1` e shell `sh` com `shell_of = Some("c1")`, `embedded = true`; `rig.s.config()` tem o pane de `sh` com `"shellOf": "c1"`.
  - `a_hidden_shell_comes_back_only_when_the_daemon_kept_it`: restaurar um layout com Claude `c1` e shell `sh` (`shellOf: "c1"`, `tabId: "sh"`) com `FakeTerms` que adota `c1` e `sh` → `shells_of("c1")` tem `sh`, `sh` é `embedded`, não está em `order()`; com `FakeTerms` que **não** adota `sh` → nenhuma aba `sh`, `shells_of("c1")` vazio.
  - `a_restored_shell_follows_its_claude_to_a_new_id`: Claude não adotado (ganha id novo), shell adotada → `shell_of` da shell é o id novo do Claude.
  - `session_json_names_the_shell_owner`: `session_json` de `sh` tem `"shellOf": "c1"`; de `c1` não tem a chave.
- [ ] **Step 2: rodar e ver falhar** — `nice -n 19 cargo test -j 4 -p mx-core -p mx-store hidden_shell -- --test-threads=4` → falha de compilação/asserção.
- [ ] **Step 3: implementar**
  - Restauração: em `open_pane`, `PaneKind::Shell` com `e.shell_of.is_some()` e `self.adopting.is_none()` → `return None`; quando adotada, marcar `embedded = true` e guardar o `shell_of` antigo. Depois do laço de `restore_panes`, remapear: montar `old tab_id → id restaurado` a partir de `layout.panes`/`restored` e trocar o `shell_of` de cada shell; shell cujo dono não voltou é fechada (`close_tab`).
  - Restaurar não põe a shell na árvore (`restore_tree` já ignora o que não está no layout salvo; conferir que shell `embedded` não entra).
- [ ] **Step 4: rodar e ver passar** — mesmo comando → PASS.
- [ ] **Step 5: commit** — `Link a shell tab to the Claude session that owns it`

### Task 2: abrir uma shell escondida pela RPC

**Files:**
- Modify: `crates/mx-plugins/src/rpc/api.rs` (`OpenShell.shell_of`), `crates/mx-plugins/src/rpc/dispatch.rs` ou onde `session.openShell` é parseado, `crates/mx-plugins/src/registry/lifecycle.rs` (capability)
- Modify: `crates/mx-store/src/plugins/sessions.rs` (`plugin_open_shell` vira `Result`)
- Modify: `crates/mx-store/src/plugins/host.rs`, `crates/mx-plugins/tests/common/host.rs`, `crates/mx-plugins/tests/sessions.rs` (lista de capabilities)
- Test: `crates/mx-store/src/tests/hidden_shells.rs`, `crates/mx-plugins/tests/api.rs`

**Interfaces:**
- Consumes: Task 1 (`shell_of`, `shells_of`).
- Produces:
  - `OpenShell { ..., shell_of: Option<String> }`, lido de `"shellOf"`.
  - `Store::plugin_open_shell(&mut self, plugin: &str, req: OpenShell) -> Result<String, RpcError>`.
  - Capability `("hiddenShells", 1, true)` depois de `terminalWait`.

- [ ] **Step 1: testes que falham**
  - `open_shell_with_shell_of_hides_it_under_the_claude`: rpc `session.openShell {"cwd": "/repo", "shellOf": "c1"}` com permissão `sessions.create` → `{tabId}`; a aba é `embedded`, `shell_of == Some("c1")`, `owner == None`, não está em `order()`, o foco não mudou, `shells_of("c1")` a contém.
  - `open_shell_refuses_a_shell_of_that_is_not_a_live_claude`: `shellOf` = id inexistente → `RpcError::no_tab`; = uma aba shell → `RpcError::invalid("\"<título>\" não é uma sessão do claude")`; = Claude `exited` → mesmo erro.
  - capability: acrescentar `"hiddenShells"` às duas listas de `the_capability_list_is_…` em `tests/sessions.rs`.
- [ ] **Step 2: rodar e ver falhar** — `nice -n 19 cargo test -j 4 -p mx-store -p mx-plugins open_shell -- --test-threads=4`.
- [ ] **Step 3: implementar** — `shell_of` presente implica `embedded = true` e `owner = None` mesmo que `owned` venha `true`; não chamar `select`.
- [ ] **Step 4: rodar e ver passar.**
- [ ] **Step 5: commit** — `Let a plugin open a shell hidden under a Claude session`

### Task 3: ciclo de vida — fechar junto, saída do processo e hibernação

**Files:**
- Modify: `crates/mx-store/src/tabs_ops.rs` (`close_tab` em cascata)
- Modify: `crates/mx-store/src/hibernate.rs`
- Modify: `crates/mx-store/src/plugins/session_api.rs` (`plugin_hibernate`)
- Modify: onde o store trata `StoreMsg::TermExited` (shell escondida que sai é fechada)
- Modify: `crates/mx-core/src/ports.rs` (`Term::runs_command(&self) -> bool { false }`), `crates/mx-term/src/port.rs` + `crates/mx-term/src/signals.rs` (`has_children(pid) -> bool`, reaproveitando `children_of`), `crates/mx-store/src/testing.rs` (`TermLog.running: bool`)
- Modify: `crates/mx-store/src/hidden_shells.rs`
- Test: `crates/mx-store/src/tests/hidden_shells.rs`

**Interfaces:**
- Consumes: Task 1; `TabWatch`/`watches_on` do 3.11 (`crates/mx-store/src/plugins/watches.rs`).
- Produces:
  - `Store::waited_shell(&self, claude: &str) -> Option<String>` — título da primeira shell de `claude` com `watches_on` não vazio.
  - `Store::busy_shells(&self, claude: &str) -> Vec<String>` — títulos das shells de `claude` esperadas **ou** com `runs_command()`.
  - `Term::runs_command(&self) -> bool`.

- [ ] **Step 1: testes que falham**
  - `closing_a_claude_closes_its_shells`: `close_tab("c1")` → `sh` some e o `FakeTerm` de `sh` foi morto (`kills == 1`).
  - `a_hidden_shell_that_exits_is_closed`: `TermExited` de `sh` → `sh` some, `shells_of("c1")` vazio.
  - `a_waited_shell_keeps_its_claude_awake`: `c1` ocioso além do limite e com `subscribe` ativo em `sh` → `hibernate_idle` não hiberna `c1`; sem o `subscribe` → hiberna; hibernar `c1` não fecha `sh`.
  - `hibernating_by_hand_is_refused_while_a_shell_is_waited`: rpc `session.hibernate {"tabId":"c1"}` → `RpcError::invalid("\"<c1>\" está esperando a shell \"<sh>\"")`.
  - `away_hibernation_leaves_hidden_shells_alone`: `hibernatable_away().unwrap().shells` não contém `sh`.
  - `busy_shells_names_waited_and_running_shells`: `sh` com `TermLog.running = true` → `busy_shells("c1") == ["<título de sh>"]`; ociosa e sem espera → vazio.
  - mx-term: `has_children_sees_a_running_child` em `tests/session.rs`: `sh -c "sleep 2"` via `TerminalSession::spawn` com `/bin/sh -i` e escrever `sleep 2\r` → `runs_command()` vira `true` em até 2 s; antes, `false`.
- [ ] **Step 2: rodar e ver falhar** — `nice -n 19 cargo test -j 4 -p mx-store -p mx-term -- --test-threads=4 shell`.
- [ ] **Step 3: implementar** — cascata em `close_tab` antes de remover o Claude (ids coletados primeiro); `hibernate_idle` filtra `waited_shell(&t.id).is_none()`; `hibernatable_away.shells` exclui `shell_of.is_some()`.
- [ ] **Step 4: rodar e ver passar.**
- [ ] **Step 5: commit** — `Close hidden shells with their session and keep a waiting session awake`

### Task 4: espiar e colocar na grade (store + preferência)

**Files:**
- Modify: `crates/mx-core/src/persist/config.rs` (`HiddenShellPeek`, campo `hidden_shell_peek` no config, chave `"hiddenShellPeek"`)
- Modify: `crates/mx-store/src/prefs.rs` (`set_hidden_shell_peek`), `crates/mx-store/src/save.rs`, `crates/mx-store/src/plugins/app_settings.rs` (chave `hiddenShellPeek`, valores `"float"`/`"beside"`)
- Modify: `crates/mx-store/src/hidden_shells.rs`, `crates/mx-store/src/tabs_ops.rs` (`dismiss`), `crates/mx-store/src/placement.rs` (`select_now`), `crates/mx-store/src/plugins/layout_api.rs` (o `focus` de plugin)
- Test: `crates/mx-store/src/tests/hidden_shells.rs`

**Interfaces:**
- Consumes: Task 1.
- Produces:
  - `pub enum HiddenShellPeek { #[default] Float, Beside }` com `key()`/`by_key()` como `PaneOpen`.
  - `Store::peek(&self) -> Option<&str>` (id da shell na janela por cima).
  - `Store::peek_shell(&mut self, id: &str)` — `Float`: `peek = Some(id)`; `Beside`: `place_shell_in_grid(id)` se o Claude dono está na tela atual, senão cai no `Float`.
  - `Store::close_peek(&mut self)`.
  - `Store::place_shell_in_grid(&mut self, id: &str)` — `embedded = false`, `peek = None`, `place_beside(id, Some(dono))`, foco na shell; `shell_of` mantido.
  - `dismiss` de uma aba com `shell_of` (na grade) → `drop_from_tree` + `embedded = true` (volta a esconder).
  - `select`/`focus` de plugin numa shell escondida → `peek_shell`.

- [ ] **Step 1: testes que falham**
  - `peeking_floats_by_default_and_closes`: `peek_shell("sh")` → `peek() == Some("sh")`, `order()` sem `sh`; `close_peek()` → `None`, `sh` segue viva e escondida.
  - `peeking_beside_places_the_shell_next_to_its_claude`: pref `Beside` com `c1` na tela → `sh` em `order()` logo depois de `c1`, `embedded == false`, `shell_of == Some("c1")`.
  - `dismissing_a_placed_shell_hides_it_again`: depois de colocar na grade, `dismiss("sh")` → fora de `order()`, `embedded`, processo não morto, ainda em `shells_of("c1")`.
  - `focusing_a_hidden_shell_peeks_it`: rpc `pane.focus {"tabId":"sh"}` (o método que o `control_tabs focus` usa) → `peek() == Some("sh")`.
  - `focusing_a_shell_of_a_hibernated_session_peeks_without_waking_it`: `c1` hibernado, rpc `pane.focus {"tabId":"sh"}` → `peek() == Some("sh")` e `c1` segue `hibernated`.
  - `selecting_a_hidden_shell_peeks_instead_of_placing`: `select_with("sh", How::Replace)` → `peek() == Some("sh")`, árvore intacta.
  - `the_peek_preference_is_an_app_setting`: `settings.app.set {"key":"hiddenShellPeek","value":"beside"}` → pref `Beside` e salva; valor `"x"` → erro `"hiddenShellPeek" é float ou beside`.
- [ ] **Step 2: rodar e ver falhar.**
- [ ] **Step 3: implementar.**
- [ ] **Step 4: rodar e ver passar.**
- [ ] **Step 5: commit** — `Peek a hidden shell over the screen or beside its Claude`

### Task 5: interface — chip no cabeçalho, janela de espiar, pergunta ao fechar, configuração

**Files:**
- Modify: `crates/mx-app/src/panes/header.rs` (campo `shells: Vec<ShellChip>` e o chip com lista)
- Create: `crates/mx-app/src/panes/peek.rs` (janela por cima, renderizada na mesma camada do modal de plugin)
- Modify: `crates/mx-app/src/plugin_ui/layer.rs` ou onde o modal de plugin é montado, para desenhar o `peek` quando `store.peek()` é `Some`
- Modify: `crates/mx-app/src/app/confirms.rs` (`close_session`), `crates/mx-app/src/chrome/dialog/confirm.rs` (`Confirm` de fechar sessão com shells)
- Modify: os fechamentos de sessão pela interface: `crates/mx-app/src/sidebar/tab_row.rs:201`, `crates/mx-app/src/app/panel_actions.rs:63`, `crates/mx-app/src/app/menu_actions.rs:98` e o atalho de fechar painel que chama `close_focused`
- Modify: `crates/mx-app/src/app/settings.rs` (linha "Espiar shell escondida": por cima / ao lado)
- Test: testes gpui existentes do mx-app (`panes/*_tests.rs`, `app/settings` tests) — acrescentar onde o padrão existe

**Interfaces:**
- Consumes: Tasks 1, 3 (`busy_shells`), 4 (`peek`, `peek_shell`, `close_peek`, `place_shell_in_grid`), `watches_on`.
- Produces: `struct ShellChip { id: String, title: String, running: bool, watched: bool }` montado em `Header::of` a partir de `shells_of`.

- [ ] **Step 1: testes que falham**
  - `header_lists_the_claude_shells`: `Header::of` de `c1` com `sh` → `shells == [ShellChip { id: "sh", title, running: false, watched: false }]`; `c1` sem shells → vazio; com `subscribe` em `sh` → `watched: true`.
  - `closing_a_session_with_a_busy_shell_asks_first` (teste da lógica pura que decide: `confirms::close_session_needs_asking(store, "c1") -> Option<Confirm>` devolve `Some` com o nome da shell quando `busy_shells` não está vazio, `None` caso contrário).
- [ ] **Step 2: rodar e ver falhar** — `nice -n 19 cargo test -j 4 -p mx-app -- --test-threads=4 shell`.
- [ ] **Step 3: implementar**
  - Chip: ícone de terminal + `N shells`, cor `fg_dim`; com alguma `watched`, o sino do 3.11 em `accent` no chip. Clique abre um menu no padrão do menu "…" do cabeçalho: uma linha por shell (título, `rodando`/`parada`, sino), clique chama `peek_shell`.
  - Janela: mesmo cartão/fundo do `plugin_ui/modal.rs` (sem animação de âncora), título `shell de <título do Claude>: <título da shell>`, botões "colocar na grade" (`place_shell_in_grid`) e "fechar (esc)" (`close_peek`); corpo = a `TerminalView` da shell (o mesmo mapa de terminais que o modal de plugin usa via `env.terms`), com foco de teclado nela ao abrir. Clique no fundo fecha.
  - Fechar sessão pela interface: se `close_session_needs_asking` é `Some`, `confirms::ask` antes de `close_tab`; texto: título "Encerrar \"<sessão>\"?", corpo "As shells dela fecham junto, e estas ainda estão em uso: <nomes>." Só para abas Claude; tirar do painel (dismiss) não pergunta.
  - Settings: linha no grupo de painéis, valores "por cima" / "ao lado", ligada a `set_hidden_shell_peek`.
- [ ] **Step 4: rodar e ver passar; `nice -n 19 cargo clippy -j 4 -p mx-app --all-targets -- -D warnings` limpo.**
- [ ] **Step 5: commit** — `Show a Claude's hidden shells in its header and peek them`

### Task 6: instruções de plugin para as sessões

**Files:**
- Modify: `crates/mx-plugins/src/manifest/contributes.rs` (`"instructions"` em `KNOWN`, campo `instructions: Option<String>`), `crates/mx-plugins/src/manifest/*.rs` (expor em `PluginManifest`)
- Modify: `crates/mx-plugins/src/registry/delivery.rs` (`Plugins::instructions(&self) -> Vec<String>`: plugins ativos, ordem do registro)
- Modify: `crates/mx-claude/src/mcp/plugin_tools.rs` (`fn instructions(&self) -> Vec<String> { Vec::new() }` no trait), `crates/mx-claude/src/mcp/protocol.rs` (`initialize`), `crates/mx-store/src/plugins/tools.rs` (`StoreTools::instructions`)
- Modify: `crates/mx-plugins/src/registry/lifecycle.rs` (capability `("instructions", 1, true)`)
- Test: `crates/mx-plugins/tests/manifest.rs`, `crates/mx-claude/tests/task_mcp.rs`

**Interfaces:**
- Produces: `PluginManifest::instructions: Option<String>`; manifesto aceita `contributes.instructions` string não vazia até 1500 caracteres (mais que isso → erro `"contributes.instructions" passa de 1500 caracteres`; não-string → erro `"contributes.instructions" é um texto`).

- [ ] **Step 1: testes que falham**
  - `manifest_reads_instructions`: válido → `Some(texto trimado)`; 1501 caracteres → erro acima; número → erro acima.
  - `initialize_appends_plugin_instructions`: `PluginTools` fake com `instructions() == ["use shells"]` → `result.instructions` começa com o texto atual (`INSTRUCTIONS`) e termina com `"\n\nuse shells"`; sem instruções → igual a `INSTRUCTIONS`.
  - capability `"instructions"` nas listas de `tests/sessions.rs`.
- [ ] **Step 2: rodar e ver falhar.**
- [ ] **Step 3: implementar** — `handle_body`/`handle_with` passam `tools.instructions()` para o `initialize`.
- [ ] **Step 4: rodar e ver passar.**
- [ ] **Step 5: commit** — `Let plugins hand instructions to every Claude session`

### Task 7: documentação, versão e changelog da Maestria

**Files:**
- Modify: `docs/spec/04-plugins.md` (`session.openShell` `shellOf`; `contributes.instructions`; capabilities `hiddenShells`, `instructions`; `settings` `hiddenShellPeek`; `pane.focus` numa shell escondida espia; session JSON `shellOf`), `crates/mx-plugins/API.md`, `crates/mx-store/API.md`, `crates/mx-claude/API.md`
- Modify: `docs/superpowers/specs/2026-12-21-shells-escondidas-design.md` (a correção do `control_close_tab`)
- Modify: `Cargo.toml`/`Cargo.lock` (`make bump V=3.12.0`, depois `cargo metadata --format-version 1 >/dev/null`)
- Create: `packaging/changelog/v3.12.0.md` (skill `release-notes` do repo; uma linha do que mudou para quem usa, terminando no número do PR, preenchido depois de abrir o PR)

- [ ] **Step 1:** docs e spec atualizados.
- [ ] **Step 2:** `nice -n 19 cargo clippy -j 4 -p mx-core -p mx-term -p mx-plugins -p mx-claude -p mx-store -p mx-app --all-targets -- -D warnings` limpo e `nice -n 19 cargo test -j 4 --no-fail-fast -p mx-core -p mx-term -p mx-plugins -p mx-claude -p mx-store -p mx-app -- --test-threads=4` sem falhas.
- [ ] **Step 3: commit** — `Document hidden shells and plugin instructions` e, separado, `Bump version to 3.12.0`.

### Task 8: plugin `control` 1.2.0 (repo `maestria-plugins`, branch nova de `origin/main`)

**Files:**
- Modify: `sdk/rust/src/types.rs` (`OpenShell.shell_of: Option<String>` como `"shellOf"`)
- Modify: `control/src/tools.rs` (`open_shell` com `hidden`), `control/maestria-plugin.json` (versão `1.2.0`, schema/descrição de `control_tabs`, `contributes.instructions`), `README.md` (linha do `control`)
- Test: `control/tests/control.rs`

**Interfaces:**
- Consumes: `session.openShell {shellOf}`, capability `hiddenShells`, `contributes.instructions` (Tasks 2 e 6).

- [ ] **Step 1: testes que falham**
  - `open_shell_hidden_ties_the_shell_to_the_caller`: com `hiddenShells` → `control_tabs {"action":"open_shell","hidden":true,"cwd":"/x"}` envia `session.openShell` com `"shellOf": "me"` e responde `{tabId}`.
  - `open_shell_hidden_needs_a_maestria_with_hidden_shells`: sem a capability → erro `precisa da Maestria 3.12 ou mais nova`; sem `hidden` continua como hoje.
- [ ] **Step 2: rodar e ver falhar** — `nice -n 19 cargo test -j 4 -p control -- --test-threads=4`.
- [ ] **Step 3: implementar** e escrever no manifesto:
  - `control_tabs`: `hidden` (boolean, "open_shell: hide the shell under your own session instead of placing it; the user peeks it from your header") e uma frase na descrição: "focus on one of your hidden shells brings it to the user (to type a password, say)".
  - `contributes.instructions` (inglês, como as outras instruções que o Claude recebe; ≤1500): diz que existe `control_tabs open_shell` com `hidden: true`; para que vale a pena (comando longo cujo fim importa, conexão remota reaproveitada — abrir o ssh uma vez e mandar os comandos por ela em vez de uma conexão por comando —, algo que pode pedir o usuário como senha); que comando curto e local segue no Bash; como esperar (`control_terminal` `wait`/`subscribe`, `mark_commands` para `command-finished`); como chamar o usuário (`control_tabs focus` na shell); que as shells fecham com a sessão e que deve fechar as que não usa mais (`control_close_tab`).
- [ ] **Step 4: rodar e ver passar; `cargo fmt -p control -p maestria-plugin`; clippy limpo.**
- [ ] **Step 5: commit** — `control: open hidden shells under the calling session and tell sessions about them`
