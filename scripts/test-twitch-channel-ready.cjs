const assert = require("node:assert/strict");
const fs = require("node:fs");
const vm = require("node:vm");
const path = require("node:path");
const { test } = require("node:test");

function run(target, options = {}) {
    let time = 0;
    let played = 0;
    const calls = [];
    const scope = "https://www.twitch.tv/alpha";
    const player = {
        paused: false,
        readyState: 4,
        get currentTime() { return time / 1000; },
        getVideoPlaybackQuality: () => ({ totalVideoFrames: played }),
        closest: () => panel,
    };
    const panel = {
        contains: (target) => target === panel,
        getBoundingClientRect: () => ({ x: 0, y: 0, width: 640, height: 360 }),
    };
    const room = { querySelector: () => input, getClientRects: () => [{}] };
    const input = {};
    const chat = { querySelector: () => room };
    const notices = [{ getClientRects: () => [{}] }];
    const document = {
        querySelectorAll(selector) {
            if (selector.startsWith("main.")) return [player];
            if (selector === ".right-column .chat-shell") return [chat];
            return options.notice ? notices : [];
        },
        elementFromPoint: () => panel,
    };
    const script = fs.readFileSync(target, "utf8")
        .replace("__PK_OFFICIAL_CHANNEL__", JSON.stringify(scope))
        .replace("__PK_OFFICIAL_RECTS__", JSON.stringify([940, 360, 0, 0, 640, 360, 640, 0, 300, 360]))
        .replace("__PK_FIT__", "runFit(videoOnly)");
    const location = { href: scope };
    return vm.runInNewContext("(async () => {" + script + "})()", {
        document,
        location,
        innerWidth: 940,
        innerHeight: 360,
        getComputedStyle: () => ({ visibility: "visible" }),
        setInterval: () => 1,
        setTimeout(callback, interval) {
            time += interval;
            played += 5;
            if (options.leave && calls.includes(true)) location.href = "https://www.twitch.tv/beta";
            callback();
        },
        performance: { now: () => time },
        runFit(videoOnly) {
            calls.push(videoOnly);
            if (!videoOnly) return "unsupported-tree";
            return options.videoFit ?? "applied";
        },
    }).then((result) => ({ result, calls }));
}

const target = path.join(__dirname, "../src/twitch_channel_ready.js");
test("incompatible shared chat preserves the moving official player", async () => {
    assert.deepEqual(await run(target), { result: "applied-separate-chat", calls: [false, true] });
});
test("video-only also refused means no publication", async () => {
    for (const reason of ["unsupported-tree", "unsupported-geometry", "wrong-document"]) {
        assert.equal((await run(target, { videoFit: reason })).result, reason);
    }
});
test("provider notice prevents any fit", async () => {
    assert.deepEqual(await run(target, { notice: true }), { result: "provider-notice", calls: [] });
});
test("navigation during video-only check prevents publication", async () => {
    assert.equal((await run(target, { leave: true })).result, "wrong-document");
});

function lowQualityCase({ minimum=true, initial={}, latency, unavailable = false, height = 720, ad = false, open = false, intervene } = {}) {
    const file = name => fs.readFileSync(path.join(__dirname, "../src", name), "utf8");
    const url = "https://player.twitch.tv/?channel=alpha&muted=true&parent=www.twitch.tv";
    const actions = [], listeners = {}, storage = {...initial};
    if (latency !== undefined) storage.lowLatencyModeEnabled = latency;
    const video = { isConnected: true, videoHeight: height, paused: false, currentTime: 5, readyState: 4 };
    const radio = (textContent, flags) => ({
        textContent,
        querySelector: () => ({ ...flags, click: () => actions.push(textContent) }),
    });
    let list = false;
    const panel = {
        querySelector: () => ({ click() { actions.push("quality"); list = true; } }),
        querySelectorAll: () => list ? [
            radio("Auto"), radio("Audio only"), radio("1080p60"), radio("360p30"),
            radio("160p", { disabled: true }), radio("720p60"),
        ] : [],
    };
    const settings = {
        isConnected: true,
        click() { open = !open; actions.push(open ? "open" : "close"); },
    };
    const page = {
        location: { href: url },
        localStorage: {
            getItem(k) { return Object.hasOwn(storage, k) ? JSON.stringify(storage[k]) : null; },
            removeItem(k) { delete storage[k]; },
            setItem(k, v) { if (unavailable) throw Error(); storage[k] = JSON.parse(v); } },
        console: { warn() {} },
        document: {
            addEventListener(key, fn) { listeners[key] = fn; },
            querySelector(selector) {
                if (selector.includes("video-ad-label")) return ad ? {} : null;
                if (selector.includes("player-settings-button")) return settings;
                return open ? panel : null;
            },
        },
        setTimeout(done) {
            if (intervene === "user") listeners.pointerdown({ isTrusted: true });
            if (intervene === "ad") ad = true;
            if (intervene === "navigate") page.location.href += "#other";
            if (intervene === "remove") video.isConnected = false;
            done();
        },
    };
    page.window = page.top = page;
    vm.runInNewContext(file("twitch_low_quality.js").replace("__PK_URL__", JSON.stringify(url)).replace("/*pk-minimum*/true",String(minimum)), page);
    return { actions, storage, apply: () => page.__pokehubLowQuality?.(video) };
}

test("Twitch asks for 160p and picks the smallest enabled video offered only once", async () => {
    for (const unavailable of [false, true]) {
        const { actions, storage, apply } = lowQualityCase({ unavailable });
        if (!unavailable) assert.equal(storage["video-quality"].default, "160p30");
        await Promise.all([apply(), apply()]);
        await apply();
        assert.deepEqual(actions, ["open", "quality", "360p30", "close"]);
    }
});

test("normal latency is the default only for an unset player preference", () => {
    assert.equal(lowQualityCase().storage.lowLatencyModeEnabled, false);
    for (const latency of [true, false]) {
        assert.equal(lowQualityCase({ latency }).storage.lowLatencyModeEnabled, latency);
    }
    assert.deepEqual(lowQualityCase({ unavailable: true }).storage, {});
});

test("no quality switch over an ad, manual settings or a replaced channel", async () => {
    for (const options of [{ height: 160 }, { ad: true }, { open: true }]) {
        const fixture = lowQualityCase(options);
        await fixture.apply();
        assert.deepEqual(fixture.actions, []);
    }
    for (const intervene of ["user", "ad", "navigate", "remove"]) {
        const fixture = lowQualityCase({ intervene });
        await fixture.apply();
        assert.deepEqual(fixture.actions, ["user", "navigate"].includes(intervene) ? ["open"] : ["open", "close"]);
    }
});

test("Turning the minimum setting off only releases the app's previous 160p preference", async () => {
    const initial = lowQualityCase().storage;
    const released = lowQualityCase({minimum:false, initial});
    await released.apply();
    assert.deepEqual(released.actions, []);
    assert.equal(released.storage["video-quality"], undefined);
    const manual = {default:"480p30"};
    const keep = lowQualityCase({minimum:false, initial:{...initial, "video-quality":manual}});
    assert.deepEqual(keep.storage["video-quality"], manual);
    assert.deepEqual(lowQualityCase({minimum:false}).storage,{});
});

function receiptChat() {
    const messages = [];
    const endpoint = "https://gql.twitch.tv/gql";
    const location = new URL("https://www.twitch.tv/popout/alpha/chat?darkpopout");
    const source = fs.readFileSync(path.join(__dirname, "../src/lives_twitch_chat_redemption.js"), "utf8")
        .replace("__PK_LOCAL__", "false").replace("__PK_RECEIPT_KEY__", "fixture:");
    let pending;
    const chat = {
        URL, Request, location, crypto: { randomUUID: () => "document" },
        webkit: { messageHandlers: { pokehubChatReceipt: { postMessage(text) {
            assert.ok(text.startsWith("fixture:"));
            messages.push(JSON.parse(text.slice("fixture:".length)));
        }}}},
        fetch: () => pending,
    };
    chat.window = chat;
    vm.runInNewContext(source, chat);
    const request = (input, response, url = endpoint) => {
        const body = JSON.stringify(input);
        pending = Promise.resolve({
            ok: true, redirected: false, url, clone: () => ({ json: async () => response }),
        });
        assert.equal(chat.fetch(url, {method:"POST", body}), pending);
    };
    return {messages, request, location};
}

test("Twitch chat pairs the exact batch position and never forwards unrelated input", async () => {
    const {messages, request} = receiptChat();
    const order = (title) => ({ operationName:"RedeemCustomReward",
        variables:{input:{title, cost:450, channelLogin:"alpha", note:"unused"}} });
    const done = { data:{redeemCustomReward:{error:null}} };
    const no = { data:{redeemCustomReward:{error:{code:"REJECTED"}}} };
    const xp = order("pokeAFK +10% XP · 1h");
    const drop = order("pokeAFK +10% Drop · 3h");
    request([{}, xp, drop], [{}, no, done]);
    request(xp, done);
    await new Promise(setImmediate);
    const starts = messages.filter(m => m.phase === "start");
    assert.deepEqual(starts.map(m => m.order.offer.kind), ["xp","drop","xp"]);
    assert.deepEqual(starts.map(m => m.order.offer.hours), [1,3,1]);
    assert.equal(new Set(starts.map(m => m.id)).size, 3);
    assert.ok(!JSON.stringify(messages).includes("unused"));
    const results = new Map(messages.filter(m => m.phase === "end").map(m => [m.id,m.ok]));
    assert.deepEqual(starts.map(m => results.get(m.id)), [false,true,true]);
});

test("Twitch chat ignores other endpoints, mismatched operations, incomplete and stale replies", async () => {
    const {messages, request, location} = receiptChat();
    const input = {title:"pokeAFK +10% Captura · 1h", cost:450};
    const order = {operationName:"RedeemCustomReward", variables:{input}};
    const done = {data:{redeemCustomReward:{error:null}}};
    request(order, done, "https://example.invalid/gql");
    request({...order, operationName:"Other"}, done);
    request({...order, variables:{input:{...input, channelLogin:"beta"}}}, done);
    request({...order, variables:{input:{...input, title:"Other reward"}}}, done);
    assert.equal(messages.length, 0);
    request([order], [done, done]);
    request(order, {data:{redeemCustomReward:null}});
    request(order, {...done, errors:[{}]});
    await new Promise(setImmediate);
    assert.deepEqual(messages.filter(m => m.phase === "end").map(m => m.ok), [false,false,false]);
    request(order, done);
    location.pathname = "/popout/beta/chat";
    await new Promise(setImmediate);
    assert.ok(!messages.some(m => m.ok));
});

test("Twitch chat requires the explicit success field on the matching redemption", async () => {
    const {messages, request} = receiptChat();
    const order = { operationName:"RedeemCustomReward", variables:{input:{
        title:"pokeAFK +10% XP · 1h", cost:450, channelLogin:"alpha"
    }} };
    for (const result of [{}, {error:false}, {error:""}, {error:0}, {error:null}])
        request(order, {data:{redeemCustomReward:result}});
    await new Promise(setImmediate);
    assert.deepEqual(messages.filter(m => m.phase === "end").map(m => m.ok),
        [false,false,false,false,true]);
});
