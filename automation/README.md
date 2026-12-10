# Operação da telemetria do PokéHUB

## Entrada e fila privada

1. Use um destino privado dedicado. A identidade de ingestão deve ter acesso apenas a esse repositório e permissão de leitura de metadados e escrita em Issues. O aplicativo recebe somente a URL HTTPS de `/v1/errors` pelo build (`POKEAFK_TELEMETRY_URL`).
2. Rode `python3 scripts/telemetry-intake.py serve --port 8765` com `POKEHUB_TELEMETRY_DB` apontando para um arquivo absoluto em diretório privado. Publique somente `POST /v1/errors` por um proxy HTTPS autorizado com limite de 512 bytes, tempo máximo de requisição e limite por origem. Configure a rota para dispensar registro de IP, cabeçalhos e corpo.
3. Agende `python3 scripts/telemetry-intake.py drain` na mesma máquina e no mesmo armazenamento. Forneça `POKEHUB_TELEMETRY_DB`, `POKEHUB_TELEMETRY_GITHUB_REPOSITORY`, `POKEHUB_TELEMETRY_GITHUB_ACTOR` e `POKEHUB_TELEMETRY_GITHUB_TOKEN` pelo armazenamento de segredos do serviço. Preserve o arquivo da fila. Se a criação remota for incerta, o registro fica no estado `ambiguous` até a reconciliação confirmar a issue. Investigue valores ambíguos antes de rearmar a entrega.

## Encaminhamento para o SinaBot

1. Na fila privada, copie `telemetry-queue.yml` para `.github/workflows/telemetry-queue.yml` e os dois scripts Python para `scripts/`. Revise as alterações ao workflow nas regras da fila. Defina `POKEHUB_QUEUE_REPO` e `POKEHUB_INTAKE_ACTOR`. Use somente o armazenamento de segredos para `SINABOT_WEBHOOK_URL` e `SINABOT_WEBHOOK_SECRET`.
2. Configure a tarefa nativa **On webhook** do SinaBot no projeto PokéHUB, com **New thread each run** e worktree isolada a partir do ramo `dev` aprovado. Exija HMAC-SHA256 no cabeçalho `x-hub-signature-256`, formato hexadecimal e prefixo `sha256=`. Filtre `body.event` por `pokehub.error.v1`, `body.repository` pelo nome exato da fila e `body.destination` por `pokehub-dev`. Use `{{body.fingerprint}}` como chave de deduplicação. O encaminhador aceita somente issues recém-abertas (até 24 horas).
3. O encaminhador confirma que a build relatada foi publicada no repositório do aplicativo. Para investigar uma interrupção, confira o run da fila antes de repetir. O mesmo fingerprint permite repetir a tentativa durante a janela de entrega sem abrir outro caso. Confira o resultado da execução em **Deliveries** e na sessão criada pelo SinaBot.

## Prova e promoção

1. Ative uma tarefa de correção somente após comprovar isolamento, escopo e identidade de automação. Use um modelo fixo no SinaBot. Ele consulta a issue privada pela referência validada, reúne evidência em fixture e bloqueia casos fora do escopo. Evite interpolar o corpo da issue ou da requisição no prompt.
2. Proteja `dev` com PR obrigatório, verificação do SHA candidato e CI obrigatória, sem bypass para a identidade de automação. A validação precisa comprovar que o mesmo teste falha no commit afetado e passa no candidato. Use execução independente para conferir a evidência antes de integrar. Preserve os controles da edição pública.
3. Quando a configuração estiver validada, `POKEAFK_DEV_RELEASE_ENABLED=true` permite ao workflow promover um push protegido em `dev`. O cliente dev já verifica o digest e o manifesto antes de oferecer **Atualizar e reiniciar**. Combine a primeira publicação com o responsável pela oferta ativa.

A pasta `automation` contém o modelo da fila privada. A rotina de merge depende de provisionamento na identidade e nas regras da organização.
