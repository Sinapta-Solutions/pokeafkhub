"use strict";
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const test = require("node:test");
const worker = fs.readFileSync(path.join(__dirname, "../extension/worker.js"), "utf8");
const url = "https://pokeafk.io/";

function fixture({ installed = true, openTabs = 0, status = "complete" } = {}) {
    const tab = { id: 7, url, status, active: true };
    let tabs = Array.from({ length: openTabs }, (_, i) => ({ ...tab, id: tab.id + i }));
    let document = "doc-A", loaded = installed, changeAfterPing = false, returnNoDocument = false;
    let updated, startup, disconnect, holdProbe = false, releaseProbe;
    let content, receive, character = "Atlas", changeDuringRead = [];
    const sends = [], messages = [], frames = [], injections = [];
    const event = { addListener() {} };
    const chrome = {
        runtime: { id: "fixture", onMessage: { addListener(fn) { receive = fn; } }, onInstalled: event,
            onStartup: { addListener(listener) { startup = listener; } },
            connectNative: () => ({ onMessage: event, onDisconnect: { addListener(fn) { disconnect = fn; } },
                postMessage: frame => frames.push(frame) }) },
        tabs: {
            query: async () => tabs, get: async () => tab,
            sendMessage: async (_id, message, target) => {
                messages.push(message.type);
                sends.push(target);
                if (target.documentId !== document || !loaded) throw Error("document unavailable");
                if (content && message.request) return content(message);
                const reply = { type: "pokeafk.hub.content.pong", nonce: message.nonce,
                    token: "token-" + document, href: url, identity: { character, email: null } };
                if (changeDuringRead.length) {
                    character = changeDuringRead.shift();
                    receive({ type: "pokeafk.hub.account.identity", token: reply.token, href: url,
                        character, email: null }, { id: "fixture", url, tab, frameId: 0, documentId: document }, () => {});
                }
                if (changeAfterPing) { changeAfterPing = false; document = "doc-B"; }
                return reply;
            }, onUpdated: { addListener(listener) { updated = listener; } }, onRemoved: event,
        },
        scripting: { executeScript: async ({ target, func, files }) => {
            if (target.documentIds && (target.documentIds.length !== 1 || target.documentIds[0] !== document)) throw Error("old document");
            if (files) { injections.push(files); loaded = true; return [{ frameId: 0, documentId: document }]; }
            const claim = func && String(func).includes("installing");
            if (holdProbe && !claim && !files) {
                holdProbe = false;
                const oldDocument = document;
                return new Promise(resolve => { releaseProbe = () => resolve([{ frameId: 0, documentId: oldDocument }]); });
            }
            return [{ frameId: 0, ...(returnNoDocument ? {} : { documentId: document }), ...(claim ? { result: true } : {}) }];
        } },
    };
    const context = vm.createContext({ chrome, URL, crypto: { randomUUID: () => "nonce" }, setTimeout, clearTimeout, console, tab });
    vm.runInContext(worker, context);
    return { context, sends, frames, messages, injections, startup,
        bind(fn) { content = fn; },
        reconnect() {
            disconnect();
            vm.runInContext("clearTimeout(reconnectTimer); reconnectTimer = null; connectNative()", context);
        },
        duplicateTab() { tabs.push({ ...tab, id: 8 }); },
        async request(id, request) {
            context.frame = { id, character, request };
            vm.runInContext("handleNativeMessage(nativePort, frame)", context);
            await new Promise(setImmediate);
            return frames.findLast(frame => frame.id === id);
        },
        switchAfterPing(...characters) { changeDuringRead = characters; },
        setDocument(value) { document = value; }, race() { changeAfterPing = true; },
        noDocument() { returnNoDocument = true; },
        holdProbe() { holdProbe = true; },
        async waitProbe() { for (let i = 0; i < 30 && !releaseProbe; i++) await Promise.resolve(); assert.ok(releaseProbe); },
        navigate(value) { document = value; updated(tab.id, { status: "loading" }, tab); },
        release() { releaseProbe(); releaseProbe = null; },
        prepare() {
            if (!tabs.length) tabs = [tab];
            return vm.runInContext("prepareContent(tab)", context);
        },
        session() { return vm.runInContext("documentSessions.get(7)", context); },
        ready(documentId, token) {
            context.msg = { href: url, token }; context.sender = { tab, documentId };
            return vm.runInContext("registerReadyDocument(msg, sender)", context);
        },
    };
}

test("cold worker recovers an open page without startup, READY or a game request", async () => {
    const h = fixture({ openTabs: 1 });
    await new Promise(setImmediate);
    assert.equal(h.session()?.documentId, "doc-A");
    assert.deepEqual(h.messages, ["pokeafk.hub.content.ping"]);
    assert.equal(h.sends[0].documentId, "doc-A");
    assert.equal(h.injections.length, 0);
    assert.deepEqual(h.frames.map(f => [f.type, f.token, f.character]),
        [["pokeafk.hub.account.identity", "token-doc-A", "Atlas"]]);
});

test("cold worker never publishes a superseded character on the same page", async () => {
    for (const character of ["Lyra", null]) {
        const h = fixture({ openTabs: 1 });
        h.switchAfterPing(character);
        await new Promise(setImmediate);
        assert.deepEqual(h.frames.map(f => f.character), [character]);
        assert.equal(h.session()?.documentId, "doc-A");
        assert.equal(h.injections.length, 0);
        assert.equal(h.messages.length, 2);
        assert.ok(h.messages.every(type => type === "pokeafk.hub.content.ping"));
    }
});

test("continuous identity changes during recovery do not bind or spin", async () => {
    const h = fixture({ openTabs: 1 });
    h.switchAfterPing("Lyra", "Atlas");
    await new Promise(setImmediate);
    assert.deepEqual(h.frames, []);
    assert.equal(h.session(), undefined);
    assert.equal(h.messages.length, 2);
    assert.equal(h.injections.length, 0);
});

test("cold worker leaves absent, loading and ambiguous tabs unbound", async () => {
    for (const options of [{ openTabs: 0 }, { openTabs: 1, status: "loading" }, { openTabs: 2 }]) {
        const h = fixture(options);
        await new Promise(setImmediate);
        assert.equal(h.session(), undefined);
        assert.deepEqual(h.messages, []);
        assert.deepEqual(h.injections, []);
        assert.deepEqual(h.frames, []);
    }
});

test("cold worker never publishes a ping reply from a replaced document", async () => {
    const h = fixture({ openTabs: 1 });
    h.race();
    await new Promise(setImmediate);
    assert.deepEqual(h.messages, ["pokeafk.hub.content.ping"]);
    assert.equal(h.session(), undefined);
    assert.deepEqual(h.frames, []);
    assert.deepEqual(h.injections, []);
});

test("cold worker discards a delayed probe after same-URL navigation", async () => {
    const h = fixture({ openTabs: 1 });
    h.holdProbe();
    await h.waitProbe();
    h.navigate("doc-B");
    h.release();
    await new Promise(setImmediate);
    assert.equal(h.session(), undefined);
    assert.deepEqual(h.frames, []);
    assert.deepEqual(h.messages, []);
    assert.deepEqual(h.injections, []);
});

test("startup shares cold preparation and READY does not reinject content", async () => {
    const h = fixture({ openTabs: 1, installed: false });
    h.startup();
    await new Promise(setImmediate);
    assert.equal(await h.ready("doc-A", "token-doc-A"), true);
    assert.equal(h.injections.length, 1);
    assert.equal(h.frames.length, 1);
    assert.equal(h.frames[0].type, "pokeafk.hub.account.identity");
    assert.ok(h.messages.every(type => type === "pokeafk.hub.content.ping"));
});

test("restart binds the existing document and scopes every ping", async () => {
    const h = fixture(); await h.prepare();
    assert.equal(h.session().documentId, "doc-A");
    assert.ok(h.sends.length > 0 && h.sends.every(target => target.documentId === "doc-A"));
});

test("same URL navigation and late READY do not replace the current document", async () => {
    const h = fixture(); h.race();
    await assert.rejects(h.prepare());
    assert.notEqual(h.session()?.documentId, "doc-A");
    await h.prepare(); assert.equal(h.session().documentId, "doc-B");
    assert.equal(await h.ready("doc-A", "token-doc-A"), false);
    assert.equal(await h.ready("doc-B", "old-token"), false);
    assert.equal(h.session().documentId, "doc-B");
    assert.equal(h.session().token, "token-doc-B");
});

test("existing loading path stays bound; missing document id fails closed", async () => {
    const h = fixture({ installed: false }); await h.prepare();
    assert.equal(h.session().documentId, "doc-A");
    const bad = fixture(); bad.noDocument(); await assert.rejects(bad.prepare());
    assert.equal(bad.session(), undefined);
});

test("a READY awaiting a probe cannot restore an old same-URL document", async () => {
    const h = fixture(); await h.prepare(); h.holdProbe();
    const pending = h.ready("doc-A", "token-doc-A"); await h.waitProbe();
    h.navigate("doc-B"); h.release();
    assert.equal(await pending, false);
    assert.equal(h.session(), undefined);
    await h.prepare(); assert.equal(h.session().documentId, "doc-B");
});

const wait = { action: "open", origin: "https://pokeafk.io", desktop: "wait", items: [] };
const recover = { action: "recover_game", origin: wait.origin, document_href: url, document_token: "token-doc-A" };

async function gameFixture() {
    const h = fixture({ openTabs: 1 });
    await new Promise(setImmediate);
    class Element {
        isConnected = true;
        getClientRects() { return [{}]; }
        closest() { return null; }
        querySelector() { return null; }
        matches(selector) {
            return this === reconnect && selector === 'div.reconnect[role="status"]:not(.ok):not(.out)';
        }
    }
    const player = new Element(), trainer = new Element(), reconnect = new Element(), panel = new Element();
    trainer.textContent = "Atlas";
    player.querySelectorAll = () => [trainer];
    const state = { now: 0, reloads: 0, actions: [], signal: () => true, trainer, h };
    const word = new Element(), subtitle = new Element(), spinner = new Element();
    word.textContent = "Reconectando";
    state.word = word;
    reconnect.querySelectorAll = selector => selector === ".rc-title > .rc-word" && state.word ? [state.word] : [];
    const textNode = { parentNode: word };
    const observed = new Map();
    const mutate = (node, type) => {
        for (const [target, { options, fn }] of observed) {
            const descendant = target === reconnect || target === node.parentNode;
            if ((target === node || (options.subtree && descendant)) && options[type]) {
                fn([{ target: node, type }]);
                break;
            }
        }
    };
    state.title = (text, type = "childList") => {
        word.textContent = text;
        mutate(type === "characterData" ? textNode : word, type);
    };
    state.animate = () => {
        mutate(subtitle, "childList");
        mutate(spinner, "attributes");
    };
    state.changed = () => mutate(reconnect, "attributes");
    let receive;
    const events = {};
    const window = { addEventListener() {} };
    window.top = window;
    const document = {
        visibilityState: "visible", addEventListener(name, fn) { events[name] = fn; },
        querySelectorAll(selector) {
            if (selector === ".hud-player") return [player];
            const found = [];
            if (selector.includes(".reconnect") && state.signal(state.now)) found.push(reconnect);
            if (state.block && selector.includes(state.block)) found.push(panel);
            return found;
        },
    };
    state.document = document;
    state.switchTab = () => {
        document.visibilityState = "hidden";
        events.visibilitychange();
        document.visibilityState = "visible";
        events.visibilitychange();
    };
    const context = vm.createContext({
        window, document, HTMLElement: Element, getComputedStyle: () => ({ visibility: "visible" }),
        location: { origin: wait.origin, href: url, reload() { state.reloads++; } },
        crypto: { randomUUID: () => recover.document_token }, AbortController,
        performance: { now: () => state.now }, setInterval() {},
        setTimeout(fn, ms) {
            if (ms !== 120) return setTimeout(fn, ms).unref();
            state.now += ms;
            state.tick?.();
            queueMicrotask(fn);
        },
        MutationObserver: class {
            constructor(fn) { this.fn = fn; }
            observe(target, options) { observed.set(target, { options, fn: this.fn }); }
            disconnect() { observed.clear(); }
        },
        chrome: { runtime: {
            id: "fixture", getURL: file => file, getManifest: () => ({ background: { service_worker: "worker.js" } }),
            onMessage: { addListener(fn) { receive = fn; } }, sendMessage: async () => ({ ok: true }),
        } },
    });
    for (const file of ["shop.js", "content.js"]) {
        vm.runInContext(fs.readFileSync(path.join(__dirname, "../extension", file), "utf8"), context);
    }
    h.bind(message => new Promise(resolve => {
        state.actions.push(message.request.action);
        receive(message, { id: "fixture", url: "worker.js" }, resolve);
    }));
    return state;
}

test("a sustained game reconnect requires a fresh host decision and reloads once without replay", async () => {
    const g = await gameFixture();
    g.tick = g.animate;
    assert.equal((await g.h.request(1, wait)).error, "game_load_stalled");
    g.animate();
    assert.equal(g.reloads, 0);
    assert.equal((await g.h.request(2, recover)).ok?.reloading, true);
    assert.ok((await g.h.request(3, recover)).error);
    g.h.navigate("doc-B");
    await g.h.prepare();
    assert.equal(g.h.session().token, "token-doc-B");
    assert.ok((await g.h.request(4, recover)).error);
    assert.equal(g.reloads, 1);
    assert.deepEqual(g.actions, ["open", "recover_game"]);
});

test("a spontaneous recovery refuses the reload explicitly and keeps the same document usable", async () => {
    const g = await gameFixture();
    assert.equal((await g.h.request(1, wait)).error, "game_load_stalled");
    g.signal = () => false;
    assert.equal((await g.h.request(2, recover)).error, "game_recovery_refused");
    assert.equal(g.reloads, 0);
    assert.equal(g.h.session().token, recover.document_token);
    assert.equal((await g.h.request(3, wait)).error, "O Poké Mart ainda não está disponível.");
    assert.deepEqual(g.actions, ["open", "recover_game", "open"]);
});

test("a hidden tab refuses before dispatch without invalidating the document", async () => {
    const g = await gameFixture();
    assert.equal((await g.h.request(1, wait)).error, "game_load_stalled");
    g.h.context.tab.active = false;
    assert.equal((await g.h.request(2, recover)).error, "game_recovery_refused");
    assert.deepEqual(g.actions, ["open"]);
    assert.equal(g.reloads, 0);
});

test("a failed dispatch cannot be reported as a definite refusal", async () => {
    const g = await gameFixture();
    assert.equal((await g.h.request(1, wait)).error, "game_load_stalled");
    g.h.bind(() => { throw new Error("reply lost"); });
    const reply = await g.h.request(2, recover);
    assert.ok(reply.error);
    assert.notEqual(reply.error, "game_recovery_refused");
    assert.equal(reply.ok, undefined);
});

test("a missing Mart, brief or interrupted reconnect cannot authorize a reload", async () => {
    for (const signal of [() => false, now => now > 16000, now => now < 6000 || now > 7000]) {
        const g = await gameFixture();
        g.signal = signal;
        assert.equal((await g.h.request(1, wait)).error, "O Poké Mart ainda não está disponível.");
        assert.ok((await g.h.request(2, recover)).error);
        assert.equal(g.reloads, 0);
    }
});

test("the bound game must still be safe when the host asks to reload", async () => {
    for (const change of [
        g => { g.signal = () => false; }, g => { g.trainer.textContent = "Lyra"; },
        g => { g.trainer.textContent = ""; }, g => { g.document.visibilityState = "hidden"; },
        g => { g.block = ".mart-buy-confirm"; }, g => { g.block = ".mart-batch-confirm"; },
        g => { g.block = ".mart-confirm"; }, g => { g.block = ".mk-ask"; },
        g => { g.block = ".modal.open"; }, g => { g.block = ".mart-result"; },
        g => { g.now += 5000; }, g => g.h.duplicateTab(), g => g.h.navigate("doc-B"),
        g => g.switchTab(), g => g.h.reconnect(), g => g.changed(),
        g => { g.h.context.tab.active = false; }, g => g.h.setDocument("doc-B"),
        g => g.h.request(2, { ...recover, extra: true }),
        g => g.h.request(2, { ...recover, document_token: "other" }),
        g => g.h.request(2, { ...recover, document_href: url + "#other" }),
        g => g.h.request(2, { action: "buy", origin: wait.origin }),
        g => g.h.request(2, { action: "sale", origin: wait.origin }),
    ]) {
        const g = await gameFixture();
        assert.equal((await g.h.request(1, wait)).error, "game_load_stalled");
        await change(g);
        assert.ok((await g.h.request(3, recover)).error, String(change));
        assert.equal(g.reloads, 0, String(change));
    }
});

test("a queued transaction or interruption during the wait invalidates recovery", async () => {
    for (const interrupt of [
        g => g.switchTab(), g => g.h.reconnect(),
        g => g.h.request(2, { action: "sale", origin: wait.origin, phase: "loot_result" }),
        g => g.h.request(2, { action: "buy", origin: wait.origin, desktop: "confirm",
            name: "Poké Ball", before: 1, quantity: 1, total: 10 }),
    ]) {
        const g = await gameFixture();
        let interruption;
        g.tick = () => { if (g.now === 12000) interruption = interrupt(g); };
        assert.notEqual((await g.h.request(1, wait))?.error, "game_load_stalled");
        await interruption;
        assert.ok((await g.h.request(3, recover)).error);
        assert.deepEqual(g.actions, ["open"]);
        assert.equal(g.reloads, 0);
    }
});

test("a disconnect during the final document check cancels the reload before dispatch", async () => {
    const g = await gameFixture();
    assert.equal((await g.h.request(1, wait)).error, "game_load_stalled");
    g.h.holdProbe();
    const pending = g.h.request(2, recover);
    await g.h.waitProbe();
    g.h.reconnect();
    g.h.release();
    await pending;
    assert.ok((await g.h.request(3, recover)).error);
    assert.deepEqual(g.actions, ["open"]);
    assert.equal(g.reloads, 0);
});

test("the channel switch and unknown or absent reconnect titles never authorize a reload", async () => {
    for (const title of ["Trocando de canal", "Conectado!", "Reconectando outro canal", "", null]) {
        const g = await gameFixture();
        if (title === null) g.word = null;
        else g.title(title);
        assert.notEqual((await g.h.request(1, wait)).error, "game_load_stalled", title);
        assert.ok((await g.h.request(2, recover)).error);
        assert.equal(g.reloads, 0);
    }
});

test("even a brief channel change in the same panel cancels continuous reconnect evidence", async () => {
    for (const type of ["childList", "characterData"]) {
        const g = await gameFixture();
        g.tick = () => {
            if (g.now !== 12000) return;
            g.title("Trocando de canal", type);
            g.title("Reconectando", type);
        };
        assert.notEqual((await g.h.request(1, wait)).error, "game_load_stalled");
        assert.ok((await g.h.request(2, recover)).error);
        assert.equal(g.reloads, 0);
    }
});

test("the same reconnect title must remain present until the reload is consumed", async () => {
    for (const change of [
        g => { g.word.textContent = "Trocando de canal"; },
        g => { g.word = null; },
        g => { g.word.isConnected = false; },
        g => { g.word = Object.assign(Object.create(g.word), { textContent: "Reconectando" }); },
        g => { g.title("Trocando de canal"); g.title("Reconectando"); },
    ]) {
        const g = await gameFixture();
        assert.equal((await g.h.request(1, wait)).error, "game_load_stalled");
        change(g);
        assert.ok((await g.h.request(2, recover)).error, String(change));
        assert.equal(g.reloads, 0);
    }
});
