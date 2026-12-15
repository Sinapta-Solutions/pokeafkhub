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
    for (const event of ["pointerdown", "keydown", "wheel"]) {
        document.addEventListener(event, input => {
            if (!input.isTrusted) return;
            const now = Date.now();
            quietUntil = now + 5000;
            const visit = nativeMechanicsVisit;
            if (!visit) return;
            const path = typeof input.composedPath === "function" ? input.composedPath() : [];
            const expected = visit.expected;
            if (event === "pointerdown" && expected && now <= expected.until
                && input.button === 0 && input.isPrimary !== false && input.pointerType === "mouse"
                && Math.abs(input.clientX - expected.x) <= 4 && Math.abs(input.clientY - expected.y) <= 4
                && path.includes(expected.element)) {
                visit.expected = null;
                visit.proof = { step: expected.step, at: now, quietUntil };
                visit.expiresAt = now + 12000;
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
    const nativeMechanicsStep = async (request, character) => {
        if (!failedDirectMechanics || !sameMechanicsIdentity(failedDirectMechanics, character, request)) {
            return { done: true };
        }
        if (nativeMechanicsVisit && (Date.now() > nativeMechanicsVisit.expiresAt
            || !sameMechanicsIdentity(nativeMechanicsVisit, character, request))) clearNativeMechanics();
        let visit = nativeMechanicsVisit;
        if (request.step !== "open" && !visit) throw new Error("summary_effects_game_busy");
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
            if (effects.length !== 5 && !hunt && !target && !missing && !reportedMissingCalculator) return false;
            const latest = {
                effects: effects.length === 5 ? effects : [], boosts, hunt, hunt_target: target, missing_calculator: missing,
            };
            const serialized = JSON.stringify([character, latest]);
            if (serialized === lastSummary && Date.now() - publishedSummaryAt < 60_000) return true;
            const reply = await chrome.runtime.sendMessage({
                type: SUMMARY_TYPE, token, href: documentHref, character, summary: latest,
            });
            if (reply?.ok && isCurrentDocument() && token === documentToken && readCharacter() === character) {
                lastSummary = serialized;
                reportedMissingCalculator = !!missing;
                publishedSummaryAt = Date.now();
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
                && ["open", "boosts", "close", "verify"].includes(request.step);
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
