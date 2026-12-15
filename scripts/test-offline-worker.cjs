"use strict";

const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const test = require("node:test");

const root = path.join(__dirname, "..");
const workerSource = fs.readFileSync(path.join(root, "extension/worker.js"), "utf8");
const gameUrl = "https://pokeafk.io/#play";
const gameMatch = "https://pokeafk.io/*";
const extensionId = "fixture";
const offlineBase = `chrome-extension://${extensionId}/offline.html`;
const ticket = "a".repeat(32);
const art = 7;
const offlineUrl = `${offlineBase}#${ticket}/${art}`;
const offlineType = "pokeafk.hub.offline";

function fixture({ initialPage = "game", autoNavigate = true, confirmation = true } = {}) {
    const tabs = new Map();
    const documents = new Map();
    const updates = [];
    const contentMessages = [];
    const nativeFrames = [];
    const ports = [];
    const updatedListeners = [];
    let runtimeMessage;
    let startupListener;
    let confirmationResult = confirmation;
    let nextDocument = 0;
    let nextNonce = 0;
    if (initialPage !== "none") {
        const url = initialPage === "offline" ? offlineUrl : gameUrl;
        tabs.set(7, { id: 7, url, status: "complete", active: true, windowId: 1 });
        documents.set(7, `${initialPage}-document`);
    }

    const copy = value => value && ({ ...value });
    const notifyUpdated = (id, changeInfo) => {
        const tab = tabs.get(id);
        for (const listener of updatedListeners) listener(id, changeInfo, copy(tab));
    };
    const createPort = () => {
        let onMessage;
        let onDisconnect;
        const port = {
            onMessage: { addListener(listener) { onMessage = listener; } },
            onDisconnect: { addListener(listener) { onDisconnect = listener; } },
            postMessage(frame) {
                nativeFrames.push(JSON.parse(JSON.stringify(frame)));
            },
            receive(message) { onMessage?.(message); },
            disconnect() { onDisconnect?.(); },
        };
        ports.push(port);
        return port;
    };
    const chrome = {
        runtime: {
            id: extensionId,
            getURL: file => `chrome-extension://${extensionId}/${file}`,
            getManifest: () => ({ background: { service_worker: "worker-v26.js" }, version: "0.2.56" }),
            onMessage: { addListener(listener) { runtimeMessage = listener; } },
            onInstalled: { addListener() {} },
            onStartup: { addListener(listener) { startupListener = listener; } },
            connectNative: createPort,
        },
        tabs: {
            async query({ url } = {}) {
                const matches = [...tabs.values()].filter(tab => !url
                    || (url === gameMatch && (tab.url.startsWith("https://pokeafk.io/")
                        || tab.pendingUrl?.startsWith("https://pokeafk.io/")))
                    || (url === `${offlineBase}*` && tab.url.startsWith(offlineBase + "#")));
                return matches.map(copy);
            },
            async get(id) {
                const tab = tabs.get(id);
                if (!tab) throw new Error("tab missing");
                return copy(tab);
            },
            async sendMessage(id, message, target) {
                contentMessages.push({ message: JSON.parse(JSON.stringify(message)), target: copy(target) });
                if (target?.documentId !== documents.get(id)) throw new Error("document changed");
                if (message.type === "pokeafk.hub.content.ping") return {
                    type: "pokeafk.hub.content.pong", nonce: message.nonce,
                    token: "game-token", href: tabs.get(id).url,
                    identity: { character: "Atlas", email: null },
                };
                if (message.type === "pokeafk.hub.offline.confirm") return {
                    ok: confirmationResult === true,
                    character: message.character, token: message.token, href: message.href,
                };
                throw new Error("unexpected content message");
            },
            async update(id, properties) {
                updates.push({ id, ...copy(properties) });
                const tab = tabs.get(id);
                if (!tab) throw new Error("tab missing");
                if (autoNavigate) {
                    tab.pendingUrl = properties.url;
                    tab.status = "loading";
                    notifyUpdated(id, { status: "loading", url: properties.url });
                    tab.url = properties.url;
                    delete tab.pendingUrl;
                    tab.status = "complete";
                    documents.set(id, `document-${++nextDocument}`);
                    notifyUpdated(id, { status: "complete", url: properties.url });
                }
                return copy(tab);
            },
            onUpdated: { addListener(listener) { updatedListeners.push(listener); } },
            onRemoved: { addListener() {} },
        },
        scripting: {
            async executeScript({ target }) {
                const documentId = documents.get(target.tabId);
                if (!documentId) throw new Error("document missing");
                return [{ frameId: 0, documentId }];
            },
        },
    };
    const context = vm.createContext({
        chrome, URL, crypto: { randomUUID: () => `nonce-${++nextNonce}` },
        setTimeout, clearTimeout, console: { info() {} },
    });
    vm.runInContext(workerSource, context);

    const flush = async () => {
        for (let i = 0; i < 12; i++) await new Promise(resolve => setImmediate(resolve));
    };
    const native = async message => {
        const port = ports.at(-1);
        assert.ok(port, "native port was not connected");
        port.receive(message);
        await flush();
    };
    const pageMessage = async (message, overrides = {}) => {
        const tab = copy(tabs.get(overrides.tabId ?? 7));
        const sender = {
            id: extensionId, url: tab?.url, origin: tab?.url ? new URL(tab.url).origin : undefined,
            tab, frameId: 0, documentId: documents.get(tab?.id), documentLifecycle: "active", ...overrides,
        };
        return new Promise(resolve => {
            const asynchronous = runtimeMessage(message, sender, resolve);
            if (!asynchronous) resolve(undefined);
        });
    };
    return {
        context, tabs, documents, updates, contentMessages, nativeFrames, ports, flush, native, pageMessage,
        setConfirmation(value) { confirmationResult = value; },
        startup() { startupListener?.(); },
        currentPort() { return ports.at(-1); },
    };
}

const park = { type: offlineType, action: "park", ticket, art,
    character: "Atlas", token: "game-token", href: gameUrl };
const ready = { type: offlineType, action: "ready", ticket, art };
const wake = { type: offlineType, action: "wake", ticket, art };

test("manifest selects the new isolated worker without extra permissions or web resources", () => {
    const manifest = JSON.parse(fs.readFileSync(path.join(root, "extension/manifest.json"), "utf8"));
    assert.equal(manifest.version, "0.2.56");
    assert.equal(manifest.background.service_worker, "worker-v26.js");
    assert.deepEqual(manifest.permissions, ["nativeMessaging", "scripting"]);
    assert.equal(manifest.web_accessible_resources, undefined);
    assert.equal(fs.readFileSync(path.join(root, "extension/worker-v26.js"), "utf8").trim(), 'importScripts("worker.js");');
});

test("park requires the current native identity and a stable content confirmation", async () => {
    const h = fixture();
    await h.flush();
    await h.native(park);
    assert.equal(h.contentMessages.filter(item => item.message.type === "pokeafk.hub.offline.confirm").length, 1);
    assert.equal(h.contentMessages.at(-1).target.documentId, "game-document");
    assert.deepEqual(h.updates, [{ id: 7, url: offlineUrl }]);
    assert.equal(h.tabs.get(7).url, offlineUrl);
    assert.equal(h.updates[0].url.includes("Atlas"), false);
    assert.equal(h.updates[0].url.includes("game-token"), false);
});

test("park fails closed for invalid identity, busy work, refused content, and changed pages", async t => {
    await t.test("rejects malformed tickets and art values", async () => {
        for (const change of [{ ticket: "A".repeat(32) }, { art: 8 }]) {
            const h = fixture(); await h.flush();
            await h.native({ ...park, ...change });
            assert.equal(h.updates.length, 0);
        }
    });
    await t.test("rejects a concurrent shop request or drawer action", async () => {
        for (const source of ["activeRequestId = 'busy'", "pendingControls.set('x', {request:{action:'buy'}})"]) {
            const h = fixture(); await h.flush();
            vm.runInContext(source, h.context);
            await h.native(park);
            assert.equal(h.updates.length, 0);
        }
    });
    await t.test("does not navigate when content refuses the Hunt", async () => {
        const h = fixture({ confirmation: false }); await h.flush();
        await h.native(park);
        assert.equal(h.updates.length, 0);
    });
    await t.test("does not accept messages from an obsolete native port", async () => {
        const h = fixture(); await h.flush();
        const stale = h.currentPort();
        stale.disconnect();
        stale.receive(park);
        await h.flush();
        assert.equal(h.updates.length, 0);
    });
});

test("offline page messages are bound to its extension URL and relayed unchanged", async t => {
    await t.test("ready connects the native port and forwards only ticket/art", async () => {
        const h = fixture({ initialPage: "offline" });
        const reply = await h.pageMessage(ready);
        assert.equal(reply.ok, true);
        assert.deepEqual(h.nativeFrames.at(-1), ready);
        const manual = { ...ready, action: "manual" };
        assert.equal((await h.pageMessage(manual)).ok, true);
        assert.deepEqual(h.nativeFrames.at(-1), manual);
    });
    await t.test("rejects game pages and another extension path", async () => {
        const h = fixture({ initialPage: "game" }); await h.flush();
        const before = h.nativeFrames.length;
        const reply = await h.pageMessage(ready);
        assert.equal(reply.ok, false);
        assert.equal(h.nativeFrames.length, before);
        const offline = fixture({ initialPage: "offline" });
        const wrong = await offline.pageMessage(ready, { url: "chrome-extension://fixture/other.html" });
        assert.equal(wrong.ok, false);
        assert.equal(offline.nativeFrames.length, 0);
    });
    await t.test("a heartbeat can reconnect the native port", async () => {
        const h = fixture({ initialPage: "offline" });
        assert.equal((await h.pageMessage(ready)).ok, true);
        h.currentPort().disconnect();
        const count = h.ports.length;
        assert.equal((await h.pageMessage(ready)).ok, true);
        assert.equal(h.ports.length, count + 1);
        assert.deepEqual(h.nativeFrames.at(-1), ready);
    });
});

test("wake requires one bound offline document and issues only the normal game GET", async t => {
    await t.test("a ready page is the only route to wake", async () => {
        const h = fixture({ initialPage: "offline" });
        h.startup();
        await h.flush();
        await h.native(wake);
        assert.equal(h.updates.length, 0);
        assert.equal((await h.pageMessage(ready)).ok, true);
        await h.native(wake);
        assert.deepEqual(h.updates, [{ id: 7, url: gameUrl }]);
    });
    await t.test("repeated wake cannot navigate the same document twice", async () => {
        const h = fixture({ initialPage: "offline", autoNavigate: false });
        await h.pageMessage(ready);
        await h.native(wake);
        await h.native(wake);
        assert.deepEqual(h.updates, [{ id: 7, url: gameUrl }]);
    });
    await t.test("another game page blocks wake", async () => {
        const h = fixture({ initialPage: "offline" });
        await h.pageMessage(ready);
        h.tabs.set(8, { id: 8, url: gameUrl, status: "complete", active: false, windowId: 1 });
        await h.native(wake);
        assert.equal(h.updates.length, 0);
    });
    await t.test("duplicate offline bindings and mismatched ticket/art block wake", async () => {
        const h = fixture({ initialPage: "offline" });
        await h.pageMessage(ready);
        await h.native({ ...wake, ticket: "b".repeat(32) });
        await h.native({ ...wake, art: 4 });
        assert.equal(h.updates.length, 0);
        h.tabs.get(7).active = false;
        h.tabs.set(8, { id: 8, url: offlineUrl, status: "complete", active: true, windowId: 1 });
        h.documents.set(8, "offline-second-document");
        assert.equal((await h.pageMessage(ready, { tabId: 8 })).ok, true);
        await h.native(wake);
        assert.equal(h.updates.length, 0);
    });
    await t.test("a worker restart rebuilds the binding from the ready heartbeat", async () => {
        const h = fixture({ initialPage: "offline" });
        assert.equal((await h.pageMessage(ready)).ok, true);
        const newContext = vm.createContext({
            chrome: h.context.chrome, URL, crypto: { randomUUID: () => "restart-nonce" },
            setTimeout, clearTimeout, console: { info() {} },
        });
        vm.runInContext(workerSource, newContext);
        await h.flush();
        await h.pageMessage(ready);
        const port = h.ports.at(-1);
        port.receive(wake);
        await h.flush();
        assert.deepEqual(h.updates, [{ id: 7, url: gameUrl }]);
    });
});
