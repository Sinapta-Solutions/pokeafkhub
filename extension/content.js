(() => {
    "use strict";

    const ORIGIN = "https://pokeafk.io";
    const WORKER_URL = chrome.runtime.getURL("worker.js");
    const STATE_KEY = "__pokeafkHubContentState";
    const READY_TYPE = "pokeafk.hub.content.ready";
    const PING_TYPE = "pokeafk.hub.content.ping";
    const PONG_TYPE = "pokeafk.hub.content.pong";
    const REQUEST_TYPE = "pokeafk.hub.shop.request";
    const IDENTITY_TYPE = "pokeafk.hub.account.identity";

    if (globalThis[STATE_KEY] === "ready" || window.top !== window || location.origin !== ORIGIN) return;

    globalThis[STATE_KEY] = "ready";
    const documentHref = location.href;
    const documentToken = crypto.randomUUID();
    let handlingRequest = false;
    let lastIdentity = null;
    let publishingIdentity = false;

    const isRecord = value => value !== null && typeof value === "object" && !Array.isArray(value);
    const hasExactKeys = (value, keys) => isRecord(value)
        && Object.keys(value).sort().join("\u0000") === [...keys].sort().join("\u0000");
    const validId = id => Number.isSafeInteger(id) && id > 0;
    const isCurrentDocument = () => window.top === window
        && location.origin === ORIGIN
        && location.href === documentHref;
    const isWorker = sender => sender.id === chrome.runtime.id
        && sender.url === WORKER_URL;
    const isVisible = element => {
        if (!(element instanceof HTMLElement) || !element.isConnected || element.getClientRects().length === 0) return false;
        const style = getComputedStyle(element);
        return style.visibility !== "hidden" && style.display !== "none" && style.opacity !== "0";
    };
    const readIdentity = () => {
        const empty = { character: null, email: null };
        if (!isCurrentDocument()) return empty;
        const card = document.querySelector(".hud-player");
        const name = card?.querySelector(".hud-trainer-name");
        if (!isVisible(card) || !isVisible(name)) return empty;

        const character = name.textContent?.replace(/\s+/g, " ").trim();
        if (!character || character.length > 80 || /^(guest|convidado|invitado|invité|gast|ospite|游客)$/iu.test(character)) {
            return empty;
        }
        return { character, email: null };
    };
    const publishIdentity = () => {
        if (!isCurrentDocument()) return;
        const identity = readIdentity();
        const serialized = JSON.stringify(identity);
        if (serialized === lastIdentity || publishingIdentity) return;
        publishingIdentity = true;
        let retry = false;
        chrome.runtime.sendMessage({
            type: IDENTITY_TYPE,
            token: documentToken,
            href: documentHref,
            ...identity,
        }).then(reply => {
            const current = JSON.stringify(readIdentity());
            if (isRecord(reply) && reply.ok === true && isCurrentDocument() && current === serialized) {
                lastIdentity = serialized;
            }
            retry = isRecord(reply) && reply.ok === true && isCurrentDocument() && current !== serialized;
        }).catch(() => {}).finally(() => {
            publishingIdentity = false;
            if (retry) publishIdentity();
        });
    };
    const validReturnTarget = value => value === null || (hasExactKeys(value, ["name", "title"])
        && ["VOLTAR À HUNT", "VOLTAR À PESCA"].includes(value.name)
        && typeof value.title === "string"
        && value.title.startsWith("Voltar para "));
    const validRequest = request => {
        if (!isRecord(request) || request.origin !== ORIGIN) return false;
        if (request.action === "open") {
            const fields = ["action", "origin", "items"];
            const desktop = ["locate", "wait"].includes(request.desktop);
            return (hasExactKeys(request, fields) || (desktop && hasExactKeys(request, [...fields, "desktop"])))
                && Array.isArray(request.items)
                && request.items.length > 0
                && request.items.every(item => typeof item === "string" && item.trim() === item && item.length > 0)
                && new Set(request.items).size === request.items.length;
        }
        if (request.action === "buy") {
            const fields = ["action", "origin", "name", "before", "quantity", "total"];
            const desktop = ["item", "cart", "confirm", "receipt"].includes(request.desktop);
            return (hasExactKeys(request, fields) || (desktop && hasExactKeys(request, [...fields, "desktop"])))
                && typeof request.name === "string"
                && request.name.trim() === request.name
                && request.name.length > 0
                && Number.isSafeInteger(request.before)
                && request.before >= 0
                && Number.isSafeInteger(request.quantity)
                && request.quantity > 0
                && Number.isSafeInteger(request.before + request.quantity)
                && Number.isSafeInteger(request.total)
                && request.total >= 0;
        }
        if (request.action === "leave") {
            const fields = ["action", "origin"];
            const desktop = ["locate", "after_close", "verify"].includes(request.desktop)
                && [null, "hunt", "fish"].includes(request.resume);
            return (hasExactKeys(request, fields)
                || hasExactKeys(request, [...fields, "return_to"])
                || (desktop && hasExactKeys(request, [...fields, "desktop", "resume", "return_to"])))
                && (request.return_to === undefined || validReturnTarget(request.return_to));
        }
        return false;
    };

    chrome.runtime.onMessage.addListener((message, sender, sendResponse) => {
        if (!isWorker(sender) || !isRecord(message)) return false;

        if (message.type === PING_TYPE) {
            if (!hasExactKeys(message, ["type", "nonce"])
                || typeof message.nonce !== "string"
                || !isCurrentDocument()) return false;
            sendResponse({
                type: PONG_TYPE,
                nonce: message.nonce,
                token: documentToken,
                href: documentHref,
                identity: readIdentity(),
            });
            return false;
        }

        if (message.type !== REQUEST_TYPE) return false;
        if (!validId(message.id)) return false;
        if (!hasExactKeys(message, ["type", "id", "documentToken", "request"])) {
            sendResponse({ id: message.id, error: "Pedido da extensão inválido." });
            return false;
        }
        if (!isCurrentDocument() || message.documentToken !== documentToken) {
            sendResponse({ id: message.id, error: "A página do jogo mudou. Envie o pedido novamente." });
            return false;
        }
        if (!validRequest(message.request)) {
            sendResponse({ id: message.id, error: "Pedido da loja inválido." });
            return false;
        }
        if (handlingRequest) {
            sendResponse({ id: message.id, error: "Já há uma ação da loja em andamento." });
            return false;
        }
        handlingRequest = true;
        Promise.resolve().then(() => {
            if (!isCurrentDocument()) throw new Error("A página do jogo mudou.");
            if (typeof run !== "function") throw new Error("O adaptador da loja não está disponível.");
            return run(message.request);
        }).then(result => {
            const response = JSON.parse(result);
            if (hasExactKeys(response, ["ok"])) {
                sendResponse({ id: message.id, ok: response.ok });
            } else if (hasExactKeys(response, ["error"]) && typeof response.error === "string") {
                sendResponse({ id: message.id, error: response.error });
            } else {
                sendResponse({ id: message.id, error: "O adaptador retornou uma resposta inválida." });
            }
        }).catch(error => {
            sendResponse({
                id: message.id,
                error: error instanceof Error ? error.message : "Não foi possível concluir o pedido da loja.",
            });
        }).finally(() => {
            handlingRequest = false;
        });
        return true;
    });

    setInterval(publishIdentity, 1500);
    document.addEventListener("visibilitychange", publishIdentity);
    chrome.runtime.sendMessage({ type: READY_TYPE, token: documentToken, href: documentHref }).then(reply => {
        if (!isRecord(reply) || reply.ok !== true) return;
        publishIdentity();
    }).catch(() => {});
    publishIdentity();
})();
