"use strict";

const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const workerSource = fs.readFileSync(path.join(__dirname, "../extension/worker.js"), "utf8");
const GAME_URL = "https://pokeafk.io/";
const DEV_ACTIVITY_TYPE = "pokeafk.hub.dev.activity";
const CONTROL_TYPE = "pokeafk.hub.control";
const LIVE_REQUEST_TYPE = "pokeafk.hub.shop.request";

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
    let WorkerError;
    let tabMode = "normal";
    let liveMode = "success";
    let releaseLiveReply = null;
    const documentId = "document-1";
    const tab = { id: 7, url: GAME_URL, status: "complete", active: true };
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
        scripting: { executeScript: async () => [{ frameId: 0, documentId }] },
        tabs: {
            query: async () => {
                if (tabMode === "query_error") throw new WorkerError("simulated tabs query failure");
                if (tabMode === "query_error_same_message") {
                    throw Object.assign(new WorkerError("Abra o PokéAFK em uma aba antes de usar a loja."),
                        { code: "drawer_tab_missing" });
                }
                if (tabMode === "missing") return [];
                const matches = [{ ...tab, status: tabMode === "loading" ? "loading" : tab.status }];
                if (tabMode === "multiple") matches.push({ id: 8, url: GAME_URL, status: "complete" });
                return matches;
            },
            get: async () => {
                if (tabMode === "get_error") throw new WorkerError("simulated tabs get failure");
                return {
                    ...tab,
                    active: tabMode !== "inactive",
                    status: tabMode === "loading" ? "loading" : tab.status,
                    url: tabMode === "changed" ? GAME_URL + "jogo" : tab.url,
                };
            },
            sendMessage: async (_tabId, message, target) => {
                if (target?.documentId !== documentId) throw new WorkerError("wrong document");
                if (message.type === LIVE_REQUEST_TYPE) {
                    if (liveMode === "transport_error") throw new WorkerError("private transport detail");
                    if (liveMode === "pending") {
                        return new Promise(resolve => {
                            releaseLiveReply = () => resolve({ id: message.id, ok: { status: "catalog" } });
                        });
                    }
                    if (liveMode === "invalid_reply") return { id: message.id, extra: true };
                    if (liveMode === "old_content_error") {
                        return { id: message.id, error: "A conta mudou ou está desconectada." };
                    }
                    if (liveMode === "unknown_content_error") {
                        return { id: message.id, error: "A conta mudou: token=private" };
                    }
                    if (liveMode.startsWith("content_error:")) {
                        return { id: message.id, error: liveMode.slice("content_error:".length) };
                    }
                    return { id: message.id, ok: { status: "catalog" } };
                }
                return {
                    type: "pokeafk.hub.content.pong",
                    nonce: message.nonce,
                    token: "document-token",
                    href: GAME_URL,
                    identity: { character: "Atlas", email: null },
                };
            },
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
    WorkerError = vm.runInNewContext("Error", context);

    const contentSender = {
        id: "extension-id",
        frameId: 0,
        tab: { id: tab.id, url: tab.url },
        url: GAME_URL,
        origin: "https://pokeafk.io",
        documentId,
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
        for (let i = 0; i < 64; i++) await Promise.resolve();
    }

    async function sendNative(message) {
        const port = ports[0];
        const offset = port.messages.length;
        port.receive(message);
        await flush();
        return port.messages.slice(offset).find(frame => frame.id === message.id);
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
        sendNative,
        sendRuntime,
        nativeReply(id) { return ports[0].messages.find(frame => frame.id === id); },
        releaseLiveReply() { releaseLiveReply?.(); releaseLiveReply = null; },
        setTabMode(value) { tabMode = value; },
        setLiveMode(value) { liveMode = value; },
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

function checkReturnNotices() {
    const drawer = fs.readFileSync(path.join(__dirname, "../extension/drawer.js"), "utf8");
    const shown = [];
    const context = vm.createContext({
        host: { hidden: false }, connectionFailedAt: null, reviewRequestFailed: false, error: false,
        lastFailure: "", lastOperationFailure: "", dismissReturn: null,
        showToast(toast) { shown.push(toast); return () => { toast.dismissed = true; }; },
        confirmation: {open:false}, sideMove: null, version:0, suspendedUntil:0, schedule() {},
    });
    for (const [start, end] of [["feedback", "reportLocalStateError"], ["suspend", "submit"]]) {
        vm.runInContext(drawer.slice(drawer.indexOf("function " + start + "("),
            drawer.indexOf("function " + end + "(")), context);
    }
    const pollAgain = () => {
        const count = shown.length;
        context.suspend();
        context.host.hidden = false;
        context.suspendedUntil = 0;
        context.feedback();
        context.feedback();
        assert.equal(shown.length, count, "a return probe must not replay the same notice");
    };
    context.state = {connected:true, account:1, session:"A", failed:true, operation_id:1,
        failure_notice:"consultation", message:"Controle coberto", return_pending:true, review:null};
    context.feedback();
    assert.equal(shown.length, 1);
    assert.equal(shown[0].title, "Não foi possível concluir a consulta");
    assert.equal(shown[0].variant, "error");
    assert.equal(shown[0].detail, undefined);
    pollAgain();
    context.state.return_pending = false;
    pollAgain();
    for (const [routine, name] of [["purchase", "Compra"], ["sale", "Venda"]]) {
        const state = context.state = { connected:true, account:1, session:"A", failed:true,
            failure_notice:routine, operation_id:1, return_pending:true, review:null, paused:false };
        context.feedback();
        assert.equal(shown.at(-1).title, name + " não concluída", "no receipt");
        pollAgain();
        const firstFailure = shown.length;
        state.operation_id = 2;
        context.feedback();
        assert.equal(shown.length, firstFailure + 1, "a second failure without an intermediate poll needs its own notice");
        pollAgain();
        state.return_pending = false;
        pollAgain();
        assert.equal(shown.at(-1).dismissed, undefined, "recovery must preserve a transaction failure");
        state.return_pending = true;
        state.failure_notice = null;
        state.message = name + " concluída. Retorno à Hunt pendente.";
        context.feedback();
        assert.equal(shown.at(-1).title, "Operação não concluída", "legacy text is not a receipt");
        state.message = "fixture";
        state.return_notice = {routine, variant:"success", activity:"hunt"};
        context.feedback();
        assert.equal(shown.at(-1).title, name + " concluída");
        assert.equal(shown.at(-1).detail, "Retorno à Hunt pendente.");
        assert.equal(shown.at(-1).variant, "error");
        state.message = "changed during verification";
        pollAgain();
        const count = shown.length;
        state.return_pending = false;
        context.feedback();
        state.failed = false;
        state.return_notice = null;
        context.feedback();
        assert.equal(shown.length, count, "no false failure during return verification");
        assert.equal(shown.at(-1).dismissed, true, "dismiss only the resolved return notice");
        state.failed = state.return_pending = true;
        state.return_notice = {routine, variant:"success", activity:"hunt"};
        context.feedback();
        assert.equal(shown.length, count + 1, "another transaction can report the same outcome");
        state.failure_notice = routine + "_review";
        state.review = routine;
        state.paused = true;
        context.feedback();
        assert.equal(shown.at(-1).title, name + " sem confirmação");
        state.return_pending = false;
        pollAgain();
        assert.equal(shown.at(-1).dismissed, undefined, "review survives return verification");
    }
    context.state = {connected:true, failed:true, return_pending:true, failure_notice:null,
        return_notice:{routine:"purchase", variant:"partial", activity:"fish"}};
    context.feedback();
    assert.equal(shown.at(-1).title, "Compra parcial");
    assert.equal(shown.at(-1).detail, "Retorno à pesca pendente.");
    context.state.return_notice.routine = "sale";
    context.feedback();
    assert.equal(shown.at(-1).title, "Operação não concluída", "partial sale is never a confirmed sale");
}

async function main() {
    checkReturnNotices();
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

    for (const routine of ["purchase", "sale"]) {
        const review = await startControl(harness, port, { action:"review", routine });
        assert.ok(review.frame);
        assert.deepEqual(review.frame.request, {action:"review", routine});
        port.receive({ type:CONTROL_TYPE, id:review.frame.id, ok:true });
        assert.deepEqual(await review.response, {ok:true});
    }
    for (const request of [
        {action:"review"}, {action:"review", routine:"unknown"},
        {action:"review", routine:"sale", enabled:true},
    ]) {
        const rejected = await startControl(harness, port, request);
        assert.equal(rejected.frame, undefined);
        assert.ok((await rejected.response).error);
    }

    const beforePoll = activityCodes(port);
    const pendingReturn = await startControl(harness, port, { action: "state" });
    port.receive({ type:CONTROL_TYPE, id:pendingReturn.frame.id, ok:{return_pending:true} });
    assert.deepEqual(await pendingReturn.response, {ok:{return_pending:true}});
    assert.deepEqual(activityCodes(port), beforePoll);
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

    const liveMessage = id => ({
        id,
        character: "Atlas",
        request: {
            action: "live_discovery",
            origin: GAME_URL.slice(0, -1),
            step: "catalog",
            scan_id: `scan-${id}`,
            document_href: GAME_URL,
            document_token: "document-token",
        },
    });
    harness.setTabMode("missing");
    assert.equal((await harness.sendNative(liveMessage(901))).error, "live_discovery.route.tab_missing");
    harness.setTabMode("multiple");
    assert.equal((await harness.sendNative(liveMessage(902))).error, "live_discovery.route.tab_multiple");
    harness.setTabMode("loading");
    assert.equal((await harness.sendNative(liveMessage(903))).error, "live_discovery.route.tab_loading");
    harness.setTabMode("query_error");
    assert.equal((await harness.sendNative(liveMessage(904))).error, "live_discovery.route.tab_query_failed");
    harness.setTabMode("get_error");
    assert.equal((await harness.sendNative(liveMessage(914))).error, "live_discovery.route.tab_unavailable");
    harness.setTabMode("changed");
    assert.equal((await harness.sendNative(liveMessage(911))).error, "live_discovery.scope.document_changed");
    harness.setTabMode("inactive");
    assert.equal((await harness.sendNative(liveMessage(913))).error, "live_discovery.game.hidden");
    harness.setTabMode("normal");
    harness.setLiveMode("transport_error");
    assert.equal((await harness.sendNative(liveMessage(905))).error, "live_discovery.bridge.content_send_failed");
    harness.setLiveMode("invalid_reply");
    assert.equal((await harness.sendNative(liveMessage(906))).error, "live_discovery.bridge.content_reply_invalid");
    harness.setLiveMode("old_content_error");
    assert.equal((await harness.sendNative(liveMessage(907))).error, "live_discovery.scope.account_changed");
    harness.setLiveMode("content_error:live_discovery.scope.account_changed");
    assert.equal((await harness.sendNative(liveMessage(908))).error, "live_discovery.scope.account_changed");
    harness.setLiveMode("content_error:live_discovery.content.invalid_envelope");
    assert.equal((await harness.sendNative(liveMessage(917))).error, "live_discovery.content.invalid_envelope");
    harness.setLiveMode("unknown_content_error");
    assert.equal((await harness.sendNative(liveMessage(912))).error, "live_discovery.bridge.game_request_failed");
    harness.setLiveMode("success");
    assert.deepEqual(await harness.sendNative(liveMessage(909)), { id: 909, ok: { status: "catalog" } });
    assert.equal((await harness.sendNative(liveMessage(909))).error, "live_discovery.request.duplicate");
    const invalidLiveEnvelope = liveMessage(910);
    invalidLiveEnvelope.request.step = "unknown";
    assert.equal((await harness.sendNative(invalidLiveEnvelope)).error, "live_discovery.request.invalid_envelope");
    harness.setLiveMode("pending");
    await harness.sendNative(liveMessage(915));
    assert.equal((await harness.sendNative(liveMessage(916))).error, "live_discovery.game.busy");
    harness.releaseLiveReply();
    await harness.flush();
    assert.deepEqual(harness.nativeReply(915), { id: 915, ok: { status: "catalog" } });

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
    for (const code of ["summary_effects_panel", "summary_effects_arbitrary", "drawer_sent"]) {
        await harness.sendRuntime({ type: DEV_ACTIVITY_TYPE, token: "document-token", href: GAME_URL, code });
    }
    await harness.flush();
    assert.deepEqual(activityCodes(port).slice(beforeLocalError + 1), ["summary_effects_panel"]);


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
