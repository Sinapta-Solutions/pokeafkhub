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

function receiptChat(fetch) {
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
        fetch: fetch ?? (() => pending),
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
    return {messages, request, location, chat, endpoint};
}

for (const mode of ["inline", "Request"]) {
    test(`Twitch chat strips the fragment and pairs only matching GQL queries (${mode})`, async () => {
        const body = JSON.stringify({operationName:"RedeemCustomReward", variables:{input:{
            title:"pokeAFK +10% Drop · 1h", cost:200, channelLogin:"alpha", name:"privateName"
        }}});
        const done = {data:{redeemCustomReward:{error:null}}};
        const gql = "https://gql.twitch.tv/gql";
        const url = gql + "?foo=privateQuery";
        for (const [target, expected, reply = target, redirected = false, data = done] of [
            [gql + "#RedeemCustomReward", true, gql],
            [url + "#RedeemCustomReward", true, url],
            [url + "#RedeemCustomReward", false, gql],
            [url, true], [gql + "?", true],
            ["https://other.invalid/gql?foo=privateQuery", null],
            ["http://gql.twitch.tv/gql?foo=privateQuery", null],
            ["https://gql.twitch.tv/other?foo=privateQuery", null],
            [gql + "extra?foo=privateQuery", null], [gql + "/other", null],
            [url, false, url, true], [url, false, gql], [url, false, gql + "?foo=other"],
            [url, false, "https://other.invalid/gql?foo=privateQuery"],
            [url, false, url, false, {data:{...done.data, redeemOther:{error:null}}}],
        ]) {
            let sent = 0;
            const pending = Promise.resolve({ok:true, redirected, url:reply, clone:() => Response.json(data)});
            const options = {method:"POST", body};
            const args = mode === "Request" ? [new Request(target, options)] : [target, options];
            const {messages, chat} = receiptChat((resource, init) => {
                assert.equal(resource, args[0]);
                assert.equal(init, args[1]);
                sent++;
                return pending;
            });
            assert.equal(chat.fetch(...args), pending);
            assert.deepEqual(messages.map(m => m.phase), expected === null ? [] :
                [mode === "Request" ? "reading" : "start"], target);
            await new Promise(setImmediate);
            assert.equal(sent, 1);
            assert.doesNotMatch(JSON.stringify(messages), /privateQuery|privateName/);
            if (expected === null) {
                assert.deepEqual(messages, []);
                continue;
            }
            const starts = messages.filter(m => m.phase === "start");
            assert.equal(starts.length, 1);
            assert.deepEqual(messages.filter(m => m.phase === "end"),
                [{phase:"end", id:starts[0].id, ok:expected}], reply);
        }
    });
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
    request({...order, variables:{input:{...input, cost:1000000000}}}, done);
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

test("Twitch chat requires positive evidence on the matching redemption", async () => {
    const {messages, request} = receiptChat();
    const order = { operationName:"RedeemCustomReward", variables:{input:{
        title:"pokeAFK +10% XP · 1h", cost:450, channelLogin:"alpha"
    }} };
    for (const result of [{}, {error:false}, {error:""}, {error:0}, 1, {error:null}])
        request(order, {data:{redeemCustomReward:result}});
    await new Promise(setImmediate);
    assert.deepEqual(messages.filter(m => m.phase === "end").map(m => m.ok),
        [false,false,false,false,false,true]);
});

test("Twitch chat pairs one redeem alias with its own operation and rejects ambiguous receipts", async () => {
    const {messages, request} = receiptChat();
    const order = {operationName:"RedeemCustomReward", variables:{input:{
        title:"pokeAFK +10% Captura · 3h", cost:1250, channelLogin:"alpha"
    }}};
    const alias = result => ({data:{redeemCommunityPointsCustomReward:result}});
    const done = alias({error:null});
    const confirmed = {redemption:{id:"confirmed"}};
    request(order, done);
    request(order, alias(confirmed));
    request([{},order], [done, {}]);
    for (const invalid of [
        null, {}, {data:{}}, [done], {...done, errors:[{}]}, {...done, errors:""},
        {...done, extensions:{operationName:"Other"}}, {...done, operationName:"Other"},
        {...done, error:"rejected"}, alias({error:null, errors:[{}]}),
        {data:{...done.data, redeemCustomReward:{error:null}}},
        alias(null), alias([]), alias(""), alias(1), alias({}), alias({redemption:{id:" "}}),
        alias({redemption:{id:1}}), alias({...confirmed, error:false}), alias({...confirmed, error:{}})
    ]) request(order, invalid);
    await new Promise(setImmediate);
    const starts = messages.filter(m => m.phase === "start");
    assert.deepEqual(starts[0].order, {slug:"alpha", offer:{
        title:"pokeAFK +10% Captura · 3h", cost:1250, kind:"capture", hours:3, available:true
    }});
    const results = messages.filter(m => m.phase === "end");
    assert.equal(results.length, starts.length);
    assert.deepEqual(results.filter(m => m.ok).map(m => m.id), starts.slice(0,2).map(m => m.id));
});

test("Twitch chat reads a Request before fetch consumes it and returns the original response", async () => {
    let sent = 0, pending, consumed;
    const {messages, chat, endpoint} = receiptChat((resource, options) => {
        assert.equal(messages.length, 1);
        assert.equal(messages[0].phase, "reading");
        assert.equal(messages[0].slug, "alpha");
        sent++;
        consumed = new Request(resource, options).text();
        const response = Response.json([{data:{redeemCommunityPointsCustomReward:{error:null}}},
            {data:{redeemCustomReward:{error:{code:"REJECTED"}}}}]);
        Object.defineProperty(response, "url", {value:endpoint});
        return pending = Promise.resolve(response);
    });
    const body = JSON.stringify(["Drop", "XP"].map(kind => ({operationName:"RedeemCustomReward",
        variables:{input:{title:`pokeAFK +10% ${kind} · 1h`, cost:450, channelLogin:"alpha"}}})));
    const resource = new Request(endpoint, {method:"POST", body});
    assert.equal(chat.fetch(resource), pending);
    assert.equal((await (await pending).json()).length, 2);
    assert.equal(await consumed, body);
    assert.equal(sent, 1);
    await new Promise(setImmediate);
    const starts = messages.filter(m => m.phase === "start");
    assert.deepEqual(starts.map(m => m.order.offer.kind), ["drop","xp"]);
    assert.ok(starts.every(m => m.request === messages[0].id));
    assert.deepEqual(messages.filter(m => m.phase === "read"), [{phase:"read", id:messages[0].id}]);
    assert.deepEqual(messages.filter(m => m.phase === "end"), starts.map((m,i) =>
        ({phase:"end", id:m.id, ok:i === 0})));
});

test("Twitch chat honors Request overrides and closes failed fetches without confirming", async () => {
    let pending;
    const {messages, chat, endpoint} = receiptChat(() => pending);
    const order = JSON.stringify({operationName:"RedeemCustomReward", variables:{input:{
        title:"pokeAFK +10% XP · 1h", cost:450, channelLogin:"alpha"
    }}});
    const resource = new Request(endpoint, {method:"POST", body:order});
    const done = {ok:true, url:endpoint, redirected:false,
        clone:() => Response.json({data:{redeemCustomReward:{error:null}}})};
    pending = Promise.resolve(done);
    await chat.fetch(resource, {body:"{}"});
    await chat.fetch(resource, {method:"PUT"});
    await chat.fetch(endpoint, {method:"POST", body:"{RedeemCustomReward"});
    await new Promise(setImmediate);
    assert.deepEqual(messages, []);
    const options = {body:order};
    for (const reply of [
        {...done, ok:false}, {...done, redirected:true}, {...done, url:endpoint + "/other"},
        {...done, clone:() => new Response("{")}, {...done, clone:() => {throw new Error("consumed")}}
    ]) {
        pending = Promise.resolve(reply);
        assert.equal(chat.fetch(resource, options), pending);
    }
    pending = Promise.reject(new Error("offline"));
    await assert.rejects(chat.fetch(resource, options), /offline/);
    await new Promise(setImmediate);
    const starts = messages.filter(m => m.phase === "start");
    assert.equal(starts.length, 6);
    const results = messages.filter(m => m.phase === "end");
    assert.equal(results.length, starts.length);
    assert.ok(results.every(m => m.ok === false));
});
