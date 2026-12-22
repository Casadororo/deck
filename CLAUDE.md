# deck

## Trabalhe num worktree, nunca na pasta principal

Várias sessões do Claude Code mexem no deck ao mesmo tempo. A pasta principal do repositório (o
clone) é de quem trabalha nela à mão: nenhuma sessão troca de branch nela, nem
deixa mudança nela. Duas sessões na mesma pasta trocam a branch uma da outra, e uma branch nova
nasce em cima dos commits da outra.

- **Toda tarefa começa num worktree próprio**, dentro do repositório, em
  `<clone>/.claude/worktrees/<assunto>`, a partir da `origin/main` atualizada:

  ```sh
  git -C <clone> fetch origin main
  git -C <clone> worktree add -b <tipo>/<assunto> <clone>/.claude/worktrees/<assunto> origin/main
  ```

  Nunca na pasta temporária da sessão nem ao lado do clone: é por esse caminho que o deck e o
  `claude agents` mostram a sessão no repositório dela, e a pasta temporária some com a sessão. O git
  ignora a pasta pelo `.git/info/exclude`, e cada clone tem o seu: se `git -C <clone> check-ignore
  -q .claude/worktrees/x` falhar, acrescente nele a linha `**/.claude/worktrees/`.

  Editar, `cargo test`, os prints, commit, push e `cargo install --path .`, tudo roda dentro dele.
- **Uma branch nasce da `origin/main`**, nunca do `HEAD` de uma pasta: ele pode estar na branch de
  outra sessão, com commits que não são seus. Antes do PR, `git log origin/main..HEAD` mostra só os
  seus.
- **O PR se abre com `gh pr create`**, em inglês ou português, com o print de cada tela que mudou
  (`.claude/rules/prints.md`). O CI roda `cargo fmt --check`, o `clippy` sem avisos e os testes.
- **Um agente novo se abre de dentro do worktree dele**: crie o worktree e rode `claude --bg --name
  "deck: <assunto>" "<briefing>"` com ele como pasta atual, para a sessão aparecer no deck.
- **O que não é seu fica como está.** Antes de `checkout`, `stash`, `reset` ou `clean` em qualquer
  pasta, confira `git status` e `git worktree list`; mudança de outra sessão não se guarda, não se
  descarta e não entra no seu commit.
- **Terminada a tarefa** (o PR mesclado ou fechado), tire o worktree: `git worktree remove <pasta>`.

## Comandos que não param a sessão pedindo aprovação

As sessões rodam no auto mode, e quem pediu a tarefa não quer parar para aprovar um comando. Um
comando que apaga com glob, ou que começa com `cd` e encadeia outros passos, cai no portão de
aprovação e trava a sessão até alguém responder. Nenhum deles é preciso aqui:

- **Nunca limpe a pasta dos prints antes de gerar de novo** (`rm -f <pasta>/*`, `rm -rf`): o
  `cargo test pictures` sobrescreve os SVGs, e o Chrome sobrescreve os PNGs. Para comparar antes e
  depois, gere numa pasta nova (`<pasta da sessão>/prints-2`), sem apagar a anterior.
- **Caminho absoluto, nunca `cd` no começo de um comando composto**: `git -C <worktree> …`,
  `cargo test --manifest-path <worktree>/Cargo.toml`, `cargo install --path <worktree>`,
  `DECK_PICTURES=<pasta> cargo test --manifest-path <worktree>/Cargo.toml pictures -- --ignored`.
- **Arquivo se edita com Edit ou Write**, ou um script que reescreve o arquivo, nunca `sed -i`.
- **Um passo destrutivo de verdade** (`git worktree remove`, `git reset`, apagar um arquivo que
  não é saída sua) vai sozinho num comando, para o pedido de aprovação, se vier, ser sobre uma
  coisa só.
- **Numa sessão em background, a pasta da sessão é `$CLAUDE_JOB_DIR/tmp`**, nunca o
  `$CLAUDE_JOB_DIR` em si: o Claude Code retoma a sessão pelos arquivos de lá, e o Edit e o Write
  se recusam a escrever nele. Nela vão os prints e o que é descartável, nunca o worktree.
