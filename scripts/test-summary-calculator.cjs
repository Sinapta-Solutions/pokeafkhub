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

test("native Mechanics closes its own panel and requires all five effects and a confirmed publication", async () => {
    const source = fs.readFileSync(path.join(__dirname, "../extension/content.js"), "utf8");
    const steps = source.slice(source.indexOf("let quietUntil ="), source.indexOf("const summaryEffects ="));
    for (const [count, accepted] of [[4, true], [5, false], [5, true]]) {
        const launcher = {}, boosts = {}, close = {}, diagnostics = [];
        const panel = { isConnected: true, querySelector: s => s.includes("close") ? close : null,
            querySelectorAll: () => [boosts] };
        let shown = null, down;
        const context = vm.createContext({
            document: { visibilityState:"visible", querySelector: () => null,
                querySelectorAll: () => shown ? [shown] : [],
                addEventListener: (key, fn) => { if (key === "pointerdown") down = fn; } },
            failedDirectMechanics: { character:"A", token:"session", href:"game" },
            nativeMechanicsVisit:null, lastNativeMechanicsVisit:null, documentToken:"session", documentHref:"game",
            isCurrentDocument:()=>true, readCharacter:()=>"A", lastIdentity:true, handlingRequest:true,
            reloading:false, drawer:null, marketHasPending:()=>false, mechanicsBlocker:()=>null, sendingSummary:null,
            textElements:()=>[launcher], enabled:()=>true, ORIGIN:"game", pointFor:()=>({x:5, y:7}),
            readEffects:()=>({effects:Array(count)}), publishSummary:async()=>accepted,
            summaryDiagnostic:code=>diagnostics.push(code)
        });
        const step = vm.runInContext(steps + '\nstep => nativeMechanicsStep({step, document_token:"session", document_href:"game"}, "A")', context);
        for (const [name, element] of [["open",launcher], ["boosts",boosts], ["close",close]]) {
            assert.ok((await step(name)).pointer, name);
            down({isTrusted:true, pointerType:"mouse", button:0, clientX:5, clientY:7, composedPath:()=>[element]});
            shown = element === close ? null : panel;
        }
        if (count === 5 && accepted) {
            assert.equal((await step("verify")).done, true);
            assert.equal(diagnostics.at(-1), null);
            assert.equal((await step("open")).done, true);
        } else {
            await assert.rejects(step("verify"), /summary_effects/);
            assert.ok(diagnostics.at(-1));
        }
    }
});
