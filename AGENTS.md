# PokéHUB

Comece pelo índice do projeto no Cérebro em `/home/yantor/Projects/cerebro/Cérebro/PokéAFK Hub/Index.md`.

Use o GitHub Spec Kit para novas entregas. Reserve o próximo número da sequência do projeto, crie `Planos/<tipo>/<NNN-assunto>/` e use a pasta absoluta em `SPECIFY_FEATURE_DIRECTORY`. Escreva `spec.md`, `plan.md` e `tasks.md` com `$speckit-specify`, `$speckit-plan` e `$speckit-tasks`. Atualize o índice com o plano e o vínculo da sessão.

Nomeie as sessões do SinaBot como `[TIPO NN] Título curto`, com o mesmo número do plano. Use `FEAT` para recurso, `BUG` para correção, `CHORE` para manutenção e `TEST` para validação com escopo próprio.

Antes de alterar a interface, leia `Design e interface.md` no Cérebro. Use as referências de Marathon, confira a hierarquia e valide os acentos em português na tela renderizada.

## Mensagens de erro, Log dev e telemetria

- Na interface, traduza falhas para mensagens curtas de produto. O toast rosa de compra ou venda identifica a operação, informa que ela falhou ou ficou sem confirmação e, quando necessário, indica uma ação simples. Use textos públicos explícitos, sem reproduzir a mensagem interna ou o conteúdo do log.
- Para diagnóstico, registre a operação, a etapa e a causa no Log dev, com conteúdo sanitizado. A edição pública usa os mesmos avisos simples.
- Na telemetria, envie apenas erros da lista prevista pelo contrato, com consentimento ativo e o endpoint configurado. Use códigos e metadados técnicos mínimos. Exclua texto bruto, conta, personagem, saldo, estoque, credenciais e outros dados de jogo.
- Ao alterar um fluxo de compra ou venda, teste o aviso público e o Log dev em caso de erro, o evento de telemetria permitido e a ausência de envio em caso de sucesso, saldo insuficiente normal ou consentimento desligado. Preserve a revisão antes de repetir uma transação incerta.

## Retorno à Hunt

- Toda rotina de compra ou venda deve devolver o personagem à Hunt de origem ao terminar, em sucesso, falha, saldo insuficiente, venda parcial ou recibo incerto. Capture o destino antes de abrir o Poké Mart e confirme o retorno no jogo. O retorno à Hunt é independente do bloqueio de revisão da transação. Preserve a conta vinculada e não efetue outra compra ou venda durante a recuperação.

## Regressão obrigatória da gaveta

Antes de aceitar uma mudança na gaveta de Compras e Vendas ou em um caminho compartilhado com ela, execute `scripts/test-drawer caminho/do/pokeafk-hub`. Isso inclui alterações no conteúdo da extensão, identidade, worker, ponte nativa, Chrome, atualização e empacotamento. O teste abre as duas abas, modifica as preferências, reinicia um perfil descartável já usado e confere os valores no Hub. O build local e o empacotamento do CI executam o teste antes de oferecer o pacote. Se falhar, corrija e repita antes de entregar.

## Encerramento de sessões

- Assim que a entrega cumprir o escopo, confira o resultado, registre o aceite e os limites no dossiê, vincule o responsável por qualquer pendência repassada e atualize o índice e o fechamento no Cérebro. Aplique Settle à sessão concluída e confira o estado no SinaBot. Mantenha abertas as sessões com trabalho próprio restante e as que Yantor reservou explicitamente.

## Regressão do Hub

Para cada recurso ou correção, registrar o resultado observável em `scripts/hub-expectations.json` e associar um teste que o comprove. Demonstrar a falha anterior quando aplicável. Atualizar o executor se o teste exigir outra preparação. Executar `scripts/test-hub` antes do aceite. Em falha, ler o log do grupo, corrigir e repetir. Tratar comprovações externas em separado. Nenhum resultado manual, ignorado ou sem evidência conta como aprovação automática.
