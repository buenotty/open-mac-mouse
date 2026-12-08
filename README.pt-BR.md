<div align="center">

<img src="docs/icon.png" width="128" alt="Ícone do Open Mac Mouse">

# Open Mac Mouse

**Rolagem suave e botões laterais úteis para qualquer mouse no macOS.**
Gratuito, de código aberto, escrito em Rust.

[Baixar](https://github.com/buenotty/open-mac-mouse/releases/latest) · [English](README.md)

<img src="docs/scrolling-pt.png" width="49%" alt="Ajustes de rolagem"> <img src="docs/buttons-pt.png" width="49%" alt="Ajustes de botões">

</div>

## Recursos

- Rolagem suave com barras de 0 a 100 para suavidade e velocidade
- Inversão da direção só no mouse; o trackpad não muda
- Botões laterais e do meio: clique, clique duplo, segurar, arrastar e rolar segurando
- Voltar, Avançar, Mission Control, mesas, Mostrar a Mesa, Apps, zoom
- Velocidade do ponteiro e opção de desligar a aceleração
- Perfis por app
- Roda em segundo plano e inicia com o sistema
- Interface em português e inglês

## Instalação

1. Baixe o `.dmg` na [última versão](https://github.com/buenotty/open-mac-mouse/releases/latest) e arraste o app para **Aplicativos**.
2. O app não é notarizado pela Apple, então a primeira abertura é bloqueada. Vá em **Ajustes do Sistema > Privacidade e Segurança** e clique em **Abrir Mesmo Assim**.
3. Libere o app em **Privacidade e Segurança > Acessibilidade**.

Depois de atualizar, talvez seja preciso remover o app da lista de Acessibilidade e adicionar de novo.

## Compilar

```bash
cargo test
sh build-dmg.sh
```

## Créditos

Inspirado no [Mac Mouse Fix](https://github.com/noah-nuebling/mac-mouse-fix), de Noah Nuebling, cujo comportamento de rolagem este projeto estudou e segue. Projeto independente, sem afiliação. Se quiser um app maduro, apoie o original.

## Licença

[MIT](LICENSE)
