<div align="center">

<img src="docs/icon.png" width="128" alt="Ícone do Open Mac Mouse">

# Open Mac Mouse

**Rolagem suave e botões laterais úteis para qualquer mouse no macOS.**
Gratuito, de código aberto, escrito em Rust.

[Baixar](https://github.com/buenotty/open-mac-mouse/releases/latest) · [English](README.md)

<img src="docs/wheel-pt.jpg" width="49%" alt="Página Roda"> <img src="docs/gestures-pt.jpg" width="49%" alt="Página Gestos">

</div>

## Recursos

- Roda fluida, com barras de 0 a 100 para Deslize e Alcance
- Inverter a roda só no mouse; o trackpad não muda
- Gestos dos botões: toque, toque duplo, pressão longa, pressionar + mover e pressionar + roda
- Voltar, Avançar, Mission Control, mesas, Lançador de apps, Lupa
- Velocidade própria do cursor e movimento puro, sem aceleração
- Regras por app
- Roda em segundo plano e inicia com o Mac
- Interface em português e inglês

Requer macOS 14 ou mais novo, em Apple Silicon.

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

## Licença

[MIT](LICENSE)
