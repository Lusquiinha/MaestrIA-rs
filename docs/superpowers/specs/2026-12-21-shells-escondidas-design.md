# Shells escondidas de uma sessão do Claude

## Intenção

Hoje, quando um Claude precisa de um terminal que dure (ssh num servidor, um REINDEX de horas, um comando que pode pedir a senha do sudo), ele ou abre uma conexão nova por comando no Bash dele, ou abre uma aba de terminal normal da Maestria, que ocupa a grade e a lateral. O Lucas quer um meio-termo: **shells escondidas que pertencem a uma sessão do Claude**. O Claude as usa por baixo dos panos (com `send_text`, `wait`, `subscribe`), elas não aparecem na grade nem na lateral, e o Lucas pode espiar qualquer uma quando quiser, pela sessão do Claude. O próprio Claude pode trazer uma para a frente quando precisa do Lucas (senha, prompt interativo).

O ganho principal: uma conexão ssh só, aberta numa shell escondida, no lugar de uma conexão por comando; e comandos longos que o Lucas consegue acompanhar sem que virem abas soltas.

## Metas

- O Claude abre shells escondidas ligadas à sessão dele e as usa com as ações que já existem do `control_terminal` (`send_text`, `read`, `wait`, `subscribe`, `mark_commands`).
- O cabeçalho do painel do Claude mostra as shells dele; um clique espia uma.
- Espiar segue uma preferência do usuário: **por cima** (janela flutuante sobre a tela) ou **ao lado** (na grade, ao lado do Claude). A janela por cima tem o botão **colocar na grade**.
- O Claude pode trazer uma shell dele para a frente; ela abre como o espiar, com o teclado nela.
- As shells fecham junto com a sessão do Claude que as abriu.
- Uma sessão que está esperando ou monitorando algo numa shell dela não hiberna (nem a automática, nem a manual).
- As sessões sabem que isso existe, por instruções que o plugin `control` entrega a cada sessão.

## Não-metas

- **Regra de quando usar.** Cada sessão decide sozinha se um comando vale uma shell escondida. As instruções só dizem para que ela serve; comando curto e local (`ls`, `cat`) segue no Bash do próprio Claude.
- Shells escondidas de outras origens (plugins, o usuário). Só um Claude abre uma, para si.
- Passar uma shell de uma sessão para outra.
- Sobreviver à sessão: não existe shell escondida órfã.

## Anti-metas

- Shell escondida que some sem o Lucas conseguir achar: se existe, aparece no cabeçalho do Claude dono.
- Espiar que bagunça a grade quando a preferência é "por cima".
- Fechar a sessão e matar um comando rodando sem perguntar.

## Restrições

- Maestria em Rust (`maestria-rs`): o ciclo de vida, o cabeçalho e o espiar são do host; o plugin `control` (`maestria-plugins/control`) só expõe ferramentas.
- Nada do ambiente do Lucas em repositório público (o `maestria-plugins` é público).
- Funciona com o ptyd: shells sobrevivem a reiniciar o app como as outras abas, e o vínculo com a sessão precisa persistir.
- Plugins detectam pela capability; Maestria antiga continua funcionando com o `control` novo (ações novas respondem "precisa da Maestria 3.12").

## Abordagens

1. **Recurso da Maestria, plugin só expõe as ferramentas (escolhida).** O host conhece o vínculo shell→sessão: esconde da grade e da lateral, desenha o chip no cabeçalho do Claude, abre o espiar com o terminal real, fecha junto e segura a hibernação. O `control` ganha os parâmetros/ações para abrir escondida, listar e trazer para a frente.
2. **Tudo no plugin.** Abas `embedded` que já existem e um espelho em view de plugin, como o Remote. Descartada: plugin não põe chip no cabeçalho do Claude nem segura a hibernação, e o espelho é mais pesado e menos fiel no teclado e na seleção.

O Lucas escolheu a 1.

## Decisões do Lucas

- Sem exceção para nenhum tipo de conexão (o SSM inclusive).
- Espiar por cima ou ao lado é **preferência do usuário**; por cima tem "colocar na grade".
- Cada sessão decide quando usar; nada de regra fixa.
- As shells fecham junto com a sessão.
- O que impede a sessão de hibernar é o Claude estar **esperando ou monitorando** algo numa shell dela, não a shell estar aberta.

## Design

### Modelo

- `Tab` ganha `shell_of: Option<String>`: o id da aba do Claude dona. Persistido junto com a aba (o ptyd mantém o processo; o vínculo volta no restart). *(escolha minha: campo próprio em vez de reaproveitar `born_of`, que tem significado de fluxo/handoff.)*
- Uma aba com `shell_of` é tratada como as `embedded` de hoje: fora da grade, fora da árvore da lateral, fora das telas/desktops — a menos que esteja **colocada na grade** (abaixo).

### Abrir

- RPC `session.openShell` ganha `shellOf` (id de uma aba do Claude). Exige `sessions.create`; recusa se `shellOf` não for uma aba Claude viva. Implica `embedded` e não muda o foco.
- `control_tabs open_shell` ganha `hidden: true`: o `control` passa o `tabId` de quem chamou (o `ToolCall.tab_id`) como `shellOf`. Resposta `{tabId}` como hoje.

### Ver no cabeçalho do Claude

- Chip `▣ N shells ▾` no cabeçalho do painel do Claude quando ele tem shells. Clique abre uma lista: título da shell, estado (`rodando` quando há comando em execução, `parada` quando está no prompt), sininho quando há `subscribe` ativo nela. Clique num item espia aquela shell.
- *(escolha minha)* A shell não aparece na lateral; o chip é o único ponto de entrada. Se o painel do Claude não está na tela, as shells continuam acessíveis pela lista da sessão na lateral (o mesmo chip na linha da sessão) — **a definir no plano se cabe na linha da lateral; mínimo é o cabeçalho.**

### Espiar e trazer para a frente

- Configuração do app `hiddenShellPeek`: `"float"` (padrão) ou `"beside"`.
- **float:** janela flutuante (o modal do host, o mesmo mecanismo que hoje mostra o terminal do btop) com o terminal real da shell, teclado nele, título "shell de <sessão>: <título>", e os botões **colocar na grade** e **fechar janela** (esc também fecha, só quando a shell não está na tela alternada: vim/less/htop recebem o esc; o botão "fechar (esc)" e o clique fora sempre fecham). Fechar a janela só esconde; a shell continua.
- **beside:** coloca a shell na grade ao lado do painel do Claude.
- **Colocar na grade** (pelo botão, ou com a preferência `beside`): a shell entra na grade como um painel comum, **continua ligada à sessão** (fecha junto, conta para a hibernação, segue no chip). Tirar do painel (o × do cabeçalho) volta a escondê-la em vez de fechar o processo.
- O Claude traz para a frente com `control_tabs focus` numa shell dele: abre conforme a preferência e põe o teclado nela. *(escolha minha: reaproveitar `focus` em vez de uma ação nova.)* Se o Lucas está em outra tela/desktop, a janela por cima aparece na tela atual; `beside` leva o painel do Claude junto para a tela atual só se ele já estiver nela, senão cai no `float`.

### Ciclo de vida

- Fechar a sessão do Claude (encerrar, não só tirar do painel) fecha as shells dela. Se alguma está sendo esperada (`subscribe` ativo) ou tem processo rodando, a Maestria pergunta antes, nomeando as shells.
- *(escolha minha)* Caminhos de fechar: o fechar da interface incluem as shells na pergunta (só o fechar de uma sessão do Claude pela interface pergunta). O `control_close_tab` não acrescenta pergunta: o próprio prompt de permissão do Claude Code é o pedido. O `session.close` de um plugin fecha sem perguntar, como já faz hoje com a sessão: o plugin decidiu. Sair do app não fecha nada: as shells ficam no ptyd como as outras abas.
- *(escolha minha)* Reiniciar o app: a shell escondida volta ligada à sessão só se o ptyd ainda tem o processo dela. Se o processo não sobreviveu (ptyd desligado, Windows, ptyd parado na saída), ela é descartada em vez de reaberta vazia: uma shell nova, sem o ssh, não é a que o Claude conhecia. Persistência: `shell_of` (e o `embedded` que ela implica) entra no `PaneEntry`.
- O processo do Claude morrer (`exited`) não fecha as shells; só fechar a aba fecha.
- Shell cujo processo sai (o usuário digitou `exit`, o ssh caiu) some do chip.
- **Estado na lista** (`rodando`/`parada`, só informativo): o processo da shell tem processos filhos (mesmo esquema do `runs_bash_tool` em `mx-term/src/signals.rs`). Uma shell com ssh conectado aparece `rodando` mesmo com o servidor parado; tudo bem, é só um rótulo.

### Hibernação

- Regra: a sessão não hiberna enquanto há um `subscribe` ativo numa shell dela (o `TabWatch` do 3.11, com `tab_id` numa shell cujo `shell_of` é a sessão). Um `wait` bloqueante já deixa a sessão ocupada no meio do turno, e sessão ocupada não hiberna hoje.
- Auto-hibernar pula a sessão nesse caso; hibernar à mão (`session.hibernate`, menu) é recusado com "\"<sessão>\" está esperando a shell \"<shell>\"".
- Shell aberta sem nada sendo esperado não segura a hibernação. Hibernar a sessão **não** fecha as shells: elas continuam no chip e o Claude as encontra quando acordar.

### Lista e estado para o Claude

- `SessionJson` das shells ganha `shellOf`; `control_state` passa a mostrá-las com esse campo, e `sessions.list` também.
- *(escolha minha)* Sem ação nova de listar: `control_state` já cobre.

### Instruções para as sessões

- Manifesto de plugin ganha `contributes.instructions` (texto, até ~1500 caracteres). A Maestria junta o texto de cada plugin ligado às `instructions` que o servidor MCP `maestria` responde no `initialize`, depois do texto atual do `suggest_task`.
- O `control` usa esse campo para dizer, em poucas linhas: existe shell escondida (`open_shell` com `hidden`), para que serve (comando longo cujo fim importa, conexão remota reaproveitada — um ssh aberto uma vez em vez de um por comando —, algo que pode pedir o usuário, como senha), que comando curto e local continua no Bash, como esperar (`wait`/`subscribe`, `mark_commands`) e como chamar o usuário (`focus`).
- Sessões abertas antes de ligar/atualizar o plugin só veem o texto novo quando reiniciam (limite do Claude Code: as instruções vêm no `initialize`).

### Versões e capability

- Maestria 3.12.0 (feature: bump minor + changelog). Capabilities novas: `hiddenShells: 1` (`shellOf`, `session.openShell` escondida, chip, espiar, hibernação) e `instructions: 1` (`contributes.instructions`).
- `control` 1.2.0, ainda com `"maestria": "3.10.0"`; ações novas checam a capability. Parte do `control` 1.1.0 (já lançado, com `wait`/`subscribe`/`mark_commands`).

## Deixado ao construtor

- Visual exato do chip e da lista (seguir o padrão dos chips do cabeçalho e do menu "…").
- Frequência de checar "comando rodando" (hoje a Maestria já sonda filhos para o `runs_bash_tool`; reaproveitar o ritmo).
- Texto exato das instruções do `control`, dentro do que está acima.
- Se o chip também aparece na linha da sessão na lateral (desejável; não obrigatório).
