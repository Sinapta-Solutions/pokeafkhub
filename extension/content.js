(() => {
    "use strict";

// pokeafk-drawer-protocol: 2

    const ORIGIN = "https://pokeafk.io";
    const WORKER_URL = chrome.runtime.getURL("worker.js");
    const STATE_KEY = "__pokeafkHubContentState";
    const READY_TYPE = "pokeafk.hub.content.ready";
    const PING_TYPE = "pokeafk.hub.content.ping";
    const PONG_TYPE = "pokeafk.hub.content.pong";
    const REQUEST_TYPE = "pokeafk.hub.shop.request";
    const IDENTITY_TYPE = "pokeafk.hub.account.identity";
    const SUMMARY_TYPE = "pokeafk.hub.account.summary";
    const CONTROL_TYPE = "pokeafk.hub.control";
    const DEV_ACTIVITY_TYPE = "pokeafk.hub.dev.activity";

    if (globalThis[STATE_KEY] === "ready" || window.top !== window || location.origin !== ORIGIN) return;

    globalThis[STATE_KEY] = "ready";
    let documentHref = location.href;
    let documentToken = crypto.randomUUID();
    let handlingRequest = false;
    let localWorkerFailureActive = false;
    let drawer = null;
    let lastIdentity = null;
    let publishingIdentity = false;
    let portrait = null;
    let lastSummary = null;
    let publishedSummaryAt = 0;

    const isRecord = value => value !== null && typeof value === "object" && !Array.isArray(value);
    const hasExactKeys = (value, keys) => isRecord(value)
        && Object.keys(value).sort().join("\u0000") === [...keys].sort().join("\u0000");
    const validId = id => Number.isSafeInteger(id) && id > 0;
    const isCurrentDocument = () => {
        if (window.top !== window || location.origin !== ORIGIN) return false;
        if (location.href !== documentHref) {
            // History navigation keeps this script in the same document.
            documentHref = location.href;
            documentToken = crypto.randomUUID();
            lastIdentity = null;
            lastSummary = null;
            announcePage();
        }
        return true;
    };
    const isWorker = sender => sender.id === chrome.runtime.id
        && sender.url === WORKER_URL;
    const isVisible = element => {
        if (!(element instanceof HTMLElement) || !element.isConnected || element.getClientRects().length === 0) return false;
        const style = getComputedStyle(element);
        return style.visibility !== "hidden" && style.display !== "none" && style.opacity !== "0";
    };
    const readPortrait = card => {
        const sprite = card.querySelector(".hud-avatar .sprite.dressable, .hud-avatar .guest-portrait");
        if (!sprite) return null;
        const style = getComputedStyle(sprite);
        const source = /^url\("(https:\/\/pokeafk\.io\/(?:v\/[a-f\d]+\/)?assets\/chars\/[\w/-]+\.png)"\)$/u
            .exec(style.backgroundImage)?.[1];
        if (!source) return null;

        // The trainer HUD positions both portraits and sprite sheets in CSS pixels.
        const pixels = /^(-?\d+(?:\.\d+)?)px$/u;
        const geometry = [style.width, style.height, ...style.backgroundSize.split(" "),
            ...style.backgroundPosition.split(" ")].map(value => Number(pixels.exec(value)?.[1]));
        if (geometry.length !== 6 || !geometry.every(Number.isFinite)
            || geometry.slice(0, 4).some(value => value <= 0)) return null;

        const key = JSON.stringify([source, ...geometry]);
        if (portrait?.key === key) return portrait.data;
        const pending = { key, data: null };
        portrait = pending;
        const image = new Image();
        image.src = source;
        void image.decode().then(() => {
            if (portrait !== pending || !isCurrentDocument()) return;
            const [width, height, sheetWidth, sheetHeight, x, y] = geometry;
            const canvas = document.createElement("canvas");
            canvas.width = canvas.height = 32;
            const context = canvas.getContext("2d");
            const scale = 32 / Math.max(width, height);
            const left = (32 - width * scale) / 2;
            const top = (32 - height * scale) / 2;
            context.imageSmoothingEnabled = false;
            context.beginPath();
            context.rect(left, top, width * scale, height * scale);
            context.clip();
            context.drawImage(image, left + x * scale, top + y * scale,
                sheetWidth * scale, sheetHeight * scale);
            pending.data = canvas.toDataURL("image/png").split(",")[1];
            publishIdentity();
        }).catch(() => {
            // A missing sprite leaves the character name available.
        });
        return null;
    };
    const trainerCard = () => {
        const cards = [...document.querySelectorAll(".hud-player")].filter(isVisible);
        return cards.length === 1 ? cards[0] : null;
    };
    const readCharacter = (card = trainerCard()) => {
        if (!isCurrentDocument()) return null;
        const names = [...(card?.querySelectorAll('button.hud-trainer-name[data-act="trainer"]') ?? [])].filter(isVisible);
        if (names.length !== 1) return null;

        const character = normalize(names[0].textContent);
        if (!character || character.length > 80 || /^(guest|convidado|invitado|invité|gast|ospite|游客)$/iu.test(character)) {
            return null;
        }
        return character;
    };
    const readIdentity = () => {
        const card = trainerCard();
        const character = readCharacter(card);
        if (!character) return { character: null, email: null, avatar: null, level: null };
        const level = onlyUiInteger(card.querySelector(".hud-trainer-level")?.textContent);
        return {
            character, email: null, avatar: readPortrait(card),
            level: Number.isInteger(level) && level > 0 && level <= 0xffffffff ? level : null,
        };
    };
    const publishIdentity = () => {
        if (!isCurrentDocument()) return;
        const identity = readIdentity();
        const serialized = JSON.stringify(identity);
        if (serialized === lastIdentity || publishingIdentity) return;
        publishingIdentity = true;
        const token = documentToken;
        let retry = false;
        chrome.runtime.sendMessage({
            type: IDENTITY_TYPE,
            token,
            href: documentHref,
            ...identity,
        }).then(reply => {
            const current = JSON.stringify(readIdentity());
            const accepted = isRecord(reply) && reply.ok === true && isCurrentDocument();
            if (accepted && token === documentToken && current === serialized) lastIdentity = serialized;
            retry = token !== documentToken || (accepted && current !== serialized);
        }).catch(() => {}).finally(() => {
            publishingIdentity = false;
            if (retry) publishIdentity();
        });
    };
    const publishSummary = () => {
        if (!isCurrentDocument()) return;
        const text = element => normalize(element?.innerText || element?.textContent).slice(0, 300);
        const effects = [...document.querySelectorAll(".mc-mults > .mc-mult")].filter(isVisible).map(item => ({
            label: text(item.querySelector("small")),
            value: text(item.querySelector("b")),
            source: text(item.querySelector(".mc-mult-sum")),
        }));
        const boosts = effects.length ? [...document.querySelectorAll(".mc-boost.is-on")].slice(0, 32).map(item => ({
            label: text(item.querySelector("h4")),
            description: text(item.querySelector(".mc-boost-x p")),
            time: text(item.querySelector(".mc-boost-t b")),
        })) : [];
        const analyzer = document.querySelector(".ha-widget:not(.aw-widget) .ha-body");
        const shiny = isVisible(analyzer) ? analyzer.querySelector(".ha-tiles .ha-shiny") : null;
        const details = shiny ? [...analyzer.querySelectorAll(
            ".ha-profit-t, .ha-profit-rate, .ha-metric-pair .ha-metric, .ha-tiles .ha-kills, .ha-tiles .ha-catches",
        )].slice(0, 6).map(item => {
            const label = text(item.querySelector(".ha-label"));
            const value = text(item.querySelector("strong, b"));
            const rate = item.matches(".ha-metric") ? item.title.split(" · ")
                .map(part => part.match(/^(.+?)\s*\/h(?:\s|$)/u)?.[1])
                .find(part => part && uiAmount(part) !== null) : null;
            const displayed = item.matches(".ha-profit-rate") && value !== "—" ? `${value}/h` : value;
            return label && value ? [label, displayed, rate && `${rate}/h`].filter(Boolean).join(" · ") : "";
        }).filter(Boolean) : [];
        // The live analyzer's tooltip lists seen and caught in order, without the tile's abbreviations.
        const counts = normalize(shiny?.title).split("·");
        const hunt = shiny && counts.length === 2 ? {
            shiny_seen: onlyUiInteger(counts[0]),
            shiny_caught: onlyUiInteger(counts[1]),
            details,
        } : null;
        const opponent = document.querySelector(".target.opponent:not([data-gw-totem=true])");
        const name = isVisible(opponent) ? normalize(opponent.querySelector(".name")?.title).slice(0, 80) : "";
        const level = onlyUiInteger(opponent?.querySelector(".lv")?.textContent);
        const target = name && Number.isInteger(level) && level > 0 && level <= 0xffffffff
            ? { name, level, sprite: null } : null;
        if (effects.length !== 5 && !hunt && !target) return;
        const latest = { effects: effects.length === 5 ? effects : [], boosts, hunt, hunt_target: target };
        const serialized = JSON.stringify(latest);
        if (serialized === lastSummary && Date.now() - publishedSummaryAt < 60_000) return;
        const token = documentToken;
        chrome.runtime.sendMessage({
            type: SUMMARY_TYPE, token, href: documentHref, summary: latest,
        }).then(reply => {
            if (reply?.ok && isCurrentDocument() && token === documentToken) {
                lastSummary = serialized;
                publishedSummaryAt = Date.now();
            }
        }).catch(() => {});
    };
    const validRequest = request => {
        if (!isRecord(request) || request.origin !== ORIGIN) return false;
        if (request.action === "vote") {
            return hasExactKeys(request, ["action", "origin", "desktop"])
                && ["menu", "open", "verify"].includes(request.desktop);
        }
        if (request.action === "sale") {
            return typeof validSalesRequest === "function" && validSalesRequest(request);
        }
        if (request.action === "open") {
            const fields = ["action", "origin", "items"];
            const desktop = ["locate", "locate_after_panel_close", "wait", "buy_tab", "stock"].includes(request.desktop);
            return (hasExactKeys(request, fields) || (desktop && hasExactKeys(request, [...fields, "desktop"])))
                && Array.isArray(request.items)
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
            const desktop = ["locate", "probe", "after_close", "verify"].includes(request.desktop)
                && [null, "hunt", "fish"].includes(request.resume);
            const pending = request.pending === undefined || (isRecord(request.pending)
                && hasExactKeys(request.pending, ["name", "quantity", "total", "origin"])
                && typeof request.pending.name === "string"
                && request.pending.name.trim() === request.pending.name
                && request.pending.name.length > 0 && request.pending.name.length <= 96
                && Number.isSafeInteger(request.pending.quantity) && request.pending.quantity > 0
                && Number.isSafeInteger(request.pending.total) && request.pending.total > 0
                && request.pending.origin === ORIGIN);
            return (hasExactKeys(request, fields)
                || hasExactKeys(request, [...fields, "return_to"])
                || (desktop && (hasExactKeys(request, [...fields, "desktop", "resume", "return_to"])
                    || (request.desktop === "locate"
                        && hasExactKeys(request, [...fields, "desktop", "resume", "return_to", "pending"])))))
                && pending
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
        if (!hasExactKeys(message, ["type", "id", "documentToken", "character", "request"])) {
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
        const requireCharacter = () => {
            if (!isCurrentDocument() || message.documentToken !== documentToken) {
                throw new Error("A página do jogo mudou durante o pedido.");
            }
            if (message.request.action !== "vote" && document.visibilityState !== "visible") {
                throw new Error("Deixe a aba do PokéAFK ativa para continuar.");
            }
            if (!message.character || readCharacter() !== message.character) {
                publishIdentity();
                throw new Error("A conta mudou ou está desconectada.");
            }
        };
        if (handlingRequest) {
            sendResponse({ id: message.id, error: "Já há uma ação da loja em andamento." });
            return false;
        }
        handlingRequest = true;
        Promise.resolve().then(() => {
            requireCharacter();
            if (typeof run !== "function") throw new Error("O adaptador da loja não está disponível.");
            checkHubCharacter = requireCharacter;
            drawer?.suspend();
            return run(message.request);
        }).then(result => {
            requireCharacter();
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
            checkHubCharacter = undefined;
            handlingRequest = false;
        });
        return true;
    });

    setInterval(publishIdentity, 1500);
    setInterval(publishSummary, 5000);
    document.addEventListener("visibilitychange", publishIdentity);
    function announcePage() {
        const token = documentToken;
        chrome.runtime.sendMessage({ type: READY_TYPE, token, href: documentHref }).then(reply => {
            if (reply?.ok === true && token === documentToken) publishIdentity();
        }).catch(() => {});
    }
    announcePage();
    if (typeof globalThis.mountHubDrawer === "function") {
        const reportDrawerLocalError = (code = "drawer_local_error") => {
            if (!isCurrentDocument()) return;
            try {
                void chrome.runtime.sendMessage({
                    type: DEV_ACTIVITY_TYPE,
                    token: documentToken,
                    href: documentHref,
                    code,
                }).catch(() => {});
            } catch {
                // Diagnostics never change the drawer's existing error flow.
            }
        };
        drawer = globalThis.mountHubDrawer(async (request, expected) => {
            if (!isCurrentDocument()) throw new Error("A página do PokéAFK mudou.");
            const character = readCharacter();
            const token = documentToken;
            if (expected && (!character || character !== expected.character)) {
                reportDrawerLocalError("drawer_identity_changed");
                publishIdentity();
                throw new Error("A conta mudou ou está desconectada.");
            }
            let response;
            try {
                response = await chrome.runtime.sendMessage({
                    type: CONTROL_TYPE, token, href: documentHref, request,
                    character, session: expected?.session ?? null,
                });
            } catch (error) {
                if (isCurrentDocument() && token === documentToken) {
                    if (request.action === "state") {
                        if (!localWorkerFailureActive) reportDrawerLocalError();
                        localWorkerFailureActive = true;
                    } else if (request.action !== "asset") {
                        reportDrawerLocalError();
                    }
                }
                throw error;
            }
            if (!hasExactKeys(response, ["ok"])) {
                throw new Error(response?.error || "O Hub não respondeu.");
            }
            if (!isCurrentDocument() || token !== documentToken) {
                throw new Error("A página do PokéAFK mudou.");
            }
            if (request.action === "state") localWorkerFailureActive = false;
            if (expected && readCharacter() !== character) {
                reportDrawerLocalError("drawer_identity_changed");
                throw new Error("A conta mudou ou está desconectada.");
            }
            return response.ok;
        }, reportDrawerLocalError);
    }
    publishIdentity();
})();
