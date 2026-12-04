# Plataforma de plugins: telas livres, controle do app, plugins em Rust

Data: 2026-12-04 · Repositórios: `maestria-rs` (núcleo) e `maestria-plugins` (SDK e plugins)

## Por que

O Lucas quer um Maestria **leve no núcleo**, em que cada usuário escolhe o que instala e
qualquer um consegue escrever um plugin para o que quiser — até coisas profundas, como
integrar outro agente de IA como tipo de sessão (o Gemini é só o exemplo; não faz parte deste
trabalho). Hoje a API de plugins não deixa: um plugin não lê nem arruma o layout, não troca de
tela, não lê terminal, não roda comandos do app, e só pode ter uma tela.

Dois plugins concretos provam a plataforma e são o que ele pediu:

- **desktops**: áreas de trabalho como as do Hyprland — várias, cada uma com suas abas
  (claude e terminal), trocar entre elas, mandar abas de uma para outra, tudo por atalho.
- **control**: um MCP que deixa o claude controlar o Maestria em quase tudo.

E ele quer escrever plugins **em Rust**, sem perder os plugins de hoje.

## Metas, não-metas, anti-metas

Metas
- Expor no protocolo de plugins o que o `Store` já sabe fazer: layout, telas, foco, comandos,
  configurações, leitura de terminal, eventos.
- Telas livres: um plugin cria quantas quiser, e elas aceitam qualquer aba (inclusive claude).
- Atalhos de plugin com argumento, regraváveis pelo usuário, com Super no Linux.
- `main` por plataforma no manifesto, para binários nativos.
- SDK Rust público e os dois plugins escritos com ele.
- Tudo o que existe continua funcionando sem mudança: manifestos, `maestria.js`, plugins node e
  Dart, catálogo.

Não-metas
- Provedor de sessão de outra IA (`contributes.agents`): projeto seguinte. Este desenho não o
  bloqueia — um plugin já consegue abrir um terminal com qualquer CLI, ler a tela e arrumar o
  layout —, mas o status/hook/retomar de outro agente fica para depois.
- Tirar funcionalidades do núcleo para plugins (enxugar o núcleo) é consequência desejada, mas
  não é feito aqui.
- Plugin carregado dentro do processo (dylib) ou WebAssembly. Descartados (ver Abordagens).

Anti-metas (falharia mesmo funcionando)
- Quebrar qualquer plugin ou manifesto existente, ou mudar o que um plugin antigo vê.
- Plugin conseguir derrubar o app.
- O núcleo ficar mais pesado em repouso: nada novo roda sem plugin que peça.
- O MCP de controle conceder permissões, instalar/remover plugins ou fechar o app.

## Abordagens consideradas (escolhida: A)

- **A. Processo separado, mesmo protocolo JSON-RPC, SDK Rust.** Compatível com tudo que existe,
  isolamento de falhas, qualquer linguagem. Interface continua por widgets RFW. Custo: binário
  por plataforma, compilado no CI do catálogo. **Escolhida pelo Lucas.**
- B. dylib no processo: UI gpui nativa e rápida, mas sem ABI estável do Rust cada versão do
  Maestria quebra todos os plugins, e um bug derruba o app.
- C. WebAssembly (wasmtime, como o Zed): portátil e isolado, mas +~15 MB no app e o plugin não
  abre processos sozinho — integrar outro agente exigiria tudo pela API.

## Parte 1 — núcleo (`maestria-rs`)

Todo método novo segue o caminho de hoje: arm em `mx-plugins/src/rpc/dispatch*.rs`, método em
`PluginHostApi` (`mx-plugins/src/rpc/api.rs`), implementação em `PluginHost`
(`mx-store/src/plugins/host.rs`) chamando o `Store`. Cada grupo novo ganha uma capability em
`CAPABILITIES` (`mx-plugins/src/registry/lifecycle.rs`) para o plugin descobrir no `initialize`.

### 1.1 Permissões novas

`mx-plugins/src/permission.rs` ganha:

| permissão | libera |
|---|---|
| `layout` | ler e arrumar a árvore de painéis, telas, foco, zoom, lateral |
| `terminal.read` | ler o texto da tela e do scrollback de um terminal |
| `app.control` | rodar ações do app e comandos de outros plugins, ler/gravar configurações, fechar qualquer aba |

Como as de hoje, aparecem para o usuário aprovar na instalação.

### 1.2 Telas livres

Hoje `Screens.parked` é indexado por `Option<pluginId>` e uma aba cai numa tela só por `owner`
ou pela view (`mx-store/src/plugins/screen.rs`). Mudanças:

- Chave da tela vira um id em string: `None` (sessões, a de sempre), `"<plugin>"` (a tela
  própria que já existe, `contributes.screen`) e `"<plugin>/<nome>"` (tela livre, nova).
- `Tab` ganha `screen: Option<String>` (persistido). Se presente e a tela existe, vale sobre
  `owner`/view em `screen_of`. Assim um claude pode morar numa tela livre.
- **Aba nova abre na tela atual** se a tela atual for livre (como janela nova no desktop atual
  do Hyprland): `place_now` carimba `tab.screen`. Nas telas próprias de plugin o comportamento de
  hoje não muda.
- Telas livres e suas árvores **são salvas** no `config.json` (hoje só `tree_of(None)` é salvo),
  com as abas resolvidas pelos mesmos `PaneEntry` do restore. Plugin desinstalado ou desativado:
  as abas das telas dele voltam para a tela de sessões, nada fecha.
- Por tela, um sinal `scoped`: com ele, a lateral lista só as abas da tela atual
  (`mx-app/src/sidebar/tree.rs`). Sem plugin que peça, a lateral é a de hoje.

**Tela atual desacoplada da lateral.** Hoje a tela atual é derivada da lateral
(`show_sidebar_view` → `land_screen`/`sync_screen`, e `enter` grava em `prefs.sidebar_view`). Passa
a ser um campo próprio (`Screens.current: Option<String>`, persistido), e:

- Abrir uma lateral qualquer (sessões, git, o próprio plugin de desktops) **não troca** de tela
  livre: estando no desktop 3, continua no 3.
- A tela própria de um plugin (`contributes.screen`, ex. argocd, wiboor) continua abrindo pela
  lateral/rail como hoje; ao sair dela, volta-se à **última tela livre ou de sessões** em que se
  estava (não sempre às sessões).
- A tela atual sobrevive ao reinício.
- Sem nenhuma tela livre criada, o comportamento é exatamente o de hoje.

Métodos (`layout`):

| método | o que faz |
|---|---|
| `screen.configure {id \| null, scoped?}` | marca uma tela (inclusive a de sessões, `null`) como `scoped`; vale enquanto o plugin estiver ativo |
| `screen.create {name, title?, scoped?}` → `id` | cria (ou devolve, se existe) a tela livre `<plugin>/<name>` |
| `screen.delete {id}` | só telas do próprio plugin; abas dela voltam para sessões |
| `screen.list` → `[{id, title, owner, current, tabs:[tabId], focused}]` | todas as telas |
| `screen.enter {id \| null}` | troca de tela (`null` = sessões); expõe o `enter()` de hoje |
| `tab.moveToScreen {tabId, screen, follow?}` | tira da árvore atual e põe na outra; `follow` troca junto |

Eventos novos: `screen.changed {from, to}`, `tab.screenChanged {tabId, from, to}`.

### 1.3 Layout e foco

Métodos (`layout`), todos sobre métodos do `Store` que já existem:

| método | base no Store |
|---|---|
| `layout.get {screen?}` → árvore JSON (`mx-core/src/layout/json.rs`) + foco + zoom | `tree_of` |
| `layout.set {screen?, tree}` | `set_panes`; ids desconhecidos são recusados |
| `pane.focus {tabId}` / `pane.focusToward {dir}` | `select_with`, `focus_toward` |
| `pane.place {tabId, how: replace\|beside\|below\|auto, target?}` | `select_with` + `How` |
| `pane.unplace {tabId}` (tira da grade sem fechar) | `drop_tab` |
| `pane.swapToward {dir}` / `pane.dropAtEdge {tabId, edge}` | `swap_toward`, `drop_at_edge` |
| `pane.zoom {tabId?}` / `pane.equalize` / `pane.pin {tabId}` / `pane.undo` | `toggle_zoom_of`, `equalize_panes`, `toggle_pin`, undo |
| `sidebar.show {view?: pluginId \| "sessions"}` / `sidebar.toggle` | `show_sidebar_view` |

Evento novo: `focus.changed {tabId, screen}` e `layout.changed {screen}` (este com debounce,
um por quadro, para não inundar).

`SessionJson` (`mx-plugins/src/host_json.rs`) ganha `screen` e `kind` — só campos novos.

**Faixa no topo da lateral de sessões** (genérico, permissão `layout`):
`sidebar.strip.set {items: [{id, label, active?, badge?: "waiting"|"working", tooltip?}]}` e
`sidebar.strip.clear`. Desenhada pelo host acima da lista de sessões; um clique manda
`view.action {viewId: "strip", action: id}`. Um plugin por vez (o primeiro ativo que a pedir;
os outros recebem erro).

### 1.4 Terminal (leitura)

`Term` (`mx-core/src/ports.rs`) ganha `screen_text()` e `scrollback(lines)`, implementados com o
`TerminalSession::screen_text` que já existe em `mx-term`. Método `terminal.read {tabId,
scrollback?: n}` → `{text, cursor, rows, cols}` (`terminal.read`).

### 1.5 Controle do app (`app.control`)

| método | o que faz |
|---|---|
| `app.actions` → `[{id, label, key}]` | as ações do keymap (`mx-app/src/keymap/action.rs`) e os comandos de plugins |
| `app.run {id, args?}` | roda ação do app ou comando de plugin (`run_plugin_command`) |
| `settings.app.get` / `settings.app.set {key, value}` | prefs do app (tema, fonte, `paneOpen`…), validadas pelo mesmo caminho da tela de configurações |
| `settings.plugin.get/set {plugin, key, value}` | `set_plugin_setting` |
| `tab.close {tabId}` | qualquer aba, menos a do próprio chamador quando vier de um `tool.call` |
| `reader.openFile {path}` | abre um arquivo no leitor (hoje só texto) |
| `folders.add {path}` / `folders.remove {path}` | pastas da lateral |

Fora de alcance de qualquer plugin: conceder permissões, instalar/remover/ativar plugins, sair do
app. Ações do keymap que são só UI (`settings`, `task`) entram em `app.run` só se tiverem
efeito sem diálogo modal; as outras são listadas com `ui: true` e recusadas.

### 1.6 Atalhos de plugin

- Novo `contributes.keybindings: [{command, key, args?, title?}]`. O `command.invoke` ganha
  `args`. `commands[].key` continua igual (vira um keybinding sem args por baixo).
- Modificador `super` novo, que no Linux é a tecla Super de verdade (o `meta` continua virando
  Ctrl+Shift, por compatibilidade). No macOS `super` = ⌘, igual a `meta`.
- O usuário regrava atalho de plugin na tela de atalhos (`mx-app/src/chrome/settings/shortcuts.rs`),
  numa seção por plugin, salvo em `prefs.shortcuts` com chave `<plugin>:<command>#<n>`.
- Ordem de resolução segue a de hoje (ação do app vence). Conflito entre plugin e ação do app
  aparece como aviso na tela de plugins, como os reservados.
- Dígitos casam pela tecla física, para Shift+1 funcionar em teclado ABNT2 (onde Shift+1 é `!`).

### 1.7 Manifesto

- `main` aceita objeto por plataforma, além da lista de hoje:
  `{"linux-x64": ["bin/linux-x64/x"], "darwin-arm64": [...], "windows-x64": [...], "default": ["node","main.js"]}`.
  Sem a plataforma e sem `default`: plugin aparece com erro "não tem binário para este sistema".
- Plugin que usa `keybindings`, `main` objeto ou métodos novos declara
  `"maestria": "<versão mínima>"` (já suportado em `manifest/mod.rs:134`): o Maestria antigo
  recusa com mensagem clara em vez de quebrar.
- `tools[].ask: true`: o host **não** coloca essa ferramenta no `permissions.allow` do claude
  (`mx-claude/src/server.rs` `settings_for`), então o Claude Code pede confirmação ao usuário.

### 1.8 Documentação

`docs/spec/04-plugins.md` atualizado (permissões, métodos, eventos, manifesto, capabilities) e
corrigidas as defasagens já conhecidas (`sessions.close`, `sendKeys`, `session.context`,
`session.renamed`). `docs/criando-um-plugin.md` ganha a seção Rust.

## Parte 2 — SDK Rust (`maestria-plugins/sdk/rust`, crate `maestria-plugin`)

- Crate público (MIT), dependência por git. Tokio, serde.
- Cliente do protocolo: `initialize` com capabilities, requisições tipadas para todos os métodos
  do host (antigos e novos), eventos como enum, `command.invoke`/`tool.call`/`view.action` como
  handlers registrados, `log`, `settings.get`.
- Tipos escritos à mão a partir do `docs/spec/04-plugins.md`; métodos e campos desconhecidos são
  tolerados nos dois sentidos (compatibilidade com Maestria mais nova e mais velha).
- Exemplo mínimo em `sdk/rust/examples/hello`.
- Testes do SDK contra um host falso em memória (JSON-RPC por pipe).

Catálogo: o workflow `release` do `maestria-plugins` passa a compilar plugins com `Cargo.toml`
numa matriz (linux x64/arm64, macOS arm64/x64, windows x64) e põe os binários em `bin/<plat>/`
dentro do `.zip`, com `main` objeto no manifesto.

## Parte 3 — plugin `desktops` (`maestria-plugins/desktops`, Rust)

Permissões: `layout`. Comportamento, inspirado no Hyprland:

- Desktop 1 é a tela de sessões de sempre. 2…9 são telas livres `maestria.desktops/2`…`/9`.
  Com o plugin ativo, todas são `scoped`, inclusive a de sessões (`screen.configure {id: null,
  scoped: true}`); desligado o plugin, a lateral volta a listar tudo. Pertencem ao desktop 1 as
  abas sem `screen` (inclusive as fora da grade e as hibernadas).
- Ir para um desktop vazio cria a tela; sair de um desktop vazio (que não seja o 1) apaga
  a tela — como no Hyprland, só existem os que têm algo, mais o atual.
- Aba nova abre no desktop atual (garantido pelo núcleo, 1.2).
- Abrir pela lateral/busca uma aba de outro desktop leva até ele (já é o comportamento de
  `enter_screen_of`).
- A lateral de sessões mostra só as abas do desktop atual (decisão do Lucas). Para um claude
  que espera você noutro desktop não sumir da vista, há um seletor no topo da lateral:
  `1 [2] 3•` — o atual entre colchetes, bolinha amarela no que tem claude esperando você (verde
  trabalhando), clicar troca. O plugin calcula com `session.status` + `screen` de cada aba.
- Lateral própria do plugin: os desktops que existem e as abas de cada um; clicar troca.

Atalhos (padrão, regraváveis):

| atalho | ação |
|---|---|
| Ctrl+Alt+1…9 | ir para o desktop N |
| Ctrl+Alt+Shift+1…9 | mandar a aba em foco para o N (fica no atual) |
| Ctrl+Alt+PgDn / PgUp | próximo / anterior que existe |
| Ctrl+Alt+` | voltar ao anterior (alterna) |

Super+N não é o padrão porque o compositor (Hyprland, GNOME) costuma capturá-lo antes do app;
quem quiser regrava para `super+N`.

## Parte 4 — plugin `control` (`maestria-plugins/control`, Rust)

Permissões: `layout`, `terminal.read`, `terminal.write`, `sessions.create`, `app.control`.
Ferramentas MCP, poucas e com `action`, para não inchar o contexto do claude:

| ferramenta | ações |
|---|---|
| `control_state` | foto do app: telas, árvore da atual, abas (tipo, título, pasta, status, tela), foco |
| `control_tabs` | `open_claude`, `open_shell`, `open_file`, `focus`, `rename`, `close` (`ask`), `move_to_screen` |
| `control_layout` | `get`, `set`, `place`, `unplace`, `swap`, `zoom`, `equalize`, `undo` |
| `control_screens` | `list`, `enter`, `create`, `delete` |
| `control_terminal` | `read` (tela + scrollback), `send_text`, `send_keys` |
| `control_app` | `actions`, `run`, `settings_get`, `settings_set` (`ask`), `sidebar` |

`close` e `settings_set` ficam em ferramentas separadas com `ask: true` se a separação por ação
não for possível no Claude Code (a confirmação é por ferramenta) — decisão do construtor. O
`maestria.sessions` continua dono de gerentes/cartões; `control` não duplica `sessions_*`.

## Verificação

- Núcleo: testes unitários do `Store` (telas livres, persistência, aba nova na tela atual,
  desinstalar plugin devolve abas), do dispatcher (permissão recusada/aceita por método), do
  manifesto (`main` objeto, `keybindings`, `super`, `ask`). Testes gpui do repo para a lateral
  `scoped`. **Nunca rodar o binário instalado do Maestria.**
- SDK: testes contra host falso.
- Plugins: testes de lógica (estado dos desktops, mapeamento de ações do `control`) contra o
  host falso do SDK.
- Compatibilidade: a suíte atual de plugins continua passando; um manifesto de cada plugin do
  catálogo é carregado num teste e não muda de resultado.

## Entrega

- `maestria-rs`: um PR (fork `Lusquiinha/MaestrIA-rs` → upstream), sem bump de versão.
- `maestria-plugins`: um PR com `sdk/rust`, `desktops`, `control` e o workflow.
- Merge é sempre do Lucas.

## Decisões minhas (para conferir)

- Desktop 1 = tela de sessões de sempre, para não mudar nada sem o plugin.
- Atalhos Ctrl+Alt+N / Ctrl+Alt+Shift+N; Super disponível para regravar.
- Lateral filtrada pelo desktop atual, com o seletor `1 [2] 3•` no topo (escolha do Lucas).
- Nome "desktops" (escolha do Lucas), porque "workspace" já são os grupos de pastas.
- Tela atual desacoplada da lateral; sair da tela de um plugin volta ao último desktop.
- O MCP de controle não instala plugins, não concede permissões, não fecha o app; fechar aba e
  mudar configuração pedem confirmação no claude.
- Tela livre salva entre reinícios.
- SDK no repositório `maestria-plugins` (público, onde estão os autores de plugin), tipos escritos
  à mão a partir da spec.
