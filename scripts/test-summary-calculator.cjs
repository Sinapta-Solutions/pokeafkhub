"use strict";

const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const vm = require("node:vm");

test("only a confirmed missing calculator in the current account and document is reported", async () => {
    class Element {
        constructor(text = "") { this.textContent = text; }
        isConnected = true;
        getClientRects() { return this.isConnected ? [{}] : []; }
        querySelector() { return null; }
    }
    const name = new Element("Atlas"), trainer = new Element();
    trainer.querySelectorAll = () => [name];
    const title = new Element("Sua calculadora"), value = new Element("Nenhuma");
    const card = () => Object.assign(new Element(), {
        querySelector: selector => selector.endsWith("small") ? title : selector.endsWith(" b") ? value : null,
    });
    let cards = [card()], token = 0, tick;
    const summaries = [];
    const location = { origin: "https://pokeafk.io", href: "https://pokeafk.io/" };
    const window = {};
    window.top = window;
    const context = vm.createContext({
        window, location, HTMLElement: Element, getComputedStyle: () => ({}),
        crypto: { randomUUID: () => "document-" + ++token },
        setInterval(callback, delay) { if (delay === 5000) tick = callback; },
        document: {
            addEventListener() {}, querySelector: () => null,
            querySelectorAll: selector => selector === ".hud-player" ? [trainer]
                : selector.includes(".mc-stat.") ? cards : [],
        },
        chrome: { runtime: {
            getURL: file => file, getManifest: () => ({ background: { service_worker: "worker.js" } }),
            onMessage: { addListener() {} },
            async sendMessage(message) {
                if (message.summary) summaries.push(JSON.parse(JSON.stringify(message.summary)));
                return { ok: true };
            },
        } },
    });
    for (const file of ["shop.js", "content.js"]) {
        vm.runInContext(fs.readFileSync(path.join(__dirname, "../extension", file), "utf8"), context);
    }
    const read = async () => {
        tick();
        await Promise.resolve();
        return summaries.at(-1)?.missing_calculator;
    };
    const scope = { character: "Atlas", document_token: "document-1" };
    assert.deepEqual(await read(), scope);
    for (const other of ["Simples", "Intermediária", "Avançada", "", "—", "Nenhuma outra"]) {
        value.textContent = other;
        assert.equal(await read(), null);
        value.textContent = "Nenhuma";
        assert.deepEqual(await read(), scope);
    }
    value.isConnected = false;
    assert.equal(await read(), null);
    value.isConnected = true;
    cards.push(card());
    assert.equal(await read(), null);
    cards = [card()];
    assert.deepEqual(await read(), scope);
    cards = [];
    assert.equal(await read(), null);
    cards = [card()];
    assert.deepEqual(await read(), scope);
    name.textContent = "Luna";
    assert.equal(await read(), null);
    cards = [card()];
    assert.deepEqual(await read(), { ...scope, character: "Luna" });
    location.href += "#new";
    assert.equal(await read(), null);
    cards = [card()];
    assert.deepEqual(await read(), { character: "Luna", document_token: "document-2" });
});
