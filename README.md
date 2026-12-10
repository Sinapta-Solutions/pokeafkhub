# PokéAFK Hub

Hub para Linux que abre quatro perfis do Chrome em uma única janela para jogar PokéAFK. A interface é escrita em Rust e GTK4 e usa Sway dentro de uma sessão Hyprland.

## Executar

Use uma sessão Hyprland/Wayland com Sway, Google Chrome em `/usr/bin/google-chrome-stable`, Rust, Cargo, `jq`, `flock`, `pkg-config` e as bibliotecas de desenvolvimento GTK4 e `gtk4-layer-shell`.

```sh
./build
./run
```

A primeira build prepara a instalação usada por `./run`. Para uma edição com o botão Log e o registro de diagnóstico, use `./build build --features dev-logs` e `./run` com uma pasta de estado própria para desenvolvimento. Os pacotes de atualização preservam a edição instalada.

O Hub cria perfis próprios do Chrome em `${XDG_DATA_HOME:-$HOME/.local/share}/pokeafk-hub/chrome-app`. Se precisar usar outro diretório para os perfis e as preferências, defina `POKEAFK_HUB_STATE` antes de rodar.

Para habilitar os controles de estoque, carregue como extensão descompactada a pasta `hub-update/extension` **dentro da pasta de estado** em cada perfil. O botão de extensões na barra abre a configuração do perfil selecionado. Se o perfil ainda usa a pasta `extension/` do checkout, selecione o novo diretório uma vez. Nas próximas atualizações locais, o Hub troca a extensão junto com o executável. A seta no meio da borda direita de cada painel abre os controles de intervalo, metas e Auto daquela conta. O botão Checar consulta o estoque sem comprar. A reposição automática começa desativada a cada abertura do Hub.

## Atualizar no Linux

Com o Hub aberto, integre a alteração ao checkout local e rode `./build` com a mesma pasta de estado. Sem argumentos, o script detecta a edição instalada e prepara o pacote certo. Com argumentos explícitos do Cargo, indique também as opções da edição em uso. Quando o pacote estiver pronto, clique em **Atualizar e reiniciar**, no canto inferior direito. O Hub aguarda as operações já em andamento, fecha as quatro janelas e reabre usando o mesmo estado. Se a nova versão falhar ao abrir, o Hub restaura a anterior.

Quem estava usando diretamente a versão anterior a esse recurso precisa fechar o Hub e abrir com `./run` uma vez. Com `POKEAFK_HUB_STATE` personalizado, use o mesmo valor em `./build` e `./run`.

O pacote local reúne o executável e a extensão, um `bundle.json` com a versão, plataforma e edição, e o arquivo `SHA256SUMS`. O identificador do pacote é o SHA-256 de `SHA256SUMS`. O formato pode ser reutilizado na distribuição via GitHub. Nesta etapa, a fonte é a compilação local.

## Testes

```sh
./build test
```

## Design do Hub

A documentação visual, as referências de Marathon e as decisões do Hub ficam no [Índice do PokéAFK Hub no Cérebro](obsidian://open?vault=C%C3%A9rebro&file=Pok%C3%A9AFK%20Hub%2FIndex). No Linux, abra /home/yantor/Projects/cerebro/Cérebro/PokéAFK Hub/Index.md.
