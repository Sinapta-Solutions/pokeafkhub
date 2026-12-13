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
    let updated, startup, holdProbe = false, releaseProbe;
    let receive, character = "Atlas", changeDuringRead = [];
    const sends = [], messages = [], frames = [], injections = [];
    const event = { addListener() {} };
    const chrome = {
        runtime: { id: "fixture", onMessage: { addListener(fn) { receive = fn; } }, onInstalled: event,
            onStartup: { addListener(listener) { startup = listener; } },
            connectNative: () => ({ onMessage: event, onDisconnect: event, postMessage: frame => frames.push(frame) }) },
        tabs: {
            query: async () => tabs, get: async () => tab,
            sendMessage: async (_id, message, target) => {
                messages.push(message.type);
                sends.push(target);
                if (target.documentId !== document || !loaded) throw Error("document unavailable");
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
