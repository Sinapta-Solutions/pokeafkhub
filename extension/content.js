(() => {
    "use strict";

// pokeafk-drawer-protocol: 2

    const ORIGIN = "https://pokeafk.io";
    const WORKER_URL = chrome.runtime.getURL(chrome.runtime.getManifest().background.service_worker);
    const PREVIOUS_WORKER_URL = chrome.runtime.getURL("worker.js");
    const STATE_KEY = "__pokeafkHubContentState";
    const READY_TYPE = "pokeafk.hub.content.ready";
    const STARTUP_TIMEOUT_TYPE = "pokeafk.hub.content.startup_timeout";
    const STARTUP_CLOSED_KEY = "pokeafk.hub.startup.524";
    const PING_TYPE = "pokeafk.hub.content.ping";
    const PONG_TYPE = "pokeafk.hub.content.pong";
    const REQUEST_TYPE = "pokeafk.hub.shop.request";
    const IDENTITY_TYPE = "pokeafk.hub.account.identity";
    const OFFLINE_CONFIRM_TYPE = "pokeafk.hub.offline.confirm";
    const SUMMARY_TYPE = "pokeafk.hub.account.summary";
    const PARTNERS_TYPE = "pokeafk.hub.twitch.partners";
    const CONTROL_TYPE = "pokeafk.hub.control";
    const DEV_ACTIVITY_TYPE = "pokeafk.hub.dev.activity";

    if (globalThis[STATE_KEY] === "ready" || window.top !== window || location.origin !== ORIGIN) return;

    globalThis[STATE_KEY] = "ready";
    let documentHref = location.href;
    let documentToken = crypto.randomUUID();
    const startupToken = documentToken;
    let handlingRequest = false;
    let reconnect = null;
    let visibilityRevision = 0;
    let reloading = false;
    let localWorkerFailureActive = false;
    let drawer = null;
    let failedDirectMechanics = null;
    let nativeMechanicsVisit = null;
    let lastNativeMechanicsVisit = null;
    let hadCharacter = false;
    let lastIdentity = null;
    let workerSupportsLives = false;
    let publishingIdentity = false;
    let portrait = null;
    let lastSummary = null;
    let lastPartnersAt = 0;
    let reportedMissingCalculator = false;
    let publishedSummaryAt = 0;
    const COLLECTION_SAMPLE_INTERVAL = 60_000;
    const COLLECTION_SAMPLE_BUDGET = 6000;
    const COLLECTION_CLEANUP_BUDGET = 1000;
    const COLLECTION_PC_BUDGET = 2800;
    const COLLECTION_MAX_PAGES = 256;
    let nextCollectionAt = 0;
    let collectionRetry = false;
    let collectionVisit = null;
    let collectionPublication = null;
    const liveDiscovery = globalThis.PokeafkLiveDiscovery?.create() ?? null;
    const LIVE_DISCOVERY_ERROR_CODES = new Set([
        "live_discovery.request.invalid_envelope", "live_discovery.request.invalid",
        "live_discovery.scope.document_changed", "live_discovery.scope.account_changed",
        "live_discovery.game.hidden", "live_discovery.game.busy",
        "live_discovery.content.unavailable", "live_discovery.result.invalid_schema",
        "live_discovery.panel.locate.ambiguous", "live_discovery.panel.locate.unrecognized",
        "live_discovery.panel.read.twitch", "live_discovery.panel.read.kick",
        "live_discovery.bridge.game_request_failed",
    ]);

    const isRecord = value => value !== null && typeof value === "object" && !Array.isArray(value);
    const hasExactKeys = (value, keys) => isRecord(value)
        && Object.keys(value).sort().join("\u0000") === [...keys].sort().join("\u0000");
    const validGameHref = value => {
        if (typeof value !== "string" || value.length > 2048) return false;
        try {
            const url = new URL(value);
            return url.origin === ORIGIN && !url.username && !url.password;
        } catch {
            return false;
        }
    };
    const validLiveDiscoveryRequest = request => {
        const base = ["action", "origin", "step", "scan_id"];
        if (request.origin !== ORIGIN || typeof request.scan_id !== "string"
            || !/^[A-Za-z0-9-]{1,64}$/u.test(request.scan_id)) return false;
        const documents = ["document_href", "document_token"];
        if (!validGameHref(request.document_href)
            || typeof request.document_token !== "string"
            || request.document_token.length === 0 || request.document_token.length > 128) return false;
        return request.step === "catalog" && hasExactKeys(request, [...base, ...documents]);
    };
    const validId = id => Number.isSafeInteger(id) && id > 0;
    const isCurrentDocument = () => {
        if (window.top !== window || location.origin !== ORIGIN) return false;
        if (location.href !== documentHref) {
            // History navigation keeps this script in the same document.
            documentHref = location.href;
            documentToken = crypto.randomUUID();
            lastIdentity = null;
            lastSummary = null;
            lastPartnersAt = Date.now();
            failedDirectMechanics = null;
            nativeMechanicsVisit = null;
            lastNativeMechanicsVisit = null;
            announcePage();
        }
        return true;
    };
    const isWorker = sender => sender.id === chrome.runtime.id
        && (sender.url === WORKER_URL || sender.url === PREVIOUS_WORKER_URL);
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
    const observeLiveCatalog = character => {
        if (!liveDiscovery?.observeCatalog) return;
        try {
            liveDiscovery.observeCatalog({
                document,
                href: documentHref,
                location,
                token: documentToken,
                character,
                isVisible,
                isCurrentDocument,
                readCharacter,
                hubDrawerOpen: () => drawer?.isOpen?.() === true,
                now: Date.now,
            });
        } catch {
            // The next catalog request reports a fixed diagnostic if the panel is still unreadable.
        }
    };
    const announcedIdentity = () => {
        const identity = readIdentity();
        if (identity.character && !hadCharacter) {
            hadCharacter = true;
            try {
                sessionStorage.setItem(STARTUP_CLOSED_KEY, "1");
            } catch {
                // Unavailable tab storage already prevents retryStartup. Keep publishing the HUD.
            }
        }
        if (workerSupportsLives) {
            observeLiveCatalog(identity.character);
            identity.lives = identity.character && liveDiscovery
                ? liveDiscovery.readHudSignal({ document, href: documentHref, location, isVisible, isCurrentDocument })
                : { twitch: "unknown", kick: "unknown" };
        }
        return identity;
    };
    const transactionPanels = '[role="alertdialog"], [role="dialog"], .mk-ask, .mart-buy-confirm, '
        + '.mart-batch-confirm, .mart-special, .mart-confirm, .pcx-sale-note, .mart-run, .mart-result';
    function startupTimeout() {
        if (hadCharacter || window.top !== window || documentToken !== startupToken || location.href !== documentHref
            || ![ORIGIN + "/", ORIGIN + "/#play"].includes(documentHref)
            || document.readyState !== "complete" || document.visibilityState !== "visible"
            || handlingRequest || reloading || drawer?.isOpen?.()
            || normalize(document.title) !== "pokeafk.io | 524: A timeout occurred"
            || document.querySelector("form, input, textarea, select, iframe, canvas, .hud-player, .hud-topbar, "
                + ".hud-quick, .reconnect, .modal.open, dialog[open], .mart-mw, .pcx-sale, .cf-turnstile, "
                + "#challenge-running, " + transactionPanels)) {
            return false;
        }
        const status = performance.getEntriesByType("navigation")[0]?.responseStatus;
        if (status !== undefined && status !== 0) return status === 524;
        const heading = normalize(document.querySelector("#cf-error-details h1")?.textContent);
        const code = normalize(document.querySelector(
            "#cf-error-details .cf-error-code, #cf-error-details .code-label",
        )?.textContent);
        return ["524", "Error code 524"].includes(code)
            && (heading === "A timeout occurred" || heading === "A timeout occurred " + code);
    }
    async function retryStartup() {
        const visibility = visibilityRevision;
        try {
            if (!startupTimeout() || sessionStorage.getItem(STARTUP_CLOSED_KEY) !== null) return;
            const reply = await chrome.runtime.sendMessage({
                type: STARTUP_TIMEOUT_TYPE, href: documentHref, token: startupToken,
            });
            if (reply?.retry !== true || visibility !== visibilityRevision || !startupTimeout()
                || sessionStorage.getItem(STARTUP_CLOSED_KEY) !== null) return;
            sessionStorage.setItem(STARTUP_CLOSED_KEY, "1");
            if (sessionStorage.getItem(STARTUP_CLOSED_KEY) !== "1") return;
            // An empty query requests a new document while #play resumes the game.
            location.replace(ORIGIN + "/?#play");
            reloading = true;
        } catch {
            // Fail closed on lost authorization or storage. A refused GET still consumes the attempt.
            return;
        }
    }
    const publishIdentity = () => {
        if (!isCurrentDocument()) return;
        const identity = announcedIdentity();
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
            const accepted = reply?.ok === true && isCurrentDocument();
            if (accepted && token === documentToken) {
                workerSupportsLives = reply.liveHud === true;
                retry = JSON.stringify(announcedIdentity()) !== serialized;
                if (!retry && lastIdentity === null && !identity.character) void retryStartup();
                if (!retry) lastIdentity = serialized;
            }
            retry ||= token !== documentToken;
        }).catch(() => {}).finally(() => {
            publishingIdentity = false;
            if (retry) publishIdentity();
        });
    };
    const calculatorScopes = new WeakMap();
    const missingCalculator = () => {
        const cards = [...document.querySelectorAll(
            '.mc > .mc-main > .mc-hero[data-section="capture"] + .mc-page > .mc-stats'
            + ' > .mc-stat.is-text.has-art:first-child:has(> .mc-stat-art > .mc-calc-ic)',
        )].filter(isVisible);
        if (cards.length !== 1) return null;
        const [card] = cards;
        const character = readCharacter();
        // A panel left mounted across a trainer or document change belongs to the old scope.
        if (!calculatorScopes.has(card)) calculatorScopes.set(card, { character, document_token: documentToken });
        const scope = calculatorScopes.get(card);
        if (!character || scope?.character !== character || scope.document_token !== documentToken) {
            calculatorScopes.set(card, null);
            return null;
        }
        const title = card.querySelector(":scope > .mc-stat-x > small");
        const value = card.querySelector(":scope > .mc-stat-x > b");
        return isVisible(title) && isVisible(value) && normalize(title.textContent) === "Sua calculadora"
            && normalize(value.textContent) === "Nenhuma" ? scope : null;
    };
    const publishPartners = async character => {
        const raw = document.documentElement?.getAttribute?.("data-pokehub-twitch-partners");
        if (!raw || raw.length > 4096) return;
        let feed;
        try {
            feed = JSON.parse(raw);
        } catch {
            return;
        }
        if (!hasExactKeys(feed, ["owner", "at", "channels"])) return;
        const { owner, at, channels } = feed;
        if (!Number.isSafeInteger(at) || at <= lastPartnersAt) return;
        const age = Date.now() - at;
        if (age < 0 || age >= 180_000) return;
        lastPartnersAt = at;
        if (!character || character !== owner || !Array.isArray(channels) || !channels.length
            || channels.length > 64 || new Set(channels).size !== channels.length
            || !channels.every(name => typeof name === "string" && /^[a-z0-9_]{1,25}$/u.test(name))) return;
        try {
            await chrome.runtime.sendMessage({ type: PARTNERS_TYPE, token: documentToken,
                href: documentHref, character, at, channels });
        } catch {
            // A disconnected bridge must not replay an old observation.
        }
    };
    const summaryText = element => normalize(element?.innerText || element?.textContent).slice(0, 300);
    const readEffects = root => {
        const text = summaryText;
        const effects = [...root.querySelectorAll(".mc-mults > .mc-mult")].filter(root === document ? isVisible : shown).map(item => ({
            label: text(item.querySelector("small")),
            value: text(item.querySelector("b")),
            source: text(item.querySelector(".mc-mult-sum")),
        }));
        const boosts = effects.length ? [...root.querySelectorAll(".mc-boost.is-on")].slice(0, 32).map(item => ({
            label: text(item.querySelector("h4")),
            description: text(item.querySelector(".mc-boost-x p")),
            time: text(item.querySelector(".mc-boost-t b")),
        })) : [];
        return { effects, boosts };
    };
    let lastVisit = null;
    let lastSummaryDiagnostic = null;
    const summaryDiagnostic = code => {
        if (lastSummaryDiagnostic === code) return;
        lastSummaryDiagnostic = code;
        if (code) reportDrawerLocalError(code);
    };
    const mechanicsBlocker = panel => {
        if (document.querySelector('.hud-auto-panel.open, [data-panel="auto"], [data-panel="settings"]')) {
            return "summary_effects_settings";
        }
        if (textElements(".zone-fade.on, .zone-loading, .reconnect:not(.ok):not(.out)").length
            || document.querySelector(".hud-quick button.back")) return "summary_effects_activity";
        const wrapper = panel?.closest(".modal");
        const unrelated = element => element !== panel && element !== wrapper;
        if (screenPanels().some(unrelated)
            || [...document.querySelectorAll('.modal.open, [data-win="mechanics"]')].some(unrelated)) {
            return "summary_effects_panel";
        }
        if (textElements(awayBlockers).some(unrelated)) return "summary_effects_overlay";
        return null;
    };
    const waitForMechanics = read => new Promise(resolve => {
        let settled = false;
        const observer = new MutationObserver(() => {
            const value = read();
            if (value) finish(value);
        });
        const finish = value => {
            if (settled) return;
            settled = true;
            observer.disconnect();
            clearTimeout(timeout);
            resolve(value);
        };
        // shortcut: 250 ms mount wait, increase only if the public UI defers beyond this window.
        const timeout = setTimeout(() => finish(read()), 250);
        observer.observe(document.documentElement, {
            childList: true, subtree: true, attributes: true, attributeFilter: ["class"],
        });
        const value = read();
        if (value) finish(value);
    });
    let quietUntil = 0;
    const mechanicsPanel = () => {
        const windows = document.querySelectorAll('.modal.open [data-win="mechanics"]');
        return windows.length === 1 ? windows[0] : null;
    };
    const clearNativeMechanics = () => {
        nativeMechanicsVisit = null;
    };
    // Updating trainer XP can replace the entire menu before the pointer arrives.
    const collectionMenuControl = (element, selector) => {
        if (element.isConnected || !selector) return element;
        const buttons = textElements(selector, enabled);
        return buttons.length === 1 ? buttons[0] : null;
    };
    for (const event of ["pointerdown", "keydown", "wheel"]) {
        document.addEventListener(event, input => {
            if (!input.isTrusted) return;
            const now = Date.now();
            quietUntil = now + 5000;
            const visit = collectionVisit || nativeMechanicsVisit;
            if (!visit) return;
            const path = typeof input.composedPath === "function" ? input.composedPath() : [];
            const expected = visit.expected;
            if (event === "pointerdown" && expected && now <= expected.until
                && input.button === 0 && input.isPrimary !== false && input.pointerType === "mouse"
                && Math.abs(input.clientX - expected.x) <= 4 && Math.abs(input.clientY - expected.y) <= 4
                && path.includes(visit.resolveControl ? visit.resolveControl()
                    : collectionMenuControl(expected.element, expected.menuSelector))) {
                visit.expected = null;
                visit.proof = { step: expected.step, at: now, quietUntil };
                if (visit === collectionVisit) visit.lastClickQuiet = quietUntil;
                visit.expiresAt = now + 12000;
                return;
            }
            if (visit === collectionVisit) {
                visit.interrupted = true;
                visit.interruptedCode = "summary_collection_user_input";
                visit.expected = null;
                return;
            }
            if (now > visit.expiresAt) clearNativeMechanics();
            else {
                visit.interrupted = true;
                visit.interruptedCode = "summary_effects_game_busy";
                visit.expected = null;
                visit.proof = null;
            }
        }, { capture: true, passive: true });
    }
    const sameMechanicsIdentity = (left, character, request) => left?.character === character
        && left.token === request.document_token && left.href === request.document_href;
    const nativeMechanicsSafe = (character, request, visit, panel, proofStep) => {
        const now = Date.now();
        if (nativeMechanicsVisit && (now > nativeMechanicsVisit.expiresAt
            || !sameMechanicsIdentity(nativeMechanicsVisit, character, request))) clearNativeMechanics();
        const fail = code => {
            if (visit && nativeMechanicsVisit === visit) {
                visit.interrupted = true;
                visit.interruptedCode = code;
            }
            summaryDiagnostic(code);
            return false;
        };
        if (!sameMechanicsIdentity(failedDirectMechanics, character, request)
            || !isCurrentDocument() || documentHref !== request.document_href
            || documentToken !== request.document_token || readCharacter() !== character || !lastIdentity) {
            return fail("summary_effects_identity_changed");
        }
        const currentVisit = nativeMechanicsVisit;
        if (visit && currentVisit !== visit) return false;
        if (visit?.interrupted) {
            return fail(visit.interruptedCode || "summary_effects_game_busy");
        }
        const proof = proofStep && currentVisit?.proof?.step === proofStep ? currentVisit.proof : null;
        if (proofStep && (!proof || now - proof.at >= 8000)) {
            clearNativeMechanics();
            return fail("summary_effects_game_busy");
        }
        const ownQuiet = proof && proof.quietUntil === quietUntil && now - proof.at < 5000;
        if (document.visibilityState !== "visible" || !handlingRequest || reloading
            || drawer?.isOpen?.() || marketHasPending() || (now < quietUntil && !ownQuiet)
            || document.querySelector(':is(input, textarea, [contenteditable]):focus')) {
            return fail("summary_effects_game_busy");
        }
        const blocker = mechanicsBlocker(panel);
        if (blocker) {
            return fail(blocker);
        }
        if (panel && (mechanicsPanel() !== panel || !panel.isConnected
            || (visit?.wrapper && panel.closest(".modal") !== visit.wrapper))) {
            return fail("summary_effects_panel");
        }
        return true;
    };
    const stopNativeMechanics = (visit, fallback = "summary_effects_game_busy") => {
        const code = visit?.interruptedCode || fallback;
        summaryDiagnostic(code);
        clearNativeMechanics();
        throw new Error(code);
    };
    // An obscured game can deliver the authorized click on a later frame.
    const waitForBackgroundPointer = async visit => {
        const until = visit.expected?.until ?? 0;
        while (visit.expected && !visit.interrupted && Date.now() < until) {
            await new Promise(resolve => setTimeout(resolve, 25));
        }
    };
    const nativeMechanicsStep = async (request, character) => {
        if (request.step === "open" && !collectionVisit) {
            const result = runCollectionSample(character, request);
            const started = collectionVisit;
            if (started) {
                return new Promise(resolve => {
                    started.reply = resolve;
                    const finish = () => {
                        if (collectionVisit === started) collectionVisit = null;
                        started.reply({ done: true });
                    };
                    result.then(finish, () => {
                        summaryDiagnostic("summary_effects_panel");
                        finish();
                    });
                });
            }
            if (await result) return { done: true };
        }
        if (collectionVisit || request.step === "point" || request.step === "continue") {
            const visit = collectionVisit;
            try {
                return await collectionStep(visit, request, character);
            } catch (error) {
                const stage = visit?.historyStage || visit?.pcStage;
                if (stage) reportDrawerLocalError(stage);
                throw error;
            }
        }
        if (!failedDirectMechanics || !sameMechanicsIdentity(failedDirectMechanics, character, request)) {
            return { done: true };
        }
        if (nativeMechanicsVisit && (Date.now() > nativeMechanicsVisit.expiresAt
            || !sameMechanicsIdentity(nativeMechanicsVisit, character, request))) clearNativeMechanics();
        let visit = nativeMechanicsVisit;
        if (request.step !== "open" && !visit) throw new Error("summary_effects_game_busy");
        if (visit?.expected && request.step !== "open") {
            await waitForBackgroundPointer(visit);
            if (nativeMechanicsVisit !== visit) throw new Error("summary_effects_game_busy");
            if (!visit.interrupted && !visit.expected && (request.step === "boosts" || request.step === "close")) {
                return { locate: true };
            }
        }
        if (visit?.interrupted) return stopNativeMechanics(visit);
        if (request.step === "open") {
            if (visit) return { done: true };
            if (sameMechanicsIdentity(lastNativeMechanicsVisit, character, request)
                && Date.now() - lastNativeMechanicsVisit.at < 45000) return { done: true };
            if (sendingSummary?.token === documentToken
                || !nativeMechanicsSafe(character, request, null, null, null)) return { done: true };
            const launchers = textElements("button.ha-launch.mc-launch", enabled);
            if (launchers.length !== 1 || mechanicsPanel()) return { done: true };
            const pointer = pointFor(launchers[0], ORIGIN, false);
            nativeMechanicsVisit = {
                character, token: request.document_token, href: request.document_href,
                panel: null, expected: {
                    step: "open", element: launchers[0], x: pointer.x, y: pointer.y, until: Date.now() + 2000,
                },
                proof: null, expiresAt: Date.now() + 12000,
            };
            return { pointer };
        }
        if (!visit || !sameMechanicsIdentity(visit, character, request)) return { done: true };
        if (request.step === "boosts") {
            if (visit.proof?.step !== "open") return stopNativeMechanics(visit);
            let panel = mechanicsPanel();
            if (!nativeMechanicsSafe(character, request, visit, panel, "open")) return stopNativeMechanics(visit);
            if (!panel) {
                panel = await waitForMechanics(mechanicsPanel);
                if (!nativeMechanicsSafe(character, request, visit, panel, "open")) return stopNativeMechanics(visit);
            }
            if (!panel) {
                summaryDiagnostic("summary_effects_mechanics_unavailable");
                clearNativeMechanics();
                throw new Error("summary_effects_mechanics_unavailable");
            }
            visit.wrapper = panel.closest(".modal");
            if (!visit.wrapper) {
                summaryDiagnostic("summary_effects_panel");
                clearNativeMechanics();
                throw new Error("summary_effects_panel");
            }
            visit.panel = panel;
            const close = panel.querySelector(':scope > .band > button.close[aria-label="Fechar"]');
            if (!close || !enabled(close)) {
                summaryDiagnostic("summary_effects_panel");
                clearNativeMechanics();
                throw new Error("summary_effects_panel");
            }
            if (panel.querySelector(".mc-mults")) {
                visit.proof = { ...visit.proof, step: "boosts" };
                return { skip: true };
            }
            const tabs = panel.querySelectorAll('button.mc-rail-i[data-mc-go="boosts"]');
            if (tabs.length !== 1 || !enabled(tabs[0])) {
                summaryDiagnostic("summary_effects_boosts_unavailable");
                clearNativeMechanics();
                throw new Error("summary_effects_boosts_unavailable");
            }
            const pointer = pointFor(tabs[0], ORIGIN, false);
            visit.expected = { step: "boosts", element: tabs[0], x: pointer.x, y: pointer.y, until: Date.now() + 2000 };
            visit.proof = null;
            return { pointer };
        }
        if (request.step === "close") {
            const panel = mechanicsPanel();
            if (visit.proof?.step !== "boosts" || !panel || panel.closest(".modal") !== visit.wrapper) {
                return stopNativeMechanics(visit, "summary_effects_panel");
            }
            if (!nativeMechanicsSafe(character, request, visit, panel, "boosts")) return stopNativeMechanics(visit);
            visit.panel = panel;
            const close = panel.querySelector(':scope > .band > button.close[aria-label="Fechar"]');
            if (!close || !enabled(close)) {
                summaryDiagnostic("summary_effects_panel");
                clearNativeMechanics();
                throw new Error("summary_effects_panel");
            }
            const sample = readEffects(panel);
            visit.sampleComplete = sample.effects.length === 5;
            visit.sample = sample;
            const pointer = pointFor(close, ORIGIN, false);
            visit.expected = { step: "close", element: close, x: pointer.x, y: pointer.y, until: Date.now() + 2000 };
            visit.proof = null;
            return { pointer };
        }
        if (request.step === "verify") {
            const openPanel = mechanicsPanel();
            const guardPanel = openPanel === visit.panel ? visit.panel : null;
            if (visit.proof?.step !== "close") return stopNativeMechanics(visit);
            if (!nativeMechanicsSafe(character, request, visit, guardPanel, "close")) return stopNativeMechanics(visit);
            if (openPanel || document.querySelector(".modal.open")) {
                summaryDiagnostic("summary_effects_panel");
                clearNativeMechanics();
                throw new Error("summary_effects_panel");
            }
            visit.sampleDelivered = await publishSummary(false, visit.sample);
            if (!nativeMechanicsSafe(character, request, visit, null, "close")) return stopNativeMechanics(visit);
            if (visit.sampleComplete !== true || visit.sampleDelivered !== true) {
                return stopNativeMechanics(visit, "summary_effects_values_unavailable");
            }
            summaryDiagnostic(null);
            lastNativeMechanicsVisit = {
                character, token: request.document_token, href: request.document_href, at: Date.now(),
            };
            clearNativeMechanics();
            return { done: true };
        }
        return { done: true };
    };
    const summaryEffects = async (character, tick) => {
        const visible = readEffects(document);
        if (visible.effects.length === 5) {
            summaryDiagnostic(null);
            return visible;
        }
        if (!tick) return visible;
        if (document.visibilityState !== "visible") {
            summaryDiagnostic("summary_effects_hidden");
            return visible;
        }
        if (document.readyState !== "complete" || !lastIdentity) {
            summaryDiagnostic("summary_effects_not_ready");
            return visible;
        }
        if (visible.effects.length) {
            summaryDiagnostic("summary_effects_values_unavailable");
            return visible;
        }
        if (handlingRequest || reloading || drawer?.isOpen?.() || marketHasPending()
            || Date.now() < quietUntil || document.querySelector(':is(input, textarea, [contenteditable]):focus')) {
            summaryDiagnostic("summary_effects_game_busy");
            return visible;
        }
        if (sameMechanicsIdentity(failedDirectMechanics, character, {
            document_token: documentToken, document_href: documentHref,
        })) return visible;
        if (lastVisit?.character === character && lastVisit.token === documentToken
            && Date.now() - lastVisit.at < 45000) return visible;
        const blocker = mechanicsBlocker();
        if (blocker) {
            summaryDiagnostic(blocker);
            return visible;
        }
        if (readCharacter() !== character) {
            summaryDiagnostic("summary_effects_identity_changed");
            return visible;
        }
        const launchers = textElements("button.ha-launch.mc-launch", enabled);
        if (launchers.length !== 1) {
            summaryDiagnostic("summary_effects_launcher_unavailable");
            return visible;
        }

        // The game can mount the mechanics sheet on the next microtask or paint.
        lastVisit = { character, token: documentToken, at: Date.now() };
        launchers[0].click();
        const safeVisit = panel => {
            if (!isCurrentDocument() || lastVisit.token !== documentToken || readCharacter() !== character) {
                summaryDiagnostic("summary_effects_identity_changed");
                return false;
            }
            if (document.visibilityState !== "visible" || handlingRequest || reloading || drawer?.isOpen?.()
                || marketHasPending() || Date.now() < quietUntil
                || document.querySelector(':is(input, textarea, [contenteditable]):focus')) {
                summaryDiagnostic("summary_effects_game_busy");
                return false;
            }
            const blocker = mechanicsBlocker(panel);
            if (blocker) {
                summaryDiagnostic(blocker);
                return false;
            }
            if (panel && (mechanicsPanel() !== panel || !panel.isConnected)) {
                summaryDiagnostic("summary_effects_panel");
                return false;
            }
            return true;
        };
        const panel = await waitForMechanics(mechanicsPanel);
        if (!safeVisit(panel)) return visible;
        if (!panel) {
            failedDirectMechanics = { character, token: documentToken, href: documentHref, at: Date.now() };
            summaryDiagnostic("summary_effects_mechanics_unavailable");
            return visible;
        }
        failedDirectMechanics = null;
        const close = panel.querySelector(':scope > .band > button.close[aria-label="Fechar"]');
        if (!close || !enabled(close)) {
            summaryDiagnostic("summary_effects_panel");
            return visible;
        }
        try {
            if (!safeVisit(panel)) return visible;
            if (!panel.querySelector(".mc-mults")) {
                let tabs = panel.querySelectorAll('button.mc-rail-i[data-mc-go="boosts"]');
                if (!tabs.length) {
                    await waitForMechanics(() => panel.isConnected
                        && (panel.querySelector(".mc-mults")
                            || panel.querySelector('button.mc-rail-i[data-mc-go="boosts"]')));
                    if (!safeVisit(panel)) return visible;
                    tabs = panel.querySelectorAll('button.mc-rail-i[data-mc-go="boosts"]');
                }
                if (!panel.querySelector(".mc-mults")) {
                    if (tabs.length !== 1 || !enabled(tabs[0])) {
                        summaryDiagnostic("summary_effects_boosts_unavailable");
                        return visible;
                    }
                    tabs[0].click();
                }
            }
            const effects = panel.isConnected ? readEffects(panel) : visible;
            if (effects.effects.length === 5) summaryDiagnostic(null);
            else summaryDiagnostic("summary_effects_values_unavailable");
            return effects;
        } finally {
            if (safeVisit(panel) && panel.contains(close) && enabled(close)) close.click();
        }
    };
    const collectionPcWindow = () => {
        const windows = [...document.querySelectorAll('.modal.open [data-win="pc"]')].filter(isVisible);
        return windows.length === 1 ? windows[0] : null;
    };
    const collectionHistoryWindow = () => {
        const windows = [...document.querySelectorAll('.modal.open [data-win="capman"]')].filter(isVisible);
        return windows.length === 1 ? windows[0] : null;
    };
    const collectionTargetName = () => {
        const targets = [...document.querySelectorAll(".target.opponent:not([data-gw-totem=true])")].filter(isVisible);
        if (targets.length !== 1) return null;
        const name = normalize(targets[0].querySelector(".name")?.title).slice(0, 80);
        return name || null;
    };
    const collectionFoldName = value => normalize(value).normalize("NFD")
        .replace(/\p{M}/gu, "").toLocaleLowerCase("pt-BR");
    const collectionFields = (sample, character, token, href, targetName, now) => {
        if (!sample || sample.character !== character || sample.token !== token || sample.href !== href) return null;
        const age = now - sample.at;
        const fresh = Number.isSafeInteger(sample.at) && age >= 0 && age < 90_000;
        const history = sample.species_history;
        const validHistory = history === null || (hasExactKeys(history, ["name", "seen", "caught"])
            && typeof history.name === "string" && history.name.length > 0 && history.name.length <= 80
            && Number.isSafeInteger(history.seen) && history.seen >= 0
            && Number.isSafeInteger(history.caught) && history.caught >= 0);
        const counts = sample.pc_counts;
        const validCounts = counts === null || (Array.isArray(counts) && counts.length === 2
            && counts.every(value => Number.isSafeInteger(value) && value >= 0));
        const validMissingCalculator = sample.collection_missing_calculator === undefined
            || typeof sample.collection_missing_calculator === "boolean";
        if (!validHistory || !validCounts || !validMissingCalculator || !fresh) {
            return { species_history: null, pc_counts: null };
        }
        // Missing leaves the previous reading on its own clock. Null explicitly clears it.
        if (sample.historyPending && counts && !history) return { pc_counts: counts };
        return {
            species_history: history && targetName === history.name ? history : null,
            pc_counts: counts,
            ...(typeof sample.collection_missing_calculator === "boolean"
                ? { collection_missing_calculator: sample.collection_missing_calculator } : {}),
        };
    };
    // The host authorizes each position separately, after any slow page read.
    const collectionStep = async (visit, request, character) => {
        if (!visit?.resume || visit.interrupted || !sameMechanicsIdentity(visit, character, request)) {
            throw new Error("summary_effects_game_busy");
        }
        if (request.step === "point" && !visit.expected && !visit.proof) {
            const { menuSelector } = visit;
            const element = visit.resolveControl ? visit.resolveControl() : collectionMenuControl(visit.control, menuSelector);
            if (!element && visit.resolveControl && !visit.cleanupMode && visit.wrapper?.isConnected
                && collectionSafe(visit, collectionHistoryWindow())) {
                // A point request can return only a pointer or done. Resolve the cleanup step here.
                const cleanup = await new Promise(resolve => {
                    visit.reply = resolve;
                    visit.resume("missed");
                });
                return cleanup.locate ? collectionStep(visit, request, character) : cleanup;
            }
            if (!element) throw new Error("summary_effects_panel");
            const panel = element.closest('[data-win="pc"], [data-win="capman"]');
            if (!element.isConnected || !collectionSafe(visit, panel)
                || (visit.away && ordinaryAwayClose() !== element)) throw new Error("summary_effects_panel");
            const pointer = pointFor(element, ORIGIN, !!panel);
            if (element.matches('button[data-act="catchManage"]')) {
                const menu = element.closest("#hud-pmenu.open");
                if (!menu) throw new Error("summary_effects_panel");
                visit.listChanged = false;
                visit.listObserver = new MutationObserver(records => {
                    for (const { addedNodes } of records) {
                        for (const node of addedNodes) {
                            const view = node.matches?.(".cmg") ? node : node.querySelector?.(".cmg");
                            if (!view) continue;
                            if (visit.initialList && visit.initialList !== view) visit.listChanged = true;
                            visit.initialList = view;
                        }
                    }
                });
                visit.listObserver.observe(document.body, { childList: true, subtree: true });
            }
            visit.expected = { step: "point", element, menuSelector, x: pointer.x, y: pointer.y, until: Date.now() + 750 };
            if (visit.away) dismissedAway.add(visit.away);
            return { pointer };
        }
        if (request.step === "continue") await waitForBackgroundPointer(visit);
        // Keep the host exchange open for cleanup of our own sheet after a lost click.
        if (request.step === "continue" && visit.expected && !visit.interrupted && !visit.cleanupMode
            && visit.wrapper?.isConnected && (visit.control.closest(".modal") === visit.wrapper
                || (visit.resolveControl && collectionHistoryWindow()?.closest(".modal") === visit.wrapper))) {
            visit.expected = null;
            return new Promise(resolve => {
                visit.reply = resolve;
                visit.resume("missed");
            });
        }
        if (request.step !== "continue" || visit.interrupted || visit.proof?.step !== "point"
            || Date.now() - visit.proof.at > 2000) throw new Error("summary_effects_game_busy");
        return new Promise(resolve => {
            visit.reply = resolve;
            visit.resume(true);
        });
    };
    const clickCollection = async (visit, element, resolveControl = null) => {
        if (!visit.native) return element.click();
        await Promise.resolve();
        const delivered = await new Promise(resolve => {
            const timer = setTimeout(() => visit.resume(false), 2500);
            visit.control = element;
            visit.resolveControl = resolveControl;
            visit.menuSelector = element.matches("button.hud-pmenu-btn")
                ? 'button.hud-pmenu-btn[data-act="playerMenu"][aria-expanded="' + element.getAttribute("aria-expanded") + '"]'
                : element.matches('button[data-act="catchManage"]')
                    ? '#hud-pmenu.open button[data-act="catchManage"]' : null;
            visit.proof = null;
            visit.resume = success => {
                clearTimeout(timer);
                visit.resume = null;
                resolve(success);
            };
            visit.reply({ locate: true });
        });
        if (delivered === "missed") throw new Error("summary_effects_game_busy");
        if (!delivered || visit.interrupted || visit.proof?.quietUntil !== quietUntil) {
            visit.interrupted = true;
            if (!delivered && (visit.historyStage || visit.pcStage)) {
                reportDrawerLocalError(visit.historyStage || visit.pcStage);
            }
            throw new Error("summary_effects_game_busy");
        }
    };
    const collectionBlocker = (panel, away = null) => {
        if (document.querySelector('.hud-auto-panel.open, [data-panel="auto"], [data-panel="settings"]')) {
            return "summary_effects_settings";
        }
        if (textElements(".zone-fade.on, .zone-loading, .reconnect:not(.ok):not(.out), .hud-quick button.back").length) {
            return "summary_effects_activity";
        }
        const wrapper = panel?.closest(".modal");
        const belongsToVisit = element => element === panel || element === wrapper || element === away
            || (wrapper && wrapper.contains(element) && element.matches("#pc-filters"));
        if (screenPanels().some(element => !belongsToVisit(element))) return "summary_effects_panel";
        if (textElements(awayBlockers).some(element => !belongsToVisit(element))) {
            return "summary_effects_overlay";
        }
        if (textElements(transactionPanels).some(element => {
            if (element.matches(".mk-ask, .mart-buy-confirm, .mart-batch-confirm, .mart-special, .mart-confirm, "
                + ".pcx-sale-note, .mart-run, .mart-result, [role=alertdialog]")) return true;
            return !belongsToVisit(element);
        })) return "summary_effects_panel";
        return null;
    };
    const collectionSafe = (visit, panel = null) => {
        const now = Date.now();
        const deadline = visit?.cleanupMode
            ? visit.cleanupPhaseDeadlineAt ?? visit.cleanupDeadlineAt
            : visit?.phaseDeadline ?? visit?.deadlineAt;
        if (!visit || visit.interrupted || !visit.nativeReserved || !handlingRequest
            || !isCurrentDocument() || visit.token !== documentToken || visit.href !== documentHref
            || visit.character !== readCharacter() || !lastIdentity || document.readyState !== "complete"
            || document.visibilityState !== "visible" || reloading || drawer?.isOpen?.()
            || marketHasPending() || (now < quietUntil && visit.lastClickQuiet !== quietUntil)
            || !Number.isFinite(deadline) || now >= deadline
            || document.querySelector(':is(input, textarea, [contenteditable]):focus')
            ) return false;
        if (collectionBlocker(panel, visit.away)) return false;
        const wrapper = panel?.closest(".modal");
        return !panel || (isVisible(panel) && wrapper && (!visit.wrapper || visit.wrapper === wrapper));
    };
    const waitForCollection = async (visit, read, panelForSafety = null, milliseconds = 1400) => {
        const overallDeadline = visit?.cleanupMode
            ? visit.cleanupPhaseDeadlineAt ?? visit.cleanupDeadlineAt
            : visit?.phaseDeadline ?? visit?.deadlineAt;
        const deadline = Math.min(Date.now() + milliseconds, overallDeadline ?? 0);
        do {
            const panel = panelForSafety?.() ?? null;
            if (!collectionSafe(visit, panel)) return null;
            const value = read();
            if (value !== null && value !== undefined && value !== false) return value;
            await new Promise(resolve => setTimeout(resolve, 35));
        } while (Date.now() < deadline);
        if (!collectionSafe(visit, panelForSafety?.() ?? null)) return null;
        return read();
    };
    const collectionCount = text => {
        const count = onlyUiInteger(text);
        return Number.isSafeInteger(count) && count >= 0 ? count : null;
    };
    const collectionPageInfo = (panel, total) => {
        const pages = Math.max(1, Math.ceil(total / 40));
        if (pages > COLLECTION_MAX_PAGES) return null;
        const statuses = [...panel.querySelectorAll(".t5-pc-pages > b")].filter(isVisible).map(status => {
            const parts = normalize(status.textContent).split(/\s*\/\s*/u);
            if (parts.length !== 2) return null;
            const page = collectionCount(parts[0]);
            const count = collectionCount(parts[1]);
            return page && count ? { page, pages: count } : null;
        });
        if (pages === 1 && !statuses.length) return { page: 1, pages };
        if (!statuses.length || statuses.length > 2 || statuses.some(status => !status
            || status.pages !== pages || status.page < 1 || status.page > pages
            || status.page !== statuses[0]?.page)) return null;
        return statuses[0];
    };
    const collectionPage = (panel, expectedPage, total) => {
        const box = panel.querySelector('[data-pc-zone="box"]');
        const count = collectionCount(box?.querySelector(".t5-count")?.textContent);
        const info = box && count === total ? collectionPageInfo(panel, total) : null;
        if (!info || info.page !== expectedPage) return null;
        const cards = [...box.querySelectorAll(".t5-mon[data-pc]")].filter(isVisible);
        const expectedCards = total ? Math.min(40, total - (expectedPage - 1) * 40) : 0;
        if (cards.length !== expectedCards) return null;
        const parsed = [];
        for (const card of cards) {
            const id = card.dataset.pc;
            const tiers = [...card.classList].filter(value => /^t[1-5]$/u.test(value));
            const tier = tiers.length === 1 ? Number(tiers[0].slice(1)) : 0;
            if (!id || id.length > 128 || /\p{Cc}/u.test(id) || !tier) return null;
            parsed.push({ id, tier });
        }
        return { panel, info, parsed };
    };
    const collectionCloseButton = panel => {
        const buttons = [...panel.querySelectorAll(':scope > .band > button.close[aria-label="Fechar"]')]
            .filter(button => isVisible(button) && enabled(button));
        return buttons.length === 1 ? buttons[0] : null;
    };
    const closeCollectionWindow = async (visit, panel, wrapper) => {
        if (!panel || !wrapper || !wrapper.isConnected || !wrapper.classList.contains("open")
            || !collectionSafe(visit, panel) || panel.closest(".modal") !== wrapper) return false;
        const close = collectionCloseButton(panel);
        if (!close) return false;
        await clickCollection(visit, close, () => {
            const current = panel.matches('[data-win="capman"]') ? collectionHistoryWindow() : collectionPcWindow();
            return current?.closest(".modal") === wrapper ? collectionCloseButton(current) : null;
        });
        const overallDeadline = visit.cleanupMode ? visit.cleanupPhaseDeadlineAt ?? visit.cleanupDeadlineAt
            : visit.phaseDeadline ?? visit.deadlineAt;
        const deadline = Math.min(Date.now() + 500, overallDeadline);
        while (Date.now() < deadline) {
            if (visit.interrupted || !isCurrentDocument() || visit.token !== documentToken
                || visit.href !== documentHref || visit.character !== readCharacter()) return false;
            if (!wrapper.isConnected || !wrapper.classList.contains("open")) return true;
            await new Promise(resolve => setTimeout(resolve, 35));
        }
        return !wrapper.isConnected || !wrapper.classList.contains("open");
    };
    const samplePcCounts = async visit => {
        if (!collectionSafe(visit)) return null;
        visit.pcStage = "summary_collection_pc_button";
        const launchers = textElements('.hud-topbar button[data-act="pc"]', enabled);
        if (launchers.length !== 1) return null;
        visit.phaseDeadline = Math.min(visit.deadlineAt, Date.now() + (visit.native ? 6000 : COLLECTION_PC_BUDGET));
        let wrapper = null;
        let firstPage = null;
        let complete = false;
        const counts = [0, 0];
        const ids = new Set();
        try {
            visit.pcStage = "summary_collection_pc_open";
            await clickCollection(visit, launchers[0]);
            let panel = await waitForCollection(visit, collectionPcWindow, collectionPcWindow, 1800);
            if (!panel) {
                if (!visit.interrupted && collectionSafe(visit)) requireNativeCollection = true;
                return null;
            }
            wrapper = panel.closest(".modal");
            visit.wrapper = wrapper;
            if (!wrapper || !collectionSafe(visit, panel)) return null;
            visit.pcStage = "summary_collection_pc_box";
            const box = panel.querySelector('[data-pc-zone="box"]');
            const total = collectionCount(box?.querySelector(".t5-count")?.textContent);
            if (total === null || Math.ceil(total / 40) > COLLECTION_MAX_PAGES) return null;
            const filter = panel.querySelector("button[data-pc-filters]");
            const selected = panel.querySelector("button[data-pc-select]");
            if ((total > 0 && (!filter || filter.getAttribute("aria-expanded") !== "false"
                || filter.classList.contains("on") || filter.querySelector(".t5-pc-fn")))
                || (selected && selected.getAttribute("aria-pressed") === "true")
                || panel.querySelector("#pc-filters, .pcx-sale, .pcx-sale-note, .mart-batch-confirm, .mart-confirm")) return null;
            visit.pcStage = "summary_collection_pc_page";
            const first = collectionPage(panel, 1, total);
            if (!first) return null;
            firstPage = first.info.page;
            for (let page = 1; page <= first.info.pages; page++) {
                if (!collectionSafe(visit, panel)) return null;
                panel = collectionPcWindow();
                const view = panel && collectionPage(panel, page, total);
                if (!view) return null;
                for (const card of view.parsed) {
                    if (ids.has(card.id)) return null;
                    ids.add(card.id);
                    if (card.tier === 1) counts[0]++;
                    else if (card.tier === 2) counts[1]++;
                }
                if (page < view.info.pages) {
                    const next = [...panel.querySelectorAll('[data-pc-page="1"]')]
                        .filter(button => enabled(button) && isVisible(button))
                        .find(button => !button.closest(".is-bottom"))
                        ?? [...panel.querySelectorAll('[data-pc-page="1"]')]
                            .find(button => enabled(button) && isVisible(button));
                    if (!next) return null;
                    await clickCollection(visit, next);
                    const nextPage = page + 1;
                    const moved = await waitForCollection(visit, () => {
                        const current = collectionPcWindow();
                        const read = current && collectionPage(current, nextPage, total);
                        return read ? read : null;
                    }, collectionPcWindow, 1200);
                    if (!moved) return null;
                    panel = moved.panel;
                }
            }
            complete = ids.size === total && counts.every(Number.isSafeInteger);
            if (!complete) return null;
            return counts;
        } finally {
            visit.cleanupMode = true;
            const phaseDeadline = Math.min(visit.cleanupDeadlineAt, Date.now() + (visit.native ? 3000 : 350));
            visit.cleanupPhaseDeadlineAt = phaseDeadline;
            let panel = collectionPcWindow();
            if (firstPage && panel && wrapper && panel.closest(".modal") === wrapper
                && !visit.interrupted && collectionSafe(visit, panel)) {
                let info = collectionPageInfo(panel, collectionCount(
                    panel.querySelector('[data-pc-zone="box"] .t5-count')?.textContent,
                ));
                let steps = 0;
                while (info && info.page > firstPage && steps++ < COLLECTION_MAX_PAGES
                    && Date.now() < phaseDeadline) {
                    const previous = [...panel.querySelectorAll('[data-pc-page="-1"]')]
                        .filter(button => enabled(button) && isVisible(button))
                        .find(button => !button.closest(".is-bottom"))
                        ?? [...panel.querySelectorAll('[data-pc-page="-1"]')]
                            .find(button => enabled(button) && isVisible(button));
                    if (!previous) break;
                    const expected = info.page - 1;
                    await clickCollection(visit, previous);
                    const moved = await waitForCollection(visit, () => {
                        const current = collectionPcWindow();
                        const count = collectionCount(current?.querySelector('[data-pc-zone="box"] .t5-count')?.textContent);
                        const currentInfo = current && count !== null ? collectionPageInfo(current, count) : null;
                        return currentInfo?.page === expected ? { panel: current, info: currentInfo } : null;
                    }, collectionPcWindow, 1200);
                    if (!moved) break;
                    panel = moved.panel;
                    info = moved.info;
                }
            }
            visit.cleanupPhaseDeadlineAt = null;
            panel = collectionPcWindow();
            if (panel && wrapper && panel.closest(".modal") === wrapper
                && await closeCollectionWindow(visit, panel, wrapper)) {
                visit.wrapper = null;
            }
            visit.cleanupMode = false;
            visit.phaseDeadline = visit.deadlineAt;
        }
    };
    const historyPanelSnapshot = panel => {
        const tabs = [...panel.querySelectorAll("button[data-cmg-tab]")];
        const activeTab = tabs.filter(tab => tab.getAttribute("aria-selected") === "true");
        const query = panel.querySelectorAll("input[data-cmg-q]");
        const order = panel.querySelectorAll("select[data-cmg-order]");
        const missing = panel.querySelectorAll("input[data-cmg-missing]");
        const all = panel.querySelectorAll("input[data-cmg-all]");
        const pageText = panel.querySelector(".cmg-pg-t")?.textContent;
        const pageMatch = /^\s*(\d+)\s*\/\s*(\d+)\s*$/u.exec(normalize(pageText));
        if (tabs.length !== 2 || activeTab.length !== 1 || query.length !== 1 || order.length !== 1
            || missing.length !== 1 || all.length !== 1) return null;
        return {
            tab: activeTab[0].dataset.cmgTab,
            query: query[0].value,
            order: order[0].value,
            missing: missing[0].checked,
            all: all[0].checked,
            page: pageMatch ? Number(pageMatch[1]) - 1 : 0,
        };
    };
    const setCollectionInput = (panel, selector, value, eventName) => {
        const controls = panel?.querySelectorAll(selector) ?? [];
        if (controls.length !== 1) return false;
        const control = controls[0];
        if (eventName === "checked") {
            if (control.checked === value) return true;
            control.checked = value;
            control.dispatchEvent(new Event("change", { bubbles: true }));
        } else {
            if (control.value === value) return true;
            control.value = value;
            control.dispatchEvent(new Event(eventName, { bubbles: true }));
        }
        return true;
    };
    const restoreHistoryPanel = async (visit, snapshot, wrapper) => {
        if (!snapshot || !wrapper?.isConnected || visit.interrupted) return false;
        let panel = collectionHistoryWindow();
        if (!panel || panel.closest(".modal") !== wrapper || !collectionSafe(visit, panel)) return false;
        if (panel.querySelector("[data-cmg-back]")) {
            const back = panel.querySelectorAll("[data-cmg-back]");
            if (back.length !== 1) return false;
            await clickCollection(visit, back[0]);
            panel = await waitForCollection(visit, () => collectionHistoryWindow()?.querySelector("input[data-cmg-q]")
                ? collectionHistoryWindow() : null, collectionHistoryWindow);
            if (!panel) return false;
        }
        let tab = panel.querySelector(`button[data-cmg-tab="${snapshot.tab}"]`);
        if (!tab) return false;
        if (tab.getAttribute("aria-selected") !== "true") {
            await clickCollection(visit, tab);
            panel = await waitForCollection(visit, () => {
                const current = collectionHistoryWindow();
                return current?.querySelector(`button[data-cmg-tab="${snapshot.tab}"][aria-selected="true"]`)
                    ? current : null;
            }, collectionHistoryWindow);
            if (!panel) return false;
        }
        if (!setCollectionInput(panel, "input[data-cmg-q]", snapshot.query, "input")) return false;
        panel = await waitForCollection(visit, () => {
            const current = collectionHistoryWindow();
            return current?.querySelector("input[data-cmg-q]")?.value === snapshot.query ? current : null;
        }, collectionHistoryWindow);
        if (!panel) return false;
        if (!setCollectionInput(panel, "select[data-cmg-order]", snapshot.order, "change")
            || !setCollectionInput(panel, "input[data-cmg-missing]", snapshot.missing, "checked")
            || !setCollectionInput(panel, "input[data-cmg-all]", snapshot.all, "checked")) return false;
        panel = await waitForCollection(visit, () => {
            const current = collectionHistoryWindow();
            const order = current?.querySelector("select[data-cmg-order]");
            const missing = current?.querySelector("input[data-cmg-missing]");
            const all = current?.querySelector("input[data-cmg-all]");
            return order?.value === snapshot.order && missing?.checked === snapshot.missing
                && all?.checked === snapshot.all ? current : null;
        }, collectionHistoryWindow);
        if (!panel) return false;
        let page = panel.querySelector(".cmg-pg-t")?.textContent;
        let currentPage = /^\s*(\d+)\s*\/\s*(\d+)\s*$/u.exec(normalize(page));
        let steps = 0;
        while (currentPage && Number(currentPage[1]) - 1 !== snapshot.page
            && steps++ < COLLECTION_MAX_PAGES && collectionSafe(visit, panel)) {
            const direction = Number(currentPage[1]) - 1 < snapshot.page ? 1 : -1;
            const button = [...panel.querySelectorAll(`[data-cmg-pg="${Number(currentPage[1]) - 1 + direction}"]`)]
                .find(candidate => enabled(candidate) && isVisible(candidate));
            if (!button) return false;
            const expected = Number(currentPage[1]) + direction;
            await clickCollection(visit, button);
            panel = await waitForCollection(visit, () => {
                const current = collectionHistoryWindow();
                const value = /^\s*(\d+)\s*\/\s*(\d+)\s*$/u.exec(normalize(
                    current?.querySelector(".cmg-pg-t")?.textContent,
                ));
                return value && Number(value[1]) === expected ? current : null;
            }, collectionHistoryWindow);
            if (!panel) return false;
            page = panel.querySelector(".cmg-pg-t")?.textContent;
            currentPage = /^\s*(\d+)\s*\/\s*(\d+)\s*$/u.exec(normalize(page));
        }
        return Boolean(!currentPage || Number(currentPage[1]) - 1 === snapshot.page);
    };
    const sampleSpeciesHistory = async (visit, targetName) => {
        if (!collectionSafe(visit)) return null;
        visit.phaseDeadline = visit.deadlineAt;
        visit.historyStage = "summary_collection_menu";
        const menuButtons = textElements("button.hud-pmenu-btn", enabled);
        if (menuButtons.length !== 1 || document.querySelector("#hud-pmenu.open")) return null;
        let menu = null;
        let panel = null;
        let wrapper = null;
        let snapshot = null;
        let historyWasOpen = null;
        let result = null;
        try {
            await clickCollection(visit, menuButtons[0]);
            menu = await waitForCollection(visit, () => {
                const menus = [...document.querySelectorAll("#hud-pmenu.open")].filter(isVisible);
                return menus.length === 1 ? menus[0] : null;
            });
            if (!menu) {
                if (!visit.interrupted && collectionSafe(visit)) requireNativeCollection = true;
                return null;
            }
            const entries = [...menu.querySelectorAll('button[data-act="catchManage"]')]
                .filter(button => isVisible(button) && enabled(button));
            if (entries.length !== 1 || !collectionSafe(visit)) return null;
            visit.historyStage = "summary_collection_manager";
            await clickCollection(visit, entries[0]);
            panel = collectionHistoryWindow()
                ?? await waitForCollection(visit, collectionHistoryWindow, collectionHistoryWindow, 1200);
            if (!panel) return null;
            wrapper = panel.closest(".modal");
            visit.wrapper = wrapper;
            if (!wrapper || !collectionSafe(visit, panel)) return null;
            visit.historyStage = "summary_collection_list";
            snapshot = historyPanelSnapshot(panel);
            if (!snapshot) return null;

            // The public manager requests dexLog on open; wait for that reply to replace the rendered view.
            const initial = panel.querySelector(".cmg");
            if (!initial) return null;
            panel = await waitForCollection(visit, () => {
                const current = collectionHistoryWindow();
                const view = current?.querySelector(".cmg");
                return view && (view !== initial || visit.listChanged) ? current : null;
            }, collectionHistoryWindow, 2500);
            if (!panel) return null;
            visit.historyStage = "summary_collection_species";
            let current = panel;
            if (snapshot.missing) {
                if (!setCollectionInput(current, "input[data-cmg-missing]", false, "checked")) return null;
                current = await waitForCollection(visit, () => collectionHistoryWindow(), collectionHistoryWindow);
                if (!current) return null;
            }
            if (snapshot.query !== targetName
                && !setCollectionInput(current, "input[data-cmg-q]", targetName, "input")) return null;
            current = await waitForCollection(visit, () => {
                const view = collectionHistoryWindow();
                return view?.querySelector("input[data-cmg-q]")?.value === targetName ? view : null;
            }, collectionHistoryWindow);
            if (!current) return null;
            let shinyTab = current.querySelectorAll('button[data-cmg-tab="s"]');
            if (shinyTab.length !== 1 || !enabled(shinyTab[0])) return null;
            if (shinyTab[0].getAttribute("aria-selected") !== "true") {
                await clickCollection(visit, shinyTab[0]);
                current = await waitForCollection(visit, () => {
                    const view = collectionHistoryWindow();
                    return view?.querySelector('button[data-cmg-tab="s"][aria-selected="true"]') ? view : null;
                }, collectionHistoryWindow);
                if (!current) return null;
            }
            const rows = [...current.querySelectorAll("button.cmg-tr[data-cmg-dex]")].filter(isVisible);
            const matches = rows.filter(row => collectionFoldName(
                row.querySelector(".cmg-mon-x > strong")?.textContent,
            ) === collectionFoldName(targetName));
            if (matches.length !== 1 || !enabled(matches[0])) return null;
            const dex = matches[0].dataset.cmgDex;
            if (!/^\d{1,4}$/u.test(dex)) return null;
            visit.historyStage = "summary_collection_history";
            // The game can repaint the entire list while the host prepares the pointer.
            await clickCollection(visit, matches[0], () => {
                const view = collectionHistoryWindow();
                if (!view || view.closest(".modal") !== wrapper
                    || !view.querySelector('button[data-cmg-tab="s"][aria-selected="true"]')) return null;
                const rows = textElements("button.cmg-tr[data-cmg-dex]", row => row.dataset.cmgDex === dex
                    && collectionFoldName(row.querySelector(".cmg-mon-x > strong")?.textContent)
                        === collectionFoldName(targetName), view);
                return rows.length === 1 && enabled(rows[0]) ? rows[0] : null;
            });
            current = await waitForCollection(visit, () => {
                const view = collectionHistoryWindow();
                return view?.querySelector(".cmg-calc-panel") ? view : null;
            }, collectionHistoryWindow);
            if (!current) return null;
            const calculator = current.querySelectorAll(".cmg-calc-panel");
            if (calculator.length !== 1) return null;
            const calc = calculator[0];
            const heading = calc.querySelector(".cmg-calc-identity > strong");
            const number = calc.querySelector(".cmg-calc-number");
            const variant = calc.querySelector(".cmg-calc-hero.shiny");
            if (!heading || !number || !variant
                || collectionFoldName(heading.textContent) !== collectionFoldName(targetName)
                || collectionCount(number.textContent) !== collectionCount(dex)) return null;
            if (calc.classList.contains("cmg-calc-locked")) {
                visit.collectionMissingCalculator = true;
                return null;
            }
            visit.collectionMissingCalculator = false;
            const histories = calc.querySelectorAll('details[data-cmg-section="history"]');
            if (histories.length !== 1) return null;
            const history = histories[0];
            historyWasOpen = history.open;
            if (!history.open) {
                const summaries = history.querySelectorAll(":scope > summary");
                if (summaries.length !== 1) return null;
                summaries[0].click();
            }
            const metrics = [...history.querySelectorAll(".cmg-calc-history .cmg-calc-metric")]
                .filter(isVisible);
            const metric = label => metrics.filter(item => normalize(
                item.querySelector(".cmg-metric-label")?.textContent,
            ) === label);
            const seenMetrics = metric("Vistos");
            const caughtMetrics = metric("Capturados");
            const seen = collectionCount(seenMetrics[0]?.querySelector("strong")?.textContent);
            const caught = collectionCount(caughtMetrics[0]?.querySelector("strong")?.textContent);
            if (seenMetrics.length !== 1 || caughtMetrics.length !== 1 || seen === null || caught === null) return null;
            result = { name: targetName, seen, caught };
            return result;
        } finally {
            visit.cleanupMode = true;
            visit.cleanupPhaseDeadlineAt = Math.min(visit.cleanupDeadlineAt, Date.now() + (visit.native ? 3000 : 350));
            panel = collectionHistoryWindow();
            const details = panel?.querySelectorAll('details[data-cmg-section="history"]') ?? [];
            if (details.length === 1 && historyWasOpen !== null && details[0].open !== historyWasOpen
                && !visit.interrupted && collectionSafe(visit, panel)) {
                details[0].querySelector(":scope > summary")?.click();
            }
            if (!visit.interrupted && snapshot && wrapper?.isConnected) {
                await restoreHistoryPanel(visit, snapshot, wrapper);
            }
            visit.cleanupPhaseDeadlineAt = null;
            panel = collectionHistoryWindow();
            if (panel && wrapper && panel.closest(".modal") === wrapper) {
                await closeCollectionWindow(visit, panel, wrapper);
            } else if (menu?.isConnected && menu.classList.contains("open")
                && !visit.interrupted && collectionSafe(visit)) {
                const toggle = textElements("button.hud-pmenu-btn", enabled);
                if (toggle.length === 1) await clickCollection(visit, toggle[0]);
            }
            visit.wrapper = null;
            visit.cleanupMode = false;
        }
    };
    let requireNativeCollection = false;
    const runCollectionSample = async (character, request) => {
        const now = Date.now();
        const away = textElements(awayPane)[0];
        if (collectionVisit || now < nextCollectionAt
            || nativeMechanicsVisit
            || sendingSummary?.token === documentToken || !lastIdentity || !character
            || !isCurrentDocument() || readCharacter() !== character || document.visibilityState !== "visible"
            || document.readyState !== "complete" || !handlingRequest || reloading || drawer?.isOpen?.()
            || marketHasPending() || now < quietUntil
            || document.querySelector(':is(input, textarea, [contenteditable]):focus')
            || collectionBlocker(null, away)) return false;
        // Direct visits share one eight-second reply. Native visits yield before every click.
        const native = !!away || requireNativeCollection;
        const deadlineAt = now + (native ? 12000 : COLLECTION_SAMPLE_BUDGET);
        const visit = {
            character, token: documentToken, href: documentHref,
            nativeReserved: true, native, away, interrupted: false, deadlineAt,
            cleanupDeadlineAt: deadlineAt + (native ? 3500 : COLLECTION_CLEANUP_BUDGET),
        };
        nextCollectionAt = now + COLLECTION_SAMPLE_INTERVAL;
        collectionVisit = visit;
        let pcCounts = null;
        let speciesHistory = null;
        let requestedTarget = null;
        try {
            if (away) {
                await clickCollection(visit, ordinaryAwayClose());
                visit.away = null;
                if (!collectionSafe(visit)) return true;
            }
            pcCounts = await samplePcCounts(visit);
            if (!visit.interrupted && collectionSafe(visit)) {
                requestedTarget = collectionTargetName();
                if (requestedTarget) speciesHistory = await sampleSpeciesHistory(visit, requestedTarget);
            }
        } catch {
            // A failed public UI read is represented as an unavailable sample below.
        } finally {
            visit.listObserver?.disconnect();
            const sameScope = () => isCurrentDocument() && visit.token === documentToken
                && visit.href === documentHref && visit.character === readCharacter();
            if (!visit.interrupted && sameScope()) {
                visit.cleanupMode = true;
                const lingeringPc = collectionPcWindow();
                const lingeringHistory = collectionHistoryWindow();
                if (lingeringPc && visit.wrapper === lingeringPc.closest(".modal")) {
                    await closeCollectionWindow(visit, lingeringPc, visit.wrapper);
                } else if (lingeringHistory && visit.wrapper === lingeringHistory.closest(".modal")) {
                    await closeCollectionWindow(visit, lingeringHistory, visit.wrapper);
                }
                visit.wrapper = null;
                visit.cleanupMode = false;
                if (!pcCounts && visit.pcStage) reportDrawerLocalError(visit.pcStage);
                if (!speciesHistory && visit.historyStage && !visit.collectionMissingCalculator) {
                    reportDrawerLocalError(visit.historyStage);
                }
            }
            const currentTarget = collectionTargetName();
            const pending = visit.native && !visit.collectionMissingCalculator && !speciesHistory
                && Boolean(requestedTarget || currentTarget);
            const retry = visit.native && (!pcCounts || pending) && !collectionRetry && sameScope();
            if (retry) nextCollectionAt = Date.now() + 10_000;
            collectionRetry = retry;
            if (sameScope() && (!visit.interrupted || (pcCounts && !visit.interruptedCode))) {
                collectionPublication = {
                    historyPending: pending || (!currentTarget && !visit.collectionMissingCalculator),
                    character, token: visit.token, href: visit.href, at: Date.now(),
                    species_history: speciesHistory && currentTarget === speciesHistory.name
                        ? speciesHistory : null,
                    pc_counts: pcCounts,
                    ...(typeof visit.collectionMissingCalculator === "boolean"
                        ? { collection_missing_calculator: visit.collectionMissingCalculator } : {}),
                };
                if (sendingSummary?.token === documentToken) sendingSummary.again = true;
                else void publishSummary();
            }
            if (!visit.native && requireNativeCollection && !pcCounts && !speciesHistory) nextCollectionAt = 0;
            if (collectionVisit === visit) collectionVisit = null;
        }
        return true;
    };
    let sendingSummary = null;
    const publishSummary = async (tick = false, effectsOverride = null) => {
        if (!isCurrentDocument()) return false;
        const character = readCharacter();
        if (tick) void publishPartners(character);
        if (!character) {
            if (tick) summaryDiagnostic(document.visibilityState !== "visible"
                ? "summary_effects_hidden"
                : "summary_effects_not_ready");
            return false;
        }
        if (collectionPublication && (collectionPublication.character !== character
            || collectionPublication.token !== documentToken || collectionPublication.href !== documentHref)) {
            collectionPublication = null;
        }
        if (sendingSummary?.token === documentToken) {
            if (tick) {
                sendingSummary.again = true;
                return false;
            }
            const previous = sendingSummary.promise;
            const published = previous ? await previous : false;
            if (!isCurrentDocument() || readCharacter() !== character) return false;
            return effectsOverride ? publishSummary(false, effectsOverride) : published;
        }
        const visiblePanel = selector => {
            const panels = [...document.querySelectorAll(selector)].filter(isVisible);
            return panels.length === 1 ? panels[0] : null;
        };
        const token = documentToken;
        const pending = { token, again: false, promise: null };
        sendingSummary = pending;
        const publication = (async () => {
            try {
            const { effects, boosts } = effectsOverride || await summaryEffects(character, tick);
            if (token !== documentToken || readCharacter() !== character) return false;
            const text = summaryText;
            const analyzer = visiblePanel(".ha-widget:not(.aw-widget) .ha-body");
            const shiny = analyzer?.querySelector(".ha-tiles .ha-shiny");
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
            const opponent = visiblePanel(".target.opponent:not([data-gw-totem=true])");
            const name = normalize(opponent?.querySelector(".name")?.title).slice(0, 80);
            const level = onlyUiInteger(opponent?.querySelector(".lv")?.textContent);
            const target = name && Number.isInteger(level) && level > 0 && level <= 0xffffffff
                ? { name, level, sprite: null } : null;
            const missing = missingCalculator();
            if (effects.length !== 5 && !hunt && !target && !missing && !reportedMissingCalculator
                && !collectionPublication) return false;
            const latest = {
                effects: effects.length === 5 ? effects : [], boosts, hunt, hunt_target: target, missing_calculator: missing,
            };
            const sample = collectionPublication;
            const collection = collectionFields(sample, character, token, documentHref,
                target?.name ?? null, Date.now());
            if (collection) Object.assign(latest, collection);
            const serialized = JSON.stringify([character, latest]);
            if (serialized === lastSummary && Date.now() - publishedSummaryAt < 60_000) return true;
            const reply = await chrome.runtime.sendMessage({
                type: SUMMARY_TYPE, token, href: documentHref, character, summary: latest,
            });
            if (reply?.ok && isCurrentDocument() && token === documentToken && readCharacter() === character) {
                lastSummary = serialized;
                reportedMissingCalculator = !!missing;
                publishedSummaryAt = Date.now();
                if (collection && collectionPublication === sample) {
                    collectionPublication = null;
                }
                return true;
            }
            return false;
            } catch {
                // Leave the sample unconfirmed for the next tick.
                return false;
            } finally {
                if (sendingSummary === pending) {
                    sendingSummary = null;
                    if (pending.again) void publishSummary();
                }
            }
        })();
        pending.promise = publication;
        return publication;
    };
    const clearReconnect = () => {
        reconnect?.observer.disconnect();
        reconnect = null;
    };
    const reconnectOverlay = () => {
        const panels = screenPanels();
        if (panels.length !== 1 || !panels[0].matches('div.reconnect[role="status"]:not(.ok):not(.out)')
            || !isVisible(panels[0]) || drawer?.isOpen?.() || marketHasPending()
            || textElements(transactionPanels).length) {
            return null;
        }
        // A channel switch uses the same panel. Only the title distinguishes it.
        const words = panels[0].querySelectorAll(".rc-title > .rc-word");
        if (words.length !== 1 || !isVisible(words[0]) || words[0].textContent !== "Reconectando") return null;
        return { panel: panels[0], word: words[0] };
    };
    const validRequest = request => {
        if (!isRecord(request) || request.origin !== ORIGIN) return false;
        if (request.action === "summary_effects") {
            return hasExactKeys(request, ["action", "origin", "document_token", "document_href", "step"])
                && validGameHref(request.document_href) && request.document_href === documentHref
                && typeof request.document_token === "string" && request.document_token.length > 0
                && request.document_token.length <= 128 && request.document_token === documentToken
                && ["open", "boosts", "close", "verify", "point", "continue"].includes(request.step);
        }
        if (request.action === "recover_game") {
            return hasExactKeys(request, ["action", "origin", "document_href", "document_token"])
                && request.document_href === documentHref && request.document_token === documentToken;
        }
        if (request.action === "live_discovery") return validLiveDiscoveryRequest(request);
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
                identity: announcedIdentity(),
            });
            return false;
        }

        if (message.type === OFFLINE_CONFIRM_TYPE) {
            const binding = hasExactKeys(message, ["type", "character", "token", "href"])
                && typeof message.character === "string" && message.character.length > 0
                && typeof message.token === "string" && message.token.length > 0
                && typeof message.href === "string";
            const ready = () => {
                if (!binding || !isCurrentDocument() || document.readyState !== "complete"
                    || document.visibilityState !== "visible" || documentHref !== message.href
                    || documentToken !== message.token || readCharacter() !== message.character
                    || handlingRequest || reloading || drawer?.isOpen?.() || marketHasPending()
                    || heading() || screenPanels().length || textElements(awayBlockers).length
                    || textElements(".reconnect, .zone-fade.on, .zone-loading, input[type='password'], "
                        + ".cf-turnstile, #challenge-running").length
                    || activeActivity() !== "hunt"
                    || textElements(huntControl + ".on").length !== 1
                    || textElements(marketControl, enabled).length !== 1 || returnToGame()) {
                    throw new Error("A caça não está em um estado seguro para pausar.");
                }
                return true;
            };
            void observeStableScreen(ready, "A caça mudou durante a verificação.", 360).then(() => {
                ready();
                sendResponse({ ok: true, character: message.character, token: message.token, href: message.href });
            }).catch(() => {
                sendResponse({ ok: false, character: message.character, token: message.token, href: message.href });
            });
            return true;
        }

        if (message.type !== REQUEST_TYPE) return false;
        const proof = reconnect?.stalled ? reconnect : null;
        clearReconnect();
        if (!validId(message.id)) return false;
        if (!hasExactKeys(message, ["type", "id", "documentToken", "character", "request"])) {
            sendResponse({
                id: message.id,
                error: message.request?.action === "live_discovery"
                    ? "live_discovery.content.invalid_envelope" : "Pedido da extensão inválido.",
            });
            return false;
        }
        if (!isCurrentDocument() || message.documentToken !== documentToken) {
            sendResponse({
                id: message.id,
                error: message.request.action === "live_discovery"
                    ? "live_discovery.scope.document_changed"
                    : "A página do jogo mudou. Envie o pedido novamente.",
            });
            return false;
        }
        if (!validRequest(message.request)) {
            sendResponse({
                id: message.id,
                error: message.request.action === "live_discovery"
                    ? "live_discovery.request.invalid" : "Pedido da loja inválido.",
            });
            return false;
        }
        const requestError = (code, publicMessage) => {
            const error = new Error(publicMessage);
            if (message.request.action === "live_discovery") error.diagnosticCode = code;
            return error;
        };
        const waiting = message.request.action === "open" && message.request.desktop === "wait";
        const visibility = visibilityRevision;
        const requireCharacter = () => {
            if (!isCurrentDocument() || message.documentToken !== documentToken) {
                throw requestError("live_discovery.scope.document_changed",
                    "A página do jogo mudou durante o pedido.");
            }
            if (message.request.action !== "vote" && document.visibilityState !== "visible") {
                throw requestError("live_discovery.game.hidden",
                    "Deixe a aba do PokéAFK ativa para continuar.");
            }
            if (!message.character || readCharacter() !== message.character) {
                publishIdentity();
                throw requestError("live_discovery.scope.account_changed",
                    "A conta mudou ou está desconectada.");
            }
            // Reuse the Mart wait's 120 ms checks. A suspended page cannot prove continuity.
            if (waiting && visibility === visibilityRevision) {
                const overlay = reconnectOverlay();
                const now = performance.now();
                if (reconnect && (overlay?.panel !== reconnect.panel || overlay.word !== reconnect.word
                    || now - reconnect.last > 500)) clearReconnect();
                if (overlay && !reconnect) {
                    const observer = new MutationObserver(clearReconnect);
                    observer.observe(overlay.panel, {
                        attributes: true, attributeFilter: ["class", "role", "hidden", "aria-hidden", "style"],
                    });
                    observer.observe(overlay.word, { childList: true, characterData: true, subtree: true });
                    reconnect = { ...overlay, observer, since: now, character: message.character, token: documentToken };
                }
                if (reconnect) reconnect.last = now;
            }
        };
        if (handlingRequest || reloading) {
            sendResponse({
                id: message.id,
                error: message.request.action === "live_discovery"
                    ? "live_discovery.game.busy" : "Já há uma ação da loja em andamento.",
            });
            return false;
        }
        handlingRequest = true;
        Promise.resolve().then(async () => {
            requireCharacter();
            if (message.request.action === "recover_game") {
                const overlay = reconnectOverlay();
                if (!proof || proof.character !== message.character || proof.token !== documentToken
                    || performance.now() - proof.last > 1000 || !overlay
                    || overlay.panel !== proof.panel || overlay.word !== proof.word) {
                    throw new Error("game_recovery_refused");
                }
                reloading = true;
                location.reload();
                return JSON.stringify({ ok: { reloading: true } });
            }
            checkHubCharacter = requireCharacter;
            if (message.request.action === "summary_effects") {
                return JSON.stringify({ ok: await nativeMechanicsStep(message.request, message.character) });
            }
            if (message.request.action === "live_discovery") {
                if (!liveDiscovery) {
                    throw requestError("live_discovery.content.unavailable",
                        "A busca de lives não está disponível.");
                }
                const href = documentHref;
                const token = documentToken;
                return JSON.stringify({ok: liveDiscovery.scanCatalog(message.request, {
                    document,
                    href,
                    location,
                    window,
                    token,
                    character: message.character,
                    viewport: {width: window.innerWidth, height: window.innerHeight},
                    isVisible,
                    isCurrentDocument,
                    readCharacter,
                    hubDrawerOpen: () => drawer?.isOpen?.() === true,
                    now: () => Date.now(),
                })});
            }
            if (typeof run !== "function") throw new Error("O adaptador da loja não está disponível.");
            drawer?.suspend();
            return run(message.request);
        }).then(result => {
            requireCharacter();
            let response;
            try {
                response = JSON.parse(result);
            } catch {
                throw requestError("live_discovery.result.invalid_schema",
                    "A página do jogo retornou uma resposta inválida.");
            }
            if (hasExactKeys(response, ["ok"])) {
                sendResponse({ id: message.id, ok: response.ok });
            } else if (hasExactKeys(response, ["error"]) && typeof response.error === "string") {
                if (waiting && response.error === marketUnavailable && reconnect
                    && reconnect.last - reconnect.since >= 15000) {
                    reconnect.stalled = true;
                    const current = reconnect;
                    setTimeout(() => { if (reconnect === current) clearReconnect(); }, 1000);
                    sendResponse({ id: message.id, error: "game_load_stalled" });
                } else sendResponse({ id: message.id, error: response.error });
            } else {
                throw requestError("live_discovery.result.invalid_schema",
                    "O adaptador retornou uma resposta inválida.");
            }
        }).catch(error => {
            if (message.request.action === "recover_game" && !reloading) {
                sendResponse({ id: message.id, error: "game_recovery_refused" });
                return;
            }
            const diagnostic = message.request.action === "live_discovery"
                ? (LIVE_DISCOVERY_ERROR_CODES.has(error?.diagnosticCode)
                    ? error.diagnosticCode
                    : liveDiscovery?.diagnosticCode(error) ?? "live_discovery.bridge.game_request_failed")
                : null;
            sendResponse({
                id: message.id,
                error: diagnostic ?? (error instanceof Error
                    ? error.message
                    : "Não foi possível concluir o pedido da loja."),
            });
        }).finally(() => {
            if (!reconnect?.stalled) clearReconnect();
            checkHubCharacter = undefined;
            handlingRequest = false;
        });
        return true;
    });

    setInterval(publishIdentity, 1500);
    setInterval(() => publishSummary(true), 5000);
    document.addEventListener("visibilitychange", () => {
        visibilityRevision++;
        clearReconnect();
        publishIdentity();
        if (document.visibilityState === "visible") void publishSummary();
    });
    document.addEventListener("click", event => {
        if (event.isTrusted && event.target instanceof Element
            && event.target.closest('button[data-act="liveBonus"][data-lb-hud]')) {
            queueMicrotask(() => observeLiveCatalog(readCharacter()));
        }
    }, true);
    function announcePage() {
        const token = documentToken;
        chrome.runtime.sendMessage({ type: READY_TYPE, token, href: documentHref }).then(reply => {
            if (reply?.ok === true && token === documentToken) {
                workerSupportsLives = reply.liveHud === true;
                publishIdentity();
                void publishSummary();
            }
        }).catch(() => {});
    }
    announcePage();
    if (typeof globalThis.mountHubDrawer === "function") {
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
        }, reportDrawerLocalError, () => readCharacter() !== null);
    }
    publishIdentity();
})();
