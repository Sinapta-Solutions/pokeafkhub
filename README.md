# PokéAFK Hub

Hub para Linux que abre quatro perfis do Chrome em uma única janela para jogar PokéAFK. A interface é escrita em Rust e GTK4 e usa Sway dentro de uma sessão Hyprland.

## Executar

Use uma sessão Hyprland/Wayland com Sway, Google Chrome em `/usr/bin/google-chrome-stable`, Rust, Cargo, `pkg-config` e as bibliotecas de desenvolvimento GTK4 e `gtk4-layer-shell`.

```sh
./build
./run
```

O Hub cria perfis próprios do Chrome em `${XDG_DATA_HOME:-$HOME/.local/share}/pokeafk-hub/chrome-app`. Se precisar usar outro diretório para os perfis e as preferências, defina `POKEAFK_HUB_STATE` antes de rodar.

Para habilitar os controles de estoque, carregue a pasta `extension/` como extensão local em cada perfil do Hub. O botão de extensões na barra abre a configuração do perfil selecionado. Depois de atualizar a pasta, recarregue a extensão e a página do PokéAFK em cada perfil. A seta no meio da borda direita de cada painel abre os controles de intervalo, metas e Auto daquela conta. O botão Checar consulta o estoque sem comprar. A reposição automática começa desativada a cada abertura do Hub.

## Testes

```sh
./build test
```
