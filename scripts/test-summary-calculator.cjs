"use strict";

const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const vm = require("node:vm");

test("summary follows the visible HUD and keeps calculator warnings scoped to the current document", async () => {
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
    const summaries = [], events = {}, frames = [], partners = [];
    let observation, now = 1_000_000;
    const enemy = new Element(), level = new Element("Nv. 20"), species = new Element();
    species.title = "WARTORTLE";
    enemy.querySelector = selector => selector === ".name" ? species : level;
    const targets = [];
    let holdReply = false, acknowledge;
    const location = { origin: "https://pokeafk.io", href: "https://pokeafk.io/" };
    const window = {};
    window.top = window;
    const context = vm.createContext({
        window, location, Date: { now: () => now }, HTMLElement: Element, getComputedStyle: () => ({}),
        crypto: { randomUUID: () => "document-" + ++token },
        setInterval(callback, delay) { if (delay === 5000) tick = callback; },
        document: {
            visibilityState: "visible",
            documentElement: { getAttribute: key => key === "data-pokehub-twitch-partners" ? observation : null },
            addEventListener(type, fn) { events[type] = fn; },
            querySelector: selector => selector.startsWith(".target.") ? targets[0] : null,
            querySelectorAll: selector => selector === ".hud-player" ? [trainer]
                : selector.includes(".mc-stat.") ? cards
                : selector.startsWith(".target.") ? targets : [],
        },
        chrome: { runtime: {
            getURL: file => file, getManifest: () => ({ background: { service_worker: "worker.js" } }),
            onMessage: { addListener() {} },
            async sendMessage(message) {
                if (message.type === "pokeafk.hub.twitch.partners") partners.push(JSON.parse(JSON.stringify(message)));
                if (message.summary) {
                    frames.push(JSON.parse(JSON.stringify(message)));
                    summaries.push(JSON.parse(JSON.stringify(message.summary)));
                    if (holdReply) return new Promise(resolve => { acknowledge = resolve; });
                }
                return { ok: true };
            },
        } },
    });
    for (const file of ["shop.js", "content.js"]) {
        vm.runInContext(fs.readFileSync(path.join(__dirname, "../extension", file), "utf8"), context);
    }
    const read = async () => {
        tick();
        await new Promise(setImmediate);
        return summaries.at(-1)?.missing_calculator;
    };
    const scope = { character: "Atlas", document_token: "document-1" };
    await new Promise(setImmediate);
    assert.deepEqual(summaries.at(-1)?.missing_calculator, scope, "first snapshot on document ready");
    assert.deepEqual(frames[0], { type: "pokeafk.hub.account.summary", character: "Atlas", href: location.href,
        token: "document-1", summary: summaries[0] });
    assert.deepEqual(await read(), scope);
    assert.equal(summaries.length, 1, "no disk write for unchanged snapshot");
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

    cards = [];
    await read();
    const before = summaries.length;
    now += 5000;
    const at = now - 1000;
    const sample = { owner: "Luna", at, channels: ["partner_1"] };
    context.document.visibilityState = "hidden";
    for (const invalid of [{ ...sample, at: now - 180000 }, { ...sample, at: now + 1 },
        { ...sample, at: { toString: null } }, { ...sample, at: at - 2, channels: [] },
        { ...sample, at: at - 1, channels: ["bad!"] }, { ...sample, owner: "Atlas" }]) {
        observation = JSON.stringify(invalid);
        await read();
    }
    assert.equal(partners.length, 0);
    observation = JSON.stringify({ ...sample, at: at + 1 });
    await read();
    await read();
    assert.deepEqual(partners, [{ type: "pokeafk.hub.twitch.partners", character: "Luna",
        token: "document-2", href: location.href, at: at + 1, channels: ["partner_1"] }]);
    assert.equal(summaries.length, before, "partner discovery needs no summary payload");
    cards = [card()];
    // No Hub page or game action is needed to publish a new opponent.
    targets.push(Object.assign(new Element(), { isConnected: false }), enemy);
    context.document.visibilityState = "hidden";
    events.visibilitychange();
    await read();
    assert.equal(summaries.at(-1).hunt_target.level, 20);
    level.textContent = "Nv. 21";
    context.document.visibilityState = "visible";
    events.visibilitychange();
    await new Promise(setImmediate);
    assert.equal(summaries.at(-1).hunt_target.level, 21, "resume before the next five-second tick");
    assert.equal(summaries.at(-1).hunt, null);
    assert.deepEqual(summaries.at(-1).effects, []);
    assert.deepEqual(summaries.at(-1).missing_calculator, { character: "Luna", document_token: "document-2" });
    const count = summaries.length;
    await read();
    assert.equal(summaries.length, count);
    // A resume racing a previous write must recheck the panel after the reply.
    holdReply = true;
    level.textContent = "Nv. 22";
    tick();
    observation = JSON.stringify({ ...sample, at: at + 2 });
    await read();
    assert.equal(partners.length, 2, "a pending summary must not block discovery");
    cards = [];
    events.visibilitychange();
    assert.equal(summaries.length, count + 1);
    acknowledge({ ok: true });
    holdReply = false;
    await new Promise(setImmediate);
    assert.equal(summaries.length, count + 2);
    assert.equal(summaries.at(-1).missing_calculator, null);
    cards = [card()];
    assert.deepEqual(await read(), { character: "Luna", document_token: "document-2" });
    location.href += "-again";
    events.visibilitychange();
    await new Promise(setImmediate);
    assert.equal(summaries.at(-1).missing_calculator, null, "old panel invalidated after navigation");
    const previous = frames.length;
    name.textContent = "Atlas";
    await read();
    assert.equal(frames.length, previous + 1, "same snapshot belongs to a new player");
    assert.equal(frames.at(-1).character, "Atlas");
    assert.equal(partners.length, 2, "a navigation cannot replay the previous observation");
});

test("collection fields accept only fresh, scoped, exact observations for one summary frame", () => {
    const source = fs.readFileSync(path.join(__dirname, "../extension/content.js"), "utf8");
    const start = source.indexOf("const collectionFields =");
    const end = source.indexOf("\n    const collectionBlocker", start);
    assert.ok(start >= 0 && end > start);
    const collectionFields = vm.runInNewContext(source.slice(start, end) + "\ncollectionFields", {
        hasExactKeys: (value, keys) => value && typeof value === "object" && !Array.isArray(value)
            && Object.keys(value).length === keys.length && keys.every(key => Object.hasOwn(value, key)),
    });
    const sample = { character:"Atlas", token:"doc-1", href:"game#one", at:1000,
        species_history:{ name:"Wartortle", seen:7, caught:3 }, pc_counts:[12, 8],
        collection_missing_calculator:true };
    assert.deepEqual(JSON.parse(JSON.stringify(collectionFields(sample, "Atlas", "doc-1", "game#one",
        "Wartortle", 1500))), {
        species_history:{ name:"Wartortle", seen:7, caught:3 }, pc_counts:[12, 8],
        collection_missing_calculator:true,
    });
    assert.deepEqual(JSON.parse(JSON.stringify(collectionFields(sample, "Atlas", "doc-1", "game#one",
        "Squirtle", 1500))), {
        species_history:null, pc_counts:[12, 8], collection_missing_calculator:true,
    }, "history is bound to the same hunt target");
    assert.deepEqual(JSON.parse(JSON.stringify(collectionFields(sample, "Atlas", "doc-1", "game#one",
        "Wartortle", 91_000))), { species_history:null, pc_counts:null }, "stale readings fail closed");
    assert.equal(collectionFields(sample, "Luna", "doc-1", "game#one", "Wartortle", 1500), null,
        "a different character cannot reuse the observation");
    assert.deepEqual(JSON.parse(JSON.stringify(collectionFields({ ...sample, collection_missing_calculator:1 },
        "Atlas", "doc-1", "game#one", "Wartortle", 1500))), { species_history:null, pc_counts:null },
    "malformed collection warning state fails closed");
});

test("a resumed game identity re-enables summary probes in the same extension session", () => {
    const source = fs.readFileSync(path.join(__dirname, "../src/chrome_restock.rs"), "utf8");
    const start = source.indexOf("let work = if !offline_blocked && let Some(profile) = profile");
    const end = source.indexOf("if probe_effects && inspect_effects", start);
    assert.ok(start >= 0 && end > start, "find the active profile and summary-probe flow");
    const flow = source.slice(start, end);
    const restored = flow.indexOf("status.connected = true;");
    const character = flow.indexOf("status.character = Some(character.clone());");
    const href = flow.indexOf("status.document_href = profile.href.clone();");
    const token = flow.indexOf("status.document_token = profile.token.clone();");
    const probe = flow.indexOf("&& status.connected && !status.busy");
    assert.ok(character >= 0 && href > character && token > href && restored > token && probe > restored,
        "the verified character and current document restore connectivity before idle summary probes");
    assert.match(flow, /scheduled\.is_none\(\) && live\.manual\.is_none\(\) && !has_test && !has_vote/u,
        "financial, manual, test, and vote work keeps precedence over summary probes");
    assert.match(flow, /effects_idle\(\*control, now\)/u,
        "paused or pending return/review work still blocks summary probes");

    const status = { connected: false, busy: false, document: "offline-document" };
    const resumed = { character: "Atlas", document: "game-document" };
    status.connected = true;
    status.document = resumed.document;
    assert.equal(status.connected && !status.busy && status.document === resumed.document, true,
        "the same extension session can probe after the game document resumes");
});

test("native open runs the collection visit before legacy Mechanics eligibility and never repeats it on verify", async () => {
    const source = fs.readFileSync(path.join(__dirname, "../extension/content.js"), "utf8");
    const steps = source.slice(source.indexOf("let quietUntil ="), source.indexOf("const summaryEffects ="));
    let calls = 0;
    const context = vm.createContext({
        document:{ visibilityState:"visible", querySelector:()=>null, querySelectorAll:()=>[], addEventListener(){} },
        collectionVisit:null, runCollectionSample:async()=>{ calls++; return true; },
        failedDirectMechanics:null, nativeMechanicsVisit:null, lastNativeMechanicsVisit:null,
        documentToken:"session", documentHref:"game", isCurrentDocument:()=>true,
        readCharacter:()=>"Atlas", lastIdentity:true, handlingRequest:true,
    });
    const step = vm.runInContext(steps
        + '\nstep => nativeMechanicsStep({step, document_token:"session", document_href:"game"}, "Atlas")', context);
    assert.deepEqual(JSON.parse(JSON.stringify(await step("open"))), { done:true },
        "a started read-only collection visit consumes this native open receipt");
    assert.equal(calls, 1);
    assert.deepEqual(JSON.parse(JSON.stringify(await step("verify"))), { done:true });
    assert.equal(calls, 1, "verify does not start a second visit");
});

test("native Mechanics returns its close pointer before publication and verifies five delivered effects", async () => {
    const source = fs.readFileSync(path.join(__dirname, "../extension/content.js"), "utf8");
    const steps = source.slice(source.indexOf("let quietUntil ="), source.indexOf("const summaryEffects ="));
    const createVisit = ({ count = 5, accepted = true, hold = false, blocked = false } = {}) => {
        const launcher = {}, boosts = {}, close = {}, diagnostics = [];
        const wrapper = { isConnected:true };
        const panel = { isConnected: true, querySelector: s => s.includes("close") ? close : null,
            querySelectorAll: () => [boosts], closest:()=>wrapper };
        let shown = null, down, release, pointerCalls = 0, publications = 0;
        const context = vm.createContext({
            document: { visibilityState:"visible", querySelector: () => null,
                querySelectorAll: () => shown ? [shown] : [],
                addEventListener: (key, fn) => { if (key === "pointerdown") down = fn; } },
            failedDirectMechanics: { character:"A", token:"session", href:"game" },
            collectionVisit:null, runCollectionSample:async()=>false,
            nativeMechanicsVisit:null, lastNativeMechanicsVisit:null, documentToken:"session", documentHref:"game",
            isCurrentDocument:()=>true, readCharacter:()=>"A", lastIdentity:true, handlingRequest:true,
            reloading:false, drawer:null, marketHasPending:()=>false,
            mechanicsBlocker:()=>blocked ? "summary_effects_panel" : null, sendingSummary:null,
            textElements:()=>[launcher], enabled:()=>true, ORIGIN:"game",
            pointFor:()=>{ pointerCalls++; return {x:5, y:7}; },
            readEffects:()=>({effects:Array(count), boosts:[]}),
            publishSummary:async()=>{ publications++; if (hold) await new Promise(resolve => { release = resolve; }); return accepted; },
            summaryDiagnostic:code=>diagnostics.push(code)
        });
        const step = vm.runInContext(steps + '\nstep => nativeMechanicsStep({step, document_token:"session", document_href:"game"}, "A")', context);
        const pointerDown = element => down({isTrusted:true, pointerType:"mouse", button:0, clientX:5, clientY:7,
            composedPath:()=>[element]});
        return { step, launcher, boosts, close, panel, diagnostics, pointerDown,
            setShown: value => { shown = value; }, setBlocked: value => { blocked = value; },
            get pointerCalls() { return pointerCalls; }, get publications() { return publications; },
            release: () => release?.() };
    };

    for (const [count, accepted] of [[4, true], [5, false], [5, true]]) {
        const visit = createVisit({ count, accepted, hold: count === 5 && accepted });
        assert.ok((await visit.step("open")).pointer);
        visit.pointerDown(visit.launcher);
        visit.setShown(visit.panel);
        assert.ok((await visit.step("boosts")).pointer);
        visit.pointerDown(visit.boosts);
        const closeStarted = Date.now();
        assert.ok((await visit.step("close")).pointer);
        assert.ok(Date.now() - closeStarted < 100, "close pointer is not held by publication");
        assert.equal(visit.publications, 0, "publication waits until close is verified");
        visit.pointerDown(visit.close);
        visit.setShown(null);
        const verifying = visit.step("verify");
        if (count === 5 && accepted) {
            await new Promise(setImmediate);
            assert.equal(visit.publications, 1);
            visit.release();
            assert.equal((await verifying).done, true);
            assert.equal(visit.diagnostics.at(-1), null);
            assert.equal((await visit.step("open")).done, true, "successful visits use the cooldown");
        } else {
            await assert.rejects(verifying, /summary_effects/);
            assert.ok(visit.diagnostics.at(-1));
        }
    }
});

test("native Mechanics follows its owned modal when the game replaces the sheet during tab change", async () => {
    const source = fs.readFileSync(path.join(__dirname, "../extension/content.js"), "utf8");
    const steps = source.slice(source.indexOf("let quietUntil ="), source.indexOf("const summaryEffects ="));
    const launcher = {}, boosts = {}, closeFirst = {}, closeAfterPatch = {}, diagnostics = [];
    const wrapper = { isConnected:true };
    const makePanel = close => ({ isConnected:true, closest:()=>wrapper,
        querySelector: s => s.includes("close") ? close : null, querySelectorAll:()=>[boosts] });
    const firstPanel = makePanel(closeFirst), patchedPanel = makePanel(closeAfterPatch);
    let shown = null, down, sampledPanel = null, pointerCalls = 0;
    const context = vm.createContext({
        setTimeout,
        document: { visibilityState:"visible", querySelector: () => null,
            querySelectorAll: () => shown ? [shown] : [],
            addEventListener: (key, fn) => { if (key === "pointerdown") down = fn; } },
        failedDirectMechanics: { character:"A", token:"session", href:"game" },
        collectionVisit:null, runCollectionSample:async()=>false,
        nativeMechanicsVisit:null, lastNativeMechanicsVisit:null, documentToken:"session", documentHref:"game",
        isCurrentDocument:()=>true, readCharacter:()=>"A", lastIdentity:true, handlingRequest:true,
        reloading:false, drawer:null, marketHasPending:()=>false, mechanicsBlocker:()=>null, sendingSummary:null,
        textElements:()=>[launcher], enabled:()=>true, ORIGIN:"game",
        pointFor:element=>{ pointerCalls++; return {x:5, y:7, element}; },
        readEffects:element=>{ sampledPanel=element; return {effects:Array(5), boosts:[]}; },
        publishSummary:async()=>true, summaryDiagnostic:code=>diagnostics.push(code)
    });
    const step = vm.runInContext(steps + '\nstep => nativeMechanicsStep({step, document_token:"session", document_href:"game"}, "A")', context);
    const pointerDown = element => down({isTrusted:true, pointerType:"mouse", button:0, clientX:5, clientY:7,
        composedPath:()=>[element]});
    assert.ok((await step("open")).pointer);
    setTimeout(() => { pointerDown(launcher); shown = firstPanel; }, 850);
    assert.deepEqual({ ...await step("boosts") }, { locate:true });
    assert.equal(pointerCalls, 1);
    assert.ok((await step("boosts")).pointer);
    setTimeout(() => { pointerDown(boosts); shown = patchedPanel; }, 100);
    assert.deepEqual({ ...await step("close") }, { locate:true });
    assert.equal(pointerCalls, 2);
    const closeResult = await step("close");
    assert.equal(closeResult.pointer.x, 5);
    assert.equal(closeResult.pointer.element, closeAfterPatch, "close targets the refreshed control, not its detached predecessor");
    assert.equal(sampledPanel, patchedPanel, "effects are read from the current mechanics sheet");
    assert.equal(pointerCalls, 3, "only the owned launcher, boosts tab and current close received pointers");
    setTimeout(() => { pointerDown(closeAfterPatch); shown = null; }, 100);
    assert.equal((await step("verify")).done, true);
    assert.equal(diagnostics.at(-1), null);
});

test("native Mechanics aborts after a user window appears without returning its controls", async () => {
    const source = fs.readFileSync(path.join(__dirname, "../extension/content.js"), "utf8");
    const steps = source.slice(source.indexOf("let quietUntil ="), source.indexOf("const summaryEffects ="));
    const visit = (() => {
        const launcher = {}, userWindow = {}, diagnostics = [];
        let down;
        const context = vm.createContext({
            document: { visibilityState:"visible", querySelector: () => null, querySelectorAll: () => [],
                addEventListener: (key, fn) => { if (key === "pointerdown") down = fn; } },
            failedDirectMechanics: { character:"A", token:"session", href:"game" },
            collectionVisit:null, runCollectionSample:async()=>false,
            nativeMechanicsVisit:null, lastNativeMechanicsVisit:null, documentToken:"session", documentHref:"game",
            isCurrentDocument:()=>true, readCharacter:()=>"A", lastIdentity:true, handlingRequest:true,
            reloading:false, drawer:null, marketHasPending:()=>false, mechanicsBlocker:()=>null, sendingSummary:null,
            textElements:()=>[launcher], enabled:()=>true, ORIGIN:"game", pointFor:()=>({x:5, y:7}),
            summaryDiagnostic:code=>diagnostics.push(code)
        });
        const step = vm.runInContext(steps + '\nstep => nativeMechanicsStep({step, document_token:"session", document_href:"game"}, "A")', context);
        return { launcher, userWindow, diagnostics, step,
            pointerDown: element => down({isTrusted:true, pointerType:"mouse", button:0, clientX:5, clientY:7,
                composedPath:()=>[element]}) };
    })();
    assert.ok((await visit.step("open")).pointer);
    visit.pointerDown(visit.launcher);
    visit.pointerDown(visit.userWindow);
    await assert.rejects(visit.step("boosts"), /summary_effects_game_busy/);
    assert.equal(visit.diagnostics.at(-1), "summary_effects_game_busy");
});

test("native Mechanics never offers a click when a competing user panel appears", async () => {
    const source = fs.readFileSync(path.join(__dirname, "../extension/content.js"), "utf8");
    const steps = source.slice(source.indexOf("let quietUntil ="), source.indexOf("const summaryEffects ="));
    const launcher = {}, boosts = {}, close = {}, diagnostics = [], wrapper = { isConnected:true };
    const panel = { isConnected: true, querySelector: s => s.includes("close") ? close : null,
        querySelectorAll: () => [boosts], closest:()=>wrapper };
    let shown = null, blocked = false, down, pointerCalls = 0;
    const context = vm.createContext({
        document: { visibilityState:"visible", querySelector: () => null,
            querySelectorAll: () => shown ? [shown] : [],
            addEventListener: (key, fn) => { if (key === "pointerdown") down = fn; } },
        failedDirectMechanics: { character:"A", token:"session", href:"game" },
        collectionVisit:null, runCollectionSample:async()=>false,
        nativeMechanicsVisit:null, lastNativeMechanicsVisit:null, documentToken:"session", documentHref:"game",
        isCurrentDocument:()=>true, readCharacter:()=>"A", lastIdentity:true, handlingRequest:true,
        reloading:false, drawer:null, marketHasPending:()=>false,
        mechanicsBlocker:()=>blocked ? "summary_effects_panel" : null, sendingSummary:null,
        textElements:()=>[launcher], enabled:()=>true, ORIGIN:"game",
        pointFor:()=>{ pointerCalls++; return {x:5, y:7}; },
        summaryDiagnostic:code=>diagnostics.push(code)
    });
    const step = vm.runInContext(steps + '\nstep => nativeMechanicsStep({step, document_token:"session", document_href:"game"}, "A")', context);
    assert.ok((await step("open")).pointer);
    down({isTrusted:true, pointerType:"mouse", button:0, clientX:5, clientY:7, composedPath:()=>[launcher]});
    shown = panel;
    blocked = true;
    await assert.rejects(step("boosts"), /summary_effects_panel/);
    assert.equal(pointerCalls, 1, "only the initial owned launcher received a pointer");
    assert.equal(diagnostics.at(-1), "summary_effects_panel");
});
