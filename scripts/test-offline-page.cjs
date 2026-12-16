"use strict";

const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");
const test = require("node:test");

const source = fs.readFileSync(path.join(__dirname, "../extension/offline.js"), "utf8");
const logicEnd = source.indexOf("// Four original illustrations");
assert.notEqual(logicEnd, -1, "offline-page logic boundary must remain available");

function fakeTimers() {
    let now = 0;
    let nextId = 0;
    const jobs = new Map();
    return {
        setTimeout(callback, delay) {
            const id = ++nextId;
            jobs.set(id, {at: now + delay, callback});
            return id;
        },
        clearTimeout(id) { jobs.delete(id); },
        advance(ms) {
            const end = now + ms;
            while (true) {
                const next = [...jobs].sort((a, b) => a[1].at - b[1].at)[0];
                if (!next || next[1].at > end) break;
                now = next[1].at;
                jobs.delete(next[0]);
                next[1].callback();
            }
            now = end;
        },
    };
}

function fixture(reply) {
    const timers = fakeTimers();
    const sent = [];
    const buttonListeners = new Map();
    const buttonAttributes = new Map();
    const windowListeners = new Map();
    const button = {
        disabled: false,
        firstChild: {nodeValue: "Voltar ao jogo"},
        addEventListener(type, callback) { buttonListeners.set(type, callback); },
        setAttribute(name, value) { buttonAttributes.set(name, value); },
        removeAttribute(name) { buttonAttributes.delete(name); },
        getAttribute(name) { return buttonAttributes.get(name) ?? null; },
        async click() {
            if (!this.disabled) await buttonListeners.get("click")();
        },
    };
    const alertBox = {textContent: ""};
    const main = {classList: {add() {}}};
    const window = {
        addEventListener(type, callback, options) {
            windowListeners.set(type, {callback, once: options?.once === true});
        },
        removeEventListener(type, callback) {
            if (windowListeners.get(type)?.callback === callback) windowListeners.delete(type);
        },
        dispatch(type) {
            const listener = windowListeners.get(type);
            if (!listener) return;
            if (listener.once) windowListeners.delete(type);
            listener.callback();
        },
    };
    const context = {
        document: {
            querySelector(selector) {
                if (selector === "button") return button;
                if (selector === "[role=alert]") return alertBox;
                if (selector === "main") return main;
                if (selector === "canvas") return {};
                throw new Error(`Unexpected selector: ${selector}`);
            },
        },
        location: {hash: `#${"a".repeat(32)}/7`},
        chrome: {runtime: {async sendMessage(message) { if (message.action === "manual") sent.push(message); return reply; }}},
        window,
        setInterval() {},
        setTimeout: timers.setTimeout,
        clearTimeout: timers.clearTimeout,
    };
    vm.runInNewContext(`${source.slice(0, logicEnd)}\nfunction illustrate() {}`, context);
    return {button, alertBox, sent, timers, window};
}

test("accepted wake stays visibly loading through the former five-second false failure", async () => {
    const h = fixture({ok: true});
    await h.button.click();
    assert.equal(h.button.disabled, true);
    assert.equal(h.button.getAttribute("aria-busy"), "true");
    assert.equal(h.button.firstChild.nodeValue, "Voltando ao jogo…");
    h.timers.advance(5000);
    assert.equal(h.alertBox.textContent, "");
    assert.equal(h.button.disabled, true);
    h.window.dispatch("pagehide");
    h.timers.advance(45000);
    assert.equal(h.alertBox.textContent, "");
    assert.equal(h.sent.length, 1);
});

test("accepted wake times out neutrally and leaves one manual retry available", async () => {
    const h = fixture({ok: true});
    await h.button.click();
    h.timers.advance(44999);
    assert.equal(h.button.disabled, true);
    assert.equal(h.alertBox.textContent, "");
    h.timers.advance(1);
    assert.equal(h.button.disabled, false);
    assert.equal(h.button.getAttribute("aria-busy"), null);
    assert.equal(h.button.firstChild.nodeValue, "Voltar ao jogo");
    assert.equal(h.alertBox.textContent, "A volta ainda não foi confirmada. Você pode tentar novamente.");
    await h.button.click();
    assert.equal(h.sent.length, 2);
    h.timers.advance(45000);
    assert.equal(h.sent.length, 2);
});

test("a failed relay keeps the explicit failure and re-enables manual retry", async () => {
    const h = fixture({ok: false});
    await h.button.click();
    assert.equal(h.button.disabled, false);
    assert.equal(h.button.getAttribute("aria-busy"), null);
    assert.equal(h.button.firstChild.nodeValue, "Voltar ao jogo");
    assert.equal(h.alertBox.textContent, "Não foi possível solicitar a volta. Tente novamente.");
    await h.button.click();
    assert.equal(h.sent.length, 2);
});
