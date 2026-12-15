# Operação da telemetria do PokéHUB

## Entrada e fila privada por linha de comando

Para operação contínua, use o serviço descrito em **Fila de issues com entrega automática**. Os comandos abaixo são uma alternativa ao serviço.

1. Use um destino privado dedicado. A identidade de ingestão deve ter acesso apenas a esse repositório e permissão de leitura de metadados e escrita em Issues. O aplicativo recebe somente a URL HTTPS de `/v1/errors` pelo build (`POKEAFK_TELEMETRY_URL`).
2. Rode `python3 scripts/telemetry-intake.py serve --port 8765` com `POKEHUB_TELEMETRY_DB` apontando para um arquivo absoluto em diretório privado. Publique somente `POST /v1/errors` por um proxy HTTPS autorizado com limite de 512 bytes, tempo máximo de requisição e limite por origem. Configure a rota para dispensar registro de IP, cabeçalhos e corpo.
3. Agende `python3 scripts/telemetry-intake.py drain` na mesma máquina e no mesmo armazenamento. Forneça `POKEHUB_TELEMETRY_DB`, `POKEHUB_TELEMETRY_GITHUB_REPOSITORY`, `POKEHUB_TELEMETRY_GITHUB_ACTOR` e `POKEHUB_TELEMETRY_GITHUB_TOKEN` pelo armazenamento de segredos do serviço. Preserve o arquivo da fila. Se a criação remota for incerta, o registro fica no estado `ambiguous` até a reconciliação confirmar a issue. Investigue valores ambíguos antes de rearmar a entrega.

## Encaminhamento para o SinaBot

1. Na fila privada, copie `telemetry-queue.yml` para `.github/workflows/telemetry-queue.yml` e `telemetry-intake.py` e `forward-telemetry.py` para `scripts/`. Revise as alterações ao workflow nas regras da fila. Defina `POKEHUB_QUEUE_REPO` e `POKEHUB_INTAKE_ACTOR`. Use somente o armazenamento de segredos para `SINABOT_WEBHOOK_URL` e `SINABOT_WEBHOOK_SECRET`.
2. Configure a tarefa nativa **On webhook** do SinaBot no projeto PokéHUB, com **New thread each run** e worktree isolada a partir do ramo `dev` aprovado. Exija HMAC-SHA256 no cabeçalho `x-hub-signature-256`, formato hexadecimal e prefixo `sha256=`. Filtre `body.event` por `pokehub.error.v1`, `body.repository` pelo nome exato da fila e `body.destination` por `pokehub-dev`. Use `{{body.fingerprint}}` como chave de deduplicação. O encaminhador aceita somente issues recém-abertas (até 24 horas).
3. O encaminhador confirma que a build relatada foi publicada no repositório do aplicativo. Para investigar uma interrupção, confira o run da fila antes de repetir. O mesmo fingerprint permite repetir a tentativa durante a janela de entrega sem abrir outro caso. Confira o resultado da execução em **Deliveries** e na sessão criada pelo SinaBot.

## Prova e promoção

1. Ative uma tarefa de correção somente após comprovar isolamento, escopo e identidade de automação. Use um modelo fixo no SinaBot. Ele consulta a issue privada pela referência validada, reúne evidência em fixture e bloqueia casos fora do escopo. Evite interpolar o corpo da issue ou da requisição no prompt.
2. Proteja `dev` com PR obrigatório, verificação do SHA candidato e CI obrigatória, sem bypass para a identidade de automação. A validação precisa comprovar que o mesmo teste falha no commit afetado e passa no candidato. Use execução independente para conferir a evidência antes de integrar. Preserve os controles da edição pública.
3. Quando a configuração estiver validada, `POKEAFK_DEV_RELEASE_ENABLED=true` permite ao workflow promover um push protegido em `dev`. O cliente dev já verifica o digest e o manifesto antes de oferecer **Atualizar e reiniciar**. Combine a primeira publicação com o responsável pela oferta ativa.

A pasta `automation` contém o modelo da fila privada. A rotina de merge depende de provisionamento na identidade e nas regras da organização.

## Fila de issues com entrega automática

O serviço de usuário `scripts/pokehub-telemetry.service` executa a entrada local e a reconciliação na mesma fila. Instale `serve-telemetry.py`, `telemetry-releases.py` e `telemetry-intake.py` em `~/.local/lib/pokehub-telemetry/`. Use um diretório privado `~/.config/pokeafk-hub/telemetry/` com arquivos de permissão 0600. Em `issues`, guarde uma credencial dedicada com escrita de Issues somente na fila. Em `builds`, mantenha as versões locais autorizadas, uma por linha. O serviço consulta as publicações oficiais ao iniciar e a cada 15 minutos, respeitando os prazos adicionais do GitHub. Só inclui versões publicadas do canal correspondente com o pacote Linux x86_64. Em caso de falha, conserva a última lista válida em memória. Após reiniciar, apenas a lista local estará disponível até a primeira consulta bem-sucedida. Essa modalidade dispensa um agendamento separado de drain.

A fila valida o repositório privado e o autor antes de criar a issue. O workflow valida novamente o evento e assina o aviso. Para testar uma edição de desenvolvimento local antes da publicação, defina a variável privada `POKEHUB_LOCAL_BUILD` com a mesma identificação exata autorizada em `builds`. As demais versões precisam de release publicada. O contador de ocorrências fica no SQLite local. Se a credencial estiver ausente ou o GitHub estiver indisponível, a entrada guarda os relatos e tenta publicar a cada 60 segundos. Uma criação sem resposta definitiva passa apenas por consulta até o GitHub confirmar a issue. A entrega HTTP 202 confirma a gravação na fila. Confira separadamente a issue, o resultado da ação e o recebimento pelo SinaBot. Uma falha no webhook pode ser reprocessada pela execução original do GitHub em até 24 horas.

A triagem em uso é somente leitura. O jogador mantém o controle do envio opcional. A lista permitida fica em `ALLOWED_ERRORS` em `scripts/telemetry-intake.py`. Ao ampliar o contrato, atualize o validador da fila privada e o receptor antes de distribuir o novo pacote. Execute `python3 -B -m unittest discover -s tests` para validar também o encaminhamento dos códigos.
