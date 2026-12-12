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
