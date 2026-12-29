# Manual do deck

Tudo o que o deck faz, tecla por tecla. Para o que ele é e como começar, veja o [README](../README.md).

As sessões do Claude Code e do Antigravity (`agy` / Gemini) de todas as contas desta máquina, num
painel do terminal: quem trabalha, quem parou esperando você, quanto sobra dos limites de cada
conta e os PRs em que cada sessão trabalhou, e a sessão de qualquer uma delas (`claude attach` ou
`agy --conversation`), aberta dentro do deck, sem sair do terminal. Tudo vem do disco e dos
processos desta máquina, do endereço do `/usage` do Claude Code, do `agy usage --json` e do
GitHub, pelo seu `gh` ([de onde vem cada coisa](#de-onde-vem-cada-coisa)). Responde ao tamanho do
painel e tem os 50 temas do vitals.

Cada comando tem a tecla dele (`espaço` começa uma sessão, `c` mostra ou esconde o Claude Code ao
lado, `Ctrl+R` renomeia, `P` mostra os PRs…), e você troca qualquer uma pelo próprio deck ou no
arquivo de teclas, no formato do Claude Code, que um agente também edita ([teclas](#teclas)).

O deck tem abas, e o número de cada uma a mostra: `1` os
[agents](#agents-todas-as-sessões-de-todas-as-contas), as contas do Claude Code desta máquina, o
uso de cada uma e todas as sessões delas, e `2` o [vitals](#vitals-a-máquina-numa-aba), o monitor
de CPU, memória, discos e limites de IA, rodando dentro do deck. Depois delas vêm
[as suas](#suas-abas-um-comando-do-terminal-numa-aba): qualquer comando do terminal, como o `htop`
ou um `watch kubectl get pods`, rodando numa aba como o vitals, na ordem que você der a todas; e
cada uma, as do deck também, liga e desliga. A linha de cima mostra as abas, cada uma depois do
número dela, e à direita quantas sessões esperam você, quantas trabalham e quantas têm um shell
rodando.

O deck abre com a lista sozinha. Num terminal largo, o `c` põe à direita dela a sessão escolhida e
o Claude Code de verdade dela, o `claude attach` da sessão, que acompanha a seleção: `Enter` entra
nele, e `Ctrl+Z` volta para a lista sem fechar nada
([a sessão dentro do deck](#o-claude-code-da-sessão-dentro-do-deck)).

![O deck num terminal de 150 x 34: à esquerda, os filtros e as sessões de cada conta por repositório, com o gráfico e o uso na linha de cada conta, e boleto vencido escolhida; à direita, em cima, a sessão boleto vencido, com a pasta do worktree, esperando você, a conta 1, há quanto tempo mudou, o modelo, o esforço e os tokens, com quantos deles foram dos subagentes, e o que ela espera de você, aprovar o push da branch com a correção; embaixo, o painel do Claude Code dela, aberto dentro do deck, com Tab entra e Esc fecha na borda](split-agents.png)

## A lista e a barra ao lado dela

A lista está sempre lá: cada sessão numa linha, sob a conta e o repositório dela, com o estado, o
nome, o que ela pergunta ou faz e há quanto tempo e, com espaço, o modelo, o esforço, os tokens e
os PRs. De 120 x 30 para cima, ela pode ganhar uma barra à direita, com os detalhes da seleção em
cima e, embaixo, o Claude Code dela, ou nada:

- **O Claude Code** da sessão escolhida (`c`), que acompanha a seleção. Os detalhes em cima dizem
  o que a linha deixa de fora: a pasta do worktree, o estado, a conta e há quanto tempo a sessão
  mudou, o modelo, o esforço e os tokens, com quantos deles foram dos subagentes, o que ela espera
  de você ou está fazendo, e os PRs.
- **Nada**, como o deck abre: a lista sozinha, como num painel do tmux ao lado do vitals e do
  Claude Code, e em qualquer tamanho abaixo de 120 x 30. Onde o que a sessão pergunta ou faz não
  cabe ao lado do nome, vai para a linha de baixo, e o `d` mostra os detalhes embaixo da lista. O
  `Enter` abre a sessão no lugar da lista, e o `Ctrl+Z` traz a lista de volta.

O deck olha o tamanho a cada quadro: aumentar o painel do tmux (`prefix z`) traz a barra, e voltar
a tira, sem perder a seleção nem a sessão aberta. `?` mostra as teclas com e sem ela.

O `c` (**Mostrar** ou **Esconder o Claude Code ao lado da lista**, no `Ctrl+D`,
`app:toggleClaude`) põe e tira o Claude Code da barra, e a escolha fica salva: o deck abre sem ele
até o primeiro `c`. Esconder fecha a sessão que estava aberta ao lado (ela segue rodando), e
nenhuma abre sozinha: quem não quer o Claude Code dentro do deck não fica com um `claude attach`
aberto, só o que abrir com `Enter`, até o `Esc`. É o que o antigo `deck --mini` fazia, agora sem
passar nada.

## Agents: todas as sessões de todas as contas

A aba `1` junta numa tela as contas do Claude Code (`~/.claude`, `~/.claude-2`, `~/.claude-3`…) e
as do Antigravity / `agy` (`~/.gemini/antigravity-cli`, `~/.gemini/antigravity-cli-*` ou
`$ANTIGRAVITY_APP_DATA_DIR`), com os limites e todas as sessões de cada uma.

![A aba agents num terminal de 140 x 36: em cima, um cartão por conta, ana@acme.dev, ana@acme.ai e ana@acme.io, cada um na cor dela, com a organização, o plano, o gráfico das últimas 5 horas do limite de 5 horas e o dos últimos 7 dias do da semana, com quanto falta para cada um zerar, e as sessões por estado, e a de mais folga marcada; embaixo, a linha de filtros e as sessões de cada conta por repositório, billing, agents e portal: o nome, o que ela pergunta ou faz e, à direita, o modelo, o esforço, os tokens, os PRs em que ela trabalhou e há quanto tempo mudou](agents.png)

![A aba agents com contas do Claude Code e do agy / Gemini juntas, num terminal de 140 x 36: os cartões conta 1 e agy ficam no alto com os limites de 5 horas e da semana; abaixo, as sessões ficam unificadas por repositório sem coluna extra, com o prefixo colorido agy antes do nome das sessões Gemini (neon 4, carbon 4), esforço, tokens e PRs](agents-agy.png)

- **Um cartão por conta**, na cor dela: quem está logado, o plano, quanto foi do limite de 5 horas
  e do da semana, com quanto falta para zerar, um gráfico de cada um (as últimas 5 horas e os
  últimos 7 dias) e as sessões por estado. O de mais folga diz `mais folga`. Onde os cartões não
  cabem lado a lado, e com a barra ao lado da lista, o uso vai na linha de cada conta. O `l` troca
  onde os limites ficam: nos cartões, na linha de cada conta, ou em lugar nenhum, e a escolha fica
  salva.

  <img src="agents-small.png" width="48%" alt="A aba agents num painel de 60 x 30, onde os cartões não cabem: os limites na linha de cada conta, 5h e 7d com o gráfico e quanto foi, ao lado de quem está logado e do plano; os filtros em duas linhas, e cada sessão com o que ela faz cortado antes de há quanto tempo mudou">

- **As sessões por conta e por repositório**, cada repositório numa linha com a pasta e o nome
  dele. O `g` junta as contas: as sessões ficam só por pasta, cada uma com o número da conta na
  cor dela (a coluna `conta`), e a escolha fica salva. Na ordem em que você as deixar: `Shift+↑` e
  `Shift+↓` trocam a sessão escolhida de lugar com a de cima ou a de baixo, só dentro do
  repositório dela, e a ordem fica salva, como no `claude agents`. Uma sessão nova entra por
  último, e só você muda a ordem: nenhuma sessão troca de lugar quando o estado dela muda.

  ![A aba agents com as contas juntas, pelo g: as sessões só por pasta, agents, billing e portal, cada uma com o número da conta na cor dela antes do nome, e Redesign Agendamento, da conta 3, escolhida](agents-together.png)

- **Seções, dentro do repositório.** O `Shift+→` (ou o `Ctrl+→`) põe a sessão na seção logo
  acima dela no repositório, ou, sem ela, na logo abaixo; sem seção ao lado, cria uma ali, com a
  sessão dentro, e o nome da seção vira um campo na linha dela: `Enter` dá o nome, e `Esc` deixa
  `nova seção`. O `n` cria uma seção só com a sessão, onde ela está, mesmo ao lado de outra. A
  seção fica no lugar da primeira sessão dela, com as sessões embaixo, recuadas. O `Shift+←` (ou
  o `Ctrl+←`) tira a sessão da seção: a primeira sai para cima dela, as outras para baixo, e a
  seção que fica sem sessão sai. O `Shift+↑↓` ordena as sessões dentro da seção, e, fora dela,
  passa uma sessão por cima de uma seção inteira. As seções ficam salvas em
  `~/.config/deck/sections`, como os grupos.

  A linha da seção, e a do grupo, também é escolhida com `↑↓`. Nela, o `Ctrl+R` dá outro nome à
  seção, ali mesmo, e o `Enter` a recolhe: as sessões saem da lista, e a linha diz quantas são e
  quantas esperam você (`▸ Agenda  2 sessões  ◆ 1 esperando você`). O `Enter` de novo a abre, e
  uma sessão que entra numa seção recolhida a abre também. O que está recolhido fica salvo em
  `~/.config/deck/closed`. O `Shift+↑↓` na linha move a seção inteira, com as sessões dela, como
  move uma sessão: ela troca de lugar com a linha de cima ou de baixo no repositório, uma sessão
  solta ou outra seção, recolhida ou não. Na linha de um grupo, ele troca de lugar com o grupo de
  cima ou de baixo, e a ordem dos grupos fica salva.

  ![A aba agents com a seção Boletos movida com Shift+↓ para baixo do relatório noturno, no billing da conta 1: a linha dela escolhida, com o fix boleto duplicado e o boleto vencido recuados embaixo, e o rodapé com ⏎ recolher, Shift+↑↓ ordenar e Ctrl+R renomear](section-move.png)

  ![A aba agents num terminal de 140 x 36 com dois grupos no alto da lista, um embaixo do outro: ▾ Release 2.14 aberto, com BI Perf da conta 3 e o auto-reviewer da conta 2, e ▸ Conciliação recolhido, que diz 1 sessão; uma linha em branco e as contas; na conta 1, no repositório billing, a linha da seção Boletos escolhida, com o fix boleto duplicado e o boleto vencido recuados embaixo dela, antes do relatório noturno; no portal da conta 3, a seção Agenda recolhida, que diz 2 sessões e ◆ 1 esperando você; e o rodapé com ⏎ recolher e Ctrl+R renomear](agents-groups.png)

  ![A mesma aba com o Ctrl+R na linha da seção Boletos: o nome virou um campo sublinhado, Boletos do banco, com o cursor no fim, e o rodapé diz Nomeando «Boletos» · Enter dá o nome · Esc o mantém](section-naming.png)

- **Grupos, no alto da lista, antes das contas.** O `Ctrl+↑` promove a seção da sessão a grupo:
  ela sai do repositório e vai para o alto, e um grupo junta sessões de qualquer conta e de
  qualquer repositório, cada uma com o número da conta na cor dela. Os grupos ficam um embaixo do
  outro, com a setinha das seções (`▾` aberto, `▸` recolhido), e uma linha em branco os separa
  das contas. O `Ctrl+↓` devolve o grupo aos repositórios, como seção. O `m` numa sessão (**Pôr a
  sessão num grupo**, no `Ctrl+P`) abre a lista dos grupos sob a linha dela, com quantas sessões
  cada um tem, e `sem grupo`. Digitar filtra os grupos e, quando o nome não é de nenhum, oferece
  `novo grupo «nome»`: o `Enter` cria o grupo com a sessão dentro. O `Shift+←` tira a sessão do
  grupo, de volta ao repositório. No grupo, o `Shift+↑↓` a ordena, e os filtros valem como no
  resto da lista. Os grupos ficam salvos em `~/.config/deck/groups`, cada nome numa linha e as
  sessões dele embaixo, com recuo, na ordem em que foram criados; o grupo que fica sem sessão sai.

  <img src="group-menu.png" width="48%" alt="A lista dos grupos aberta sob a sessão relatório noturno: digite para filtrar, 3 de 3, Release 2.14 com 2 sessões, Conciliação com 1 e sem grupo, aceso e marcado com ✓, na conta e no repositório dela">
  <img src="group-new.png" width="48%" alt="A mesma lista com Hotfix boleto digitado: 1 de 4, só novo grupo «Hotfix boleto», aceso, que o Enter cria com a sessão dentro">

- **O que cada sessão é**, numa linha: o estado (◆ esperando você, ⠸ trabalhando, ◷ shell
  rodando, ● ociosa, ✗ encerrada), o nome, o que ela pergunta ou faz e há quanto tempo. Com
  espaço, o modelo e o esforço com que ela respondeu por último (`opus 5.5`, `high`), os tokens (o
  total, os dos subagentes dela junto), os PRs em que ela trabalhou (`PR #4174 +1`: o que mais
  pede um olhar seu, revisado, CI falhando, rascunho, aprovado, aberto ou com o CI rodando,
  mesclado, fechado, e quantos mais, que os detalhes listam; na primeira cor que vale: roxo
  mesclado, apagado fechado sem merge, amarelo revisado e esperando você agir, verde aprovado,
  vermelho com a CI falhando, amarelo com o CI ainda rodando, azul-escuro em review, cinza
  rascunho, azul aberto) e a pasta do worktree vêm à direita; o `p` abre todos os PRs dela, e o
  `P` os mostra num modal ([os PRs de uma sessão](#os-prs-de-uma-sessão)). Ao lado do Claude
  Code, eles ficam nos detalhes. **Editar as colunas das sessões**, no `Ctrl+P`, liga e desliga
  cada uma com o espaço, o tempo também, e as ordena com `Shift+↑↓`; a escolha fica salva. A linha
  `à direita, na borda` divide o menu: as colunas acima dela ficam logo depois do nome, e as de
  baixo, presas à borda direita; o `Shift+↑↓` passa uma coluna de um lado para o outro. Sem o que
  ela faz, as da esquerda ficam ao lado do nome. A coluna `conta` aparece com as contas juntas e
  nos grupos. Num painel estreito, saem primeiro a pasta, os tokens, o esforço, o modelo e o PR;
  sem a barra ao lado, o que ela faz vai para a linha de baixo. Uma coluna que nenhuma sessão
  preenche não aparece.

  ![O menu Colunas das sessões sobre a aba agents: a conta (1), com as contas juntas, o nome da sessão, que fica sempre, o que pergunta ou faz, a linha à direita, na borda, e embaixo dela o modelo, o esforço (high), os tokens, o PR, a pasta do worktree (fix-login), desligada, e há quanto tempo mudou (5m), sempre no fim; embaixo, espaço liga · Shift+↑↓ move de lugar e de lado · Esc fecha](columns-menu.png)

  Uma sessão que trabalha com um shell rodando ao lado está trabalhando. Uma cujo turno acabou com
  um shell rodando em background está ◷ com shell rodando, em azul, e não conta entre as que
  trabalham; passada meia hora assim, o ◷ fica vermelho, para você ver se o shell travou ou ficou
  esquecido.
- **Filtros**, numa linha sobre a lista, cada um numa caixinha que acende quando está ligado:
  **só as que esperam você**, **esconder ociosas e paradas** (fica salvo), **esconder as do leme**
  ([abaixo](#as-sessões-do-leme)), **o período**, uma
  faixa com `tudo`, `hoje` e `semana`, as que mudaram nas últimas 24 horas ou 7 dias (o `h` passa
  pelos três, e fica salvo), **só as de uma conta**, uma faixa com `todas` e o número de cada conta
  na cor do cartão dela, e, no fim da linha, a busca pelo nome ou pela PR: `Ctrl+K` (ou `/`) filtra
  as sessões enquanto você digita, pelo nome ou pelo número de uma PR em que ela trabalhou
  (`PR #100`, `#100` ou `100`), `Enter` mantém e `Esc` limpa. A linha diz quantas sessões ficaram
  de fora, e o `Esc` volta um passo: a busca, a conta, e só então sai. Num painel estreito, os
  nomes encurtam e os filtros seguem nas linhas de baixo: nenhum some.

  ![A aba agents com o Ctrl+K e #4171 digitado na busca: só BI Perf, da conta 3, no portal, que trabalhou nesse PR, e embaixo 7 sessões fora dos filtros](search.png)

- **Cada sessão abre na própria conta.** `Enter` abre dentro do deck o `claude attach` de uma
  sessão do Claude Code (com o `CLAUDE_CONFIG_DIR` da conta dela) ou o
  `agy --server --conversation <id>` de uma sessão do `agy` (com o `ANTIGRAVITY_APP_DATA_DIR`
  quando diferente do padrão), como na
  [sessão dentro do deck](#o-claude-code-da-sessão-dentro-do-deck): `Ctrl+Z` volta para a lista,
  `Tab` volta para a sessão e `Esc` a recolhe. O deck garante que o servidor compartilhado local do
  `agy` (`agy server start`) esteja ativo e conecta as conversas com `--server`, para que os turnos
  em andamento continuem rodando em segundo plano mesmo ao trocar de conversa, fechar ou reiniciar
  o deck (como no Claude Code; só o `Ctrl+X` arquiva/encerra). Quando há contas do Claude Code e do
  `agy` na mesma máquina, a lista abre unificada por repositório com o prefixo colorido `agy `
  inline antes do nome das sessões Gemini, sem ocupar uma coluna extra; o `g` continua alternando o
  agrupamento por conta. Na linha de uma conta (ou clicando no cartão dela), o `Enter` abre o
  `claude agents` ou o `agy --server agentview`. Com o painel ao lado da lista, a sessão escolhida
  aparece ao lado, com os detalhes em cima e o terminal dela embaixo, acompanhando a seleção.
- **Criar uma sessão nova** (`espaço`), como o `claude agents` começa uma: uma caixa no lugar do
  rodapé para escrever o pedido, que quebra entre palavras onde a caixa acaba, como no Claude Code
  (`Alt+Enter`, ou `Shift+Enter`, quebra a linha, e `↑↓` anda entre elas), e, embaixo, onde e como
  ela roda: a pasta, a conta, o modelo e o esforço, que o `Tab` percorre, como as setas `↑↓` fora
  do pedido. A pasta, a conta, o modelo e o esforço são selects: com um aceso, `←→` trocam o valor
  e o `espaço`, ou começar a digitar, abre a lista por cima da tela, saindo do valor para cima. Na
  lista, digitar filtra pelo que as opções dizem, `↑↓` (e `PgUp` `PgDn`) andam, `Enter` fica com a
  acesa, `Tab` fica com ela e segue para a próxima escolha, `Esc` apaga o que foi digitado e depois
  fecha sem mudar nada, e o clique escolhe; no alto dela, quantas opções o filtro deixa, e a atual
  marcada com ✓. A pasta lista os repositórios das sessões (a da escolhida primeiro) e os outros
  repositórios git nas mesmas pastas que eles, como todos de `~/code`. A conta vem em `auto`, a de
  mais folga: a que ainda pode gastar mais até o fim do dia, às 19h, com 5 pontos a menos por
  sessão trabalhando nela. É o livre no 5 horas, mais o quanto do 5 horas seguinte cabe entre ele
  zerar e as 19h: um inteiro no da manhã, que zera às 14h, e quase nada num que zera às 18h59; o da
  tarde é tudo o que sobra do dia. A semana limita isso em pontos do 5 horas, que gasta uns 15%
  dela quando enche: a 90% ela ainda cabe 66 pontos, a 95%, 33. E o 5 horas seguinte só conta o
  que a semana aguenta por dia até zerar: uma a 55% que zera em 5 dias dá 61 pontos por dia, e uma
  a 0% que zera em 6 dá o 5 horas inteiro. Vem também um palpite simples de se cabe; o esforço vem
  no padrão do Claude Code, ou `low` a `max`. `Enter` a começa em background (`claude --bg
  --model`, e `--effort` quando escolhido), na conta e na pasta escolhidas, e `Esc` desiste.
  `Ctrl+S` fecha a caixa e guarda o pedido, com a pasta, a conta, o modelo e o esforço: o rodapé
  diz `espaço pedido guardado`, e o `espaço` a abre de novo como estava, enquanto o deck estiver
  aberto. As teclas da caixa ficam na borda de baixo dela. O modelo, o esforço e a conta ficam
  salvos: a próxima sessão começa com os da última, também depois de reabrir o deck (a conta
  escolhida, ou `auto`, em `~/.config/deck/account`). A caixa só sai quando a sessão começa: se o
  Claude Code a recusa, como numa pasta em que ele ainda não confia, o pedido fica nela, e embaixo
  dela o que rodar antes do `Enter` de novo.

  ![A caixa de nova sessão com a pasta acesa e a lista dela por cima da tela, saindo do valor da pasta para cima, sobre a caixa: digite para filtrar, 6 de 6, /home/ana/code/portal acesa e marcada com ✓, depois billing, agents, legal, app e o repositório vizinho vitals; embaixo, a pasta, a conta auto → 1 ana@acme.dev, que cabe, o modelo opus e o esforço xhigh, cada um com ▾](new-session.png)

  Ao escolher uma conta do `agy`, o select de modelo muda automaticamente para os modelos Gemini
  (`gemini-4-neon`, `gemini-4-carbon`, `gemini-4-hydrogen`, `gemini-helium`,
  `gemini-pro-orchestrator-neon` e `gemini-pro-orchestrator`), com o padrão salvo à parte em
  `~/.config/deck/agy-session`, e o `Enter` inicia `agy -p <pedido> --model ...` (e `--effort`
  quando escolhido) na pasta selecionada.

  ![A caixa de nova sessão com uma conta do agy escolhida e a lista de modelos Gemini aberta por cima da tela: gemini-4-neon marcada com ✓, seguida de gemini-4-carbon, gemini-4-hydrogen, gemini-helium, gemini-pro-orchestrator-neon e gemini-pro-orchestrator](new-session-agy.png)

  ![A caixa de nova sessão recusada numa pasta em que o Claude Code ainda não confia: o pedido Adicione um filtro na agenda continua nela; embaixo, pasta /home/ana/code/legal, conta 2 ana@acme.ai, que pode não caber, e o aviso de rodar cd ~/code/legal && CLAUDE_CONFIG_DIR=~/.claude-2 claude, aceitar e dar enter de novo](new-session-untrusted.png)

  ![A aba agents depois do Ctrl+S: a caixa fechou, e o rodapé diz Space guardado e pedido guardado: espaço o abre de novo](new-session-kept.png)

- **Renomear** (`Ctrl+R`), como no `claude agents`: o nome vira um campo na própria linha da
  sessão, com o cursor no fim, e o rodapé diz `Renomeando «nome» · Enter renomeia · Esc cancela`.
  No Claude Code, o `Enter` dá o novo nome com o `/rename` digitado no `claude attach` dela (o
  aberto ao lado da lista, ou um só para isso, que sai em seguida), na conta dela; no `agy`, envia
  `UpdateConversation` ao daemon local (ou atualiza `annotations/<id>.pbtxt` quando o daemon não
  está aberto). A sessão segue, mesmo trabalhando. Uma sessão interativa do Claude Code aberta num
  terminal se renomeia lá, com `/rename`.

  O deck só digita no prompt vazio do Claude Code. Se a tela da sessão mostra um menu (um pedido de
  permissão, uma pergunta com opções, o menu do limite) ou um texto escrito e não enviado, ele não
  digita nem uma letra, e o rodapé diz `não digitei nada em <sessão>`. Vale para o **Renomear** e
  para o **Retomar**: responda lá e tente de novo. Num menu, um número sozinho já escolhe a opção.

  E só diz que renomeou ou retomou depois de ver na tela da sessão que o Claude Code recebeu a
  linha. Se não vê em 5 s (a máquina travada, por exemplo), o rodapé diz `digitei em <sessão>, mas
  não consegui confirmar: confira a sessão`. O deck não digita de novo
  sozinho, porque a linha ainda pode chegar, e um segundo `continue` iria para a conversa.

  ![A aba agents com Ctrl+R na sessão Redesign Agendamento: o nome virou um campo sublinhado na própria linha, Redesign da agenda, com o cursor depois de da, e o rodapé diz Renomeando «Redesign Agendamento» · Enter renomeia · Esc cancela](rename.png)

- **Avisos no canto.** O que pede você aparece num canto, em qualquer aba, e o terminal toca o
  sino:
  - **Uma sessão que começa a esperar você**, em roxo, com a pergunta.
  - **Um PR que recebeu revisão**, em amarelo, a cor do PR para você responder: alguém pediu
    mudanças ou comentou, e ninguém foi chamado a revisar de novo. Diz o título, quem revisou e se
    pediu mudanças. Um PR já revisado quando o deck abre não avisa.

  O aviso não some com o tempo: fica até você abri-lo (`Ctrl+O`: a sessão no deck, o PR no
  navegador), dispensá-lo (`Esc`) ou ele deixar de valer (a sessão respondida, o PR chamado a
  revisar de novo, mesclado ou fechado). Com mais de um, aparece o mais novo e o rodapé dele diz
  quantos há atrás; o `Esc` passa para o seguinte. O `Enter` continua sendo da lista.

  <img src="notice-waiting.png" width="48%" alt="A aba agents com o aviso de uma sessão que começa a esperar você no canto, em roxo: ◆ espera você, Redesign Agendamento · conta 3, Posso apagar o componente antigo?, e embaixo Ctrl+O abre · Esc dispensa">
  <img src="notice-review.png" width="48%" alt="A aba agents com o aviso de PR revisado no canto, em amarelo: ↩ revisão no PR, Paginação na lista de faturas do BI · portal#4186, mudanças pedidas, e embaixo Ctrl+O abre · Esc dispensa · mais 1 aviso">

- **Retomar.** Uma sessão parada no limite da conta mostra `⏸`, quando o limite zera e o cartão
  diz quantas pararam. **Retomar**, no `Ctrl+P`, a retoma na hora, se o limite já zerou, ou agenda
  a retomada para quando ele zerar, enquanto o deck estiver aberto; de novo, desagenda. No Claude
  Code, retomar digita `continue` num `claude attach` da própria sessão, como você faria, e sai (e
  uma sessão parada por outro motivo volta com `claude respawn`); no `agy`, roda
  `agy --conversation <id> -p continue` na pasta da conversa. Ela segue a mesma sessão, com a
  conversa, o modelo e o esforço dela, sem outra ao lado. Na hora marcada, a retomada só segue se a
  sessão ainda está parada no limite; senão o rodapé diz que não retomou.
- **As mesmas sessões do agent view.** As de cada conta são as que o `claude agents` dela lista:
  todas as de background que ele guarda, rodando, paradas, terminadas ou que falharam, por mais
  antigas que sejam (as encerradas com ✗, e o cartão da conta as conta). As que terminaram mas
  ainda têm trabalho em andamento, um cron que as traz de volta, um comando rodando no terminal
  delas, uma mensagem na fila ou um monitor, aparecem ociosas, não encerradas. As reservas que o
  Claude Code deixa abertas para o próximo `claude --bg`, com o id no lugar do nome, não são
  sessões e não aparecem, como no `claude agents`. Uma parada que perguntou algo continua entre as
  que esperam você. As sessões interativas, abertas num terminal, não aparecem, como no
  `claude agents`: ficam no terminal delas.
- **Nada passa de uma conta para outra.** O deck nunca troca uma sessão de conta: o `auto` só
  sugere onde começar a próxima, e você decide.

Os filtros de só as que esperam você, de esconder as ociosas e de uma conta, **Editar as colunas
das sessões** e **Retomar** estão no `Ctrl+P` e não trazem tecla: dê a deles no `Tab` do `Ctrl+P`,
ou com `deck keys` ([teclas](#teclas)).

O uso vem do mesmo endereço que o `/usage` do Claude Code pergunta, com o login de cada conta, e
só enquanto a aba agents está aberta: um deck que nunca a mostra não pergunta nada com o login
de ninguém. O deck nunca grava o login, e o token vai ao `curl` pela entrada padrão, nunca na linha
de comando que o `ps` mostra. O Claude Code só renova o token quando volta a falar com a API: numa
conta parada, como quando o deck abre junto com a máquina e nenhum Claude está aberto, o token fica
vencido. Aí o deck roda o `claude auth status` naquela conta, que renova o login como uma sessão
renovaria, com a trava do próprio Claude Code, e não manda mensagem nenhuma, então não gasta nada
do limite. Se nem assim o token renova (a rede ainda não subiu, o login caiu), a conta diz `login
não renovado` e o deck tenta de novo a cada minuto. Sem resposta, a aba mostra o último uso que o
Claude Code salvou, em cinza quando tem mais de 10 minutos. As leituras da última semana ficam em `~/.config/deck/usage`, uma por linha, com a
pasta e o e-mail da conta, e o gráfico abre com as do login de agora, com um ponto onde nenhum deck
estava com a aba aberta.

### As sessões do leme

Quem usa o app leme vê o deck encher das sessões que ele abre, e por isso elas vêm escondidas: os
trabalhos dele, de nome `leme · …`, e as conversas, que rodam numa pasta dentro da pasta de dados
dele (`$XDG_DATA_HOME/leme`, ou `~/.local/share/leme`). Um agente seu chamado `leme: …`, mexendo no
código do leme, fica na lista. Escondidas, elas não entram nas contagens de estado nem avisam, que o
leme já avisa no app dele, e a revisão de um PR em que só elas trabalharam também não; a caixinha **esconder N do leme**, que só aparece quando há alguma, diz
quantas são, e o `L` mostra ou esconde, e fica salvo. A busca (`Ctrl+K`) acha uma mesmo escondida.

![A aba agents com três sessões do leme escondidas: a caixinha esconder 3 do leme, acesa, com a tecla L antes, e na lista a sessão leme: botão de voltar](leme-after.png)

### Os PRs de uma sessão

O `P` abre num modal os PRs da sessão escolhida. Uma linha por PR, pelo número, o mais velho
primeiro, com o estado nos nomes do GitHub (`✓ merged`, `★ approved`, `✗ CI failing`,
`↻ CI running`, `↩ reviewed`, `◐ in review`, `◌ draft`, `✕ closed`, `● open`) e na cor da lista,
o PR, o título, os checks (✓ passou, ✗ falhou, ⧗ roda), a revisão, o tamanho e quem abriu e quando
mudou. Embaixo, o escolhido inteiro: o título, a branch e a base, e o nome dos checks que falharam.

![O modal PRs da sessão BI Perf · 7 sobre a aba agents, num terminal de 140 x 36: uma tabela com as colunas estado, PR, título, checks, revisão, tamanho e quem, pelo número; portal#4162 closed apagado, portal#4171 merged em roxo, portal#4174 CI failing em vermelho e escolhido, portal#4180 CI running em amarelo, um rascunho com os 8 checks rodando, portal#4183 approved em verde, mesmo com um check que falhou, portal#4186 reviewed em amarelo, com mudanças pedidas e a vez de quem abriu, e portal#4189 in review em azul-escuro, com a revisão pendente; embaixo, o portal#4174 inteiro, com perf/bi-4 → main, ✗ run_tests falhou, @ana e atualizado há 2h; e os botões ↑↓ escolher, ⏎ abrir, t abrir todos, r atualizar e Esc fechar](prs.png)

O `Enter`, ou um clique na linha, abre o PR escolhido; o `t` abre todos; o `r` pergunta ao GitHub
de novo, na hora; o `Esc`, ou um clique fora, fecha. Num terminal estreito, saem da tabela o quem,
o tamanho, a revisão e os checks, nessa ordem, antes de o título ficar curto demais.

### Matar e trazer de volta

**Matar** (`agent:stop`, `Ctrl+X` duas vezes, como no `claude agents`) mata a sessão escolhida e a
tira da lista. O primeiro `Ctrl+X` só pergunta, no rodapé (`Ctrl+X de novo para matar «nome» e
tirá-lo da lista`); o segundo, em até 3 s e com a mesma sessão escolhida, mata. Qualquer outra
tecla desiste, e escolher **Matar** no `Ctrl+P` é o primeiro. A operação roda fora do desenho da
tela.

No Claude Code, a sessão, rodando ou já encerrada, sai pelo `claude rm`, na conta dela, como no
`Ctrl+X` do `claude agents`: ele encerra o processo, se ainda houver um, e apaga a sessão e o
worktree dela. Num worktree com commits que não subiram, o Claude Code recusa, e o rodapé mostra o
que ele disse: nada é descartado. No `agy`, com um daemon ativo, o `Ctrl+X` arquiva a conversa via
`UpdateConversation` (e o `X` a desarquiva na hora); sem daemon ativo, remove com
`agy conversations clean --yes <id>`. Uma conversa apagada do `agy`, pelo deck ou fora dele, sai da
lista e do `X`: o que fica dela no disco é só o transcript.

**Trazer de volta** (`agent:recover`, `X`) abre a lista das sessões que o `Ctrl+X` matou, a última
primeiro, com o nome, o repositório, a conta e há quanto tempo morreu; embaixo, a pasta, o modelo e
o esforço da escolhida. `Enter`, ou o botão **⏎ trazer de volta**, roda
`claude --bg --resume <sessão>` na conta e na pasta dela, com o mesmo modelo e esforço: a sessão
volta ao `claude agents` com o mesmo id e a conversa inteira, porque o `claude rm` apaga a sessão e
o worktree, mas não o transcript. Ela volta sem pedido nenhum, esperando você, que abre com `Enter`
e diz o que fazer; o worktree, se sumiu, se recria da branch, que o `claude rm` não apaga. Uma pasta
que não existe mais dá lugar à mais próxima que ficou. O deck guarda as 50 últimas em
`~/.config/deck/killed`, um JSON por linha; uma sessão só entra lá quando o `Ctrl+X` deu certo, e
sai quando volta.

![O modal Mortos pelo Ctrl+X · 4 sobre a aba agents: nota fiscal duplicada há 4m no billing da conta 1, BI índices das views há 52m no portal da conta 3, escolhida, portal do cliente há 3h e revisar o PR #4162 há 1d; embaixo, a pasta, o modelo e o esforço da escolhida, /home/ana/code/portal · claude-sonnet-5-5 · medium, e ↑↓ escolher, ⏎ trazer de volta e Esc fechar](killed.png)

## Vitals: a máquina numa aba

A aba `2` é o [vitals](https://github.com/victorlcampos/vitals) de verdade, rodando dentro do deck
como o Claude Code de uma sessão: CPU, memória, swap, discos e quanto dos limites do Claude Code e
do Codex você já usou, no tema que você escolheu nele. Ele abre na primeira vez que a aba aparece e
segue medindo atrás das outras abas, para os gráficos, até o deck fechar. As teclas ficam com o
deck, então o número de cada aba leva a ela; `Enter` ou `Tab` as passa ao vitals (`t` o tema dele,
`g` os gráficos…), e `Ctrl+Z` as devolve. Um `q` dentro dele o fecha, e o `Enter` o abre de novo.
Em cima fica a linha do deck, com quantas sessões esperam você e quantas trabalham.

![A aba vitals numa tela de 150 x 34: em cima, a linha do deck com as abas, vitals acesa, e quantas sessões esperam você, trabalham e têm um shell rodando; no meio, onde o vitals desenha a tela dele; embaixo, ⏎ entrar no vitals e, à direita, Ctrl+K buscar, Ctrl+P comandos, Ctrl+D deck e ? ajuda](vitals.png)

Sem o vitals no `PATH`, a aba aparece apagada, e o `2` pergunta se você quer instalá-lo, com uma
foto dele, de números inventados. O `y` roda
`cargo install --locked --git https://github.com/victorlcampos/vitals --rev 83daf18f4092e33fcc21c836c485b51c781438eb`,
que é o vitals 0.2.0, preso pelo commit, porque uma tag pode mudar de lugar. O deck não trava
enquanto isso: quando termina, a aba acende e abre, e se não deu, o rodapé diz o erro do cargo.
Outra tecla fecha a pergunta, e uma instalação em andamento segue.

![A aba agents numa tela de 150 x 34 com a aba vitals apagada na linha de cima e, no meio, a pergunta: o que o vitals mostra, uma foto dele com CPU, memória, swap, discos e os limites do Claude e do Codex, e embaixo «O vitals não está instalado. Instalar?», com y instala com cargo install e outra tecla fecha](vitals-offer.png)

## ttyd: o deck no navegador de outro computador (beta)

A aba ttyd abre o deck deste computador no navegador de outro, sem SSH. Ela vem desligada: ligue-a
no `Ctrl+D`, em Abas, e ela ganha um número na linha de cima.

![O modal de abas numa tela de 118 x 30, com a linha ttyd escolhida e riscada, desligada, e à direita: Beta: liga e desliga o ttyd, que abre o deck no navegador de outro computador, pelo Tailscale. Só no deck deste computador, não no que o navegador abre.](tabs-ttyd.png)

A aba só liga e desliga o [ttyd](https://github.com/tsl0922/ttyd), que mostra um programa do
terminal numa página da web. O `Enter` grava um serviço do usuário no systemd, na pasta do deck, e o
liga. Esse serviço roda o ttyd, que não abre porta nenhuma: escuta num socket Unix (um arquivo no
lugar da porta), numa pasta que só o seu usuário abre. Ele abre um deck novo para cada página que
se conecta, com as mesmas sessões, grupos e configurações, porque o deck guarda tudo em disco.
Fechar a página fecha só o deck dela. O serviço segue ligado quando o deck que o ligou fecha, e volta
sozinho depois que o computador reinicia, quando você entra na sua conta.

![A aba ttyd desligada numa tela de 118 x 30: ● desligado, ttyd · beta, e ⏎ liga o ttyd, e o deck abre no navegador de outro computador, pelo Tailscale. Não há senha: alcança a página quem as regras de acesso da sua tailnet deixarem, e quem tem conta neste computador; embaixo, ⏎ ligar o ttyd](ttyd.png)

Se o computador tem o [Tailscale](https://tailscale.com), o `Enter` também publica a página, com
HTTPS, na porta 8443 da sua tailnet (a sua rede do Tailscale), e a aba mostra o endereço. No outro
computador, entre no Tailscale e abra esse endereço. Abra-o como aplicativo, pelo ícone de instalar
da barra do Chrome, para atalhos como `Ctrl+K` e `Ctrl+P` irem ao deck, e não ao navegador. Sem o
Tailscale, não há endereço para abrir.

**Quem alcança a página.** Ela não pede senha, e quem a abre usa o seu terminal, porque o deck cria
abas que rodam comandos. Numa tailnet só sua, alcançam a página os seus aparelhos. **Numa tailnet
com mais pessoas, alcança a página quem as regras de acesso dela permitirem**, não só você. Quem tem
conta neste computador também a alcança, pelo mesmo endereço. Ligue a aba só se confia em todos
eles. Um site aberto num navegador não consegue digitar no deck: o ttyd só aceita conexões de
páginas do próprio endereço.

![A aba ttyd ligada: ● ligado e o endereço https://ana-desktop.tail1a2b3c.ts.net:8443, e Abra esse endereço no navegador do outro computador, com o aviso de que não há senha e de quem alcança a página; embaixo, ⏎ desligar o ttyd](ttyd-on.png)

O `Enter` de novo desliga o serviço e tira a página do Tailscale. Se o Tailscale não responder, o
deck diz que a página pode seguir publicada: confira com `tailscale serve status`. O deck que o
navegador abre não tem a aba ttyd, porque desligá-la de lá fecharia a própria página.

Quem ligou a aba numa versão anterior segue com o serviço antigo, numa porta sem senha
(`127.0.0.1:7681`), até desligar e ligar de novo. A aba avisa.

Precisa do ttyd no `PATH` (no Ubuntu, `sudo apt install ttyd`) e, no Linux, do systemd. O pacote do
Ubuntu liga, ao instalar, um serviço próprio na porta 7681, com uma tela de login. A aba não usa
esse serviço; se ele não tem outro uso, desligue-o com `sudo systemctl disable --now ttyd`.

**No Windows**, instale o ttyd com `winget install tsl0922.ttyd` e abra o deck num terminal novo,
que já o acha no `PATH`. O `Enter` liga e desliga do mesmo jeito, sem pedir administrador, com estas
diferenças:

- No lugar do serviço do systemd, o deck cria no Agendador de Tarefas a tarefa `deck-ttyd`, que roda
  o ttyd sem janela e o liga de novo quando você entra no Windows. Com o computador ligado e ninguém
  logado, a página não abre.
- O Tailscale não publica um socket Unix no Windows, então o ttyd escuta na porta 7681, só neste
  computador (`127.0.0.1`), e recusa quem não traz a identificação que o Tailscale põe em cada
  pedido. Um site aberto num navegador daqui não consegue forjá-la; um programa daqui consegue. Um
  aparelho com tag na tailnet não tem essa identificação, e a página o recusa.
- Se outro programa já usa a porta 7681, ou a 8443 do Tailscale, o deck avisa e não mexe nele.
- Se o ttyd não subir, o motivo fica em `deck-ttyd.log`, na pasta do deck.

![A aba ttyd no Windows, desligada, numa tela de 118 x 30: ● desligado, ttyd · beta, e ⏎ liga o ttyd, e o deck abre no navegador de outro computador, pelo Tailscale; ele segue ligado quando o deck fecha, e volta quando você entra no Windows; embaixo, ⏎ ligar o ttyd](ttyd-windows.png)

**Quando o Tailscale recusa.** Publicar um socket pede mais do Tailscale do que publicar uma porta,
e ele pode recusar mesmo ao operador dele. O ttyd fica ligado, e a aba mostra o comando, que você
roda uma vez, noutro terminal:

```sh
sudo tailscale serve --bg --tls-terminated-tcp=8443 unix:$XDG_RUNTIME_DIR/deck-ttyd/ttyd.sock
```

Depois, saia da aba e volte: ela mostra o endereço. A publicação continua depois de reiniciar o
computador. Desligar a aba a tira, então ligar de novo pede o comando outra vez. O deck nunca roda
`sudo`.

![A aba ttyd ligada sem publicação: O ttyd está ligado, mas o Tailscale não publica a página, e embaixo o comando sudo tailscale serve, com o caminho do socket; no rodapé, ⏎ desligar o ttyd](ttyd-publish.png)

**Os seus outros sites no `tailscale serve`.** O Tailscale confere a configuração inteira a cada
mudança. Com a página do deck publicada, mudar qualquer outro site com `tailscale serve` ou
`tailscale funnel` pode pedir `sudo` também. Desligar a aba não pede quando os outros sites são de
porta comum; se o Tailscale recusar, o deck mostra o comando para tirar a página.

Os certificados HTTPS precisam estar ligados na tailnet (no painel do Tailscale, em DNS).

## Suas abas: um comando do terminal numa aba

As abas são módulos: cada uma liga e desliga, as do deck também, e qualquer comando do terminal
vira uma aba, que roda dentro do deck como o vitals: o `htop`, o `lazygit`, um `watch kubectl get
pods`, um `tail -f` de um log. Tudo se faz num modal só, **Abas**, com as teclas ou com o mouse: o
`+` depois das abas, na linha de cima, o abre já numa aba nova, e **Abas: criar, ligar e desligar,
editar e ordenar**, no `Ctrl+D` (`app:tabs`), na aba que está aberta. Cada botão do modal traz a
tecla dele ao lado, e tudo nele se faz também sem o mouse.

<img src="tabs.png" width="48%" alt="O modal Abas sobre a aba agents, grande mas não da tela toda: em cima, a linha de cima como vai ficar, 1 agents, 2 pods e 3 logs; à esquerda, as abas na ordem, pods escolhida com ● comando e o vitals riscado, desligada; à direita, pods: o interruptor ligada aceso, Nome pods, Comando watch -n 5 kubectl get pods, rodando há 12m, também quando você está em outra aba, o botão p parar agora, o que ela mostra agora com a saída do watch, e os botões com a tecla de cada um: ⇧↑ subir, ⇧↓ descer, ⏎ editar e x tirar">
<img src="tabs-new.png" width="48%" alt="O mesmo modal numa aba nova: + nova aba escolhida; à direita, Nome vazio com a dica o do programa, se ficar vazio, Comando lazygit com o cursor, a explicação de que qualquer comando do terminal roda pelo sh -c, e os botões ⏎ salvar e Esc cancelar">

- **A linha de cima como vai ficar**, no alto do modal, muda a cada coisa que você faz nele.
- **A lista**, à esquerda: todas as abas na ordem, as desligadas riscadas e sem número, e por
  último **+ nova aba**. `↑` `↓`, a rodinha ou um clique escolhem a linha.
- **O formulário da aba escolhida**, à direita:
  - **Ligada ou desligada**, um interruptor (ou o espaço, na lista). Uma aba desligada sai da
    linha de cima e não roda nem gasta nada: a sua e o vitals fecham o terminal, e o **agents**
    desligado não lê as sessões nem o uso das contas, e não avisa de quem passa a esperar você.
    Uma aba fica sempre ligada.
  - **Nome e Comando**, em campos separados, numa aba sua: **editar**, `Enter` ou um clique num
    campo os escrevem, `Tab` troca de campo, **salvar** (`Enter`) guarda e roda o comando novo no
    lugar do outro, e `Esc` desiste. Sem nome, a aba tem o do programa (`htop`). Um nome que outra
    aba já tem, o modal diz e espera outro.
  - **O que ela está fazendo**, e o que ela mostra agora, a tela do terminal dela.
  - **Os botões** `↑ subir` e `↓ descer` (ou `Shift+↑↓`), que trocam a aba com a vizinha, as do
    deck também, com o número junto, e **tirar a aba**, numa aba sua, que pergunta antes.
- **Ligada, ela segue rodando atrás das outras**, como o vitals sempre fez para os gráficos. O
  modal diz há quanto tempo, com um `●` na lista, e tem o botão **parar agora** (`p`). Parada, ela
  roda de novo quando você volta a ela.
- **Rodar**, como o vitals: o comando abre na primeira vez que a aba aparece, pelo `sh -c`, na
  pasta em que o deck abriu. `Enter` ou `Tab` lhe passam as teclas, e `Ctrl+Z` as devolve. Quando
  ele termina, o rodapé diz, e o `Enter` o roda de novo. Do `1` ao `9`, cada aba ligada tem o seu
  número; da décima em diante, o clique.

<img src="tab.png" alt="O deck numa tela de 150 x 34 com a aba pods aberta, entre agents e vitals: na linha de cima, 1 agents, 2 pods, acesa, 3 vitals e o +; no meio, o watch -n 5 kubectl get pods rodando, com os pods do portal, do billing, da agenda, do redis e do postgres, um deles em CrashLoopBackOff; embaixo, ⏎ entrar no pods">

A ordem, as suas abas e as desligadas ficam em `~/.config/deck/tabs`, uma por linha, que você
também edita: as do deck pelo nome (`agents`, `vitals`), as suas como `nome: comando`, ou só o
comando, e um `-` antes das desligadas. Uma aba do deck que o arquivo não lista vem no fim, ligada.
Com mais de um deck aberto, a aba que você cria, liga, desliga, move ou tira num deles muda nos
outros em até 2 s.

```
agents
pods: watch -n 5 kubectl get pods
vitals
-htop
```

## Navegar: `Ctrl+K` busca, `Ctrl+P` e `Ctrl+D` comandos

Como no Obsidian, três teclas levam a tudo, com a barra ao lado da lista ou sem ela:

- **`Ctrl+K` busca** as sessões, pelo nome ou pelo número de uma PR em que ela trabalhou. Na aba
  agents, filtra a lista enquanto você digita; de outra aba, leva à agents com a busca aberta.
  `Enter` mantém o filtro e `Esc` o limpa ([os filtros](#agents-todas-as-sessões-de-todas-as-contas)).
- **`Ctrl+P` lista os comandos da aba aberta**, do que está escolhido nela, com a tecla de cada
  um à direita, quando tem: na aba agents, abrir a sessão ou o `claude agents` da conta, criar uma
  sessão, os filtros, as contas juntas, os limites, as colunas, retomar, os PRs, matar, renomear,
  os grupos e as seções, e trazer de volta uma sessão morta; na vitals e nas suas abas, entrar
  nela. Digite para filtrar e `Enter` faz o comando. `Tab` num deles dá a ele a tecla que você
  apertar em seguida ([teclas](#teclas)).
- **`Ctrl+D` lista os comandos do deck**, os mesmos em qualquer aba: as configurações, voltar à
  sessão aberta ou fechá-la, ir para outra aba, as abas, a busca, o Claude Code ao lado da lista e
  os detalhes (na aba agents), atualizar o deck sozinho, o `agy` no deck, o tema, atualizar as
  sessões, a ajuda e sair. Filtra, faz e dá tecla como o `Ctrl+P`. Com uma das listas aberta, a
  tecla da outra a troca por ela, e o rodapé diz qual é.

![O Ctrl+D aberto na aba agents: Comandos do deck, com as configurações, ir para a aba vitals, as abas, buscar sessões pelo nome ou pela PR, mostrar o Claude Code ao lado da lista, mostrar o painel de detalhes, não atualizar o deck sozinho, tirar o agy (Gemini) do deck, trocar o tema, atualizar as sessões, a ajuda e sair, cada um com a tecla dele à direita, e no rodapé Ctrl+P os da aba](deck-commands.png)

O rodapé mostra as teclas numa caixinha cada: à esquerda as da seleção, as que mais se usam com
ela (o `Enter`, a sessão nova, ordenar, retomar, o PR, renomear, o grupo, as colunas, os detalhes,
o tema, atualizar e matar); à direita as do deck, `c` o Claude Code ao lado da lista, `Ctrl+K`
busca, `Ctrl+P` comandos, `Ctrl+D` os do deck e `?` ajuda. Cada tecla tem uma prioridade, e onde
falta largura, sai uma por vez, a de menor prioridade; as configurações (`,`) ficam só no
`Ctrl+D`. Mover, sair e o número de cada aba funcionam sem o rodapé dizer, e a ajuda (`?`) tem
todas. Com o Claude Code ao lado, à esquerda fica só o `Enter` e o caminho de volta. Dentro do
Claude Code de uma sessão, `Ctrl+K`, `Ctrl+P` e `Ctrl+D` são dele.

![A ajuda na aba agents num painel de 93 x 25: Teclas · agents; à esquerda, as teclas do deck, ↑↓ jk, ⏎, Esc, Tab, Ctrl+Z, Ctrl+C e 1 2 as abas, e os comandos do deck, Ctrl+P, Ctrl+D, Ctrl+K /, ?, q, r, a vírgula, t e d; à direita, os da aba, c, p, P, Shift+↑↓, Space, Ctrl+X, X, Ctrl+R, L, h, g, l, m, Shift+→, Shift+←, n, Ctrl+↑, Ctrl+↓ e Ctrl+O; embaixo, Ctrl+P lista os comandos da aba, e Ctrl+D os do deck; Tab num deles define a tecla](help.png)

As imagens são o próprio deck, no tema Tokyo Night, com dados de demonstração. Cada estado tem a
sua cor: roxo para quem espera você, verde para quem trabalha, azul para o shell rodando, amarelo
para quem está ocioso, e apagado para a sessão encerrada.

## O Claude Code da sessão, dentro do deck

`Enter` na linha de uma sessão abre o Claude Code dela dentro do próprio deck. Não é uma imitação:
é o `claude attach` da sessão, na conta do Claude Code certa, rodando num terminal só dele dentro do
deck (um pseudo-terminal, com um emulador de terminal que desenha a tela dele no painel), como uma
página num iframe. A lista continua viva ao lado, atualizando a cada 2 s.

- **Ao lado da lista, o painel acompanha a seleção.** Quando ela para 0,3 s numa sessão que o deck
  abre, o Claude Code dela aparece à direita, sem as teclas, que continuam na lista; `Enter` ou
  `Tab` entram nele. Ao sair da linha, ele fecha na hora, e o painel diz o que está escolhido.
  Passar pela lista com `j` e `k` não abre um `claude attach` por linha: só um fica aberto, o da
  linha onde a seleção parou.
- **As teclas são dele** enquanto a moldura está acesa: `Esc`, `Ctrl+C`, `Shift+Tab`, `←` (a lista
  de agentes do próprio Claude Code) e colar um texto inteiro com várias linhas (enviado via
  *bracketed paste*, também no Windows, para que quebras de linha não enviem a mensagem antes da
  hora). O mouse sobre ele também vai para ele, como num terminal.
- **`Ctrl+Z` volta ao deck**, como sai de um `claude attach` em qualquer terminal; `Ctrl+]`
  também. A sessão continua aberta: à direita, com o Claude Code ao lado da lista, ou atrás da
  lista, sem ele. `Tab`, ou um clique nela, volta para ela.
- **`Esc` fecha a sessão**, o primeiro passo de volta. Só o `claude attach` termina: a sessão segue
  rodando em background, como quando você sai dele em outro terminal. Ao lado da lista, ela fica
  fechada até a seleção mudar de linha; sem a barra, `Enter` em outra sessão troca uma pela outra.
- **Quando o `claude attach` termina**, porque a sessão parou, o painel fecha e o rodapé diz por
  quê. Uma sessão interativa, que está no terminal onde foi aberta, não tem `claude attach`: o
  painel e o rodapé dizem isso.

Num painel pequeno a sessão ocupa tudo entre a linha de cima e o rodapé:

<img src="mini-agent.png" width="70%" alt="O deck num painel de 93 x 25, do tamanho de um painel do tmux, com o painel do Claude Code da sessão boleto vencido no lugar da lista; em cima, as abas e quantas sessões esperam você, trabalham e têm um shell rodando, e embaixo, Ctrl+Z volta ao deck">

## Instalar

No Linux x86_64, o deck vem pronto da última release:

```sh
mkdir -p ~/.local/bin
curl -fL https://github.com/Casadororo/deck/releases/latest/download/deck-x86_64-linux -o ~/.local/bin/deck && chmod +x ~/.local/bin/deck
```

A pasta `~/.local/bin` precisa estar no PATH: no
Ubuntu, o `~/.profile` a põe lá quando ela existe, a partir do próximo login. O deck pronto é
compilado no Ubuntu 22.04 e roda em todo Linux com glibc 2.34 ou mais nova (Ubuntu 22.04+, Debian
12+). Dali em diante ele se atualiza sozinho ([Atualizar](#atualizar)).

No Windows x86_64, também, pelo PowerShell, com a pasta `%USERPROFILE%\.local\bin` no PATH:

```powershell
$bin = "$HOME\.local\bin"; mkdir -Force $bin | Out-Null
curl.exe -fL https://github.com/Casadororo/deck/releases/latest/download/deck-x86_64-windows.exe -o "$bin\deck.exe"
```

Em outro sistema, ou para compilar você mesmo, o cargo instala do código:

```sh
cargo install --git https://github.com/Casadororo/deck --locked
deck update
```

Precisa do Rust 1.88 ou mais novo ([rustup.rs](https://rustup.rs)). Feito para Linux; no macOS
roda confiando no arquivo da sessão para saber se ela está viva.

O `cargo install` compila a `main`, que diz a versão do último PR que subiu o `Cargo.toml`. As
merges seguintes saem em tags fora dela ([Publicar uma versão](#publicar-uma-versão)), e por isso
o `deck update` logo depois instala a versão publicada mais nova.

### Atualizar

```sh
deck update           # instala por cima deste deck a versão mais nova
deck update --check   # só diz se há uma mais nova
deck --version        # a versão deste deck
```

Cada merge na `main` publica uma versão ([Publicar uma versão](#publicar-uma-versão)): uma tag
`vX.Y.Z` e, minutos depois, uma release do GitHub com o deck pronto para Linux e Windows x86_64. O
deck baixa a release das páginas públicas dela com o `curl` da máquina, sem login:

- **No Linux e no Windows x86_64, com o `curl`**, a versão mais nova é a da última release (a tag para onde o
  GitHub manda o `releases/latest`). O `deck update` baixa o `deck-x86_64-linux`, ou o
  `deck-x86_64-windows.exe`, numa pasta ao lado do deck e confere o SHA-256 com o `.sha256` da release. Uma versão só
  aparece quando a release dela já tem o deck pronto.
- **Em outro sistema, sem o `curl` ou sem rede até o GitHub**, a versão mais nova é a tag `vX.Y.Z` mais
  alta do repositório, sem contar as pré-versões (`v1.0.0-rc.1`), e o `git ls-remote` lê as tags
  sem baixar nada. O `deck update` a compila com o git e o cargo desta máquina, pelo mesmo acesso
  do `cargo install` de [Instalar](#instalar), em uns 30 s, numa pasta ao lado do deck. No lugar
  do SHA-256 da release, quem confere é o git, que traz o commit da tag, e o cargo, que com
  `--locked` confere cada dependência com o SHA-256 do `Cargo.lock`.
- **Quando o deck da release não roda aqui**, como numa glibc anterior à 2.34 (Ubuntu 20.04), o
  `deck update` diz o porquê, com a linha do erro, e compila a mesma versão com o cargo.

Nos dois caminhos, o deck novo só entra no lugar do que está rodando depois de dizer, no
`--version`, a versão nova. A troca é um rename só: se algo falhar no meio, o deck fica como
estava, e os decks já abertos seguem na versão antiga até fechar. `$DECK_REPO` troca o repositório
e faz o `deck update` compilar dele: o https, um fork ou uma cópia local (`file:///...`); o padrão
é `https://github.com/Casadororo/deck.git`.

O Windows não deixa gravar por cima de um programa aberto. Nele, o deck antigo é antes renomeado
para `.deck-update-<número>.old`, na mesma pasta, e volta se o novo não puder entrar. A atualização
seguinte apaga os que nenhum deck aberto usa mais.

O download e a compilação usam pastas ao lado do deck (`.deck-update-<número>.download` e
`.deck-update-<número>.build`). Elas são criadas na hora, só para o seu usuário, e apagadas no fim.
Um `Ctrl+C` ou uma queda no meio pode deixar uma delas para trás. Ela não impede a próxima
atualização, e você pode apagá-la. Se o deck não conseguir apagar uma sobra com o nome que vai usar,
ele avisa e não muda nada.

O deck aberto também se atualiza sozinho, como o Claude Code. De hora em hora, contada entre todos
os decks abertos, ele roda em segundo plano o `deck update --quiet`: o mesmo `deck update`, sem
perguntar nada e, quando compila, com o cargo na prioridade mais baixa (`nice`, ou a classe ociosa no Windows). O git não pede
senha, e o git não pede a frase da chave SSH: sem a chave no ssh-agent, a compilação não
acontece. Tudo o que ele diz vai para `~/.config/deck/update.log`, nada para a tela, e ele termina
mesmo que você feche o deck no meio. Com o deck novo no lugar, o rodapé avisa
(`deck 0.2.47 instalado: reabra o deck para usar`), e o próximo deck aberto já é o novo.

Se atualiza sozinho o deck da release, como o de [Instalar](#instalar), e o que o cargo compilou do
repositório que ele mesmo baixou: o do `cargo install --git` e o de todo `deck update` que compila.
Quem já tem o deck só precisa de um `deck update` para ele se atualizar sozinho dali em diante. O
deck de um `cargo install --path .`, compilado de um clone, não se atualiza: ele diz a versão da
`main`, menor que todas as tags, e seria trocado pela publicada na primeira vez que abrisse. O deck
aberto também só troca o executável que ele mesmo é: se outro deck ou um `cargo install` o trocou
antes, ele para de conferir.

Para desligar, o `Ctrl+D` tem «Não atualizar o deck sozinho» (`app:toggleAutoUpdate`), e o mesmo
comando liga de novo. A escolha fica gravada em `~/.config/deck/autoupdate` e vale para todos os
decks abertos, que releem o arquivo antes de cada conferência.

## Usar

```sh
deck                                          # todas as contas do Claude Code e do agy
deck --claude-dir ~/.claude-2                 # só esta do Claude Code (repetível)
deck --agy-dir ~/.gemini/antigravity-cli      # só esta do agy / Gemini (repetível; --gemini-dir)
deck --theme "tokyo night"                    # e fica salvo; veja --list-themes
deck --links terminal                         # onde abrir os links, e fica salvo
deck --print                                  # uma tela em texto e sai ($COLUMNS x $LINES)
deck --svg tela.svg                           # a mesma tela em SVG, com as cores do tema
deck keys                                     # cada comando e as teclas dele
deck update                                   # a versão mais nova
```

Rode `deck --help` para todas as opções.

### Sem o agy

Quem tem o `agy` instalado e não quer vê-lo no deck o tira com o `Ctrl+D`: «Tirar o agy (Gemini) do
deck» (`app:toggleAgy`), e o mesmo comando o traz de volta. O deck passa a ler só as contas do Claude
Code, sem chamar o `agy`, a partir da próxima vez que abrir. A escolha fica gravada em
`~/.config/deck/agy`. Nada do `agy` é apagado, e um `--agy-dir` na linha de comando ainda lê a pasta
que você passar.

### Teclas

O deck vem com as teclas de andar pela tela, que são dele, e uma tecla para quase todo comando.
O `Ctrl+P` lista os comandos da aba com a tecla de cada um, o `Ctrl+D` os do deck, e você troca
qualquer uma, na aba em que o comando existe.

| Tecla | Ação |
| --- | --- |
| `↑` `↓` ou `j` `k` | Mover (`Home` e `End` vão ao início e ao fim, e `G` também ao fim; `PgUp` e `PgDn`, de 10 em 10) |
| `1` `2` … | A aba: os [agents](#agents-todas-as-sessões-de-todas-as-contas) de todas as contas do Claude Code, o [vitals](#vitals-a-máquina-numa-aba), que sem ele instalado pergunta se você quer instalá-lo, e depois [as suas](#suas-abas-um-comando-do-terminal-numa-aba), na ordem da linha de cima. A aba fica salva para a próxima vez, e a busca leva à agents |
| `Enter` | Abrir: na aba agents, a sessão, na conta dela, e entrar nela (com o Claude Code ao lado da lista, ela já abre sozinha quando a seleção para na linha: [a sessão dentro do deck](#o-claude-code-da-sessão-dentro-do-deck)), o `claude agents` da conta na linha dela, ou recolher e abrir uma seção ou um grupo; na vitals e nas suas abas, entrar nelas |
| `Esc` | Um passo de volta: fecha a sessão aberta (ela segue rodando), o aviso, a busca, a conta; sem eles, sai |
| `Tab` | Voltar à sessão aberta; na vitals e nas suas abas, entrar nelas |
| `Ctrl+Z` ou `Ctrl+]` | Dentro da sessão, do vitals ou de uma aba sua: voltar ao deck, com ela ainda aberta. As outras teclas são todas dela |
| `Ctrl+C` | Sair |
| `Ctrl+P` | Os comandos da seleção na aba, com a tecla de cada um, se tem; `Tab` dá uma ao escolhido |
| `Ctrl+D` | Os comandos do deck, os mesmos em todas as abas: as abas, os painéis, o tema, as configurações; `Tab` dá uma tecla ao escolhido |
| `Ctrl+K` ou `/` | Buscar as sessões pelo nome ou pela PR ([navegar](#navegar-ctrlk-busca-ctrlp-e-ctrld-comandos)) |
| `?` | As teclas da aba: as do deck e as dos comandos que têm uma nela; qualquer tecla fecha |
| `q` | Sair |
| `Shift+↑` `Shift+↓` | Na aba agents, a sessão no repositório dela; na linha de uma seção, ela inteira, e na de um grupo, ele entre os grupos |
| `Ctrl+O` | Abrir o aviso do canto, em qualquer aba: a sessão que espera você, ou o PR revisado no navegador |
| `c` | O Claude Code na barra ao lado da lista, ou a lista sozinha |

As de `Ctrl+P` em diante são de comandos, e você pode trocá-las como as outras; os outros comandos
têm a tecla deles na tabela mais abaixo. As teclas do deck, as setas, `Enter`, `Esc`, `Tab`,
`Ctrl+C` e os números das abas, não vão para comando nenhum.

**Escrever, como no Claude Code.** Nas caixas de texto do deck (o pedido da sessão nova, o nome de
uma sessão, de uma seção ou de um grupo), o cursor vai a qualquer lugar: as setas andam um
caractere e, com `Alt` ou `Ctrl`, uma palavra; `Ctrl+A` e `Ctrl+E` (ou `Home` e `End`) vão ao
começo e ao fim da linha; `Alt+Backspace` ou `Ctrl+W` apagam a palavra antes do cursor, e `Ctrl+U`
e `Ctrl+K`, o resto da linha antes e depois dele. Nas buscas, `Alt+Backspace` e `Ctrl+W` também
apagam a última palavra.

**O mouse também.** Um clique numa aba da linha de cima a mostra, e numa tecla do rodapé faz o que
ela diz. Numa linha da lista, uma conta, uma sessão, uma seção ou um grupo, o clique a escolhe, e
outro clique na já escolhida a abre, como o `Enter`. O cartão de uma conta a escolhe, e os filtros
respondem ao clique: só as que esperam você, esconder as ociosas e as do leme, a conta (ou todas) e
a busca. No
`Ctrl+P` e no `Ctrl+D`, o clique escolhe o comando e outro o faz; um clique fora dele o fecha. A
roda move a seleção. Sobre o Claude Code da sessão, o mouse é dele, e um clique ali lhe dá as
teclas.

**Cada aba tem os seus comandos, e as suas teclas.** Os contextos do Claude Code são as abas do
deck: uma tecla de `Global` vale em todas, e uma de `Agents` ou de `Vitals`, só nessa aba, por cima
da global. Cada comando existe nas abas em que faz sentido: os da sessão (matar, renomear, os PRs,
os filtros, os grupos, as seções, criar uma sessão), o painel de detalhes e o Claude Code ao lado
da lista só em agents; e os do deck todo (`app:`), como o tema e a busca, em todas. As suas abas
não têm contexto: valem nelas as teclas de `Global`. Uma tecla global de um comando que não existe
na aba não faz nada ali. Assim a mesma tecla pode fazer uma coisa em cada aba: com o arquivo do
exemplo abaixo, `x` mata a sessão em agents e troca o tema na vitals.

**Dar uma tecla a um comando.** São três jeitos, e todos gravam no mesmo arquivo:

- **No deck:** `Ctrl+P`, ou `Ctrl+D` para um do deck, escolha o comando e aperte `Tab`: a linha
  dele diz `aperte a tecla`, com a lista aberta, e a tecla seguinte passa a ser dele ali mesmo, à
  direita da linha. `Backspace` no lugar da tecla deixa o comando sem nenhuma, e `Esc` deixa como
  estava; a lista continua aberta para o próximo. Um comando do deck todo (`app:`) ganha a tecla em
  todas as abas; os outros, só na aba em que você está. A tecla que já fazia outra coisa ali passa
  a fazer só esta, e o rodapé diz qual era.
- **No terminal:** `deck keys` lista cada ação, a tecla que ela tem em cada aba e a que vem no
  deck. `deck keys shift+l agents:limits` dá uma tecla (as `app:` vão para `Global`; as outras,
  para a aba onde existem, ou para a que você disser: `deck keys x agent:stop agents`), e
  `deck keys q null` tira uma.
- **No arquivo:** `~/.config/deck/keybindings.json` (ou `$XDG_CONFIG_HOME/deck/`), no formato do
  `~/.claude/keybindings.json` do Claude Code, que um agente já sabe editar. Peça ao Claude Code,
  até ao que está aberto dentro do deck, "no deck, L troca onde ficam os limites das contas": ele
  roda `deck keys`, vê as ações e as abas, e grava.

```json
{
  "bindings": [
    {
      "context": "Global",
      "bindings": { "t": "app:theme", "q": null }
    },
    {
      "context": "Agents",
      "bindings": { "x": "agent:stop", "shift+l": "agents:limits" }
    },
    {
      "context": "Vitals",
      "bindings": { "x": "app:theme" }
    }
  ]
}
```

As teclas se escrevem como no Claude Code: `ctrl+k`, `alt+enter`, `shift+up`, `f5`, `space`; uma
letra maiúscula é a mesma com `shift` (`L` é `shift+l`), e um caractere que já é com Shift vale
como é (`?`). Não há sequência de teclas (`ctrl+k ctrl+s`). Como no Claude Code, a tecla que você
dá a uma ação soma às que ela tinha, e `null` tira uma: em `Global`, de todas as abas; no contexto
de uma aba, só dela. Os decks abertos releem o arquivo a cada 2 s: a tecla que o agente gravou
vale em seguida, sem reabrir o deck. O que o deck não entende no arquivo, uma ação que não existe,
uma que não é da aba do contexto ou uma tecla dele, ele diz no rodapé e no `deck keys`, e o resto
do arquivo continua valendo.

| Ação | O que faz | Abas | Teclas que o deck traz |
| --- | --- | --- | --- |
| `app:commands` | Os comandos da aba aberta, da seleção (o `Ctrl+P`) | todas | `ctrl+p` |
| `app:deckCommands` | Os comandos do deck (o `Ctrl+D`) | todas | `ctrl+d` |
| `app:search` | Buscar as sessões pelo nome ou pela PR; de outra aba, leva à agents | todas | `ctrl+k`, `/` |
| `app:help` | Ver as teclas da aba | todas | `?` |
| `app:exit` | Sair do deck | todas | `q` |
| `app:refresh` | Atualizar as sessões agora (sozinho, o disco a cada 2 s) | todas | `r` |
| `app:settings` | Configurações: [onde abrir os links](#onde-abrir-os-links) | todas | `,` |
| `app:theme` | Tema de cores | todas | `t` |
| `app:toggleDetails` | Mostrar ou esconder o painel de detalhes, sem a barra ao lado da lista; a escolha fica salva | agents | `d` |
| `app:toggleClaude` | O Claude Code na barra ao lado da lista, ou a lista sozinha; a escolha fica salva | agents | `c` |
| `app:toggleAutoUpdate` | O deck se atualizar sozinho, de hora em hora, ou só com `deck update`; a escolha fica salva | todas |  |
| `app:toggleAgy` | [O `agy` no deck](#sem-o-agy), ou só as contas do Claude Code; a escolha fica salva | todas |  |
| `app:new` | Criar uma sessão nova | agents | `space` |
| `app:openNotice` | Abrir o aviso do canto: a sessão que espera você, ou o PR revisado | todas | `ctrl+o` |
| `app:tabs` | [As abas](#suas-abas-um-comando-do-terminal-numa-aba): criar uma com um comando do terminal, ligar e desligar, editar, ordenar e tirar | todas |  |
| `agent:openPr` | Abrir os PRs da sessão | agents | `p` |
| `agent:prs` | Ver num modal os PRs da sessão: o estado, o título, os checks, a revisão, o tamanho, quem e quando de cada um | agents | `P` |
| `agent:moveUp` | Subir a sessão no repositório dela; na linha de uma seção, ela inteira, e na de um grupo, ele entre os grupos | agents | `shift+up` |
| `agent:moveDown` | Descer a sessão no repositório dela; na linha de uma seção, ela inteira, e na de um grupo, ele entre os grupos | agents | `shift+down` |
| `agent:stop` | Matar a sessão e tirá-la do `claude agents`, com o worktree (`claude rm`): duas vezes seguidas, como no `claude agents` | agents | `ctrl+x` |
| `agent:recover` | Ver as sessões mortas pelo `Ctrl+X` e trazer uma de volta, com a conversa (`claude --bg --resume`) | agents | `X` |
| `agent:rename` | Renomear a sessão na própria linha, com o `/rename` do Claude Code; na linha de uma seção ou de um grupo, dar outro nome a ele | agents | `ctrl+r` |
| `agents:filterWaiting` | Só as sessões que esperam você; de novo, todas | agents |  |
| `agents:filterQuiet` | Esconder as sessões ociosas e paradas; a escolha fica salva | agents |  |
| `agents:filterLeme` | Esconder as sessões do app leme, como vêm; de novo, mostrá-las; a escolha fica salva | agents | `L` |
| `agents:filterAccount` | Só as sessões de uma conta, uma de cada vez, e depois todas | agents |  |
| `agents:filterRecent` | Só as sessões que mudaram hoje (24 h), nesta semana (7 dias), e depois todas; a escolha fica salva | agents | `h` |
| `agents:accounts` | As sessões separadas por conta, ou todas juntas só por pasta, com a conta de cada uma; a escolha fica salva | agents | `g` |
| `agents:limits` | Os limites das contas em cartões, na linha de cada conta ou escondidos; a escolha fica salva | agents | `l` |
| `agents:columns` | As colunas das sessões: quais aparecem e em que ordem | agents |  |
| `agents:resume` | Retomar a sessão parada; a parada no limite, na hora ou quando o limite zerar | agents |  |
| `agents:group` | Pôr a sessão num grupo, no alto da lista: um seu, um novo pelo nome digitado, ou nenhum; a escolha fica salva | agents | `m` |
| `agents:indent` | Pôr a sessão na seção do repositório logo acima ou logo abaixo dela; sem seção ao lado, criar uma ali e pedir o nome dela | agents | `shift+right`, `ctrl+right` |
| `agents:outdent` | Tirar a sessão da seção, ou do grupo, de volta ao repositório | agents | `shift+left`, `ctrl+left` |
| `agents:section` | Criar uma seção só com a sessão, onde ela está, mesmo ao lado de outra | agents | `n` |
| `agents:promote` | Promover a seção a grupo, no alto da lista | agents | `ctrl+up` |
| `agents:demote` | Devolver o grupo aos repositórios, como seção | agents | `ctrl+down` |

<p>
<img src="keys-commands.png" width="48%" alt="O Ctrl+P aberto na sessão boleto vencido, com as teclas que o deck traz: os comandos da aba para a sessão, abrir, criar uma sessão nova com Space, os filtros, o período com h, as contas juntas com g, os limites com l, a conta, as colunas, matar com Ctrl+X, renomear com Ctrl+R, o grupo com m, a seção com Shift+→ e n, e trazer de volta com X; no rodapé, Tab definir tecla e Ctrl+D os do deck">
<img src="keys-binding.png" width="48%" alt="Depois do Tab em Renomear a sessão boleto vencido, com renomear digitado no filtro: o Ctrl+P continua aberto, a linha do comando diz aperte a tecla no lugar da tecla dele, e o rodapé diz Aperte a tecla para «renomear a sessão na própria linha; na linha de uma seção ou de um grupo, ele» · Backspace a deixa sem tecla · Esc cancela">
</p>

Na lista de temas: digite para filtrar, `↑` `↓` para provar, `Enter` para manter e `Esc` para
voltar ao tema de antes.

### Temas

`Terminal` (o padrão) usa as cores do seu terminal. Os outros 50 vêm do
[cerne](https://github.com/victorlcampos/cerne), os mesmos do vitals: Tokyo Night, Dracula, One
Dark, Monokai, Nord, Gruvbox, Solarized, Catppuccin, Rosé Pine, Kanagawa, Everforest, Ayu, GitHub,
VS Code e outros. Terminais que não anunciam cor de 24 bits (`COLORTERM=truecolor`) recebem a cor
mais próxima da paleta de 256.

## De onde vem cada coisa

O disco local e os processos das sessões; com a aba agents aberta, o endereço do uso do Claude
Code, com o login de cada conta; e o GitHub, pelo `gh` da máquina, para o estado dos PRs. O deck
lê as sessões e age nelas pelo próprio `claude` (`claude --bg`, `claude attach`, `claude rm`,
`claude stop`, `claude respawn`) ou `agy`, quando você pede. O que ele grava fora da pasta dele
está em [Estado salvo](#estado-salvo).

- **Sessões.** `<conta>/sessions/<pid>.json` e `<conta>/jobs/<id>/state.json` de cada conta, a cada
  2 s: nome, pasta, estado e o pedido de aprovação de cada sessão, as que o `claude agents` da
  conta lista, só as de background. Uma sessão só conta como viva se o processo ainda é o mesmo
  que gravou o arquivo (mesmo horário de início), porque arquivos sobrevivem a um crash e pids são
  reaproveitados.
- **Sessões do Antigravity (`agy` / Gemini).** O deck lê as pastas de dados do `agy`
  (`$ANTIGRAVITY_APP_DATA_DIR`, `$ANTIGRAVITY_DATA_DIR`, `~/.gemini/antigravity-cli`,
  `~/.gemini/antigravity-cli-*`): conversa ao vivo via RPC HTTP+JSON `ConversationService`
  (`ListConversations`) nos daemons anunciados em `daemon/*.json`, títulos e estado de arquivo em
  `annotations/<id>.pbtxt`, pasta de trabalho e pedidos em `history.jsonl`, e último turno, modelo,
  esforço, perguntas (`ask_question` / aprovações), shells em background, tokens (incluindo
  subagentes ligados por `sender=<id>`) e PRs (`gh pr` / `git push`) em
  `brain/<id>/.system_generated/logs/transcript.jsonl`. Só é sessão a conversa que um daemon lista ou
  que tem o arquivo dela em `conversations/` (`<id>.db`, ou `<id>.pb` no formato antigo), porque o
  `agy conversations clean` apaga o arquivo e deixa o `brain/<id>`. O e-mail e os limites de 5 horas
  e da semana dos modelos Gemini vêm de `agy login --status` e `agy usage --json`, a cada 5 min
  enquanto a aba agents está aberta.
- **Abre na hora.** A primeira tela vem com as sessões, lidas só no fim de cada transcript. A
  leitura inteira deles, para os PRs e os tokens dos subagentes, quase 1 s na primeira vez, roda
  numa thread, e dali em diante cada volta só lê o que foi escrito desde a anterior. O `--print` e
  o `--svg` esperam a leitura inteira.
- **Os PRs de cada sessão.** Os em que ela trabalhou, no transcript dela, na ordem em que começou
  cada um: os que ela criou, editou, comentou, revisou, mesclou, fechou, reabriu ou marcou pronto
  com o `gh pr` (o link ou o `dono/repo#n` que o `gh` responde), e os das branches que ela subiu
  com `git push` (o `To <remote>` e as linhas `<de> -> <branch>` que o `git` responde). A branch
  vira PR com o `gh pr list --head` da máquina, numa thread à parte: os PRs dela que não estavam
  fechados antes do push. Uma branch sem PR é perguntada de novo a cada 5 min enquanto o push tem
  menos de um dia, para o PR aberto depois dele. O PR que ela só leu (`gh pr view`, `diff`,
  `checks`) ou só citou não conta, e um `git push -q`, sem resposta, também não. Não é o link que o
  próprio Claude Code grava (`pr-link`): ele liga a sessão ao PR da branch da pasta em que a sessão
  abriu, para qualquer push, e a branch que recebeu o push pode ser outra, de outro worktree ou
  repositório. Sem o `gh`, ficam os que o `gh pr` respondeu.
- **O uso de cada conta.** `https://api.anthropic.com/api/oauth/usage`, o endereço do `/usage` do
  Claude Code, com o login de `<conta>/.credentials.json`, a cada 5 min enquanto a aba agents está
  aberta (15 min depois de um 429: o endereço aceita poucos pedidos). Sem resposta, fica a última
  leitura, a do deck ou a que o Claude Code salvou no `.claude.json` da conta, a mais nova; com
  mais de 10 min, os números apagam e o cartão diz quando foi lida e por que não veio outra
  (`lido há 25m · muitos pedidos à API`). Sem leitura nenhuma, o cartão diz o motivo e a hora em
  que o deck pergunta de novo. O e-mail e a organização vêm desse `.claude.json` (o de `~/.claude`
  é o `~/.claude.json`), e o plano, do `.credentials.json`.
- **O modelo, o esforço e os tokens de cada sessão.** O modelo e o esforço da última resposta no
  transcript (`message.model` e `effort`), que são os que rodam de fato: o `claude --bg` com
  `opus` ou `opus[1m]` roda o mesmo modelo, e sem `--effort` roda no esforço do Claude Code. Antes
  da primeira resposta, o `--model` e o `--effort` do `respawnFlags`. O `tokens` vem do
  `jobs/<id>/state.json`: são os tokens de saída que o processo da sessão gastou, as respostas dos
  subagentes dela junto: a linha mostra esse total. Os detalhes dizem quantos deles foram dos
  subagentes (`35k (12k de subagentes)`), somando o `output_tokens` de cada resposta nas
  transcrições deles, em `<sessão>/subagents/agent-*.jsonl` ao lado da dela. O Claude Code só
  regrava o `state.json` quando a sessão mesma anda, e um subagente em background escreve antes:
  enquanto isso, o total não fica abaixo do dos subagentes.
- **O estado dos PRs.** O `gh-pr-status-cache.json` de cada conta, onde o próprio Claude Code
  guarda o que viu de cada PR (aberto, rascunho, mesclado, fechado, a revisão e quantos checks
  falharam). Ele só se renova enquanto a sessão trabalha, então o deck também pergunta ao GitHub,
  com o `gh pr view` da máquina, o estado, a revisão e os checks de cada PR que mostra ainda
  aberto, no máximo uma vez a cada 5 min: o PR de uma sessão parada fica roxo quando é mesclado,
  verde quando é aprovado, vermelho quando um check falha, amarelo enquanto um check ainda roda e
  nenhum falhou, e amarelo também quando outra pessoa pediu mudanças ou comentou numa revisão e
  ninguém foi chamado a revisar de novo: a vez é de quem abriu. Fica azul-escuro, em review, quando
  tem a label `review-ok`, alguém foi chamado a revisar e todo mundo que já revisou foi chamado de
  novo: a vez é de quem revisa, de todos eles (o cache não sabe das revisões nem das labels, então
  esses dois só vêm do GitHub). Um check falhou quando terminou em falha, erro, cancelado ou
  estourou o tempo; um check que rodou de novo no mesmo commit vale pela rodada mais nova, como no
  `gh pr checks`, e um job de um run do GitHub Actions que um run mais novo do mesmo workflow
  substituiu não conta: o que o run novo cancelou antes de chegar no mesmo job não falhou. O que o
  GitHub diz vence o cache, menos quando o cache já sabe o PR mesclado ou fechado. Sem o `gh`, fica
  o cache.
- **O que o modal de PRs diz.** O `gh pr view` de cada PR do modal, quando o `P` o abre: o título,
  o estado, cada check (passou, falhou ou ainda roda) e o nome dos que falharam, a revisão, as
  linhas somadas e tiradas, a branch e a base, quem abriu e quando mudou. Até o GitHub responder,
  a linha diz o estado do cache e `lendo no GitHub…`. Cada PR é perguntado no máximo uma vez a
  cada 5 min, 8 de cada vez, e o `r` pergunta de novo na hora.
- **A sessão parada no limite.** O `needs` do `state.json` que começa com `rate limited`, e a hora
  em que o limite zera na última linha do transcript sobre ele (`quotaLimits.resetsAt`).

## Estado salvo

As suas escolhas ficam em `~/.config/deck/` (ou `$XDG_CONFIG_HOME/deck/`), cada uma num arquivo:

- `theme`: o nome do tema, gravado quando você o escolhe com **Trocar o tema de cores** ou com
  `--theme`.
- `tab`: a aba em que o deck abre, `agents`, `vitals` ou uma sua, gravada sempre que um número
  troca de aba. Sem o arquivo, ou com `vitals` e o vitals fora do `PATH`, ele abre na primeira aba
  ligada.
- `tabs`: as abas na ordem da linha de cima, uma por linha, as do deck pelo nome e as suas como
  `nome: comando`, um `-` antes das desligadas ([suas abas](#suas-abas-um-comando-do-terminal-numa-aba)),
  gravadas a cada aba criada, ligada, desligada, editada, movida ou tirada. Os decks abertos o
  releem a cada 2 s.
- `details`: `on` quando o painel de detalhes aparece e `off` quando não, gravado sempre que você o
  mostra ou esconde. Sem o arquivo, ele fica escondido.
- `claude`: `on` quando o Claude Code aparece ao lado da lista e `off` quando não, gravado sempre
  que você o mostra ou esconde. Sem o arquivo, ele fica escondido.
- `autoupdate`: `off` quando o deck não se atualiza sozinho ([Atualizar](#atualizar)) e `on` quando
  se atualiza, gravado pelo comando do `Ctrl+D`. Sem o arquivo, ele se atualiza.
- `agy`: `off` quando o deck não lê as pastas do `agy` ([sem o agy](#sem-o-agy)) e `on` quando lê,
  gravado pelo comando do `Ctrl+D`. Sem o arquivo, ele lê.
- `links`: onde abrir os links, `browser` ou `terminal`, gravado nas **Configurações** ou com
  `--links` ([onde abrir os links](#onde-abrir-os-links)).
- `order`: a ordem em que você deixou as sessões da aba agents, um id por linha, gravada a cada
  `Shift+↑` ou `Shift+↓`.
- `groups` e `sections`: os grupos e as seções da aba agents, cada nome numa linha e os ids das
  sessões dele embaixo, com recuo, na ordem em que foram criados.
- `closed`: as seções e os grupos recolhidos, pelas sessões deles, um id por linha.
- `columns`: as colunas das sessões da aba agents, na ordem, as desligadas depois de um `-`
  (`conta,nome,faz,direita,modelo,esforço,-tokens,pr,-pasta,tempo`), gravadas a cada mudança no
  menu. Uma coluna que o arquivo não tem entra no fim, como o deck a traz.
- `quiet`: `on` quando a aba agents esconde as sessões ociosas e paradas, e `off` quando não.
- `leme`: `off` quando a aba agents mostra as sessões do app leme; sem o arquivo, ou com `on`, elas
  ficam escondidas.
- `together`: `on` quando as sessões de todas as contas ficam juntas, só por pasta, gravado a cada
  `g`.
- `recent`: o período das sessões, `tudo`, `hoje` ou `semana`, gravado a cada `h`.
- `limits`: onde ficam os limites das contas, `cards`, `lines` ou `hidden`, gravado a cada `l`.
- `session`: o modelo e o esforço da sessão nova do Claude Code (`opus xhigh`), gravados a cada
  `←→` neles. Sem o arquivo, `opus` e o padrão do Claude Code.
- `agy-session`: o modelo e o esforço da sessão nova do `agy` (`gemini-4-neon high`), gravados a
  cada `←→` quando uma conta do `agy` está escolhida. Sem o arquivo, `gemini-4-neon` e o padrão
  do `agy`.
- `account`: a conta da sessão nova, pelo número (`2`), ou `auto`, a de mais folga. Sem o arquivo,
  `auto`.
- `killed`: as sessões que o `Ctrl+X` matou, as 50 últimas, um JSON por linha, que o `X` traz de
  volta.
- `keybindings.json`: as teclas que você deu aos comandos, no formato do Claude Code, com um
  contexto por aba, gravadas pelo `Tab` do `Ctrl+P` e do `Ctrl+D`, pelo `deck keys` ou à mão
  ([teclas](#teclas)). Sem o arquivo, só as que o deck traz. Os decks abertos o releem a cada 2 s.
- `deck-ttyd.service`: o serviço do ttyd, gravado pelo `Enter` da [aba ttyd](#ttyd-o-deck-no-navegador-de-outro-computador-beta)
  ao ligá-lo. O systemd do usuário o liga pela pasta do deck, e o `Enter` que o desliga tira essa
  ligação. No Windows, são o `deck-ttyd.cmd`, que a tarefa `deck-ttyd` do Agendador roda, e o
  `deck-ttyd.log`, com os erros do ttyd; o `Enter` que o desliga apaga a tarefa.

Na mesma pasta ficam as leituras do uso das contas (`usage`), a hora em que um deck conferiu a
versão mais nova (`update`) e como foi (`update.log`). No Unix, o deck deixa a pasta aberta só para
o dono (`0700`), também a que já existia; o `~/.config` fica como está.

`--print` e `--svg` mostram o tema, a aba, o painel de detalhes e as teclas gravados, a tela que o
deck abriria, mas não gravam nada na pasta.

Fora dela, o próprio deck só grava:

- o `annotations/<id>.pbtxt` de uma conversa do `agy`, quando você a renomeia, ou a traz de volta
  com o `X`, e nenhum servidor do `agy` responde;
- o próprio executável, que o `deck update` e o deck aberto trocam (o novo é baixado ou compilado
  numa pasta temporária ao lado dele);
- o arquivo que você passa ao `--svg`.

O deck não escreve em nenhum arquivo do Claude Code. Os programas que ele roda por você (`claude`,
`agy`, `tailscale`, `ttyd` e o `cargo`, que instala o vitals e compila uma atualização) gravam os
arquivos deles: o socket do `ttyd` fica numa pasta que o systemd cria em `/run/user/<uid>/`.

## Desenvolvimento

```sh
cargo test
cargo clippy --all-targets -- -D warnings
cargo fmt --check
```

O CI roda os três, e o `shellcheck .github/release.sh`, em todo PR e na `main`, no `ubuntu-latest`
do GitHub, e o `clippy` e os testes também no `windows-latest`. Um PR se abre com o `gh pr create`.

O workflow Audit (`.github/workflows/audit.yml`) passa o `cargo audit` no `Cargo.lock`, atrás dos
avisos do [RustSec](https://rustsec.org). Ele roda no PR e no push para a `main` que mudam o
`Cargo.toml` ou o `Cargo.lock`, e toda segunda. Falha com vulnerabilidade ou aviso `unsound`; os
outros avisos (versão retirada do crates.io, pacote sem manutenção) só aparecem no log. Não é
exigido para o merge: um aviso novo não segura um PR que não mexe em dependência.

As imagens deste manual e do README vêm dos dados de demonstração dos testes: três contas,
ana@acme.dev, ana@acme.ai e ana@acme.io, e as sessões inventadas delas.
`DECK_PICTURES=<pasta> cargo test pictures -- --ignored` faz as da aba agents: a lista em vários
tamanhos, de 45 x 20 a 140 x 36 (`agents-140x36` é a do README), com e sem o painel de detalhes, e
o modal de PRs, os avisos, a sessão nova, as seções, os grupos, as colunas, a busca, o renomear e
as sessões mortas. `DECK_PICTURES=<pasta> cargo test split_pictures -- --ignored` faz as da barra
ao lado da lista (`split-agents-150x34`), da sessão aberta sozinha (`mini-agent-93x25`), da aba
vitals e da pergunta que o oferece, das suas abas e do modal **Abas**, da ajuda e do `Ctrl+P` e do
`Ctrl+D`, e diz o tamanho do painel da sessão em cada uma. As duas gravam cada tela em SVG na
pasta, que o Chrome headless converte em PNG na escala 2; com `--nocapture`, também as imprimem.

O Claude Code delas é de verdade: com `DECK_AGENT=<pasta>`, cada painel mostra o que um
`claude attach` escreveu num terminal daquele tamanho, gravado em `<pasta>/<colunas>x<linhas>`, por
exemplo com `script -q -c "stty rows 23 cols 87; claude attach <id>" /dev/null > <pasta>/87x23`, e
a aba vitals (`vitals-150x34`), o que o vitals escreveu, gravado do mesmo jeito em
`<pasta>/vitals-<colunas>x<linhas>`. Sem ela, os painéis ficam vazios. A pergunta que oferece o
vitals (`vitals-offer-150x34`) tem a foto que o deck guarda em `src/vitals.ans`: a demonstração do
vitals em 60 x 14, no tema Terminal, que o deck pinta com as cores do tema dele.
Para uma foto da sua máquina, há o `deck --svg` (em `COLORTERM=truecolor`). `--print` e `--svg` não
gravam nada, nem o tema de `--theme`: uma foto da tela é uma olhada, não uma mudança.

### Publicar uma versão

Cada merge na `main` publica uma versão sozinha. O workflow Release
(`.github/workflows/release.yml`) tem cinco jobs:

1. **`check`** compila o deck da merge e confere que o `--version` diz a versão do `Cargo.toml`,
   antes de existir tag.
2. **`tag`** roda o `.github/release.sh`, que cria a tag `vX.Y.Z`, a envia ao GitHub e passa a
   versão aos jobs seguintes. Um deck que compila (outro sistema, sem o `curl`) já a instala.
3. **`deck`** compila o deck da tag num contêiner `ubuntu:22.04`, para rodar em todo Linux com
   glibc 2.34 ou mais nova, e sobe o `deck-x86_64-linux` e o `deck-x86_64-linux.sha256` como
   artefato. O `DECK_RELEASE` do build diz ao deck que ele é de release, e que se atualiza sozinho.
4. **`windows`** faz o mesmo no `windows-latest`, com o `deck-x86_64-windows.exe`, que leva o runtime
   do C dentro dele e não pede o Visual C++ instalado.
5. **`publish`** cria a release do GitHub da tag com os arquivos dos dois, e a partir daí o
   `deck update` a baixa.

A trava `release` cobre só o job `tag`: a tag da merge seguinte sai enquanto o deck da anterior
compila.

- **Que versão.** O patch seguinte ao da tag mais alta: `v0.2.0`, `v0.2.1`, `v0.2.2`. Para um minor
  ou um major novo, suba a `version` do `Cargo.toml` e do `Cargo.lock` no PR, e na merge ela vira
  a versão. Só contam as tags `vX.Y.Z`, como no `deck update`: uma pré-versão como `v1.0.0-rc.1`,
  mesmo na merge, não é versão publicada.
- **Onde fica a tag.** Um deck compilado de uma tag diz a versão do `Cargo.toml` dela. Quando o
  `Cargo.toml` da merge já diz a versão nova, a tag vai na própria merge. Senão, vai num commit só
  dela, `chore: Release vX.Y.Z`: a merge com o `Cargo.toml` e o `Cargo.lock` na versão nova. Como a
  `main` só aceita PR, esse commit fica fora dela, preso à tag, e o `Cargo.toml` da `main` continua
  na última versão que um PR escreveu.
- **Conferências.** Antes da tag, o job `check` compila o deck da merge e confere o `--version`, e
  o `release.sh` confere que o `Cargo.toml` diz a versão nova e que o `Cargo.lock` combina com ele.
  Depois da tag, os jobs `deck` e `windows` conferem que o deck compilado diz a versão dela, como o `deck update`
  confere antes da troca; se não disser, a release não sai, e a merge seguinte publica outra
  versão. Nenhum job que grava no repositório compila, porque compilar roda o código das
  dependências. As merges são publicadas uma por vez, e rodar o workflow de novo numa merge que já
  está numa versão não publica nada.

`.github/release.sh --dry-run` diz, sem publicar nada, o que a merge em que você está publicaria.
Antes de escolher, o script busca as tags do `origin`, porque o `git pull` não traz as que ficam
num commit próprio, fora da `main`. Se não conseguir buscar (sem rede, por exemplo), ele avisa e
escolhe entre as tags que o clone já tem. `cargo test --test release` confere, em repositórios de
teste, a escolha da versão e que publicar não compila nada.
`cargo test --test update -- --ignored` roda tudo de verdade: merges num repositório local, o
`release.sh` publicando as versões e o `deck update` instalando a mais nova numa cópia do deck numa
pasta temporária, sem tocar no deck instalado.

## Onde abrir os links

Abra **Configurações** pelo `Ctrl+D` (`app:settings`, ou `,`). Escolha com `↑`/`↓` e pressione
`Enter`: a preferência é aplicada e salva nessa máquina. `Esc` volta.

- **Navegador nesta máquina** (padrão): o PR de uma sessão, ou os PRs dela, abrem direto no
  navegador.
- **Link no terminal**: mostra um link clicável; use Ctrl+clique no terminal para abrir no
  navegador da máquina local, mesmo quando o deck roda remotamente. `↑`/`↓` percorrem os links
  quando há vários PRs; `Esc` volta ao deck.

A preferência fica em `~/.config/deck/links` (ou `$XDG_CONFIG_HOME/deck/links`).
Também pode ser definida por `deck --links terminal` ou `deck --links browser`.
O modo terminal requer suporte a hyperlinks OSC 8 para o rótulo clicável; a URL
completa também é exibida quando cabe na tela.
