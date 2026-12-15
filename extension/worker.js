"use strict";

// pokeafk-drawer-protocol: 2

const GAME_ORIGIN = "https://pokeafk.io";
const GAME_MATCH = "https://pokeafk.io/*";
const NATIVE_HOST = "io.pokeafk.hub";
const READY_TYPE = "pokeafk.hub.content.ready";
const STARTUP_TIMEOUT_TYPE = "pokeafk.hub.content.startup_timeout";
const PING_TYPE = "pokeafk.hub.content.ping";
const PONG_TYPE = "pokeafk.hub.content.pong";
const REQUEST_TYPE = "pokeafk.hub.shop.request";
const IDENTITY_TYPE = "pokeafk.hub.account.identity";
const OFFLINE_TYPE = "pokeafk.hub.offline";
const OFFLINE_CONFIRM_TYPE = "pokeafk.hub.offline.confirm";
const SUMMARY_TYPE = "pokeafk.hub.account.summary";
const PARTNERS_TYPE = "pokeafk.hub.twitch.partners";
const CONTROL_TYPE = "pokeafk.hub.control";
const DEV_ACTIVITY_TYPE = "pokeafk.hub.dev.activity";
const WINDOWS_TYPE = "pokeafk.hub.dev.windows";
const CONTENT_STATE_KEY = "__pokeafkHubContentState";
const RECONNECT_BASE_MS = 250;
const RECONNECT_MAX_MS = 15000;
const CONTENT_ACTIVITY_CODES = new Set([
    "drawer_local_error", "drawer_identity_changed",
    "summary_effects_not_ready",
    "summary_effects_hidden",
    "summary_effects_launcher_unavailable",
    "summary_effects_panel",
    "summary_effects_overlay",
    "summary_effects_activity",
    "summary_effects_settings",
    "summary_effects_game_busy",
    "summary_effects_identity_changed",
    "summary_effects_mechanics_unavailable",
    "summary_effects_boosts_unavailable",
    "summary_effects_values_unavailable",
    "summary_collection_pc_button",
    "summary_collection_pc_open",
    "summary_collection_pc_box",
    "summary_collection_pc_page",
    "summary_collection_menu",
    "summary_collection_manager",
    "summary_collection_list",
    "summary_collection_species",
    "summary_collection_history",
]);
const DEV_ACTIVITY_CODES = new Set([
    ...CONTENT_ACTIVITY_CODES,
    "drawer_unauthorized", "drawer_document_changed", "drawer_tabs_multiple",
    "drawer_tab_missing", "drawer_tab_loading", "drawer_bridge_unavailable", "drawer_timeout",
    "drawer_invalid_reply", "drawer_send_failed", "drawer_request_failed", "drawer_sent",
    "drawer_completed",
]);
const LIVE_DISCOVERY_ERROR_CODES = new Set([
    "live_discovery.request.invalid_envelope", "live_discovery.request.duplicate",
    "live_discovery.content.invalid_envelope",
    "live_discovery.request.invalid", "live_discovery.scope.document_changed",
    "live_discovery.scope.account_changed", "live_discovery.game.hidden", "live_discovery.game.busy",
    "live_discovery.route.tab_query_failed", "live_discovery.route.tab_missing",
    "live_discovery.route.tab_multiple", "live_discovery.route.tab_loading",
    "live_discovery.route.tab_unavailable", "live_discovery.content.prepare_failed",
    "live_discovery.content.unavailable", "live_discovery.result.invalid_schema",
    "live_discovery.bridge.content_send_failed",
    "live_discovery.bridge.content_reply_invalid", "live_discovery.bridge.game_request_failed",
    "live_discovery.panel.locate.ambiguous", "live_discovery.panel.locate.unrecognized",
    "live_discovery.panel.read.twitch", "live_discovery.panel.read.kick",
]);
const LEGACY_LIVE_DISCOVERY_ERRORS = new Map([
    ["A página do jogo mudou durante o pedido.", "live_discovery.scope.document_changed"],
    ["A página do PokéAFK mudou antes do pedido.", "live_discovery.scope.document_changed"],
    ["A página do PokéAFK mudou durante o pedido.", "live_discovery.scope.document_changed"],
    ["Deixe a aba do PokéAFK ativa para continuar.", "live_discovery.game.hidden"],
    ["A conta mudou ou está desconectada.", "live_discovery.scope.account_changed"],
    ["A conta mudou ou foi desconectada durante a rodada.", "live_discovery.scope.account_changed"],
    ["Já há uma ação da loja em andamento.", "live_discovery.game.busy"],
    ["Mantenha apenas uma aba do PokéAFK aberta.", "live_discovery.route.tab_multiple"],
    ["Abra o PokéAFK em uma aba antes de usar a loja.", "live_discovery.route.tab_missing"],
    ["A aba do PokéAFK ainda está carregando.", "live_discovery.route.tab_loading"],
]);
const MAX_LOCAL_DEV_ACTIVITY = 8;

let nativePort = null;
let reconnectTimer = null;
let reconnectDelay = RECONNECT_BASE_MS;
let activeRequestId = null;
let gameLoad = null;
let devActivityEnabled = false;
let localDevFallbackEnabled = false;
let localDevActivityCount = 0;
const pollFailureCodes = new Set();
let identity = null;
const seenRequestIds = new Set();
const documentSessions = new Map();
const documentRevisions = new Map();
const offlineSessions = new Map();
const parkingDocuments = new Set();
const wakingDocuments = new Set();
function revisionFor(tabId) {
    if (!documentRevisions.has(tabId)) documentRevisions.set(tabId, {});
    return documentRevisions.get(tabId);
}
function invalidateDocument(tabId) {
    if (documentRevisions.has(tabId)) documentRevisions.set(tabId, {});
    documentSessions.delete(tabId);
    offlineSessions.delete(tabId);
    for (const key of parkingDocuments) if (key.startsWith(`${tabId}:`)) parkingDocuments.delete(key);
    for (const key of wakingDocuments) if (key.startsWith(`${tabId}:`)) wakingDocuments.delete(key);
    clearIdentity(tabId);
}
const validDocumentId = value => typeof value === "string" && value.length > 0 && value.length <= 128;
const injections = new Map();
const pendingControls = new Map();
const pendingDrawerAction = () => [...pendingControls.values()].some(({ request }) =>
    !["state", "asset"].includes(request.action));
const pendingWindows = new Map();

const isRecord = value => value !== null && typeof value === "object" && !Array.isArray(value);
const hasExactKeys = (value, keys) => isRecord(value)
    && Object.keys(value).sort().join("\u0000") === [...keys].sort().join("\u0000");
const validId = id => Number.isSafeInteger(id) && id > 0;
const validHudText = value => value === null || (typeof value === "string"
    && value.trim() === value
    && value.length > 0
    && [...value].length <= 80
    && !/[\u0000-\u001f\u007f]/u.test(value));
const validEmail = value => value === null || (typeof value === "string"
    && value.length <= 254
    && /^[^\s@]+@[^\s@]+\.[^\s@]+$/u.test(value));
const validAvatar = value => value === null || (typeof value === "string"
    && value.length <= 8192
    && value.length % 4 === 0
    && /^iVBORw0KGgoAAAANSUhEUgAAACAAAAAg[A-Za-z0-9+/]*={0,2}$/u.test(value));
const validLiveHud = value => hasExactKeys(value, ["twitch", "kick"])
    && [value.twitch, value.kick].every(state =>
        ["unknown", "not_eligible", "eligible"].includes(state));
const validIdentity = value => isRecord(value)
    && Object.keys(value).every(key => ["character", "email", "avatar", "level", "lives"].includes(key))
    && validHudText(value.character)
    && validEmail(value.email)
    && validAvatar(value.avatar ?? null)
    && (value.lives === undefined || validLiveHud(value.lives))
    && (value.level == null || (Number.isInteger(value.level) && value.level > 0 && value.level <= 0xffffffff))
    && (value.character !== null || (value.email === null && value.avatar == null
        && value.level == null));
const isGameUrl = value => {
    if (typeof value !== "string") return false;
    try {
        const url = new URL(value);
        return url.origin === GAME_ORIGIN && !url.username && !url.password;
    } catch {
        return false;
    }
};
const loadedGameTab = tab => tab
    && Number.isInteger(tab.id)
    && isGameUrl(tab.url)
    && tab.status === "complete"
    && !tab.pendingUrl;
const validOfflineTicket = value => typeof value === "string" && /^[0-9a-f]{32}$/u.test(value);
const validOfflineArt = value => [7, 4, 9, 10].includes(value);
const offlinePageUrl = (ticket, art) => `${chrome.runtime.getURL("offline.html")}#${ticket}/${art}`;

function validOfflinePark(message) {
    return hasExactKeys(message, ["type", "action", "ticket", "art", "character", "token", "href"])
        && message.type === OFFLINE_TYPE && message.action === "park"
        && validOfflineTicket(message.ticket) && validOfflineArt(message.art)
        && typeof message.character === "string" && validHudText(message.character)
        && typeof message.token === "string" && message.token.length > 0 && message.token.length <= 128
        && isGameUrl(message.href);
}

function validOfflineWake(message) {
    return hasExactKeys(message, ["type", "action", "ticket", "art"])
        && message.type === OFFLINE_TYPE && message.action === "wake"
        && validOfflineTicket(message.ticket) && validOfflineArt(message.art);
}

class GameTabError extends Error {
    constructor(code, message) {
        super(message);
        this.code = code;
    }
}

async function uniqueGameTab(forLiveDiscovery = false) {
    const query = async () => {
        try {
            return await chrome.tabs.query({ url: GAME_MATCH });
        } catch (error) {
            if (forLiveDiscovery) throw new Error("live_discovery.route.tab_query_failed");
            throw error;
        }
    };
    const tabs = await query();
    const matches = tabs.filter(tab => isGameUrl(tab.url));
    if (matches.length !== 1 || !Number.isInteger(matches[0]?.id)) {
        if (matches.length > 1) {
            if (forLiveDiscovery) throw new Error("live_discovery.route.tab_multiple");
            throw new GameTabError("drawer_tabs_multiple", "Mantenha apenas uma aba do PokéAFK aberta.");
        }
        if (forLiveDiscovery) throw new Error("live_discovery.route.tab_missing");
        throw new GameTabError("drawer_tab_missing", "Abra o PokéAFK em uma aba antes de usar a loja.");
    }

    let tab;
    try {
        tab = await chrome.tabs.get(matches[0].id);
    } catch (error) {
        if (forLiveDiscovery) throw new Error("live_discovery.route.tab_unavailable");
        throw error;
    }
    if (!loadedGameTab(tab)) {
        if (forLiveDiscovery) throw new Error("live_discovery.route.tab_loading");
        throw new GameTabError("drawer_tab_loading", "A aba do PokéAFK ainda está carregando.");
    }
    const current = await query();
    const currentMatches = current.filter(candidate => isGameUrl(candidate.url));
    if (currentMatches.length !== 1 || currentMatches[0].id !== tab.id
        || currentMatches[0].url !== tab.url) {
        if (forLiveDiscovery) throw new Error("live_discovery.scope.document_changed");
        throw new Error("A aba do PokéAFK mudou durante o pedido.");
    }
    return tab;
}

function rememberDocument(tabId, token, href, documentId) {
    if (!validDocumentId(documentId)) return false;
    const current = documentSessions.get(tabId);
    if (current?.token === token && current.href === href && current.documentId === documentId) return true;
    if (identity?.tabId === tabId && (identity.token !== token || identity.href !== href
        || current?.documentId !== documentId)) clearIdentity(tabId);
    documentSessions.set(tabId, { token, href, documentId });
    return true;
}

function sendIdentity(port, value) {
    if (nativePort !== port) return;
    try {
        port.postMessage({
            type: IDENTITY_TYPE,
            href: value?.href ?? null,
            token: value?.token ?? null,
            character: value?.character ?? null,
            email: value?.email ?? null,
            avatar: value?.avatar ?? null,
            level: value?.level ?? null,
            lives: value?.lives ?? { twitch: "unknown", kick: "unknown" },
        });
    } catch {
        // onDisconnect owns reconnecting; identity is replayed on the next connection.
    }
}

function logLocalDevActivity(code) {
    if (!localDevFallbackEnabled || localDevActivityCount >= MAX_LOCAL_DEV_ACTIVITY) return;
    localDevActivityCount++;
    console.info("PokéHUB dev activity", code);
}

function reportDrawerActivity(code, { poll = false } = {}) {
    if (!DEV_ACTIVITY_CODES.has(code)) return;
    if (poll) {
        if (pollFailureCodes.has(code)) return;
        pollFailureCodes.add(code);
    }

    if (devActivityEnabled && nativePort) {
        try {
            nativePort.postMessage({
                type: DEV_ACTIVITY_TYPE,
                code,
                version: chrome.runtime.getManifest().version,
            });
            return;
        } catch {
            devActivityEnabled = false;
            localDevFallbackEnabled = true;
            logLocalDevActivity(code);
            return;
        }
    }
    if (!devActivityEnabled && localDevFallbackEnabled) logLocalDevActivity(code);
}

function reportDrawerRequestActivity(code, request) {
    if (request?.action === "asset") return;
    reportDrawerActivity(code, { poll: request?.action === "state" });
}

async function acceptDrawerLocalError(message, sender) {
    if (!isContentSender(sender, message.href)
        || !hasExactKeys(message, ["type", "token", "href", "code"])
        || !CONTENT_ACTIVITY_CODES.has(message.code)
        || typeof message.token !== "string") return;
    const session = documentSessions.get(sender.tab.id);
    if (!session || session.token !== message.token || session.href !== message.href
        || session.documentId !== sender.documentId) return;
    try {
        const tab = await uniqueGameTab();
        if (tab.id !== sender.tab.id || tab.url !== message.href
            || documentSessions.get(sender.tab.id) !== session) return;
        reportDrawerActivity(message.code);
    } catch {
        // A stale document cannot report a local drawer diagnostic.
    }
}

function updateIdentity(tabId, token, href, { character, email, avatar = null, level = null, lives }) {
    const sameDocument = identity?.tabId === tabId && identity.token === token
        && identity.href === href && identity.character === character;
    const next = { tabId, token, href, character, email, avatar, level,
        lives: lives ?? (sameDocument ? identity.lives : { twitch: "unknown", kick: "unknown" }) };
    if (sameDocument
        && identity.email === next.email
        && identity.avatar === next.avatar
        && identity.level === next.level
        && JSON.stringify(identity.lives) === JSON.stringify(next.lives)) return;
    identity = next;
    if (nativePort) sendIdentity(nativePort, identity);
}

function clearIdentity(tabId) {
    if (!identity || (tabId !== undefined && identity.tabId !== tabId)) return;
    identity = null;
    if (nativePort) sendIdentity(nativePort, null);
}

async function currentDocumentId(tab) {
    const result = await chrome.scripting.executeScript({
        target: { tabId: tab.id, frameIds: [0] },
        func: () => null,
    });
    if (!Array.isArray(result) || result.length !== 1 || result[0]?.frameId !== 0
        || !validDocumentId(result[0]?.documentId)) throw new Error("Documento do jogo indisponível.");
    return result[0].documentId;
}

async function pingContent(tab, documentId) {
    if (!validDocumentId(documentId)) return null;
    const nonce = crypto.randomUUID();
    try {
        const reply = await chrome.tabs.sendMessage(tab.id, { type: PING_TYPE, nonce }, { documentId });
        if (!hasExactKeys(reply, ["type", "nonce", "token", "href", "identity"])
            || reply.type !== PONG_TYPE || reply.nonce !== nonce
            || typeof reply.token !== "string" || reply.token.length === 0
            || reply.href !== tab.url || !isGameUrl(reply.href) || !validIdentity(reply.identity)) return null;
        return reply;
    } catch {
        return null;
    }
}

async function prepareContent(tab) {
    const revision = revisionFor(tab.id);
    const unchanged = () => revisionFor(tab.id) === revision;
    let current = await uniqueGameTab();
    if (!unchanged() || current.id !== tab.id || current.url !== tab.url) {
        throw new Error("A aba do PokéAFK mudou antes de preparar a extensão.");
    }
    const documentId = await currentDocumentId(current);
    if (!unchanged()) throw new Error("A página do PokéAFK mudou.");
    let profile = revision.profile;
    let ready = await pingContent(current, documentId);
    if (!ready) {
        const claimed = await chrome.scripting.executeScript({
            target: { tabId: current.id, documentIds: [documentId] },
            func: () => {
                const key = "__pokeafkHubContentState";
                if (globalThis[key]) return false;
                globalThis[key] = "installing";
                return true;
            },
        });
        if (!unchanged() || claimed.length !== 1 || claimed[0]?.frameId !== 0
            || claimed[0]?.documentId !== documentId || claimed[0]?.result !== true) {
            throw new Error("O conteúdo da extensão já foi preparado para esta página.");
        }
        await chrome.scripting.executeScript({
            target: { tabId: current.id, documentIds: [documentId] },
            files: ["shop.js", "sales.js", "vendor/transitions-ui-generation.js", "drawer.js", "live-discovery.js", "content.js"],
        });
        current = await uniqueGameTab();
        if (!unchanged() || current.id !== tab.id || current.url !== tab.url) {
            throw new Error("A aba do PokéAFK mudou durante a preparação.");
        }
        profile = revision.profile;
        ready = await pingContent(current, documentId);
    }
    // A character can change in the same document before its first identity is accepted.
    for (let retry = false; ; retry = true) {
        if (!ready || !unchanged() || await currentDocumentId(current) !== documentId || !unchanged()) {
            throw new Error("A extensão não conseguiu preparar a página do PokéAFK.");
        }
        current = await uniqueGameTab();
        if (!unchanged() || current.id !== tab.id || current.url !== tab.url) {
            throw new Error("A página do PokéAFK mudou durante a preparação.");
        }
        if (profile === revision.profile) break;
        if (retry) throw new Error("A conta mudou durante a preparação.");
        profile = revision.profile;
        const fresh = await pingContent(current, documentId);
        if (!fresh || fresh.token !== ready.token) throw new Error("A página do PokéAFK mudou.");
        ready = fresh;
    }
    rememberDocument(current.id, ready.token, ready.href, documentId);
    updateIdentity(current.id, ready.token, ready.href, ready.identity);
    return { tab: current, session: documentSessions.get(current.id) };
}

function ensureContent(tab) {
    const existing = injections.get(tab.id);
    if (existing) return existing;
    const preparation = prepareContent(tab).finally(() => injections.delete(tab.id));
    injections.set(tab.id, preparation);
    return preparation;
}

async function prepareExistingTab() {
    try {
        const tab = await uniqueGameTab();
        await ensureContent(tab);
        connectNative();
    } catch {
        // No target tab or an incomplete install leaves requests fail-closed until the page is ready.
    }
}

async function registerReadyDocument(message, sender) {
    const tabId = sender.tab.id;
    if (!validDocumentId(sender.documentId)) return false;
    const revision = revisionFor(tabId);
    try {
        const tab = await uniqueGameTab();
        if (revisionFor(tabId) !== revision || tab.id !== tabId || tab.url !== message.href
            || await currentDocumentId(tab) !== sender.documentId
            || revisionFor(tabId) !== revision) return false;
        const ready = await pingContent(tab, sender.documentId);
        if (!ready || ready.token !== message.token || ready.href !== message.href
            || revisionFor(tabId) !== revision) return false;
        const latest = await uniqueGameTab();
        if (revisionFor(tabId) !== revision || latest.id !== tabId || latest.url !== message.href) return false;
        return rememberDocument(tabId, message.token, message.href, sender.documentId);
    } catch {
        return false;
    }
}

async function acceptIdentity(message, sender) {
    const tabId = sender.tab.id;
    if (!validDocumentId(sender.documentId)) return false;
    const session = documentSessions.get(tabId);
    if (session && (session.token !== message.token || session.href !== message.href
        || sender.documentId !== session.documentId)) return false;
    const revision = revisionFor(tabId);
    const profile = {};
    revision.profile = profile;
    if (!session) return false;
    try {
        const tab = await uniqueGameTab();
        if (tab.id !== tabId || tab.url !== session.href || revision.profile !== profile
            || documentSessions.get(tabId) !== session) return false;
        updateIdentity(tabId, session.token, session.href, message);
        return true;
    } catch {
        if (revision.profile === profile && documentSessions.get(tabId) === session) clearIdentity(tabId);
        return false;
    }
}

function post(port, frame) {
    if (nativePort !== port) return;
    try {
        port.postMessage(frame);
    } catch {
        // onDisconnect owns reconnecting; this request is never replayed.
    }
}

function replyError(port, id, message) {
    post(port, { id, error: message });
}

function scheduleReconnect() {
    if (reconnectTimer !== null) return;
    const delay = reconnectDelay;
    reconnectDelay = Math.min(reconnectDelay * 2, RECONNECT_MAX_MS);
    reconnectTimer = setTimeout(() => {
        reconnectTimer = null;
        connectNative();
    }, delay);
}

function connectNative() {
    if (nativePort || reconnectTimer !== null) return;
    try {
        const port = chrome.runtime.connectNative(NATIVE_HOST);
        devActivityEnabled = false;
        localDevFallbackEnabled = false;
        pollFailureCodes.clear();
        nativePort = port;
        seenRequestIds.clear();
        port.onMessage.addListener(message => handleNativeMessage(port, message));
        port.onDisconnect.addListener(() => {
            if (nativePort !== port) return;
            if (devActivityEnabled) localDevFallbackEnabled = true;
            devActivityEnabled = false;
            nativePort = null;
            gameLoad = null;
            for (const pending of pendingControls.values()) {
                clearTimeout(pending.timer);
                reportDrawerRequestActivity("drawer_bridge_unavailable", pending.request);
                pending.reject(new Error("O Hub foi desconectado."));
            }
            pendingControls.clear();
            for (const pending of pendingWindows.values()) pending({ unavailable: true });
            pendingWindows.clear();
            scheduleReconnect();
        });
        const session = identity && documentSessions.get(identity.tabId);
        if (identity && session?.token === identity.token && session.href === identity.href) {
            sendIdentity(port, identity);
        } else {
            clearIdentity();
        }
    } catch {
        scheduleReconnect();
    }
}

function gameParkingAllowed(port) {
    return nativePort === port && activeRequestId === null && !gameLoad && !pendingDrawerAction();
}

async function gameBindingMatches(port, tab, session, profile, message) {
    if (!gameParkingAllowed(port) || identity !== profile || profile?.tabId !== tab.id
        || profile.token !== message.token || profile.href !== message.href
        || profile.character !== message.character || documentSessions.get(tab.id) !== session
        || session?.token !== message.token || session.href !== message.href
        || session.documentId !== (await currentDocumentId(tab))) return false;
    const current = await uniqueGameTab();
    return nativePort === port && gameParkingAllowed(port) && identity === profile
        && documentSessions.get(tab.id) === session && current.id === tab.id
        && current.url === message.href && current.active === true
        && await currentDocumentId(current) === session.documentId;
}

async function parkGame(port, message) {
    if (!validOfflinePark(message) || !gameParkingAllowed(port)) return;
    let tab;
    let session;
    const profile = identity;
    try {
        tab = await uniqueGameTab();
        session = documentSessions.get(tab.id);
        if (tab.active !== true || !session || !profile || profile.tabId !== tab.id
            || profile.token !== message.token || profile.href !== message.href
            || profile.character !== message.character || session.token !== message.token
            || session.href !== message.href || !validDocumentId(session.documentId)) return;
        const key = `${tab.id}:${session.documentId}`;
        if (parkingDocuments.has(key)) return;
        parkingDocuments.add(key);
        try {
            if (!await gameBindingMatches(port, tab, session, profile, message)) return;
            const confirmation = await chrome.tabs.sendMessage(tab.id, {
                type: OFFLINE_CONFIRM_TYPE,
                character: message.character,
                token: message.token,
                href: message.href,
            }, { documentId: session.documentId });
            if (!hasExactKeys(confirmation, ["ok", "character", "token", "href"])
                || confirmation.ok !== true || confirmation.character !== message.character
                || confirmation.token !== message.token || confirmation.href !== message.href
                || !await gameBindingMatches(port, tab, session, profile, message)) return;
            await chrome.tabs.update(tab.id, { url: offlinePageUrl(message.ticket, message.art) });
        } finally {
            parkingDocuments.delete(key);
        }
    } catch {
        // Native retries after any uncertain confirmation or navigation result.
    }
}

function ensureNativeForOfflinePage() {
    if (nativePort) return nativePort;
    if (reconnectTimer !== null) {
        clearTimeout(reconnectTimer);
        reconnectTimer = null;
    }
    connectNative();
    return nativePort;
}

function isOfflinePageSender(sender, message) {
    const href = offlinePageUrl(message.ticket, message.art);
    return sender.id === chrome.runtime.id && sender.frameId === 0
        && sender.tab && validId(sender.tab.id) && sender.tab.active === true
        && sender.url === href && sender.tab.url === href
        && (!sender.origin || sender.origin === new URL(href).origin)
        && validDocumentId(sender.documentId)
        && (sender.documentLifecycle === undefined || sender.documentLifecycle === "active");
}

async function relayOfflinePageMessage(message, sender) {
    if (!hasExactKeys(message, ["type", "action", "ticket", "art"])
        || message.type !== OFFLINE_TYPE || !["ready", "manual"].includes(message.action)
        || !validOfflineTicket(message.ticket) || !validOfflineArt(message.art)
        || !isOfflinePageSender(sender, message)) return { ok: false };
    const port = ensureNativeForOfflinePage();
    if (!port) return { ok: false };
    try {
        const tab = await chrome.tabs.get(sender.tab.id);
        if (nativePort !== port || tab.id !== sender.tab.id || tab.url !== sender.url
            || tab.active !== true || tab.status !== "complete" || tab.pendingUrl) return { ok: false };
        const previous = offlineSessions.get(tab.id);
        if (previous && previous.documentId !== sender.documentId) return { ok: false };
        const binding = previous ?? { ticket: message.ticket, art: message.art,
            documentId: sender.documentId, url: sender.url };
        if (previous && (previous.ticket !== binding.ticket || previous.art !== binding.art
            || previous.url !== binding.url)) return { ok: false };
        offlineSessions.set(tab.id, binding);
        try {
            if (nativePort !== port) return { ok: false };
            port.postMessage(message);
            return { ok: true };
        } catch {
            if (offlineSessions.get(tab.id) === binding) offlineSessions.delete(tab.id);
            return { ok: false };
        }
    } catch {
        return { ok: false };
    }
}

async function noGamePageOpen() {
    try {
        const tabs = await chrome.tabs.query({ url: GAME_MATCH });
        return !tabs.some(tab => isGameUrl(tab.url) || isGameUrl(tab.pendingUrl));
    } catch {
        return false;
    }
}

async function wakeGame(port, message) {
    if (!validOfflineWake(message) || nativePort !== port) return;
    const matches = [...offlineSessions.entries()].filter(([, binding]) =>
        binding.ticket === message.ticket && binding.art === message.art);
    if (matches.length !== 1 || identity !== null || !gameParkingAllowed(port)) return;
    const [tabId, binding] = matches[0];
    const key = `${tabId}:${binding.documentId}`;
    if (wakingDocuments.has(key)) return;
    wakingDocuments.add(key);
    let navigationAccepted = false;
    try {
        const verify = async () => {
            if (nativePort !== port || identity !== null || !gameParkingAllowed(port)
                || offlineSessions.get(tabId) !== binding || !await noGamePageOpen()) return null;
            const tab = await chrome.tabs.get(tabId);
            if (tab.url !== offlinePageUrl(message.ticket, message.art) || tab.active !== true
                || tab.status !== "complete" || tab.pendingUrl) return null;
            return tab;
        };
        if (!await verify() || !await verify()) return;
        await chrome.tabs.update(tabId, { url: GAME_ORIGIN + "/#play" });
        navigationAccepted = true;
    } catch {
        // Native owns retries; only a navigation accepted by Chrome keeps the document lock.
    } finally {
        if (!navigationAccepted || offlineSessions.get(tabId) !== binding) wakingDocuments.delete(key);
    }
}

function validRequestEnvelope(message) {
    const request = message?.request;
    if (!hasExactKeys(message, ["id", "character", "request"])
        || typeof message.character !== "string" || !validHudText(message.character)
        || !isRecord(request) || request.origin !== GAME_ORIGIN) return false;
    if (request.action === "live_discovery" || request.action === "recover_game") {
        const fields = ["action", "origin", "document_href", "document_token"];
        if (!isGameUrl(request.document_href) || typeof request.document_token !== "string"
            || request.document_token.length === 0 || request.document_token.length > 128) return false;
        if (request.action === "recover_game") return hasExactKeys(request, fields);
        return request.step === "catalog" && typeof request.scan_id === "string"
            && /^[A-Za-z0-9-]{1,64}$/u.test(request.scan_id)
            && hasExactKeys(request, [...fields, "step", "scan_id"]);
    }
    if (request.action === "summary_effects") {
        const fields = ["action", "origin", "document_href", "document_token", "step"];
        return isGameUrl(request.document_href) && typeof request.document_token === "string"
            && request.document_token.length > 0 && request.document_token.length <= 128
            && ["open", "boosts", "close", "verify", "point", "continue"].includes(request.step)
            && hasExactKeys(request, fields);
    }
    return ["open", "buy", "leave", "sale", "vote"].includes(request.action);
}

function validSummaryEffectsResult(result, step) {
    if (hasExactKeys(result, ["done"])) return result.done === true;
    if (step === "boosts" && hasExactKeys(result, ["skip"])) return result.skip === true;
    if (["open", "continue", "boosts", "close"].includes(step) && hasExactKeys(result, ["locate"])) return result.locate === true;
    if (["open", "boosts", "close", "point"].includes(step) && hasExactKeys(result, ["pointer"])) {
        const pointer = result.pointer;
        return hasExactKeys(pointer, ["x", "y", "width", "height"])
            && [pointer.x, pointer.y, pointer.width, pointer.height].every(Number.isFinite)
            && pointer.width > 0 && pointer.height > 0
            && pointer.x >= 0 && pointer.x < pointer.width
            && pointer.y >= 0 && pointer.y < pointer.height;
    }
    return false;
}

function validContentReply(reply, id, request) {
    if (!isRecord(reply) || reply.id !== id) return null;
    if (hasExactKeys(reply, ["id", "ok"])) {
        if (request?.action === "summary_effects" && !validSummaryEffectsResult(reply.ok, request.step)) return null;
        return { id, ok: reply.ok };
    }
    if (hasExactKeys(reply, ["id", "error"]) && typeof reply.error === "string") {
        return { id, error: reply.error };
    }
    return null;
}

function liveDiscoveryErrorCode(error) {
    const message = typeof error === "string" ? error : error?.message;
    if (LIVE_DISCOVERY_ERROR_CODES.has(message)) return message;
    return LEGACY_LIVE_DISCOVERY_ERRORS.get(message) ?? "live_discovery.bridge.game_request_failed";
}

async function sendToGame(id, character, request) {
    const liveDiscovery = request.action === "live_discovery";
    const summaryEffects = request.action === "summary_effects";
    const findGameTab = () => uniqueGameTab(liveDiscovery);
    let tab = await findGameTab();
    let session = documentSessions.get(tab.id);
    if (!session || session.href !== tab.url) {
        if (request.action === "recover_game") throw new Error("A página do PokéAFK mudou antes do pedido.");
        let prepared;
        try {
            prepared = await ensureContent(tab);
        } catch (error) {
            if (liveDiscovery) throw new Error("live_discovery.content.prepare_failed");
            throw error;
        }
        tab = prepared.tab;
        session = prepared.session;
    }

    const current = await findGameTab();
    if (!session || current.id !== tab.id || current.url !== session.href
        || documentSessions.get(tab.id) !== session) {
        if (liveDiscovery) throw new Error("live_discovery.scope.document_changed");
        throw new Error("A página do PokéAFK mudou antes do pedido.");
    }
    const verifySummaryBinding = async currentTab => {
        if (!summaryEffects) return;
        if (request.document_href !== session.href || request.document_token !== session.token
            || identity?.tabId !== tab.id || identity?.character !== character
            || identity?.token !== session.token || identity?.href !== session.href
            || await currentDocumentId(currentTab) !== session.documentId
            || documentSessions.get(tab.id) !== session) {
            throw new Error("A página do PokéAFK mudou antes do pedido.");
        }
    };
    await verifySummaryBinding(current);
    if (request.action !== "vote" && current.active !== true) {
        if (liveDiscovery) throw new Error("live_discovery.game.hidden");
        throw new Error("Deixe a aba do PokéAFK ativa para continuar.");
    }
    if (request.action === "recover_game") {
        if (gameLoad?.session !== session || request.document_href !== session.href
            || request.document_token !== session.token || await currentDocumentId(current) !== session.documentId
            || !gameLoad?.stalled || gameLoad.identity !== identity || documentSessions.get(tab.id) !== session
            || identity.tabId !== tab.id || identity.character !== character) {
            throw new Error("A recuperação do jogo não foi autorizada.");
        }
        // A lost reply after dispatch is not proof that the page refused to reload.
        gameLoad.dispatched = true;
        gameLoad = null;
    }
    const target = { documentId: session.documentId };
    let reply;
    try {
        reply = await chrome.tabs.sendMessage(tab.id, {
            type: REQUEST_TYPE,
            id,
            documentToken: session.token,
            character,
            request,
        }, target);
    } catch (error) {
        if (liveDiscovery) throw new Error("live_discovery.bridge.content_send_failed");
        throw error;
    }

    if (documentSessions.get(tab.id) !== session) {
        if (liveDiscovery) throw new Error("live_discovery.scope.document_changed");
        throw new Error("A página do PokéAFK mudou durante o pedido.");
    }
    const latest = await findGameTab();
    if (latest.id !== tab.id || latest.url !== session.href) {
        if (liveDiscovery) throw new Error("live_discovery.scope.document_changed");
        throw new Error("A página do PokéAFK mudou durante o pedido.");
    }
    await verifySummaryBinding(latest);
    if (request.action !== "vote" && latest.active !== true) {
        if (liveDiscovery) throw new Error("live_discovery.game.hidden");
        throw new Error("Deixe a aba do PokéAFK ativa para continuar.");
    }
    const result = validContentReply(reply, id, request);
    if (!result) {
        if (liveDiscovery) throw new Error("live_discovery.bridge.content_reply_invalid");
        throw new Error("A página do jogo retornou uma resposta inválida.");
    }
    if (liveDiscovery && typeof result.error === "string") {
        return { id, error: liveDiscoveryErrorCode(result.error) };
    }
    return result;
}

function handleNativeMessage(port, message) {
    if (nativePort !== port) return;
    reconnectDelay = RECONNECT_BASE_MS;
    if (message?.type === OFFLINE_TYPE) {
        if (message.action === "park") void parkGame(port, message);
        else if (message.action === "wake") void wakeGame(port, message);
        return;
    }
    if (message?.type === DEV_ACTIVITY_TYPE) {
        if (!hasExactKeys(message, ["type", "enabled"]) || typeof message.enabled !== "boolean") return;
        devActivityEnabled = message.enabled;
        localDevFallbackEnabled = false;
        pollFailureCodes.clear();
        return;
    }
    if (message?.type === WINDOWS_TYPE) {
        pendingWindows.get(message.id)?.(message.result);
        return;
    }
    if (message?.type === CONTROL_TYPE) {
        const pending = pendingControls.get(message.id);
        if (!pending) return;
        pendingControls.delete(message.id);
        clearTimeout(pending.timer);
        if (hasExactKeys(message, ["type", "id", "ok"])) {
            if (pending.request.action === "state") {
                if (message.ok !== false) pollFailureCodes.clear();
            } else if (pending.request.action !== "asset" && message.ok !== false) {
                reportDrawerRequestActivity("drawer_completed", pending.request);
            }
            pending.resolve(message.ok);
        } else {
            const validError = hasExactKeys(message, ["type", "id", "error"])
                && typeof message.error === "string";
            if (!validError) reportDrawerRequestActivity("drawer_invalid_reply", pending.request);
            pending.reject(new Error(typeof message.error === "string"
                ? message.error : "O Hub retornou uma resposta inválida."));
        }
        return;
    }
    if (!isRecord(message) || !validId(message.id)) return;

    const id = message.id;
    // Only the immediately following native request can consume a stalled wait.
    const previousLoad = gameLoad;
    gameLoad = null;
    if (seenRequestIds.has(id)) {
        if (activeRequestId !== id) replyError(port, id,
            message.request?.action === "live_discovery"
                ? "live_discovery.request.duplicate" : "ID de pedido duplicado.");
        return;
    }
    seenRequestIds.add(id);

    if (!validRequestEnvelope(message)) {
        replyError(port, id, message.request?.action === "live_discovery"
            ? "live_discovery.request.invalid_envelope"
            : "Pedido da extensão desconhecido ou inválido.");
        return;
    }
    if (activeRequestId !== null) {
        replyError(port, id, message.request.action === "live_discovery"
            ? "live_discovery.game.busy" : "Já há um pedido da loja em andamento.");
        return;
    }

    const request = message.request;
    const waiting = request.action === "open" && request.desktop === "wait";
    if (waiting && identity?.character === message.character
        && !pendingDrawerAction()) {
        gameLoad = { identity, session: documentSessions.get(identity.tabId), stalled: false };
    }
    if (request.action === "recover_game") {
        if (!previousLoad?.stalled) {
            replyError(port, id, "game_recovery_refused");
            return;
        }
        gameLoad = previousLoad;
    }
    activeRequestId = id;
    void sendToGame(id, message.character, request).then(result => {
        if (waiting && result.error === "game_load_stalled") {
            if (gameLoad?.session && gameLoad.identity === identity
                && documentSessions.get(identity.tabId) === gameLoad.session) gameLoad.stalled = true;
            else return replyError(port, id, "A recuperação do jogo não foi autorizada.");
        }
        post(port, result);
    }).catch(error => {
        if (request.action === "recover_game" && !previousLoad.dispatched) {
            return replyError(port, id, "game_recovery_refused");
        }
        replyError(port, id, message.request.action === "live_discovery"
            ? liveDiscoveryErrorCode(error)
            : error instanceof Error ? error.message : "Não foi possível enviar o pedido à loja.");
    }).finally(() => {
        if (request.action === "recover_game" || !gameLoad?.stalled) gameLoad = null;
        if (activeRequestId === id) activeRequestId = null;
    });
}

function isContentSender(sender, href) {
    // Chrome keeps sender.url at the URL that created the document after History navigation.
    return sender.id === chrome.runtime.id
        && sender.frameId === 0
        && sender.tab
        && Number.isInteger(sender.tab.id)
        && isGameUrl(sender.url)
        && isGameUrl(href)
        && sender.tab.url === href
        && (!sender.origin || sender.origin === GAME_ORIGIN);
}

function validDrawerRequest(request) {
    if (request?.action === "auto") {
        return hasExactKeys(request, ["action", "routine", "enabled"])
            && ["purchase", "sale"].includes(request.routine)
            && typeof request.enabled === "boolean";
    }
    if (request?.action === "review") {
        return hasExactKeys(request, ["action", "routine"]) && ["purchase", "sale"].includes(request.routine);
    }
    if (request?.action === "sales") {
        return hasExactKeys(request, ["action", "settings"]) && validSaleSettings(request.settings);
    }
    if (request?.action === "set") {
        const booleanField = request.field === "drawer_left";
        return hasExactKeys(request, ["action", "field", "value"])
            && (booleanField ? typeof request.value === "boolean"
                : ["hours", "sales_hours", "ball_kind", "ball_target", "potion_kind", "potion_target", "revive_target"].includes(request.field)
                    && Number.isSafeInteger(request.value));
    }
    if (request?.action === "asset") {
        return hasExactKeys(request, ["action", "name"]) && ["images", "sans", "mono"].includes(request.name);
    }
    return hasExactKeys(request, ["action"]) && ["state", "inspect", "sale_preview"].includes(request.action);
}

function validSaleSettings(settings) {
    return hasExactKeys(settings, ["pokemon", "loot", "shiny", "minimum_iv"])
        && [settings.pokemon, settings.loot, settings.shiny].every(value => typeof value === "boolean")
        && Array.isArray(settings.minimum_iv) && settings.minimum_iv.length === 5
        && settings.minimum_iv.every((value, index) => value === null
            || (index < 2 && Number.isInteger(value) && value >= 0 && value <= 100));
}

async function requestDrawer(message, sender) {
    const request = message?.request;
    const contentSender = isContentSender(sender, message.href);
    if (!contentSender || !hasExactKeys(message, ["type", "token", "href", "request", "character", "session"])
        || typeof message.token !== "string"
        || !validHudText(message.character)
        || !(message.session === null || (typeof message.session === "string" && /^\d{1,10}:\d{1,20}$/.test(message.session)))
        || !validDrawerRequest(request)) {
        if (contentSender) reportDrawerRequestActivity("drawer_unauthorized", request);
        throw new Error("Pedido da gaveta não autorizado.");
    }
    if (!["state", "asset"].includes(request.action)) gameLoad = null;
    let tab;
    try {
        tab = await uniqueGameTab();
    } catch (error) {
        const code = error instanceof GameTabError ? error.code : "drawer_request_failed";
        reportDrawerRequestActivity(code, request);
        throw error;
    }
    if (tab.id !== sender.tab.id || tab.url !== message.href) {
        reportDrawerRequestActivity("drawer_document_changed", request);
        throw new Error("A página do PokéAFK mudou.");
    }
    let session;
    try {
        session = documentSessions.get(tab.id) ?? (await ensureContent(tab)).session;
    } catch (error) {
        reportDrawerRequestActivity("drawer_request_failed", request);
        throw error;
    }
    if (!session || session.token !== message.token || session.href !== message.href
        || session.documentId !== sender.documentId) {
        reportDrawerRequestActivity("drawer_document_changed", request);
        throw new Error("A página do PokéAFK mudou.");
    }
    if (!["state", "asset"].includes(message.request.action)) {
        const ready = await pingContent(tab, session.documentId);
        if (!message.session || !ready || ready.token !== session.token
            || ready.href !== session.href || documentSessions.get(tab.id) !== session
            || !ready.identity.character || ready.identity.character !== message.character) {
            reportDrawerRequestActivity("drawer_identity_changed", request);
            throw new Error("A conta mudou ou está desconectada. Abra os controles novamente.");
        }
        updateIdentity(tab.id, ready.token, ready.href, ready.identity);
    }
    connectNative();
    const port = nativePort;
    if (!port) {
        reportDrawerRequestActivity("drawer_bridge_unavailable", request);
        throw new Error("O Hub está desconectado.");
    }
    const id = crypto.randomUUID();
    return new Promise((resolve, reject) => {
        const timer = setTimeout(() => {
            pendingControls.delete(id);
            reportDrawerRequestActivity("drawer_timeout", request);
            reject(new Error("O Hub não respondeu. Confira o estado antes de repetir."));
        }, 7000);
        pendingControls.set(id, { resolve, reject, timer, request });
        try {
            port.postMessage({
                type: CONTROL_TYPE, id, request: message.request,
                character: message.character, session: message.session,
            });
            if (request.action !== "state" && request.action !== "asset") {
                reportDrawerRequestActivity("drawer_sent", request);
            }
        } catch (error) {
            clearTimeout(timer);
            pendingControls.delete(id);
            reportDrawerRequestActivity("drawer_send_failed", request);
            reject(error);
        }
    });
}

async function allowStartupRetry(message, sender) {
    if (!hasExactKeys(message, ["type", "href", "token"]) || !isContentSender(sender, message.href)
        || ![GAME_ORIGIN + "/", GAME_ORIGIN + "/#play"].includes(message.href)) return false;
    const tabId = sender.tab.id;
    const session = documentSessions.get(tabId);
    const profile = identity;
    const port = nativePort;
    if (!port || !session || session.documentId !== sender.documentId || session.token !== message.token
        || session.href !== message.href || profile?.tabId !== tabId || profile.token !== session.token
        || profile.href !== session.href || profile.character !== null) return false;
    const idle = () => nativePort === port && identity === profile && documentSessions.get(tabId) === session
        && activeRequestId === null && !gameLoad && seenRequestIds.size === 0
        && !pendingDrawerAction();
    if (!idle() || sender.tab.active !== true) return false;
    await new Promise(resolve => setTimeout(resolve, 20000));
    if (!idle()) return false;
    const tab = await uniqueGameTab();
    return tab.id === tabId && tab.url === session.href && tab.active === true
        && await currentDocumentId(tab) === session.documentId && idle();
}

async function forwardObservation(message, sender) {
    const { type, token, href, character, at, channels } = message;
    const keys = ["type", "token", "href", "character"];
    const session = documentSessions.get(sender.tab?.id);
    const port = nativePort;
    if (!port || !isContentSender(sender, href) || !session || session.documentId !== sender.documentId
        || (sender.documentLifecycle !== undefined && sender.documentLifecycle !== "active")
        || session.token !== token || session.href !== href || !character || !validHudText(character)) return false;
    if (type === PARTNERS_TYPE) {
        if (!hasExactKeys(message, [...keys, "at", "channels"]) || !validId(at)
            || !Array.isArray(channels) || !channels.length || channels.length > 64
            || new Set(channels).size !== channels.length
            || !channels.every(name => typeof name === "string" && /^[a-z0-9_]{1,25}$/u.test(name))) return false;
    } else if (!hasExactKeys(message, [...keys, "summary"]) || !isRecord(message.summary)
        || JSON.stringify(message.summary).length > 16_384) return false;

    const profile = revisionFor(sender.tab.id).profile;
    const tab = await uniqueGameTab();
    if (tab.id !== sender.tab.id || tab.url !== href || await currentDocumentId(tab) !== session.documentId
        || nativePort !== port || documentSessions.get(tab.id) !== session || revisionFor(tab.id).profile !== profile
        || identity?.tabId !== tab.id || identity.token !== token || identity.href !== href
        || identity.character !== character) return false;
    if (type === PARTNERS_TYPE) {
        const age = Date.now() - at;
        if (age < 0 || age >= 180_000 || at <= (session.partnersAt ?? 0)) return false;
        session.partnersAt = at;
    }
    port.postMessage(message);
    return true;
}

chrome.runtime.onMessage.addListener((message, sender, sendResponse) => {
    if (!isRecord(message)) return false;
    if (message.type === OFFLINE_TYPE) {
        void relayOfflinePageMessage(message, sender).then(sendResponse)
            .catch(() => sendResponse({ ok: false }));
        return true;
    }
    if (message.type === STARTUP_TIMEOUT_TYPE) {
        void allowStartupRetry(message, sender).then(retry => sendResponse({ retry }))
            .catch(() => sendResponse({ retry: false }));
        return true;
    }
    if (message.type === WINDOWS_TYPE) {
        const status = hasExactKeys(message, ["type", "op"]) && message.op === "status";
        const batch = (hasExactKeys(message, ["type", "op", "run", "sequence", "events"])
            || hasExactKeys(message, ["type", "op", "run", "sequence", "events", "frame"]))
            && message.op === "batch" && Number.isSafeInteger(message.run)
            && Number.isInteger(message.sequence) && Array.isArray(message.events)
            && message.events.length > 0 && message.events.length <= 24;
        const document = sender.documentId;
        const port = nativePort;
        const current = documentSessions.get(sender.tab?.id);
        if (!devActivityEnabled || !port || pendingWindows.size >= 8 || (!status && !batch)
            || !isContentSender(sender, sender.tab?.url)
            || typeof document !== "string" || !(/^(?:[0-9a-f]{32}|[0-9a-f]{8}(?:-[0-9a-f]{4}){3}-[0-9a-f]{12})$/iu).test(document)
            || (identity && identity.tabId !== sender.tab.id)
            || (current?.documentId && current.documentId !== document)) {
            sendResponse({ unavailable: true });
            return false;
        }
        const id = crypto.randomUUID();
        const finish = result => {
            clearTimeout(timer);
            pendingWindows.delete(id);
            sendResponse(result);
        };
        const unavailable = { unavailable: true };
        const timer = setTimeout(() => finish(unavailable), 2250);
        pendingWindows.set(id, finish);
        const request = status ? { op: "status" } : {
            op: "batch", run: message.run, document: document.replaceAll("-", "").toLowerCase(), sequence: message.sequence, events: message.events,
        };
        if (batch && isRecord(message.frame) && current?.documentId === document
            && typeof current.token === "string" && identity?.token === current.token) {
            request.frame = { ...message.frame, token: current.token };
        }
        try {
            if (JSON.stringify(request).length > 24 * 1024) throw new Error();
            port.postMessage({ type: WINDOWS_TYPE, id, request });
        } catch {
            finish(unavailable);
        }
        return true;
    }
    if (message.type === DEV_ACTIVITY_TYPE) {
        void acceptDrawerLocalError(message, sender);
        return false;
    }
    if (message.type === SUMMARY_TYPE || message.type === PARTNERS_TYPE) {
        void forwardObservation(message, sender).then(ok => sendResponse({ ok }))
            .catch(() => sendResponse({ ok: false }));
        return true;
    }
    if (message.type === CONTROL_TYPE) {
        void requestDrawer(message, sender).then(ok => {
            sendResponse({ ok });
        }).catch(error => {
            sendResponse({ error: error.message });
        });
        return true;
    }
    if (message.type === IDENTITY_TYPE) {
        const {type, token, href, ...profile} = message;
        if (!isContentSender(sender, href)
            || typeof token !== "string"
            || token.length === 0
            || !validIdentity(profile)) {
            sendResponse({ error: "Identidade da página não autorizada." });
            return false;
        }
        void acceptIdentity(message, sender).then(accepted => {
            sendResponse(accepted ? { ok: true, liveHud: true } : { error: "A página do PokéAFK mudou." });
        }).catch(() => {
            sendResponse({ error: "Não foi possível validar a identidade da página." });
        });
        return true;
    }
    if (message.type !== READY_TYPE) return false;
    if (!isContentSender(sender, message.href)
        || !hasExactKeys(message, ["type", "token", "href"])
        || typeof message.token !== "string"
        || message.token.length === 0) {
        sendResponse({ error: "Página de conteúdo não autorizada." });
        return false;
    }

    connectNative();
    void registerReadyDocument(message, sender).then(registered => {
        sendResponse(registered ? { ok: true, liveHud: true } : { error: "Não foi possível validar a página do PokéAFK." });
    }).catch(() => {
        sendResponse({ error: "Não foi possível validar a página do PokéAFK." });
    });
    return true;
});

chrome.runtime.onInstalled.addListener(() => {
    connectNative();
    void prepareExistingTab();
});

chrome.runtime.onStartup.addListener(() => {
    connectNative();
    void prepareExistingTab();
});

chrome.tabs.onUpdated.addListener((tabId, changeInfo, tab) => {
    if (changeInfo.status === "loading" || changeInfo.url) {
        invalidateDocument(tabId);
    }
    if (changeInfo.status === "complete" || (changeInfo.url && tab?.status === "complete")) {
        void prepareExistingTab();
    }
});

chrome.tabs.onRemoved.addListener(tabId => {
    invalidateDocument(tabId);
    documentRevisions.delete(tabId);
    injections.delete(tabId);
});

// MV3 can wake with a game page already open and no new startup or READY event.
void prepareExistingTab();
