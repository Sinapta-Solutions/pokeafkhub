(() => {
    "use strict";

    const HOSTS = Object.freeze({ twitch: "www.twitch.tv", kick: "kick.com" });
    const CHANNELS = Object.freeze({
        twitch: /^[A-Za-z0-9_]{1,25}$/u,
        kick: /^[A-Za-z0-9_-]{1,25}$/u,
    });
    const isCollapsedCapture = element => element.matches?.('section.capture-compact[data-win="bag"]')
        && !element.classList.contains("open");
    const DIAGNOSTICS = new Set([
        "live_discovery.request.invalid_envelope",
        "live_discovery.request.invalid",
        "live_discovery.scope.document_changed",
        "live_discovery.scope.account_changed",
        "live_discovery.game.hidden",
        "live_discovery.game.busy",
        "live_discovery.content.unavailable",
        "live_discovery.result.invalid_schema",
        "live_discovery.panel.locate.ambiguous",
        "live_discovery.panel.locate.unrecognized",
        "live_discovery.panel.read.twitch",
        "live_discovery.panel.read.kick",
    ]);

    function create() {
        let panelObservations = new WeakMap();
        const panelTime = (root, scope) => {
            if (!panelObservations.has(root)) panelObservations.set(root, scope.now());
            return panelObservations.get(root);
        };
        const visible = (root, selector, scope) => [...root.querySelectorAll(selector)]
            .filter(element => scope.isVisible(element));
        const fail = code => {
            const error = new Error("A leitura do painel de lives não foi confirmada.");
            error.diagnosticCode = code;
            throw error;
        };
        const checkScope = scope => {
            if (!scope.isCurrentDocument() || scope.href !== scope.location.href) {
                fail("live_discovery.scope.document_changed");
            }
            if (scope.document.visibilityState !== "visible") {
                fail("live_discovery.game.hidden");
            }
            if (!scope.character || scope.readCharacter() !== scope.character) {
                fail("live_discovery.scope.account_changed");
            }
        };
        const diagnosticCode = error => DIAGNOSTICS.has(error?.diagnosticCode)
            ? error.diagnosticCode
            : "live_discovery.bridge.game_request_failed";
        const readCatalogPanel = scope => {
            checkScope(scope);
            if (scope.hubDrawerOpen?.()) return null;
            const roots = visible(scope.document, '[data-win="liveBonus"]', scope);
            if (roots.length === 0) return null;
            if (roots.length !== 1) fail("live_discovery.panel.locate.ambiguous");

            const root = roots[0];
            const platform = root.dataset.lb;
            if (!Object.hasOwn(HOSTS, platform)) {
                fail("live_discovery.panel.locate.unrecognized");
            }
            const wrappers = visible(scope.document, ".modal.open", scope);
            if (wrappers.length !== 1
                || !wrappers[0].contains?.(root)
                || visible(wrappers[0], '[data-win="liveBonus"]', scope).length !== 1) {
                return null;
            }
            const windows = visible(scope.document, "[data-win]", scope)
                .filter(element => element !== root
                    && !isCollapsedCapture(element));
            const blockers = visible(scope.document,
                '.modal.open, dialog[open], [aria-modal="true"], [data-win].open, .toast.show', scope)
                .filter(element => element !== wrappers[0]
                    && !root.contains(element)
                    && !isCollapsedCapture(element));
            if (windows.length !== 0 || blockers.length !== 0) return null;

            const live = root.querySelector(".lb-sl-live");
            const empty = root.querySelector(".lb-sl-none") || root.querySelector(".lb-none");
            if (live && scope.isVisible(live)) {
                const anchors = visible(live, "a.lb-pc[href]", scope);
                if (anchors.length === 0 || anchors.length > 64) {
                    if (anchors.length === 0 && empty && scope.isVisible(empty)) {
                        return {
                            platform,
                            state: "verified",
                            urls: [],
                            href: scope.href,
                            token: scope.token,
                            character: scope.character,
                            captured_at: panelTime(root, scope),
                        };
                    }
                    fail(`live_discovery.panel.read.${platform}`);
                }
                const urls = new Set();
                const viewers = Object.create(null);
                for (const anchor of anchors) {
                    if (typeof anchor.href !== "string" || anchor.href.length > 256) {
                        fail(`live_discovery.panel.read.${platform}`);
                    }
                    let url;
                    try {
                        url = new URL(anchor.href, scope.href);
                    } catch {
                        fail(`live_discovery.panel.read.${platform}`);
                    }
                    if (url.protocol !== "https:" || url.hostname !== HOSTS[platform]
                        || url.username || url.password || url.port || url.search || url.hash) {
                        fail(`live_discovery.panel.read.${platform}`);
                    }
                    const match = /^\/([^/]+)\/?$/u.exec(url.pathname);
                    if (!match || !CHANNELS[platform].test(match[1])) {
                        fail(`live_discovery.panel.read.${platform}`);
                    }
                    const channel = `https://${HOSTS[platform]}/${match[1].toLowerCase()}`;
                    urls.add(channel);
                    const count = anchor.querySelector?.(".lb-pc-t small")?.textContent
                        ?.trim().match(/^([0-9]+(?:[.,\s\u202f][0-9]{3})*)(?:\s+assistindo)?$/iu);
                    if (count) {
                        const value = Number(count[1].replace(/[.,\s\u202f]/gu, ""));
                        if (Number.isSafeInteger(value) && value <= 0xffffffff) viewers[channel] = value;
                    }
                }
                return {
                    platform,
                    state: "verified",
                    urls: [...urls],
                    viewers,
                    href: scope.href,
                    token: scope.token,
                    character: scope.character,
                    captured_at: panelTime(root, scope),
                };
            }
            if (empty && scope.isVisible(empty)) {
                return {
                    platform,
                    state: "verified",
                    urls: [],
                    href: scope.href,
                    token: scope.token,
                    character: scope.character,
                    captured_at: panelTime(root, scope),
                };
            }
            fail(`live_discovery.panel.read.${platform}`);
        };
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
        const snapshots = new Map();
        const panelLists = new Map();
        let lastScope;
        const observeCatalog = scope => {
            if (!lastScope || lastScope.token !== scope.token || lastScope.href !== scope.href
                || lastScope.character !== scope.character) {
                snapshots.clear();
                panelLists.clear();
                panelObservations = new WeakMap();
                lastScope = { token: scope.token, href: scope.href, character: scope.character };
            }
            if (!scope.character || scope.document.visibilityState !== "visible") return;
            const signal = readHudSignal(scope);
            for (const [platform, snapshot] of snapshots) {
                if (snapshot.signal !== signal[platform] || scope.now() - snapshot.captured_at > 120_000
                    || scope.now() < snapshot.captured_at) {
                    snapshots.delete(platform);
                }
            }
            const panel = readCatalogPanel(scope);
            if (panel?.state === "verified") {
                const signature = JSON.stringify([...panel.urls].sort());
                const previous = panelLists.get(panel.platform);
                if (previous?.signature === signature) panel.captured_at = previous.captured_at;
                else panelLists.set(panel.platform, { signature, captured_at: panel.captured_at });
            }
            if (panel?.state === "verified" && scope.now() >= panel.captured_at
                && scope.now() - panel.captured_at <= 120_000) {
                snapshots.set(panel.platform, { ...panel, signal: signal[panel.platform] });
            }
        };
        const scanCatalog = (request, scope) => {
            if (typeof request.scan_id !== "string" || !/^[A-Za-z0-9-]{1,64}$/u.test(request.scan_id)
                || request.document_href !== scope.href || request.document_token !== scope.token) {
                fail("live_discovery.request.invalid");
            }
            checkScope(scope);
            const channels = { twitch: [], kick: [] };
            const viewers = Object.create(null);
            const platform_captured_at = Object.create(null);
            const unknownPlatforms = ["twitch", "kick"];
            const published = scope.document.documentElement?.getAttribute("data-pokehub-live-catalog");
            let feed = null;
            if (published && published.length <= 65536) {
                try { feed = JSON.parse(published); } catch { /* use the visible panel */ }
            }
            const age = scope.now() - feed?.at;
            if (feed?.owner === scope.character && Number.isSafeInteger(feed.at) && feed.at > 0 && age >= 0 && age < 180000
                && Array.isArray(feed.channels) && feed.channels.length <= 128
                && feed.channels.every(entry => Array.isArray(entry) && entry.length === 3
                    && typeof entry[1] === "string" && Object.hasOwn(CHANNELS, entry[0])
                    && CHANNELS[entry[0]].test(entry[1]) && (entry[2] === null
                        || (Number.isInteger(entry[2]) && entry[2] >= 0 && entry[2] <= 0xffffffff)))) {
                for (const [platform, name, count] of feed.channels) {
                    const url = `https://${HOSTS[platform]}/${name.toLowerCase()}`;
                    if (!channels[platform].includes(url)) channels[platform].push(url);
                    if (count !== null) viewers[url] = count;
                }
                if (Object.values(channels).every(urls => urls.length <= 64)) {
                    unknownPlatforms.length = 0;
                    platform_captured_at.twitch = feed.at;
                    platform_captured_at.kick = feed.at;
                }
            }
            if (unknownPlatforms.length) {
                channels.twitch = [];
                channels.kick = [];
                for (const url of Object.keys(viewers)) delete viewers[url];
                observeCatalog(scope);
            } else {
                // An unreadable visible panel must not erase an otherwise verified feed.
                try { observeCatalog(scope); } catch { /* retain feed */ }
            }
            const feedAt = platform_captured_at.twitch;
            for (const [platform, snapshot] of snapshots) {
                const unknown = unknownPlatforms.indexOf(platform);
                if (unknown >= 0 || snapshot.captured_at > platform_captured_at[platform]) {
                    for (const url of channels[platform]) delete viewers[url];
                    channels[platform] = snapshot.urls;
                    platform_captured_at[platform] = snapshot.captured_at;
                    Object.assign(viewers, snapshot.viewers);
                    if (unknown >= 0) unknownPlatforms.splice(unknown, 1);
                }
            }
            // Older native hosts reject new fields. They issue unprefixed scan IDs.
            if (request.scan_id.startsWith("feedv1-") && feedAt !== undefined
                && (platform_captured_at.twitch === feedAt || platform_captured_at.kick === feedAt)) {
                platform_captured_at.feed = feedAt;
            }
            checkScope(scope);
            return {
                status: "catalog",
                scan_id: request.scan_id,
                document_href: scope.href,
                document_token: scope.token,
                restored: true,
                twitch: channels.twitch,
                kick: channels.kick,
                viewers,
                unknown_platforms: unknownPlatforms,
                platform_captured_at,
                captured_at: scope.now(),
            };
        };

        return Object.freeze({ readHudSignal, readCatalogPanel, observeCatalog, scanCatalog, diagnosticCode });
    }

    globalThis.PokeafkLiveDiscovery = Object.freeze({ create });
})();
