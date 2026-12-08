"use strict";

// pokeafk-drawer-protocol: 2

const GAME_ORIGIN = "https://pokeafk.io";
const GAME_MATCH = "https://pokeafk.io/*";
const NATIVE_HOST = "io.pokeafk.hub";
const READY_TYPE = "pokeafk.hub.content.ready";
const PING_TYPE = "pokeafk.hub.content.ping";
const PONG_TYPE = "pokeafk.hub.content.pong";
const REQUEST_TYPE = "pokeafk.hub.shop.request";
const IDENTITY_TYPE = "pokeafk.hub.account.identity";
const SUMMARY_TYPE = "pokeafk.hub.account.summary";
const CONTROL_TYPE = "pokeafk.hub.control";
const DEV_ACTIVITY_TYPE = "pokeafk.hub.dev.activity";
const CONTENT_STATE_KEY = "__pokeafkHubContentState";
const RECONNECT_BASE_MS = 250;
const RECONNECT_MAX_MS = 15000;
const DEV_ACTIVITY_CODES = new Set([
    "drawer_unauthorized", "drawer_document_changed", "drawer_tabs_multiple",
    "drawer_tab_missing", "drawer_tab_loading", "drawer_bridge_unavailable", "drawer_timeout",
    "drawer_invalid_reply", "drawer_send_failed", "drawer_request_failed", "drawer_sent",
    "drawer_completed", "drawer_local_error", "drawer_identity_changed",
]);
const MAX_LOCAL_DEV_ACTIVITY = 8;

let nativePort = null;
let reconnectTimer = null;
let reconnectDelay = RECONNECT_BASE_MS;
let activeRequestId = null;
let devActivityEnabled = false;
let localDevFallbackEnabled = false;
let localDevActivityCount = 0;
const pollFailureCodes = new Set();
let identity = null;
const seenRequestIds = new Set();
const documentSessions = new Map();
const injections = new Map();
const pendingControls = new Map();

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

class GameTabError extends Error {
    constructor(code, message) {
        super(message);
        this.code = code;
    }
}

async function uniqueGameTab() {
    const tabs = await chrome.tabs.query({ url: GAME_MATCH });
    const matches = tabs.filter(tab => isGameUrl(tab.url));
    if (matches.length !== 1 || !Number.isInteger(matches[0]?.id)) {
        if (matches.length > 1) {
            throw new GameTabError("drawer_tabs_multiple", "Mantenha apenas uma aba do PokéAFK aberta.");
        }
        throw new GameTabError("drawer_tab_missing", "Abra o PokéAFK em uma aba antes de usar a loja.");
    }

    const tab = await chrome.tabs.get(matches[0].id);
    if (!loadedGameTab(tab)) {
        throw new GameTabError("drawer_tab_loading", "A aba do PokéAFK ainda está carregando.");
    }
    const current = await chrome.tabs.query({ url: GAME_MATCH });
    const currentMatches = current.filter(candidate => isGameUrl(candidate.url));
    if (currentMatches.length !== 1 || currentMatches[0].id !== tab.id
        || currentMatches[0].url !== tab.url) {
        throw new Error("A aba do PokéAFK mudou durante o pedido.");
    }
    return tab;
}

function rememberDocument(tabId, token, href, documentId) {
    const current = documentSessions.get(tabId);
    if (current?.token === token && current.href === href
        && (typeof documentId !== "string" || current.documentId === documentId)) return;
    if (identity?.tabId === tabId && (identity.token !== token || identity.href !== href)) {
        clearIdentity(tabId);
    }
    documentSessions.set(tabId, {
        token,
        href,
        documentId: typeof documentId === "string" ? documentId : null,
    });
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
        || !["drawer_local_error", "drawer_identity_changed"].includes(message.code)
        || typeof message.token !== "string") return;
    const session = documentSessions.get(sender.tab.id);
    if (!session || session.token !== message.token || session.href !== message.href
        || (session.documentId && session.documentId !== sender.documentId)) return;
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

async function pingContent(tab) {
    const nonce = crypto.randomUUID();
    try {
        const reply = await chrome.tabs.sendMessage(tab.id, { type: PING_TYPE, nonce }, { frameId: 0 });
        if (!hasExactKeys(reply, ["type", "nonce", "token", "href", "identity"])
            || reply.type !== PONG_TYPE
            || reply.nonce !== nonce
            || typeof reply.token !== "string"
            || reply.token.length === 0
            || reply.href !== tab.url
            || !isGameUrl(reply.href)
            || !validIdentity(reply.identity)) return null;
        return reply;
    } catch {
        return null;
    }
}

async function prepareContent(tab) {
    let current = await uniqueGameTab();
    if (current.id !== tab.id || current.url !== tab.url) {
        throw new Error("A aba do PokéAFK mudou antes de preparar a extensão.");
    }

    let ready = await pingContent(current);
    if (!ready) {
        const claimed = await chrome.scripting.executeScript({
            target: { tabId: current.id, frameIds: [0] },
            func: () => {
                const key = "__pokeafkHubContentState";
                if (globalThis[key]) return false;
                globalThis[key] = "installing";
                return true;
            },
        });
        if (claimed[0]?.result !== true) {
            throw new Error("O conteúdo da extensão já foi preparado para esta página.");
        }

        await chrome.scripting.executeScript({
            target: { tabId: current.id, frameIds: [0] },
            files: ["shop.js", "sales.js", "vendor/transitions-ui-generation.js", "drawer.js", "live-discovery.js", "content.js"],
        });
        current = await uniqueGameTab();
        if (current.id !== tab.id || current.url !== tab.url) {
            throw new Error("A aba do PokéAFK mudou durante a preparação.");
        }
        ready = await pingContent(current);
    }

    if (!ready) throw new Error("A extensão não conseguiu preparar a página do PokéAFK.");
    rememberDocument(current.id, ready.token, ready.href, current.documentId);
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
    } catch {
        // No target tab or an incomplete install leaves requests fail-closed until the page is ready.
    }
}

async function registerReadyDocument(message, sender) {
    const tabId = sender.tab.id;
    try {
        const tab = await uniqueGameTab();
        if (tab.id !== tabId || tab.url !== message.href) {
            documentSessions.delete(tabId);
            clearIdentity(tabId);
            return false;
        }
        rememberDocument(tabId, message.token, message.href, sender.documentId);
        return true;
    } catch {
        documentSessions.delete(tabId);
        clearIdentity(tabId);
        return false;
    }
}

async function acceptIdentity(message, sender) {
    const tabId = sender.tab.id;
    const session = documentSessions.get(tabId);
    if (!session || session.token !== message.token || session.href !== message.href
        || (session.documentId && sender.documentId !== session.documentId)) return false;
    try {
        const tab = await uniqueGameTab();
        if (tab.id !== tabId || tab.url !== session.href
            || documentSessions.get(tabId) !== session) return false;
        updateIdentity(tabId, session.token, session.href, message);
        return true;
    } catch {
        clearIdentity(tabId);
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
            for (const pending of pendingControls.values()) {
                clearTimeout(pending.timer);
                reportDrawerRequestActivity("drawer_bridge_unavailable", pending.request);
                pending.reject(new Error("O Hub foi desconectado."));
            }
            pendingControls.clear();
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

function validRequestEnvelope(message) {
    const request = message?.request;
    const validLiveDiscovery = request => {
        const base = ["action", "origin", "step", "scan_id"];
        if (request.origin !== GAME_ORIGIN || typeof request.scan_id !== "string"
            || !/^[A-Za-z0-9-]{1,64}$/u.test(request.scan_id)) return false;
        if (request.step === "start") {
            if (hasExactKeys(request, base)) return true;
            const fields = [...base, "platforms"];
            return hasExactKeys(request, fields) && Array.isArray(request.platforms)
                && request.platforms.length >= 1 && request.platforms.length <= 2
                && request.platforms.every((platform, index) =>
                    ["twitch", "kick"].includes(platform)
                    && request.platforms.indexOf(platform) === index);
        }
        const documents = ["document_href", "document_token"];
        if (!isGameUrl(request.document_href) || typeof request.document_token !== "string"
            || request.document_token.length === 0 || request.document_token.length > 128) return false;
        if (request.step === "finish") return hasExactKeys(request, [...base, ...documents]);
        return ["verify_target", "read", "verify_close", "next"].includes(request.step)
            && ["twitch", "kick"].includes(request.platform)
            && hasExactKeys(request, [...base, "platform", ...documents]);
    };
    return hasExactKeys(message, ["id", "character", "request"])
        && typeof message.character === "string" && validHudText(message.character)
        && isRecord(request)
        && (request.action === "live_discovery"
            ? validLiveDiscovery(request)
            : ["open", "buy", "leave", "sale", "vote"].includes(request.action)
                && request.origin === GAME_ORIGIN);
}

function validContentReply(reply, id) {
    if (!isRecord(reply) || reply.id !== id) return null;
    if (hasExactKeys(reply, ["id", "ok"])) return { id, ok: reply.ok };
    if (hasExactKeys(reply, ["id", "error"]) && typeof reply.error === "string") {
        return { id, error: reply.error };
    }
    return null;
}

async function sendToGame(id, character, request) {
    let tab = await uniqueGameTab();
    let session = documentSessions.get(tab.id);
    if (!session || session.href !== tab.url) {
        const prepared = await ensureContent(tab);
        tab = prepared.tab;
        session = prepared.session;
    }

    const current = await uniqueGameTab();
    if (current.id !== tab.id || current.url !== session.href
        || documentSessions.get(tab.id) !== session) {
        throw new Error("A página do PokéAFK mudou antes do pedido.");
    }
    if (request.action !== "vote" && current.active !== true) {
        throw new Error("Deixe a aba do PokéAFK ativa para continuar.");
    }
    const target = session.documentId ? { documentId: session.documentId } : { frameId: 0 };
    const reply = await chrome.tabs.sendMessage(tab.id, {
        type: REQUEST_TYPE,
        id,
        documentToken: session.token,
        character,
        request,
    }, target);

    if (documentSessions.get(tab.id) !== session) {
        throw new Error("A página do PokéAFK mudou durante o pedido.");
    }
    const latest = await uniqueGameTab();
    if (latest.id !== tab.id || latest.url !== session.href) {
        throw new Error("A página do PokéAFK mudou durante o pedido.");
    }
    if (request.action !== "vote" && latest.active !== true) {
        throw new Error("Deixe a aba do PokéAFK ativa para continuar.");
    }
    const result = validContentReply(reply, id);
    if (!result) throw new Error("A página do jogo retornou uma resposta inválida.");
    return result;
}

function handleNativeMessage(port, message) {
    if (nativePort !== port) return;
    reconnectDelay = RECONNECT_BASE_MS;
    if (message?.type === DEV_ACTIVITY_TYPE) {
        if (!hasExactKeys(message, ["type", "enabled"]) || typeof message.enabled !== "boolean") return;
        devActivityEnabled = message.enabled;
        localDevFallbackEnabled = false;
        pollFailureCodes.clear();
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
    if (seenRequestIds.has(id)) {
        if (activeRequestId !== id) replyError(port, id, "ID de pedido duplicado.");
        return;
    }
    seenRequestIds.add(id);

    if (!validRequestEnvelope(message)) {
        replyError(port, id, "Pedido da extensão desconhecido ou inválido.");
        return;
    }
    if (activeRequestId !== null) {
        replyError(port, id, "Já há um pedido da loja em andamento.");
        return;
    }

    activeRequestId = id;
    void sendToGame(id, message.character, message.request).then(result => {
        post(port, result);
    }).catch(error => {
        replyError(port, id, error instanceof Error ? error.message : "Não foi possível enviar o pedido à loja.");
    }).finally(() => {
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
        || (session.documentId && session.documentId !== sender.documentId)) {
        reportDrawerRequestActivity("drawer_document_changed", request);
        throw new Error("A página do PokéAFK mudou.");
    }
    if (!["state", "asset"].includes(message.request.action)) {
        const ready = await pingContent(tab);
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

chrome.runtime.onMessage.addListener((message, sender, sendResponse) => {
    if (!isRecord(message)) return false;
    if (message.type === DEV_ACTIVITY_TYPE) {
        void acceptDrawerLocalError(message, sender);
        return false;
    }
    if (message.type === SUMMARY_TYPE) {
        const session = documentSessions.get(sender.tab?.id);
        if (!isContentSender(sender, message.href) || !session || session.token !== message.token
            || session.href !== message.href
            || (session.documentId && session.documentId !== sender.documentId)
            || !isRecord(message.summary) || JSON.stringify(message.summary).length > 16_384) {
            sendResponse({ error: "Leitura do Resumo não autorizada." });
            return false;
        }
        try {
            if (!nativePort) throw new Error("Hub desconectado.");
            nativePort.postMessage({ type: SUMMARY_TYPE, summary: message.summary });
            sendResponse({ ok: true });
        } catch (error) {
            sendResponse({ error: error.message });
        }
        return false;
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

    if (identity?.tabId === sender.tab.id
        && (identity.token !== message.token || identity.href !== message.href)) clearIdentity(sender.tab.id);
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
        documentSessions.delete(tabId);
        clearIdentity(tabId);
    }
    if (changeInfo.status === "complete" || (changeInfo.url && tab?.status === "complete")) {
        void prepareExistingTab();
    }
});

chrome.tabs.onRemoved.addListener(tabId => {
    documentSessions.delete(tabId);
    injections.delete(tabId);
    clearIdentity(tabId);
});
