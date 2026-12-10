---
name: pokehub-design
description: "Aplica as decisões de UI/UX do PokéHUB ao propor, criticar, alterar ou validar qualquer tela, componente, texto, ícone ou animação do Hub e de sua extensão."
---

# PokéHub Design

Use esta skill em toda tarefa de interface do PokéHUB, inclusive propostas, críticas, correções pontuais e validação. Ela vale para telas existentes e novas. Os detalhes de cada superfície ficam em [Decisões por superfície](references/superficies.md). Abra as seções ligadas ao pedido antes de desenhar ou editar.

## Antes de começar

1. Abra o índice do PokéHUB no Cérebro pelo caminho do `AGENTS.md`. Leia `Design e interface.md` e consulte o dossiê da superfície. Aplique a última decisão explícita de Yantor. Quando houver conflito entre protótipos antigos e o aceite, use a versão aceita e suas correções posteriores.
2. Confira a tela real no app ou na extensão e localize os componentes, as fontes e os assets que ela usa. Use a prévia aprovada como referência de implementação. Preserve o que estiver fora do pedido, inclusive a moldura do Hub, a navegação, o conteúdo da gaveta e as animações.
3. Para criar ou rever uma direção visual, estude exemplos reais do design system nas [referências de Marathon](#referências-de-marathon). Se o FigJam estiver restrito, use o guia e os estudos visuais. Registre as referências que conseguiu abrir. Aplique a linguagem visual em uma composição própria do Hub.

## Referências de Marathon

- [Projeto de UX/UI da comunidade no FigJam](https://www.figma.com/board/sjtwrUPuSJ84N2jXWLcNKm/Marathon-Design-Community-Project-UX-UI?node-id=258-477&p=f&t=nI5GfRm6rsYeIeiG-0)
- [Marathon Graphic Resources · paleta e tipografia](https://docs.google.com/document/d/1s8Ncqww692X0FuWthVYiRPbzRtVWOtUjAW0Aq13Poc8/edit?usp=sharing)
- [Busca de imagens enviada por Yantor](https://www.google.com/search?sca_esv=5db7ca07315f4400&sxsrf=AKL5yDgS7108nRNmgwmyifsGecfVKb2ieg:1796483597057&udm=2&fbs=ACAhTvwdifjn2dKXmjtOfBxVFl_koHVe5RLSnJlTH2QYaq_YVWJKALjCNlIJviHEZmQkH1sn-YIO7qUGKgahHUqK1rQelwoxrjCOCmffYj3jTNwSGdFTBA_3CkYU678h9IqiR8Tuc9_KkQV9_cfL6oFWcz3n1aVNoOamoZ871dT8OUgeoQIQVIBxaNfLBGo1_-MdtVla33FzNifytJICV5z7A05bzYnLjg&q=marathon+design+system&sa=X&ved=2ahUKEwjCtZb1xryYAxWjIbkGHd4SKAoQtKgLegQIFxAB&biw=1382&bih=1171&dpr=1#sv=CAMSOhoyKhBlLUdTb0F0dXhkZDFXRGxNMg5HU29BdHV4ZGQxV0RsTToOS1lzM2l2MUFlR2FhSk0gBDgAUAIYByDDur-5AjoASggQAhgBIAIoAQ)
- [Michael Rigley · estudos visuais de Marathon](https://www.michaelrigley.com/work/marathon/)
- [Kurppa Hosk · identidade visual de Bungie](https://www.kurppahosk.com/work/bungie/)

## Regras visuais do Hub

- **Fundo e formas.** Use na página o mesmo tom de fundo da aba ativa. Priorize superfícies chapadas, contraste por cor e opacidade, cortes geométricos e bordas contínuas mesmo na diagonal. Evite relevo, chanfro, aspecto prensado, sombra interna e sombras de profundidade.
- **Linguagem de jogo.** Nas superfícies ligadas ao jogo, prefira uma linguagem de HUD, com Marathon como referência e composição própria do PokéHUB. Use pictogramas pixelados, encaixes, marcas de sinal e módulos de bônus quando ajudarem a reconhecer um estado ou comparar valores. Preserve texto direto e leitura rápida. Evite aparência de CRM, enfeites sem função e controles extras em blocos que pedem apenas consulta.
- **Hierarquia e ritmo.** Use a mesma tipografia, marca inicial e alinhamento em títulos equivalentes. Separe seções primeiro pelo espaço. Quando uma divisória for útil, use um motivo legível da referência, como X com opacidades variadas ou segmentos inclinados, em escala discreta. Repita o motivo onde a função for a mesma naquela composição. Remova números decorativos, texto duplicado e ornamentos sem função.
- **Tipografia.** Use as famílias, pesos, tamanhos e proporções aprovados para a superfície. Preserve a leitura dos acentos, especialmente em Automações, Pokémon e Caça. Deixe fontes de títulos distintos em hierarquia clara e use fontes legíveis em tempos, rótulos e valores.
- **Componentes e ícones.** Reutilize o componente original do Hub, com estados, quinas, brilho e comportamento. Para novos pictogramas, desenhe geometrias próprias e nítidas, em componente nativo ou vetor. Use sprites do jogo onde já forem parte do produto. Mantenha ícones, labels e números alinhados às bordas que organizam o restante da tela.
- **Interação.** Diferencie repouso, hover e seleção. Use mãozinha nos filtros clicáveis de hora e tier. Preserve os respiros, as áreas de interação, a direção dos tooltips e as transições que já foram aprovadas. Evite saltos de layout na troca de seleção e sobreponha avisos quando essa for a decisão da superfície.

## Propor, criticar e implementar

- **Propostas.** Use a quantidade pedida. Varie a disposição, a hierarquia e os controles que estão sob discussão. Trate os elementos elogiados como insumos para explorar, evitando colar a mesma seção em todas as alternativas. Mostre estados relevantes, como aberto/fechado ou ativo/inativo, na moldura real do Hub. Use amostras coerentes sem selo visível de “dados de exemplo” nem números de opção dentro da interface. Use `html_preview` e `html_render` para apresentar as variantes no chat quando estiverem disponíveis. Mantenha as prévias separadas do produto até a escolha.
- **Crítica.** Use as skills de espaçamento, Impeccable Critique e dashboard quando o pedido for de avaliação do layout. Aponte achados com evidência da tela. Aguarde a escolha antes de aplicar ideias de uma crítica. Para UI/UX delegada, respeite a escolha de **Terra 6.1 com xhigh ou superior**, sem usar Luna Worker nessa especialidade. Com o modelo pedido indisponível, mantenha a parte visual com o coordenador.
- **Implementação.** Aplique a opção aprovada e os ajustes pedidos depois. Compare a implementação no aplicativo com a prévia, incluindo tipografia, cor, proporções e posição. Uma correção de tag, ícone, texto ou alinhamento não autoriza redesenhar o contêiner ou alterar outras telas. Aplique o fluxo de Spec Kit do projeto quando a tarefa constituir uma nova entrega.
- **Validação.** Confira a tela renderizada em larguras estreitas e amplas representativas. Inclua quadrantes estreitos para a gaveta e desktop amplo ou 4K quando a composição puder esticar. Teste os estados afetados, os acentos, a troca de conta, o empilhamento em rolagem, os tooltips e a animação conforme o escopo. Use dados isolados em fluxos que podem executar ações no jogo. Para aceitar a implementação nativa, verifique a própria UI nativa.
- **Registro e entrega.** Registre referência, opção escolhida, evidências e pendências no dossiê da entrega. Preserve o jogo e o app em uso durante propostas e testes isolados. Use a oferta local para teste quando pedida. Push, aplicação de pacote e reinício seguem a autorização dada para aquela entrega.
