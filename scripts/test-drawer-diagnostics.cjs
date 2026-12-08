"use strict";

const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const workerSource = fs.readFileSync(path.join(__dirname, "../extension/worker.js"), "utf8");
const GAME_URL = "https://pokeafk.io/";
const DEV_ACTIVITY_TYPE = "pokeafk.hub.dev.activity";
const CONTROL_TYPE = "pokeafk.hub.control";

class FakePort {
    constructor() {
        this.messages = [];
        this.messageListeners = [];
        this.disconnectListeners = [];
        this.onMessage = { addListener: listener => this.messageListeners.push(listener) };
        this.onDisconnect = { addListener: listener => this.disconnectListeners.push(listener) };
        this.disconnected = false;
        this.failNextPost = false;
    }

    postMessage(message) {
        if (this.disconnected) throw new Error("port disconnected");
        if (this.failNextPost) {
            this.failNextPost = false;
            throw new Error("port send failed");
        }
        this.messages.push(JSON.parse(JSON.stringify(message)));
    }

    receive(message) {
        for (const listener of this.messageListeners) listener(message);
    }

    disconnect() {
        this.disconnected = true;
        for (const listener of this.disconnectListeners) listener();
    }
}

function createHarness() {
    let runtimeListener;
    let nextId = 1;
    let nextTimer = 1;
    const ports = [];
    const timers = new Map();
    const localLogs = [];
    let tabMode = "normal";
    const tab = { id: 7, url: GAME_URL, status: "complete", documentId: "document-1" };
    const chrome = {
        runtime: {
            id: "extension-id",
            getManifest: () => ({ version: "0.2.29" }),
            connectNative: () => {
                const port = new FakePort();
                ports.push(port);
                return port;
            },
            onMessage: { addListener: listener => { runtimeListener = listener; } },
            onInstalled: { addListener: () => {} },
            onStartup: { addListener: () => {} },
        },
        tabs: {
            query: async () => {
                if (tabMode === "query_error") throw new Error("simulated tabs query failure");
                if (tabMode === "query_error_same_message") {
                    throw Object.assign(new Error("Abra o PokéAFK em uma aba antes de usar a loja."),
                        { code: "drawer_tab_missing" });
                }
                if (tabMode === "missing") return [];
                const matches = [{ ...tab, status: tabMode === "loading" ? "loading" : tab.status }];
                if (tabMode === "multiple") matches.push({ id: 8, url: GAME_URL, status: "complete" });
                return matches;
            },
            get: async () => ({
                ...tab,
                status: tabMode === "loading" ? "loading" : tab.status,
                url: tabMode === "changed" ? GAME_URL + "jogo" : tab.url,
            }),
            sendMessage: async (_tabId, message) => ({
                type: "pokeafk.hub.content.pong",
                nonce: message.nonce,
                token: "document-token",
                href: GAME_URL,
                identity: { character: "Atlas", email: null },
            }),
            onUpdated: { addListener: () => {} },
            onRemoved: { addListener: () => {} },
        },
    };
    const context = {
        chrome,
        URL,
        crypto: { randomUUID: () => `id-${nextId++}` },
        setTimeout: (callback, delay) => {
            const id = nextTimer++;
            timers.set(id, { callback, delay });
            return id;
        },
        clearTimeout: id => timers.delete(id),
        console: { info: (...args) => localLogs.push(args) },
    };
    vm.runInNewContext(workerSource, context, { filename: "extension/worker.js" });

    const contentSender = {
        id: "extension-id",
        frameId: 0,
        tab: { id: tab.id, url: tab.url },
        url: GAME_URL,
        origin: "https://pokeafk.io",
        documentId: tab.documentId,
    };

    function sendRuntime(message, sender = contentSender, legacy = false) {
        if (message.type === CONTROL_TYPE && !legacy) {
            message = { character: "Atlas", session: "42:1", ...message };
        }
        return new Promise((resolve, reject) => {
            let responded = false;
            const keepChannelOpen = runtimeListener(message, sender, response => {
                responded = true;
                resolve(response === undefined ? undefined : JSON.parse(JSON.stringify(response)));
            });
            if (!keepChannelOpen && !responded) resolve(undefined);
        });
    }

    async function flush() {
        for (let i = 0; i < 24; i++) await Promise.resolve();
    }

    function runTimer(delay) {
        const entry = [...timers].find(([, timer]) => timer.delay === delay);
        assert.ok(entry, `expected a ${delay} ms timer`);
        timers.delete(entry[0]);
        entry[1].callback();
    }

    return {
        contentSender,
        flush,
        localLogs,
        ports,
        runTimer,
        sendRuntime,
        setTabMode(value) { tabMode = value; },
        tab,
    };
}

function activityCodes(port) {
    return port.messages.filter(message => message.type === DEV_ACTIVITY_TYPE).map(message => message.code);
}

async function startControl(harness, port, request, sender = harness.contentSender) {
    const messageOffset = port.messages.length;
    const response = harness.sendRuntime({
        type: CONTROL_TYPE,
        token: "document-token",
        href: GAME_URL,
        request,
    }, sender);
    await harness.flush();
    const frame = port.messages.slice(messageOffset).find(message => message.type === CONTROL_TYPE);
    return { frame, response };
}

async function main() {
    const harness = createHarness();
    const ready = await harness.sendRuntime({
        type: "pokeafk.hub.content.ready",
        token: "document-token",
        href: GAME_URL,
    });
    assert.deepEqual(ready, { ok: true, liveHud: true });
    const port = harness.ports[0];
    assert.ok(port);

    await harness.sendRuntime({
        type: CONTROL_TYPE,
        token: "wrong-token",
        href: GAME_URL,
        request: { action: "inspect" },
    }, { ...harness.contentSender, id: "untrusted-extension" });
    assert.deepEqual(activityCodes(port), [], "unknown dev mode must not log");

    port.receive({ type: DEV_ACTIVITY_TYPE, enabled: true });
    const unauthorized = await harness.sendRuntime({
        type: CONTROL_TYPE,
        token: "wrong-token",
        href: GAME_URL,
        request: { action: "inspect" },
    });
    assert.equal(unauthorized.error, "A página do PokéAFK mudou.");
    assert.deepEqual(activityCodes(port), ["drawer_document_changed"]);

    await harness.sendRuntime({
        type: CONTROL_TYPE,
        token: "document-token",
        href: GAME_URL,
        request: { action: "inspect" },
    }, { ...harness.contentSender, id: "untrusted-extension" });
    assert.deepEqual(activityCodes(port), ["drawer_document_changed"],
        "senders outside the authenticated content script do not create diagnostics");

    const malformedContentRequest = await harness.sendRuntime({
        type: CONTROL_TYPE,
        token: "stale-token",
        href: GAME_URL,
        request: { action: "inspect" },
    }, harness.contentSender, true);
    assert.equal(malformedContentRequest.error, "Pedido da gaveta não autorizado.");
    assert.deepEqual(activityCodes(port), ["drawer_document_changed", "drawer_unauthorized"],
        "an authenticated content sender reports an incompatible request before session checks");

    const changedDocument = await harness.sendRuntime({
        type: CONTROL_TYPE,
        token: "document-token",
        href: GAME_URL,
        request: { action: "inspect" },
    }, { ...harness.contentSender, documentId: "document-2" });
    assert.equal(changedDocument.error, "A página do PokéAFK mudou.");
    assert.deepEqual(activityCodes(port), [
        "drawer_document_changed", "drawer_unauthorized", "drawer_document_changed",
    ]);

    const click = await startControl(harness, port, { action: "inspect" });
    assert.ok(click.frame);
    assert.equal(click.frame.character, "Atlas");
    assert.equal(click.frame.session, "42:1");
    assert.equal(activityCodes(port).at(-1), "drawer_sent");
    port.receive({ type: CONTROL_TYPE, id: click.frame.id, ok: true });
    assert.deepEqual(await click.response, { ok: true });
    assert.equal(activityCodes(port).at(-1), "drawer_completed");

    const beforePoll = activityCodes(port);
    const asset = await startControl(harness, port, { action: "asset", name: "images" });
    port.receive({ type: CONTROL_TYPE, id: asset.frame.id, ok: true });
    assert.deepEqual(await asset.response, { ok: true });
    assert.deepEqual(activityCodes(port), beforePoll, "state and asset traffic does not create success noise");

    const rustError = await startControl(harness, port, { action: "inspect" });
    const beforeRustReply = activityCodes(port).length;
    port.receive({ type: CONTROL_TYPE, id: rustError.frame.id, error: "Falha no Hub" });
    assert.deepEqual(await rustError.response, { error: "Falha no Hub" });
    assert.equal(activityCodes(port).length, beforeRustReply,
        "a valid Rust error response is not duplicated as an invalid extension reply");

    const falseState = await startControl(harness, port, { action: "state" });
    const beforeFalseStateReply = activityCodes(port).length;
    port.receive({ type: CONTROL_TYPE, id: falseState.frame.id, ok: false });
    assert.deepEqual(await falseState.response, { ok: false });
    assert.equal(activityCodes(port).length, beforeFalseStateReply,
        "a Rust-declared state failure is not duplicated as a local drawer error");

    port.failNextPost = true;
    const sendFailure = await startControl(harness, port, { action: "inspect" });
    assert.equal(sendFailure.frame, undefined);
    assert.match((await sendFailure.response).error, /port send failed/u);
    assert.equal(activityCodes(port).at(-1), "drawer_send_failed");

    async function stateFailure() {
        return harness.sendRuntime({
            type: CONTROL_TYPE,
            token: "document-token",
            href: GAME_URL,
            request: { action: "state" },
        });
    }

    harness.setTabMode("missing");
    assert.deepEqual(await stateFailure(), { error: "Abra o PokéAFK em uma aba antes de usar a loja." });
    assert.equal(activityCodes(port).at(-1), "drawer_tab_missing");
    await stateFailure();
    assert.equal(activityCodes(port).filter(code => code === "drawer_tab_missing").length, 1,
        "the same poll failure reason is reported once until recovery");

    harness.setTabMode("multiple");
    assert.deepEqual(await stateFailure(), { error: "Mantenha apenas uma aba do PokéAFK aberta." });
    assert.equal(activityCodes(port).at(-1), "drawer_tabs_multiple",
        "a different reason in the same failure period is reported");

    harness.setTabMode("loading");
    assert.deepEqual(await stateFailure(), { error: "A aba do PokéAFK ainda está carregando." });
    assert.equal(activityCodes(port).at(-1), "drawer_tab_loading");

    harness.setTabMode("changed");
    assert.deepEqual(await stateFailure(), { error: "A aba do PokéAFK mudou durante o pedido." });
    assert.equal(activityCodes(port).at(-1), "drawer_request_failed");

    harness.setTabMode("query_error");
    assert.deepEqual(await stateFailure(), { error: "simulated tabs query failure" });
    assert.equal(activityCodes(port).filter(code => code === "drawer_request_failed").length, 1);
    harness.setTabMode("normal");

    async function invalidPoll() {
        const poll = await startControl(harness, port, { action: "state" });
        assert.ok(poll.frame);
        port.receive({ type: CONTROL_TYPE, id: poll.frame.id, ok: false, extra: true });
        const result = await poll.response;
        assert.match(result.error, /resposta inválida/u);
    }

    await invalidPoll();
    assert.equal(activityCodes(port).filter(code => code === "drawer_invalid_reply").length, 1);
    await invalidPoll();
    assert.equal(activityCodes(port).filter(code => code === "drawer_invalid_reply").length, 1,
        "a recurring poll failure is reported once");

    const recoveredPoll = await startControl(harness, port, { action: "state" });
    port.receive({ type: CONTROL_TYPE, id: recoveredPoll.frame.id, ok: { prefs: {}, account: 1 } });
    assert.deepEqual(await recoveredPoll.response, { ok: { prefs: {}, account: 1 } });
    await invalidPoll();
    assert.equal(activityCodes(port).filter(code => code === "drawer_invalid_reply").length, 2,
        "poll recovery allows a later episode to be reported");

    port.receive({ type: DEV_ACTIVITY_TYPE, enabled: true });
    const beforeLocalError = activityCodes(port).length;
    await harness.sendRuntime({
        type: DEV_ACTIVITY_TYPE,
        token: "document-token",
        href: GAME_URL,
        code: "drawer_local_error",
    }, { ...harness.contentSender, documentId: "stale-document" });
    assert.equal(activityCodes(port).length, beforeLocalError, "stale documents cannot report diagnostics");
    await harness.sendRuntime({
        type: DEV_ACTIVITY_TYPE,
        token: "document-token",
        href: GAME_URL,
        code: "free-form-data",
    });
    assert.equal(activityCodes(port).length, beforeLocalError, "content can send only the fixed local error code");
    await harness.sendRuntime({
        type: DEV_ACTIVITY_TYPE,
        token: "document-token",
        href: GAME_URL,
        code: "drawer_local_error",
    });
    await harness.flush();
    assert.equal(activityCodes(port).filter(code => code === "drawer_local_error").length, 1);

    port.receive({ type: DEV_ACTIVITY_TYPE, enabled: false });
    const beforePublicClick = activityCodes(port).length;
    harness.setTabMode("missing");
    assert.deepEqual(await stateFailure(), { error: "Abra o PokéAFK em uma aba antes de usar a loja." });
    harness.setTabMode("normal");
    const publicClick = await startControl(harness, port, { action: "inspect" });
    port.receive({ type: CONTROL_TYPE, id: publicClick.frame.id, ok: true });
    assert.deepEqual(await publicClick.response, { ok: true });
    assert.equal(activityCodes(port).length, beforePublicClick, "public mode sends no diagnostics");

    port.receive({ type: DEV_ACTIVITY_TYPE, enabled: true });
    harness.setTabMode("query_error_same_message");
    assert.deepEqual(await stateFailure(), { error: "Abra o PokéAFK em uma aba antes de usar a loja." });
    assert.equal(activityCodes(port).at(-1), "drawer_request_failed",
        "a browser exception cannot impersonate a classified tab failure by copying its text and code");
    harness.setTabMode("normal");

    const timeout = await startControl(harness, port, { action: "inspect" });
    harness.runTimer(7000);
    assert.match((await timeout.response).error, /não respondeu/u);
    assert.equal(activityCodes(port).at(-1), "drawer_timeout");

    const disconnected = await startControl(harness, port, { action: "inspect" });
    assert.ok(disconnected.frame);
    port.disconnect();
    assert.match((await disconnected.response).error, /desconectado/u);
    assert.ok(harness.localLogs.some(args => args[0] === "PokéHUB dev activity"
        && args[1] === "drawer_bridge_unavailable"), "a proven dev channel falls back locally on disconnect");

    const unavailable = await harness.sendRuntime({
        type: CONTROL_TYPE,
        token: "document-token",
        href: GAME_URL,
        request: { action: "inspect" },
    });
    assert.match(unavailable.error, /desconectado/u);
    assert.equal(harness.localLogs.at(-1)[1], "drawer_bridge_unavailable");

    for (let i = 0; i < 12; i++) {
        await harness.sendRuntime({
            type: CONTROL_TYPE,
            token: "document-token",
            href: GAME_URL,
            request: { action: "unsupported" },
        });
    }
    assert.ok(harness.localLogs.length <= 8, "local fallback is capped at eight entries");

    for (const message of port.messages.filter(entry => entry.type === DEV_ACTIVITY_TYPE)) {
        assert.deepEqual(Object.keys(message).sort(), ["code", "type", "version"]);
        assert.equal(message.version, "0.2.29");
    }
    console.log("drawer diagnostics: ok");
}

main().catch(error => {
    console.error(error);
    process.exitCode = 1;
});
