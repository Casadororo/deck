---
description: Uma tela do deck se mostra com um print de verdade, em PNG, nunca desenhada em ASCII, no PR, no README e na conversa
---
# Telas: print, nunca ASCII

Para mostrar uma tela do deck, tire um print de verdade, em PNG. Nunca desenhe a tela em ASCII nem
cole o texto dela num bloco de código para descrevê-la: nem na descrição de um PR, nem no README,
num comentário ou numa resposta na conversa. Sempre, mesmo numa mudança pequena.

## Como tirar

1. **A tela em SVG.**
   - Com os dados de demonstração: `DECK_PICTURES=<pasta> cargo test pictures -- --ignored` faz as
     da aba agents sozinha, e `DECK_PICTURES=<pasta> cargo test split_pictures -- --ignored` as
     do Claude Code ao lado da lista, do agente aberto, da aba vitals, das abas e da ajuda. Uma
     tela que nenhum dos dois faz ganha um caso neles, nunca um desenho.
   - Com o Claude Code de verdade no painel do agente: `DECK_AGENT=<pasta>`, com a gravação de um
     `claude attach` no tamanho que o `split_pictures` imprime (`docs/manual.md`, seção Desenvolvimento).
   - A tela da sua máquina: `COLORTERM=truecolor deck --svg <arquivo>.svg`.
2. **Do SVG para o PNG, na escala 2**, com o Chrome headless, na largura e na altura do `<svg>`:

   ```sh
   google-chrome --headless --disable-gpu --hide-scrollbars --user-data-dir=<pasta temporária> \
     --force-device-scale-factor=2 --window-size=<largura>,<altura> \
     --screenshot=<arquivo>.png file://<arquivo>.svg
   ```

3. **Olhe o PNG antes de usar**: abra a imagem e confira que ela mostra o que o texto diz.

## Onde vai

- **README e manual** (`docs/manual.md`): o PNG fica em `docs/`. Se o PR muda uma tela que um
  deles mostra, o print dela é refeito no mesmo PR.
- **PR**: o PNG vai em `docs/` no próprio PR, e o corpo o mostra com o link do commit, que não muda
  depois do merge: `https://github.com/Casadororo/deck/blob/<sha>/docs/<arquivo>.png?raw=true`.
  Uma mudança de tela mostra o antes (o PNG na `main`) e o depois (o do PR).
- **Conversa**: o caminho do PNG, para quem pediu abrir.
