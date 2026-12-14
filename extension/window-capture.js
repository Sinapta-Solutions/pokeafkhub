"use strict";

(() => {
    const type = "pokeafk.hub.dev.windows";
    const types = [
        ["invasion", "#moltres-call, .moltres-invasion"],
        ["shiny", "aside.social-toasts article.st-card:is(.is-shiny, .st-shiny, .shiny, [data-type=shiny], [data-kind=shiny])"],
        ["social", "aside.social-toasts article.st-card"],
        ["coliseum", "#coliseum-live"],
        ["tournament", "#tournament-call, #tournament-wo, #tournament-entries"],
        ["toast", ".win-toast.show, .zk[data-zk]"],
        ["settings", ".hud-settings-panel.open"],
        ["pc", '.modal.open:has([data-pc-zone="box"])'],
        ["mart", ".modal.open:has(.mart-dock .mart-mw)"],
        ["purchase_confirm", ".mart-buy-confirm"],
        ["sale_confirm", ".mart-batch-confirm, .mart-confirm, .mart-special"],
        ["receipt", ".pcx-sale-note, .mart-run, .mart-result"],
        ["battle", ".battle-overlay"],
        ["evolution", ".evo"],
        ["route", ".arp-back"],
        ["survival", 'iframe[title="Survival"]'],
        ["reconnect", ".reconnect:not(.ok):not(.out)"],
        ["alert_dialog", '[role="alertdialog"], .mk-ask'],
        ["modal", 'dialog[open], [aria-modal="true"], [role="dialog"]'],
        ["notice", '[role="alert"], [role="status"], [aria-live="assertive"]'],
        ["game_panel", ".modal.open"],
    ];
    const candidates = types.map(([, selector]) => selector).join(",");
    const targets = [
        ["mart", '.hud-quick button.mart[data-act="shop"]'],
        ["hunt_return", '.hud-quick button.hunt.back[data-act="hunt"]'],
        ["pc", '.hud-topbar button[data-act="pc"]'],
        ["buy", '.mart-mw [data-mart-buy], .mart-mw [data-mart-top][data-mart="buy"]'],
        ["sell", '.mart-mw [data-mart-top][data-mart="sell"], .pcx-sale button[data-pc-sell]'],
        ["confirm_purchase", ".mart-buy-confirm [data-mart-buy-yes]"],
        ["confirm_sale", '.mart-batch-confirm [data-mart-batch="yes"], .mart-special [data-mart-batch="all-in"], .mart-confirm [data-loot-yes]'],
    ];
    const controlSelector = 'button, [role="button"], a[href], input[type="button"], input[type="submit"]';
    const actions = [
        ["close", /^(?:×|✕|✖|x|close|fechar|cerrar|fermer|schließen|chiudi|关闭|關閉)$/iu],
        ["cancel", /^(?:cancel|cancelar|annuler|abbrechen|annulla|取消)$/iu],
        ["confirm", /^(?:confirm|confirmar|confirmer|bestätigen|conferma|确认|確認|comprar|vender)$/iu],
        ["view", /^(?:view|ver|assistir|watch|voir|ansehen|查看)$/iu],
        ["claim", /^(?:claim|resgatar|reivindicar|reclamar|réclamer|领取)$/iu],
    ];
    const action = node => {
        if (node.matches('[data-mart-buy-yes], [data-mart-batch="yes"], [data-mart-batch="all-in"], [data-loot-yes]')) return "confirm";
        if (node.matches("[data-mart-buy-no]")) return "cancel";
        if (node.matches(".mc-x, .coliseum-close, [data-st-close], button.close, .hs-close, dialog button[formmethod=dialog]"))
            return "close";
        // Only the fixed action code escapes the document; labels, title and content never do.
        const label = node.getAttribute("aria-label") || node.getAttribute("title") || node.textContent;
        return typeof label === "string" && label.length <= 32
            ? actions.find(([, pattern]) => pattern.test(label.trim()))?.[0] || "other"
            : "other";
    };
    const clamp = (value, min, max) => Math.max(min, Math.min(max, Number.isFinite(value) ? Math.round(value) : 0));
    const viewport = () => [clamp(innerWidth, 0, 65535), clamp(innerHeight, 0, 65535)];
    const visible = () => document.visibilityState === "visible";
    const measure = node => {
        const r = node.getBoundingClientRect();
        if (!r.width || !r.height || r.right <= 0 || r.bottom <= 0 || r.left >= innerWidth || r.top >= innerHeight)
            return null;
        const style = getComputedStyle(node);
        if (style.visibility !== "visible" || style.opacity === "0" || node.closest("[hidden]")) return null;
        return {
            bounds: r, rect: [r.x, r.y, r.width, r.height].map(n => clamp(n, -65535, 65535)),
            layer: clamp(Number(style.zIndex), -32768, 32767), position: style.position,
        };
    };
    const points = (r, grid) => {
        const left = Math.max(r.left, 0), top = Math.max(r.top, 0);
        const right = Math.min(r.right, innerWidth), bottom = Math.min(r.bottom, innerHeight);
        if (right <= left || bottom <= top) return [];
        return grid.flatMap(y => grid.map(x =>
            document.elementFromPoint(left + (right - left) * x, top + (bottom - top) * y)));
    };
    const locate = node => {
        let depth = 0;
        const position = [];
        for (let item = node; item && depth < 255; item = item.parentElement) {
            if (depth < 8) {
                let index = 1;
                for (let sibling = item.previousElementSibling; sibling && index < 65535; sibling = sibling.previousElementSibling)
                    index++;
                position.push(index);
            }
            depth++;
        }
        while (position.length < 8) position.push(0);
        return { depth, position };
    };

    let run, observer, heartbeat, deadline, scanTimer, flushTimer, busy = false;
    let sequence = 0, nextKey = 0, dropped = 0, pending = null;
    let recorded = new Map();
    const queue = [], floating = new Set();
    const transmit = async message => {
        try { return await chrome.runtime.sendMessage({ type, ...message }); }
        catch { return { unavailable: true }; }
    };
    const enqueue = record => {
        if (!run || Date.now() >= run.deadline_ms) return;
        if (!record.observed_ms) record.observed_ms = Date.now();
        if (queue.length >= 192) { dropped = Math.min(dropped + 1, 0xffffffff); return; }
        queue.push(record);
        flushTimer ??= setTimeout(flush, 300);
    };
    const photoFrame = events => {
        const [width, height] = viewport();
        if (!visible() || !width || !height || !chrome.dom?.openOrClosedShadowRoot) return null;
        const open = new Set(events.filter(event => event.event === "overlay" && event.phase === "open").map(event => event.key));
        const keys = [...recorded.values()].map(state => state.key).filter(key => open.has(key));
        if (!keys.length) return null;
        const bounds = node => {
            const box = measure(node)?.bounds;
            if (!box) return null;
            const x = Math.max(0, Math.floor(box.left) - 8), y = Math.max(0, Math.floor(box.top) - 8);
            const right = Math.min(width, Math.ceil(box.right) + 8);
            const bottom = Math.min(height, Math.ceil(box.bottom) + 8);
            return right > x && bottom > y ? [x, y, right - x, bottom - y] : null;
        };
        const masks = [];
        for (const host of document.documentElement.children) {
            if (!(host instanceof HTMLDivElement) || host.hidden) continue;
            const root = chrome.dom.openOrClosedShadowRoot(host);
            if (!root?.querySelector("section.drawer#hub-restock")) continue;
            // A modal backdrop changes every pixel in the game; a rectangle cannot remove it.
            if (root.querySelector("dialog[open]")) return null;
            for (const node of root.querySelectorAll("button.handle, .drawer, .error-toast, .tip:not([hidden])")) {
                const area = bounds(node);
                if (area) masks.push(area);
            }
        }
        for (const node of document.querySelectorAll(".hud-chat, .chat-dock, #game-chat, [data-chat-panel]")) {
            const area = bounds(node);
            if (area) masks.push(area);
        }
        return masks.length <= 16 ? { at_ms: Date.now(), viewport: [width, height], masks, keys } : null;
    };
    const flush = async () => {
        flushTimer = null;
        if (busy || !run || Date.now() >= run.deadline_ms) return;
        if (!pending && queue.length) pending = { events: queue.splice(0, 16), attempts: 0 };
        if (!pending) return;
        busy = true;
        const expectedRun = run;
        const batch = pending;
        let frame;
        try { if (run.photos) frame = photoFrame(batch.events); }
        catch { /* A missing image never interrupts the event journal. */ }
        const result = await transmit({
            op: "batch", run: run.run, sequence, events: batch.events,
            ...(frame ? { frame } : {}),
        });
        if (run !== expectedRun) return;
        busy = false;
        if (result?.accepted) {
            sequence++;
            pending = null;
        } else if (result?.active === false || result === null) {
            stop();
            return;
        } else if (++batch.attempts >= 3 && sequence > 0) {
            dropped = Math.min(dropped + batch.events.length, 0xffffffff);
            sequence++;
            pending = null;
        }
        if (pending || queue.length) flushTimer ??= setTimeout(flush, pending ? 2000 : 300);
    };
    const expediteScan = () => { scanTimer ??= setTimeout(scan, 90); };
    const addFloating = node => {
        if (!(node instanceof Element) || !node.parentElement || floating.has(node)
            || node.matches("html, body, script, style, link, canvas, video, img, svg")
            || node.closest(".pokeafk-hub-drawer, .pcx-card, .social-toasts article")) return;
        if (floating.size >= 96) {
            dropped = Math.min(dropped + 1, 0xffffffff);
            return;
        }
        const style = getComputedStyle(node);
        if ((style.position === "fixed" || style.position === "absolute") && Number(style.zIndex) > 0)
            floating.add(node);
    };
    function scan() {
        scanTimer = null;
        if (!run || Date.now() >= run.deadline_ms) return;
        for (const node of floating) if (!node.isConnected) floating.delete(node);
        // A container may switch from hidden to visible without being inserted again.
        const next = new Map();
        const hits = targets.flatMap(([target, selector]) => {
            const node = [...document.querySelectorAll(selector)].find(node =>
                (!target.startsWith("confirm_") || action(node) === "confirm") && measure(node));
            return node ? [{ target, control: node, hits: points(node.getBoundingClientRect(), [0.25, 0.5, 0.75]) }] : [];
        });
        for (const node of new Set([...document.querySelectorAll(candidates), ...floating])) {
            if (next.size >= 56) { dropped = Math.min(dropped + 1, 0xffffffff); break; }
            const shape = measure(node);
            if (!shape) continue;
            let kind = types.find(([, selector]) => node.matches(selector))?.[0];
            if (!kind && (!["fixed", "absolute"].includes(shape.position) || shape.layer <= 0)) continue;
            kind ||= "floating";
            const controls = [];
            for (const button of node.querySelectorAll(controlSelector)) {
                if (controls.length >= 10) break;
                const shape = measure(button);
                if (!shape) continue;
                controls.push({
                    action: action(button), rect: shape.rect,
                    enabled: !button.matches(":disabled,[aria-disabled=true]") && !button.closest("[inert]"),
                    exposed: points(shape.bounds, [0.5]).some(hit => button.contains(hit)),
                });
            }
            const covers = hits.flatMap(({ target, control, hits }) => {
                if (node.contains(control)) return [];
                const count = hits.filter(hit => node.contains(hit) && !control.contains(hit)).length;
                return count ? [{ target, points: count, tested: hits.length }] : [];
            });
            const previous = recorded.get(node);
            const key = previous?.key ?? ++nextKey;
            const state = {
                key, kind, rect: shape.rect, ...locate(node), layer: shape.layer,
                modal: node.matches('dialog:modal, [aria-modal="true"], [role="alertdialog"], .modal.open'),
                controls, covers,
            };
            next.set(node, state);
            if (!previous || JSON.stringify(previous) !== JSON.stringify(state))
                enqueue({ event: "overlay", phase: previous ? "change" : "open", ...state });
        }
        for (const [node, old] of recorded) {
            if (!next.has(node)) enqueue({ event: "overlay", phase: "close", ...old });
        }
        recorded = next;
    }
    const mutations = list => {
        let dirty = false;
        let isOverlayAdded = false;
        for (const mutation of list) {
            if (mutation.type === "childList") {
                if ([...mutation.addedNodes, ...mutation.removedNodes].some(node => node instanceof Element)) dirty = true;
                for (const node of mutation.addedNodes) {
                    addFloating(node);
                    if (node instanceof Element && node.matches(candidates)) isOverlayAdded = true;
                }
            } else {
                // Skip style churn on the game world outside recognizable overlays.
                if (mutation.attributeName !== "style" || mutation.target.closest(candidates) || floating.has(mutation.target)) {
                    dirty = true;
                    addFloating(mutation.target);
                }
            }
        }
        if (isOverlayAdded) {
            clearTimeout(scanTimer);
            scan();
        } else if (dirty) expediteScan();
    };
    const documentPulse = () => {
        if (!run) return;
        if (Date.now() >= run.deadline_ms) { stop(); return; }
        expediteScan();
        enqueue({ event: "heartbeat", viewport: viewport(), visible: visible(), dropped });
    };
    function stop() {
        observer?.disconnect();
        clearInterval(heartbeat);
        clearTimeout(deadline);
        clearTimeout(scanTimer);
        clearTimeout(flushTimer);
        document.removeEventListener("visibilitychange", documentPulse);
        window.removeEventListener("resize", expediteScan);
        run = scanTimer = flushTimer = pending = null;
        busy = false;
        recorded.clear();
        floating.clear();
        queue.length = 0;
    }
    function start(config) {
        stop();
        run = config;
        sequence = nextKey = dropped = 0;
        enqueue({ event: "document_start", viewport: viewport(), visible: visible() });
        observer = new MutationObserver(mutations);
        observer.observe(document, {
            subtree: true, childList: true, attributes: true,
            attributeFilter: ["open", "hidden", "inert", "role", "class", "style", "aria-hidden", "aria-modal", "aria-disabled"],
        });
        // Shortcut: only discover existing floating containers in one bounded initial pass.
        const initial = document.querySelectorAll("body > *, body > * > *, [style*='z-index']");
        for (let i = 0; i < initial.length && i < 256; i++) addFloating(initial[i]);
        scan();
        heartbeat = setInterval(documentPulse, 30_000);
        deadline = setTimeout(stop, config.deadline_ms - Date.now());
        document.addEventListener("visibilitychange", documentPulse);
        window.addEventListener("resize", expediteScan);
    }
    async function check() {
        const config = await transmit({ op: "status" });
        if (config === null) stop();
        else if (Number.isSafeInteger(config?.run) && Number.isSafeInteger(config?.deadline_ms)
            && config.deadline_ms > Date.now()) {
            if (run?.run !== config.run) start(config);
            else run.photos = config.photos === true;
        }
        setTimeout(check, 12_000);
    }
    void check();
})();
