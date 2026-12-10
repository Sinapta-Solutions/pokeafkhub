# PokéHUB

Comece pelo índice do projeto no Cérebro em `/home/yantor/Projects/cerebro/Cérebro/PokéAFK Hub/Index.md`.

## Referências para toda implementação e correção

1. Leia primeiro o fluxo correspondente no Idleterino v0.3.10 (`d98ba6b`) e depois no Atauan/PokeIdle-Hub (`3415b76e`). Toda sessão recebe essa ordem antes de escrever código.
2. Porte o comportamento demonstrado nas referências para o Rust e as dependências existentes. Registre os trechos de origem, o equivalente no Hub e o que a validação confirmou.
3. Quando houver impedimento concreto ao porte, leve as evidências ao Architect. Envie toda modificação ao Sentinel para revisão independente antes de integrar.

Use o GitHub Spec Kit para novas entregas. Reserve o próximo número da sequência do projeto, crie `Planos/<tipo>/<NNN-assunto>/` e use a pasta absoluta em `SPECIFY_FEATURE_DIRECTORY`. Escreva `spec.md`, `plan.md` e `tasks.md` com `$speckit-specify`, `$speckit-plan` e `$speckit-tasks`. Atualize o índice com o plano e o vínculo da sessão.

Nomeie as sessões do SinaBot como `[TIPO NN] Título curto`, com o mesmo número do plano. Use `FEAT` para recurso, `BUG` para correção, `CHORE` para manutenção e `TEST` para validação com escopo próprio.

O Pokemólogo gerencia as frentes de trabalho em threads filhas desta conversa. Consulte `Threads do Pokemólogo.md` no Cérebro para retomar a frente e localizar o histórico. Preserve o escopo, o checkout e as permissões de cada entrega.

Em toda sessão de UI/UX do PokéHUB, abra e aplique a skill [PokéHub Design](.agents/skills/pokehub-design/SKILL.md) antes de propor, criticar, alterar ou validar a interface. A skill indica as decisões aprovadas por superfície. Leia também `Design e interface.md` no Cérebro para as referências de Marathon e confira a interface renderizada.

## Mensagens de erro, Log dev e telemetria

- Na interface, mostre falhas em um toast rosa no canto inferior esquerdo da superfície atual. Em Jogo, mantenha o aviso dentro do quadrante correspondente. O aviso de compra ou venda identifica a operação, informa que ela falhou ou ficou sem confirmação e, quando necessário, indica uma ação simples. Use textos públicos curtos e preserve os estados de espera na própria interface. Os detalhes técnicos ficam no Log dev.
- Para diagnóstico, registre a operação, a etapa e a causa no Log dev, com conteúdo sanitizado. A edição pública usa os mesmos avisos simples.
- Na telemetria, envie apenas erros da lista prevista pelo contrato, com consentimento ativo e o endpoint configurado. Use códigos e metadados técnicos mínimos. Exclua texto bruto, conta, personagem, saldo, estoque, credenciais e outros dados de jogo.
- Ao alterar um fluxo de compra ou venda, teste o aviso público e o Log dev em caso de erro, o evento de telemetria permitido e a ausência de envio em caso de sucesso, saldo insuficiente normal ou consentimento desligado. Preserve a revisão antes de repetir uma transação incerta.

## Retorno à Hunt

- Toda rotina de compra ou venda deve devolver o personagem à Hunt de origem ao terminar, em sucesso, falha, saldo insuficiente, venda parcial ou recibo incerto. Capture o destino antes de abrir o Poké Mart e confirme o retorno no jogo. O retorno à Hunt é independente do bloqueio de revisão da transação. Preserve a conta vinculada e não efetue outra compra ou venda durante a recuperação.

## Regressão obrigatória da gaveta

Antes de aceitar uma mudança na gaveta de Compras e Vendas ou em um caminho compartilhado com ela, execute `scripts/test-drawer caminho/do/pokeafk-hub`. Isso inclui alterações no conteúdo da extensão, identidade, worker, ponte nativa, Chrome, atualização e empacotamento. O teste abre as duas abas, modifica as preferências, reinicia um perfil descartável já usado e confere os valores no Hub. O build local e o empacotamento do CI executam o teste antes de oferecer o pacote. Se falhar, corrija e repita antes de entregar.

Se o protocolo entre o Hub e a extensão mudar, use uma nova entrada de service worker no manifesto e incremente a versão. Reproduza a atualização a partir da extensão do pacote afetado com `POKEHUB_DRAWER_PREVIOUS_EXTENSION`. O teste de atualização verifica a extensão realmente executada no navegador e o retorno do catálogo pelo host nativo.

## Encerramento de sessões

- Assim que a entrega cumprir o escopo, confira o resultado, registre o aceite e os limites no dossiê, vincule o responsável por qualquer pendência repassada e atualize o índice e o fechamento no Cérebro. Aplique Settle à sessão concluída e confira o estado no SinaBot. Mantenha abertas as sessões com trabalho próprio restante e as que Yantor reservou explicitamente.

## Acompanhamento paralelo das frentes

Assim que uma frente entrar em teste ou revisão, avance outra frente independente. Implemente, teste e devolva o resultado ao responsável. Para cada execução iniciada, guarde o identificador, confira o resultado terminal e as evidências, corrija falhas recuperáveis e repita até obter um resultado verificável. Registre aceite ou impedimento concreto no dossiê antes de dar a frente por tratada.
