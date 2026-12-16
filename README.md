# PokéHUB

Hub para Linux que abre quatro perfis do Chrome em uma única janela para jogar PokéAFK. A interface é escrita em Rust e GTK4 e usa Sway dentro de uma sessão Hyprland.

## Executar

Use uma sessão Hyprland/Wayland com Sway, Google Chrome em `/usr/bin/google-chrome-stable`, Rust, Cargo, `jq`, `flock`, `pkg-config` e as bibliotecas de desenvolvimento GTK4 e `gtk4-layer-shell`.

```sh
./build
./run
```

A primeira build prepara a instalação usada por `./run`. Use `./build build --features dev-logs` com uma pasta de estado própria para preparar pacotes do canal de desenvolvimento. Use a mesma pasta para abrir o Hub. Os pacotes de atualização preservam o canal instalado.

O Hub cria perfis próprios do Chrome em `${XDG_DATA_HOME:-$HOME/.local/share}/pokeafk-hub/chrome-app`. Se precisar usar outro diretório para os perfis e as preferências, defina `POKEAFK_HUB_STATE` antes de rodar.

Para habilitar os controles de estoque, carregue como extensão descompactada a pasta `hub-update/extension` **dentro da pasta de estado** em cada perfil. Ela aparece na lista de extensões como **PokéHUB**. O botão de extensões na barra abre a configuração do perfil selecionado. Se o perfil ainda usa a pasta `extension/` do checkout, selecione o novo diretório uma vez. Nas próximas atualizações locais, o Hub troca a extensão junto com o executável. A seta no meio da borda direita de cada painel abre os controles de intervalo, metas e Auto daquela conta. O botão Checar consulta o estoque sem comprar. A reposição automática começa desativada a cada abertura do Hub.

## Atualizar no Linux

O Hub consulta as [releases do GitHub](https://github.com/Sinapta-Solutions/pokeafkhub/releases) na abertura e a cada 15 minutos. Ele baixa e verifica a próxima versão da edição instalada em segundo plano. Passe o ponteiro ou navegue com o teclado até **Atualizar e reiniciar** para ler as notas. Ao clicar, o Hub aguarda as operações em andamento e reabre com os mesmos perfis. Se a nova versão falhar na abertura, o supervisor restaura a anterior.

Para usar o arquivo publicado, extraia o pacote inteiro em uma pasta nova e confira `sha256sum --strict -c SHA256SUMS` nela. Com o Hub fechado, use `./pokeafk-hub --telemetria status` para verificar a inicialização sem abrir contas. A prévia 59 e clientes anteriores desconhecem o formato 4 e exigem esse primeiro download manual. Para instalações avulsas, execute `./pokeafk-hub` na nova pasta. Preserve a versão anterior e os perfis. Em instalações gerenciadas, não sobrescreva `active`. A atualização protegida em segundo plano continua exigindo a versão do Sway com suporte a título de abertura do Hub.

Para instalar o primeiro cliente com download automático, use `./build` e `./run` a partir de um checkout que já inclua esta entrega. Use `./build build --features dev-logs` para a edição dev e preserve o `POKEAFK_HUB_STATE` da edição em uso. Com o supervisor da atualização local aberto, rode a build e clique em **Atualizar e reiniciar** para ativá-la. Se ainda abria o binário diretamente, feche-o e inicie com `./run` uma vez. A compilação local continua disponível.

O pacote distribuído é para Linux x86-64 com glibc 2.43 ou superior. Ele usa GTK4 4.10+, GTK4 Layer Shell 1.x, Sway e Chrome já instalados, além de `curl` e `sha256sum`. O arquivo inclui o executável, a extensão, `bundle.json`, `SHA256SUMS` e a pasta `webkit-runtime` com WebKitGTK 6, JavaScriptCore, processos auxiliares e bibliotecas de mídia. Mantenha a pasta ao lado do executável. O sistema ainda precisa de Bubblewrap com suporte a sobreposição, GStreamer e dependências compatíveis de vídeo, além das bibliotecas básicas do ambiente gráfico. O GitHub fornece o SHA-256 do arquivo compactado e o Hub também verifica seu conteúdo antes de prepará-lo.

### Publicar versões

O GitHub Actions testa os dois canais. A publicação dev exige push no ramo `dev` protegido e a variável `POKEAFK_DEV_RELEASE_ENABLED=true`. Ela gera uma pré-release `dev-<número da execução>-<commit>` após testar e empacotar o mesmo commit. Os pushes em branches de trabalho e os pull requests validam sem publicar. Para registrar mudanças específicas nas notas em português, inclua `Nota-titulo:` e `Nota-resumo:` no fim da mensagem do commit em linhas separadas. A pipeline também resume as áreas alteradas.

A publicação estável usa uma tag `vMAJOR.MINOR.PATCH` sobre um commit presente na `main`. Antes da primeira tag estável, configure revisores obrigatórios no ambiente `stable-release`, restrinja a criação de tags de versão a responsáveis pelo lançamento e habilite a variável de repositório `POKEAFK_STABLE_RELEASE_ENABLED` com valor `true`. O job de publicação aguarda a aprovação desse ambiente após os testes. O canal estável recebe apenas releases versionadas e uma primeira versão precisa ser maior que a versão local registrada.

## Envio opcional de erros

O envio de erros vem ligado nos pacotes Linux com receptor configurado. Desmarque **Ajustes → Enviar erros técnicos do Hub** para desligar em todas as contas desta instalação. A escolha permanece após atualizações. As versões antigas que apenas apagavam a preferência ao desativar não deixaram registro dessa escolha. Sem preferência salva, vale o novo padrão. Pelo terminal, use `./run --telemetria status`, `./run --telemetria ativar` ou `./run --telemetria desativar`.

O Hub envia apenas códigos de falha previstos, etapa, componente, versão, plataforma e versão do formato. Os relatos chegam a uma fila privada e erros iguais da mesma versão ficam agrupados em uma issue. Nomes, contas, mensagens livres, registros completos e dados de jogo ficam fora do relato. Se a entrega falhar, o Hub mantém até 32 relatos neste computador por até sete dias e tenta reenviar enquanto estiver aberto. Ao atingir esse limite, o relato mais antigo dá lugar ao novo. Desativar o envio descarta os pendentes locais e preserva os relatos já recebidos. [Configuração da fila e do receptor](automation/README.md).

## Testes

```sh
./build test
./build test --features dev-logs
node --test scripts/test-drawer-diagnostics.cjs scripts/test-drawer-connection.cjs
```

### Erros da interface e Log dev

Ao acrescentar um erro no GTK, use `chrome_activity::shown_error` no ponto que publica o erro, com código estável, conta quando aplicável e texto público sem dados externos. Use o método de erro da superfície quando ele já chama essa rota. Se o estado de erro é produzido no bridge ou no atualizador, registre na origem e deixe a interface apenas apresentar o estado. Preserve a exibição na edição pública.

Em telas e consultas periódicas, registre a entrada no estado de falha e rearme após a recuperação. `error_episode` faz isso para o mesmo campo ou conta. Registre cada ação explícita que falhar, inclusive uma nova tentativa com o mesmo texto. Na extensão, vincule códigos permitidos ao ponto de falha via `reportDrawerActivity`, usando o frame de diagnóstico separado. As falhas de leitura ou gravação do próprio Log usam apenas o stderr local, uma vez por episódio.

Mantenha textos de subprocessos, payloads, tokens, senhas, emails, IDs de usuário e URLs fora dos eventos. A extensão só envia códigos fixos e sua versão ao bridge de desenvolvimento. O nome do personagem e o ID da execução ficam no Log dev local, em campos opcionais do JSONL. Para um novo ponto de erro, cubra em teste a exibição pública e o registro no dev. Se houver atualização periódica, cubra repetição e recuperação.

## Regressão local

Execute `./scripts/test-hub` para testar a fonte atual. Use `./scripts/test-hub --list` para consultar as expectativas. O processo compila a edição dev com duas tarefas Cargo, em prioridade baixa. Os testes usam perfis temporários, rede isolada e dois grupos simultâneos. A compilação offline exige dependências locais. Não instala o Hub nem opera a conta real.

Além dos requisitos de desenvolvimento, use Python 3, Node com o executor de testes, Bubblewrap com suporte a overlay, OpenSSL, D-Bus, wtype e os runtimes Sway e WebKit do pacote Linux. Para outra instalação, indique a raiz do pacote em `POKEHUB_TEST_RUNTIME` e a pasta da extensão anterior em `POKEHUB_DRAWER_PREVIOUS_EXTENSION`. Sem essa indicação, usa o pacote ativo e a maior versão inferior da extensão encontrada nos pacotes locais.

O comando imprime o caminho da execução em `~/.cache/pokeafk-hub-test/`. Consulte `resultado.md` ou `report.json`. Código zero aprova somente a bateria local. Se um grupo falhar, suas expectativas ficam sem aceite. Abra o log indicado, corrija a causa e repita. O JSON lista testes opcionais que ficaram de fora. Itens manuais exigem confirmação separada.

Para cada mudança funcional, atualize o teste correspondente e seu resultado esperado em `scripts/hub-expectations.json`. Use o nome completo do teste Rust, o título Node, o método Python ou a mensagem exata da prova de integração. Confira com `./scripts/test-hub --check-changes BASE`, substituindo BASE pelo commit anterior. A verificação de alterações compara o catálogo com a base. A revisão confere se o teste realmente cobre a mudança.
