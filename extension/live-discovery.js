(() => {
    "use strict";

    const HOSTS = Object.freeze({ twitch: "www.twitch.tv", kick: "kick.com" });
    const ID_PATTERN = /^[A-Za-z0-9-]{1,64}$/u;
    const CHANNEL_PATTERN = Object.freeze({
        twitch: /^[A-Za-z0-9_]{1,25}$/u,
        kick: /^[A-Za-z0-9_-]{1,25}$/u,
    });

    function create() {
        let scan = null;

        const fail = message => {
            scan = null;
            throw new Error(message);
        };
        const visible = (root, selector, scope) => [...root.querySelectorAll(selector)]
            .filter(element => scope.isVisible(element));
        const readHudSignal = scope => {
            const state = platform => {
                if (!scope.isCurrentDocument() || scope.document.visibilityState !== "visible"
                    || scope.href !== scope.location.href) return "unknown";
                const buttons = visible(scope.document,
                    `button[data-act="liveBonus"][data-lb-hud="${platform}"]`, scope);
                if (buttons.length !== 1) return "unknown";
                const linked = visible(buttons[0], ".hud-live-ok", scope);
                const live = visible(buttons[0], ".hud-live-now", scope);
                if (linked.length > 1 || live.length > 1 || (!linked.length && !live.length)) {
                    return "unknown";
                }
                return linked.length === 1 && live.length === 1 ? "eligible" : "not_eligible";
            };
            return { twitch: state("twitch"), kick: state("kick") };
        };
        const point = (element, scope) => {
            const rect = element.getBoundingClientRect();
            const width = scope.viewport.width;
            const height = scope.viewport.height;
            if (![rect.left, rect.top, rect.width, rect.height, width, height].every(Number.isFinite)
                || rect.width <= 0 || rect.height <= 0 || width <= 0 || height <= 0) return null;
            const x = rect.left + rect.width / 2;
            const y = rect.top + rect.height / 2;
            if (!(x >= 0 && x < width && y >= 0 && y < height)) return null;
            const hit = scope.document.elementFromPoint(x, y);
            if (!hit || (hit !== element && !element.contains?.(hit))) return null;
            return { x, y, width, height };
        };
        const target = (platform, scope) => {
            const buttons = visible(scope.document,
                `button[data-act="liveBonus"][data-lb-hud="${platform}"]`, scope);
            if (buttons.length !== 1 || buttons[0].disabled) return null;
            return point(buttons[0], scope);
        };
        const hasUnrelatedWindow = (scope, root = null) => {
            const windows = visible(scope.document, "[data-win]", scope);
            return root
                ? windows.length !== 1 || windows[0] !== root
                    || visible(scope.document, '[role="dialog"][aria-modal="true"]', scope)
                        .some(dialog => !root.contains(dialog))
                : windows.length !== 0
                    || visible(scope.document, '[role="dialog"][aria-modal="true"]', scope).length !== 0;
        };
        const liveRoot = (platform, scope) => {
            const roots = visible(scope.document, '[data-win="liveBonus"]', scope);
            if (roots.length !== 1 || roots[0].dataset.lb !== platform
                || hasUnrelatedWindow(scope, roots[0])) return null;
            return roots[0];
        };
        const closePoint = (root, scope) => {
            const buttons = visible(root, 'button.close[aria-label="Fechar"]', scope);
            return buttons.length === 1 && !buttons[0].disabled ? point(buttons[0], scope) : null;
        };
        const channelUrl = (platform, href, scope) => {
            if (typeof href !== "string" || href.length > 256) return null;
            let url;
            try {
                url = new URL(href, scope.href);
            } catch {
                return null;
            }
            if (url.protocol !== "https:" || url.hostname !== HOSTS[platform]
                || url.username || url.password || url.port || url.search || url.hash) return null;
            const match = /^\/([^/]+)\/?$/u.exec(url.pathname);
            if (!match || !CHANNEL_PATTERN[platform].test(match[1])) return null;
            return `https://${HOSTS[platform]}/${match[1].toLowerCase()}`;
        };
        const panel = (platform, scope) => {
            const root = liveRoot(platform, scope);
            if (!root) return null;
            const close = closePoint(root, scope);
            if (!close) return null;
            const live = root.querySelector(".lb-sl-live");
            const empty = root.querySelector(".lb-sl-none") || root.querySelector(".lb-none");
            if (live && scope.isVisible(live)) {
                const anchors = visible(live, "a.lb-pc[href]", scope);
                if (anchors.length === 0) return { state: "unknown", close };
                const urls = [];
                for (const anchor of anchors) {
                    const url = channelUrl(platform, anchor.href, scope);
                    if (!url) return { state: "unknown", close };
                    if (!urls.includes(url) && urls.length < 2) urls.push(url);
                }
                return { state: "verified", urls, close };
            }
            if (empty && scope.isVisible(empty)) return { state: "verified", urls: [], close };
            return { state: "unknown", close };
        };
        const checkScope = (request, scope) => {
            if (!scope.isCurrentDocument() || scope.document.visibilityState !== "visible"
                || scope.href !== scope.location.href || scope.token !== scan.token
                || scope.href !== scan.href || request.document_token !== scan.token
                || request.document_href !== scan.href || scope.readCharacter() !== scan.character
                || scan.expiresAt < scope.now()) fail("A página ou a conta mudou durante a busca.");
        };
        const checkIdle = scope => {
            if (scope.hubDrawerOpen() || hasUnrelatedWindow(scope)) {
                fail("Feche a janela aberta no jogo antes de buscar as lives.");
            }
        };
        const envelope = (status, extra, scope) => ({
            status,
            scan_id: scan.id,
            document_href: scan.href,
            document_token: scan.token,
            ...extra,
        });
        const start = (request, scope) => {
            if (scan && scan.expiresAt < scope.now()) scan = null;
            const platforms = request.platforms ?? ["twitch", "kick"];
            if (scan || !ID_PATTERN.test(request.scan_id) || !scope.isCurrentDocument()
                || scope.document.visibilityState !== "visible" || scope.href !== scope.location.href
                || !scope.character || scope.readCharacter() !== scope.character
                || !Array.isArray(platforms) || platforms.length < 1 || platforms.length > 2
                || !platforms.every((platform, index) => HOSTS[platform]
                    && platforms.indexOf(platform) === index)) {
                fail("A conta ou a página do jogo não está disponível para a busca.");
            }
            checkIdle(scope);
            if (!platforms.every(platform => target(platform, scope))) {
                fail("Os canais parceiros não estão visíveis em Jogo.");
            }
            scan = {
                id: request.scan_id,
                href: scope.href,
                token: scope.token,
                character: scope.character,
                expiresAt: scope.now() + 20_000,
                platforms,
                platformIndex: 0,
                stage: `open_${platforms[0]}`,
                twitch: [],
                kick: [],
                unknown: false,
            };
            return envelope("target", {
                platform: platforms[0],
                pointer: target(platforms[0], scope),
            }, scope);
        };
        const handle = (request, scope) => {
            if (!request || request.action !== "live_discovery" || typeof request.step !== "string") {
                fail("Pedido de busca inválido.");
            }
            if (request.step === "start") return start(request, scope);
            if (!scan || request.scan_id !== scan.id) fail("A busca expirou.");
            checkScope(request, scope);

            if (request.step === "verify_target") {
                const platform = scan.stage === `open_${scan.platforms[scan.platformIndex]}`
                    ? scan.platforms[scan.platformIndex] : null;
                if (platform !== request.platform) fail("A etapa da busca mudou.");
                checkIdle(scope);
                const pointer = target(platform, scope);
                if (!pointer) fail("O painel do jogo mudou durante a busca.");
                return envelope("target", { platform, pointer }, scope);
            }
            if (request.step === "read") {
                const platform = scan.platforms[scan.platformIndex];
                if (platform !== request.platform || scan.stage !== `open_${platform}`) {
                    fail("A etapa da busca mudou.");
                }
                const data = panel(platform, scope);
                if (!data) fail("Não foi possível confirmar o painel de lives.");
                scan.stage = `close_${platform}`;
                scan.unknown ||= data.state === "unknown";
                scan[platform] = data.urls || [];
                if (data.state === "unknown") {
                    return envelope("unrecognized", { platform, close_pointer: data.close }, scope);
                }
                return envelope("verified", {
                    platform,
                    channels: data.urls,
                    close_pointer: data.close,
                }, scope);
            }
            if (request.step === "verify_close") {
                const platform = scan.stage === `close_${scan.platforms[scan.platformIndex]}`
                    ? scan.platforms[scan.platformIndex] : null;
                if (platform !== request.platform) fail("A etapa da busca mudou.");
                const root = liveRoot(platform, scope);
                const pointer = root && closePoint(root, scope);
                if (!pointer) fail("O painel de lives mudou durante a busca.");
                return envelope("close", { platform, pointer }, scope);
            }
            if (request.step === "next") {
                const platform = scan.platforms[scan.platformIndex];
                const nextIndex = scan.platformIndex + 1;
                const nextPlatform = scan.platforms[nextIndex];
                if (scan.stage !== `close_${platform}` || request.platform !== platform
                    || !nextPlatform) {
                    fail("A etapa da busca mudou.");
                }
                checkIdle(scope);
                const pointer = target(nextPlatform, scope);
                if (!pointer) fail("Os canais parceiros mudaram durante a busca.");
                scan.platformIndex = nextIndex;
                scan.stage = `open_${nextPlatform}`;
                return envelope("target", { platform: nextPlatform, pointer }, scope);
            }
            if (request.step === "finish") {
                const platform = scan.platforms[scan.platformIndex];
                if (scan.platformIndex !== scan.platforms.length - 1
                    || scan.stage !== `close_${platform}`) fail("A etapa da busca mudou.");
                checkIdle(scope);
                if (!scan.platforms.every(platform => target(platform, scope))) {
                    fail("O painel do jogo não voltou ao estado inicial.");
                }
                if (scan.unknown) {
                    const result = envelope("unknown", { restored: true }, scope);
                    scan = null;
                    return result;
                }
                const result = envelope("complete", {
                    restored: true,
                    twitch: scan.twitch,
                    kick: scan.kick,
                    captured_at: scope.now(),
                }, scope);
                scan = null;
                return result;
            }
            fail("Etapa de busca desconhecida.");
        };
        return Object.freeze({ handle, readHudSignal, reset: () => { scan = null; } });
    }

    globalThis.PokeafkLiveDiscovery = Object.freeze({ create });
})();
