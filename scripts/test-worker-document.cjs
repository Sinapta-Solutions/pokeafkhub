"use strict";
const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const test = require("node:test");
const worker = fs.readFileSync(path.join(__dirname, "../extension/worker.js"), "utf8");
const url = "https://pokeafk.io/";

function fixture({ installed = true } = {}) {
    const tab = { id: 7, url, status: "complete", active: true };
    let document = "doc-A", loaded = installed, changeAfterPing = false, returnNoDocument = false;
    let updated, holdProbe = false, releaseProbe;
    const sends = [];
    const event = { addListener() {} };
    const chrome = {
        runtime: { id: "fixture", onMessage: event, onInstalled: event, onStartup: event },
        tabs: {
            query: async () => [tab], get: async () => tab,
            sendMessage: async (_id, message, target) => {
                sends.push(target);
                if (target.documentId !== document || !loaded) throw Error("document unavailable");
                const reply = { type: "pokeafk.hub.content.pong", nonce: message.nonce,
                    token: "token-" + document, href: url, identity: { character: "Atlas", email: null } };
                if (changeAfterPing) { changeAfterPing = false; document = "doc-B"; }
                return reply;
            }, onUpdated: { addListener(listener) { updated = listener; } }, onRemoved: event,
        },
        scripting: { executeScript: async ({ target, func, files }) => {
            if (target.documentIds && (target.documentIds.length !== 1 || target.documentIds[0] !== document)) throw Error("old document");
            if (files) { loaded = true; return [{ frameId: 0, documentId: document }]; }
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
    return { context, sends, setDocument(value) { document = value; }, race() { changeAfterPing = true; },
        noDocument() { returnNoDocument = true; },
        holdProbe() { holdProbe = true; },
        async waitProbe() { for (let i = 0; i < 30 && !releaseProbe; i++) await Promise.resolve(); assert.ok(releaseProbe); },
        navigate(value) { document = value; updated(tab.id, { status: "loading" }, tab); },
        release() { releaseProbe(); releaseProbe = null; },
        prepare() { return vm.runInContext("prepareContent(tab)", context); },
        session() { return vm.runInContext("documentSessions.get(7)", context); },
        ready(documentId, token) {
            context.msg = { href: url, token }; context.sender = { tab, documentId };
            return vm.runInContext("registerReadyDocument(msg, sender)", context);
        },
    };
}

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
