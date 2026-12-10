# PokéHub Design · decisões por superfície

Use apenas as seções relevantes para a tarefa. Os caminhos começando em `Planos/` são relativos à raiz **PokéAFK Hub** do Cérebro. Os números das opções identificam as prévias no dossiê da FEAT 03.

## Resumo · cabeçalho e Origem dos bônus

- Use a **opção 01** como referência consolidada. A exploração inicial aproveitou a paleta e os detalhes da 01 e a disposição do cabeçalho da 08. A página Resumo pertence ao Hub e o jogo segue em segundo plano. Preserve a versão aprovada para celular.
- Ponha o **Resumo** à esquerda no eixo das marcas roxas dos títulos. Use o desenho geométrico aprovado com peso que preserve a abertura das letras. Preserve o mapa tipográfico da opção 01, incluindo Tektur, Barlow Semi Condensed, IBM Plex Sans e IBM Plex Mono conforme cada papel na prévia. Deixe espaço antes dos indicadores. Retire a divisória sob o cabeçalho.
- Agrupe **XP Treinador, XP Pokémon, Drop, Captura e Shiny** à direita, acima de Automações. A borda direita de Shiny acompanha a do último cartão de conta. Reproduza o tamanho dos ícones, das fontes e dos valores do HTML aprovado. Rótulo e valor cabem na altura da badge. Números acima de `1` ficam em verde e o `×` alinha pela base. Mostre cada bônus uma vez.
- Use um ícone pequeno e legível à direita de Shiny, alinhado com a palavra, com área de interação própria. Evite moldura em volta do ícone e linha reservada. Exiba a origem sob demanda, sem expandir a página.
- Aplique a **01 · Lista direta**, escolhida entre cinco opções. O tooltip pode ganhar altura mantendo a largura aprovada. Dê um tópico a cada indicador e uma linha com marcador por origem. Nos exemplos de XP, exiba base `100%`, VIP `+25%` e **Buff global** `+10%`, conforme os dados. Use “Sem bônus” para Drop ou Captura quando aplicável. Em Shiny, separe a identificação do evento, como 10k Players ou Outland, da linha `+5% de Shiny`. Evite quebras no meio da origem ou do valor.

## Resumo · Automações e Compra/Venda por conta

- Exiba quatro cartões de conta e atualize o seletor global e os indicadores ao selecionar um. O sprite fica à esquerda, sem fundo quadrado, com tamanho estável mesmo ao trocar a espécie. A borda acompanha toda a quina cortada, sem buracos.
- **HUNT fica à esquerda**, junto ao sprite, com nome e nível do Pokémon caçado. **CONTA fica à direita**, com o nome da conta. Alinhe os rótulos pela mesma linha. Faça `CONTA` menor que `HUNT` e que o nome da conta. Alinhe o fim das duas linhas da direita ao início do corte superior. O nome da conta tem mais presença que o rótulo. O nome do Pokémon e seu nível cabem sem dominar o cartão. Retire o local, o chip de CONTA e a numeração da conta quando há nome. Preserve essa ordem ao portar o HTML para GTK.
- Em repouso, use o fundo da página. No hover, use verde discreto. Selecionado, use contorno verde e preenchimento verde de baixa opacidade, seguindo o tratamento do cartão de Receita. Retire a barra verde acima da seleção. **Pausada** usa roxo, substituindo o rosa. Diferencie as rotinas desligadas.
- Coloque os tempos de **Compra** e **Venda** por conta em controles legíveis, com realce suave que permaneça distinto sobre a conta selecionada. Use o mesmo ícone de informação de Shiny, com o mesmo respiro para cima e para a direita. Use tipografia legível para os rótulos, mesmo em caixa alta.
- Os tooltips de Compra e Venda abrem **centralizados para cima**, com fundo opaco e ponta contínua. Explique a próxima verificação de reposição ou a próxima execução de venda automática. Evite que o texto se misture com o cartão ou que uma linha da moldura corte a seta.

## Resumo · títulos, financeiro e históricos

- **Automações**, **Ganhos e Gastos**, **Caça e Coleção** e **Pokémons Vendidos** são títulos equivalentes com marca roxa à esquerda e ficam fora do conteúdo dos blocos. Use a fonte quadrada da 01. **Vendas** e **Compras** são subtítulos menores. Repita o espaçamento entre Resumo e Automações, entre cartões e Ganhos e Gastos, antes dos históricos e antes de Caça e Coleção. Retire as duas divisórias entre Automações e Ganhos e Gastos e entre os totais e os históricos, mantendo o respiro.
- Use **`1h` `8h` `12h` `24h`** em botões retangulares e legíveis, com `h` minúsculo, mãozinha e verde-limão no período ativo. A solução em dropdown foi substituída. **Zerar** usa a mesma moldura, altura e efeitos. Mantenha a ação restrita à conta selecionada e sua confirmação logo abaixo de Zerar, à direita. Confira cancelamento, confirmação e troca de período após fechar.
- Use os três cartões **Ganhos**, **Despesas** e **Receita**, com a faixa fina no topo das 05 e 16. Preserve as cores aprovadas na captura nativa, inclusive os matizes de verde, vermelho rosado e violeta. Retire painel verde único, tracejados de preenchimento e nome duplicado da conta. Mantenha o rótulo **Receita**.
- Alinhe o valor por hora **na mesma linha do total e do lado direito** em tela larga. Só empilhe abaixo do total quando a largura exigir. Preserve uma altura compacta sem esconder o valor por hora.
- Ponha **Vendas à esquerda** e **Compras à direita**, com cinco linhas visíveis em cada lista e rolagem independente. Em tela estreita, preserve a sequência de leitura. Dê mais peso ao nome em relação ao horário, suavize os divisores e realce a linha no hover. Use nos valores positivos de Vendas o próprio verde-limão do período ativo. Preserve o vermelho legível de Compras. Deixe uma folga entre os valores e a barra de rolagem.

## Resumo · Caça e Coleção, Pokémons Vendidos e IV

- Coloque **Shiny, T1 e T2** à esquerda e **Pokémons Vendidos** à direita no desktop. Use a coloração da opção 16. Os dois lados ocupam toda a largura útil. Os três cartões à esquerda definem a faixa de altura da seção direita, incluindo a tabela. Em tela estreita, preserve a versão móvel aprovada. Evite colunas frouxas em 4K ou alterações de altura ao clicar em espécies ou trocar de conta.
- Use a tag **Shiny** em primeiro lugar e as tags **T1** e **T2** da mesma largura visual. Remova os rótulos repetidos “Pokémon T1” e “Pokémon T2”. Alinhe o topo das tags com **Vistos/Capturados** para Shiny e **No PC/Vendidos** em T1 e T2. Use números maiores e equilibre o respiro acima e abaixo. Separe a porcentagem da tag. Mostre a porcentagem vendida em T1 e T2 quando houver dados, sem repetir “7 de 19 T1”. Preserve a definição dos contadores no produto. Ao explicá-los, diferencie o que vem da última leitura do PC e o que vem das vendas do período.
- Use **Pokémons Vendidos** com a mesma marca roxa e o mesmo tamanho dos outros títulos. Retire a contagem “exemplares · espécies”. Coloque os filtros à direita com respiro igual ao do título até o início da tabela. Só o seletor de espécies e a tabela ficam dentro do bloco roxo.
- Use cinco filtros **T1–T5**, sem Shiny. Reutilize o desenho das tags de **Proteção**, incluindo corte de quina e brilho. Complemente as novas classes com as cores de **Classe de IV do Mercado da Comunidade**. T1 é dourado, T2 roxo, T3 azul, T4 verde e T5 cinza. Use o componente nativo ou vetor, sem imagem rasterizada da tag. Nos filtros, prefira retângulos compactos de cerca de **1,5×** a escala inicial e altura visual da letra minúscula do título. Inativos ficam em preto e branco com menor opacidade. Ativos recuperam a cor e não ganham caixa quadrada por cima. Use mãozinha no hover.
- **Sem filtro selecionado**, mostre todas as espécies e use tags de classe na coluna **IV** quando a classe for conhecida. **Com um ou mais tiers ativos**, filtre pelas classes selecionadas e exiba a porcentagem de IV na mesma coluna. Preserve a ausência de dados quando tier ou IV não foram registrados. Use as colunas **Data, Hora, IV, Natureza e Preço**, com Preço afastado da barra de rolagem e sem coluna de RMT.
- Mostre o sprite e o nome de **todas** as espécies na faixa horizontal. Reserve espaço para espécies além das quatro Hunts atuais. Use amostra com espécies suficientes para demonstrar excesso de largura. Setas sólidas em verde nas bordas esquerda e direita percorrem **um cartão por clique** e só aparecem na direção com conteúdo. Mantenha a seleção e o tamanho da tabela estáveis para um ou vários exemplares. Na rolagem, o cabeçalho e a barra roxa ficam acima das tags. Confira o alinhamento da faixa, das setas e da tabela nas duas pontas.

## Gaveta de automações · abertura, lados e Compras

- Use **04 · Lingueta integrada**. A seta fica no centro vertical, na borda do quadrante quando recolhida e na borda externa da gaveta quando aberta. A barra verde externa se conecta ao acionador. Preserve o conteúdo interno. Como alternativas de exploração para a barra, use motivos geométricos como segmentos inclinados.
- Preserve o efeito original de **construir e desconstruir** ao abrir ou fechar. Estenda-o à lingueta e à barra, em **verde mais escuro**. Na troca de lado, desconstrua na origem e construa no destino, mantendo a aba ativa. Espelhe seta e barra. Preserve a animação de Checar e o comportamento em movimento reduzido.
- Retire a sobra abaixo de **Auto** e **Checar** criada pela antiga lingueta. Igualar a altura das abas **Vendas** e **Compras** à do controle branco de horas. Use em Vendas **“5 Protegidos, Shiny e T1 100%”** em uma linha, com a contagem correta. Pode reduzir a fonte para caber. No hover do botão de trocar de lado, use o mesmo verde de Checar.
- Use **06 · Marca na base** para seleção rápida. Sob cada campo de Bolas, Poções e Reanimação, coloque **`10` `100` `1.000` `5.000` `10K`**. O selecionado ganha a marca na base, com referência nos seletores de período do Resumo. Use **Reanimação** acima de Reviver, no lugar de Meta. A escolha altera a meta do item da conta correspondente, pelo mesmo fluxo do campo manual.

## Confirmações do Auto

- Preserve a moldura dos modais. O trabalho aprovado foi de formatação e texto. As duas confirmações usam **Ativar** e os títulos **Compras automáticas** e **Vendas automáticas**.
- Em Compras, combine o texto da proposta **01** e a disposição das metas de estoque em três colunas da **07**. Abertura aprovada — “A primeira rodada de compras acontece **na hora, ao ativar.** O HUB repõe o que falta, conforme o saldo e a disponibilidade.”
- Em Vendas, parta da **04 · Limites de IV alinhados**. Abertura para loot e Pokémon — “A primeira rodada de venda acontece **na hora, ao ativar.** Ela vende todo o loot e Pokémon elegíveis do PC.” Adapte ao que a conta configurou para vender. Use a largura disponível para os dois textos. Inclua um lembrete curto e amigável para conferir e ajustar a aba Proteção antes de ativar, sem quebra forçada depois de “ajuste”.
- Use **Proteção padrão** com quatro marcadores no estilo de Origem dos bônus — **Equipe**, **Favoritos**, **T1 100%** e **Shinies**. Só `100%` recebe o destaque verde em `T1 100%`. Shinies têm proteção permanente, sem opção de desmarcar e sem frase condicional. Em **Proteção da conta**, mostre só as opções marcadas e seus cortes de IV. Oculte a seção se não houver regras opcionais ativas.

## Barra superior, Log dev e atualização

- Preserve logo e nome **PokéHUB** à esquerda, os menus **Resumo, Jogo, Lives, Alertas e Ajustes**, e o seletor original de contas à direita. Preserve geometria, respiro, avatar, nome, nível e número do seletor. Retire **Conectado** debaixo do nome, sem compactar o componente.
- Use a **opção 25 · Pictogramas em células de cor chapada** para os horários. **Compra** e **Venda** aparecem em qualquer página, cada qual apenas quando a rotina correspondente estiver configurada naquela conta. Troque o “Próximo” genérico por rótulo e tempo específicos. Ajuste a fonte do tempo para que **rótulo e tempo juntos** caibam na altura da célula do ícone. Use o oliva de Compra e o violeta de Venda.
- Use o par de pictogramas **10 · Pacote em trânsito** e a moldura **09 · Régua lateral**, com ícones vetoriais de **22 px em células de 33 px**. Preserve o restante da barra ao trocar um ícone.
- Reserve os atalhos **Log** e **Extensões** à edição dev. Os botões quadrados ficam junto à área do seletor. Mantenha o Log abrindo e fechando pelo atalho. Use **02 · Por conta** no Log, com grupos Conta 01–04 e Geral, eventos mais recentes primeiro e filtro preservado ao chegarem novos eventos.
- Use **01 · Faixa abaixo da navegação** para atualização. A faixa aparece **em sobreposição**, sem empurrar o conteúdo ou reservar altura na página. Ao lado de **Atualização pronta**, use só o ícone aprovado de seta para baixo com bandeja, sem o bloco de fundo do anexo. Preserve os outros textos, ações e estados de atualização.

## Lives · rodada de design de desktop

- Use o seletor de conta no cabeçalho do Hub. A página mostra os dados dessa conta e usa estados reais de Auto, como Ligado e Desligado.
- Mostre vídeo e chat apenas do canal selecionado. As demais transmissões aparecem em lista ou abas. Selecionar o que aparece na página é independente dos canais que o Auto acompanha.
- Nas linhas da lista, apresente o olho e a contagem de espectadores antes da seta de canal oficial. Mantenha a mesma distância entre o número e a seta com qualquer quantidade de dígitos. A seta é o último controle e abre o canal sem mudar a seleção do player. A moldura de hover é quadrada e mede 24 × 24 px. Em repouso, só o ícone fica visível. Preserve o indicador de foco pelo teclado.
- Centralize Lives com a mesma largura máxima do Resumo e pelo menos 5% de margem em cada lado no desktop. Mantenha a área de vídeo em 16:9, abaixo do cabeçalho. Alinhe a primeira linha dos quatro subtítulos do checklist.
- Nos Módulos de bônus, deixe os custos de Twitch e Kick à vista por bônus e duração, com ícones pixelados para Drop, XP e Captura. Use os mesmos valores em toda a tela e dispense seletores no bloco de consulta.
- Desenhe estados vazios para Canais ao vivo, Ao vivo e Chat. Na lista vazia, mantenha Adicionar canal acessível. No vídeo, informe que falta selecionar um canal. No chat, diferencie a espera por um canal do canal aberto sem mensagens. Carregamento, falha da consulta e chat indisponível são estados próprios. Bônus e Checklist são referências fixas da página e dispensam estado vazio.
- Use composição compacta, fontes legíveis e estados claros. As referências em exploração incluem a lista da proposta 02, as abas da 03, as superfícies por plataforma da 12 e o checklist da 17. Na rodada nova, compare as telas de kits, inventário, facções, contratos, armaria e personagens de Marathon.
- O player e o chat da galeria são estudos. A implementação do player, o estado de visualização e o crédito de pontos exigem prova no fluxo oficial. A escolha do layout de produto precede o HTML.

## Avisos de erro

- Use um toast rosa com mensagem curta no canto inferior esquerdo da superfície atual. Em Jogo, mantenha o aviso dentro do respectivo quadrante, junto à borda esquerda da área livre quando a gaveta ocupar esse lado. Em Lives e Resumo, mantenha o aviso fixo enquanto o conteúdo rola. Nos toasts nativos, mantenha o título em uma linha e reduza cartão e fonte em janelas estreitas.
- Use toast branco para avisos neutros e mantenha estados vazios no próprio painel. Em Lives, mantenha a área abaixo dos filtros livre de mensagens. Registre a causa técnica sanitizada no Log dev.

## Referências para conferir o aceite

| Superfície | Dossiê no Cérebro |
| --- | --- |
| Resumo, tags, Origem dos bônus e prévia aprovada | `Planos/feat/003-redesign-resumo/rodada-10/Index.md` |
| Zerar e botões de período | `Planos/bug/007-zerar-periodos-resumo/Index.md` |
| Confirmações e copy do Auto | `Planos/feat/003-redesign-resumo/formatacao-auto/Index.md` |
| Lingueta, transições e troca de lado | `Planos/feat/003-redesign-resumo/seta-das-automacoes/Index.md` |
| Atalhos de Compras e faixa de atualização | `Planos/feat/003-redesign-resumo/compras-e-aviso-de-atualizacao/Index.md` |
| Barra superior e ícones | `Planos/feat/003-redesign-resumo/barra-superior/implementacao-25/Index.md` e `barra-superior/icones-compra-venda/molduras-opcao-10/Index.md` dentro do mesmo dossiê |
| Log por conta | `Planos/feat/003-redesign-resumo/log-atividade/Index.md` |

Os estudos que gostou em rodadas anteriores orientam novas propostas. O resultado aprovado e os ajustes posteriores definem a referência para mudanças pontuais no produto.
