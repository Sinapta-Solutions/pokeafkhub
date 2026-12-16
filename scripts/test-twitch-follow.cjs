"use strict";

const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const test = require("node:test");
const vm = require("node:vm");

const source = fs.readFileSync(path.join(__dirname, "../src/lives_twitch_follow.js"), "utf8");

function control({ text = "", aria = "", target = "", selector = "", visible = true, disabled = false } = {}) {
    let clicks = 0;
    const node = {
        tagName: "BUTTON", textContent: text, disabled, isConnected: true, parentElement: null,
        getClientRects: () => visible ? [{}] : [],
        getAttribute(name) {
            return name === "aria-label" ? aria
                : name === "data-a-target" ? target
                : name === "data-test-selector" ? selector : null;
        },
        click() { clicks++; },
        get clicks() { return clicks; },
    };
    return node;
}

function player({ href, buttons = [], frame = true, login = [], overlays = [] } = {}) {
    const owner = {};
    const document = {
        querySelectorAll(selector) {
            if (selector === "button") return buttons;
            if (selector.includes("login-button") || selector.includes("signup-button")
                || selector.includes("role=") || selector.includes("dialog[open]")) return [...login, ...overlays];
            return [];
        },
    };
    const context = vm.createContext({
        window: owner, top: frame ? owner : {}, URL,
        location: { href: href ?? "https://player.twitch.tv/?channel=partner_1&muted=true&parent=www.twitch.tv" },
        document,
        getComputedStyle(node) {
            return { display: node.getClientRects().length ? "block" : "none", visibility: "visible", opacity: "1" };
        },
    });
    const adapter = vm.runInContext(`(${source})`, context);
    return { run: (channel = "partner_1", click = false) => adapter(channel, click), buttons };
}

test("only the exact visible Twitch Follow button is ready and gets one direct click (PT/EN)", () => {
    for (const text of ["Seguir", "Follow"]) {
        const button = control({ text, target: "follow-button" });
        const page = player({ buttons: [button] });
        assert.equal(page.run("partner_1", false), "#ready");
        assert.equal(button.clicks, 0, "probe does not click");
        assert.equal(page.run("partner_1", true), "#clicked");
        assert.equal(button.clicks, 1, "act makes one ordinary click");
    }
});

test("revalidates the native control immediately before acting", () => {
    const button = control({ text: "Follow", target: "follow-button" });
    const page = player({ buttons: [button] });
    assert.equal(page.run("partner_1", false), "#ready");
    button.textContent = "Unfollow";
    assert.equal(page.run("partner_1", true), "#blocked");
    assert.equal(button.clicks, 0);
});

test("recognizes explicit followed state in English and Portuguese without clicking", () => {
    for (const text of ["Unfollow", "Deixar de seguir"]) {
        const button = control({ text });
        const page = player({ buttons: [button] });
        assert.equal(page.run("partner_1", true), "#following");
        assert.equal(button.clicks, 0);
    }
});

test("fails closed for scope, login, disabled, unknown, conflicting, or ambiguous controls", () => {
    const follow = () => control({ text: "Follow", target: "follow-button" });
    const hidden = player({ buttons: [control({ text: "Follow", target: "follow-button", visible: false })] });
    const blocked = [
        player({ href: "https://evil.invalid/?channel=partner_1&muted=true&parent=www.twitch.tv", buttons: [follow()] }),
        player({ href: "https://player.twitch.tv/?channel=partner_1&muted=true&parent=evil.invalid", buttons: [follow()] }),
        player({ href: "https://player.twitch.tv/?channel=other&muted=true&parent=www.twitch.tv", buttons: [follow()] }),
        player({ href: "https://player.twitch.tv/?channel=partner_1&channel=other&muted=true&parent=www.twitch.tv", buttons: [follow()] }),
        player({ frame: false, buttons: [follow()] }),
        player({ buttons: [control({ text: "Follow", target: "follow-button", disabled: true })] }),
        player({ buttons: [control({ text: "Follow this channel", target: "follow-button" })] }),
        player({ buttons: [follow(), follow()] }),
        player({ buttons: [follow(), control({ text: "Unfollow" })] }),
        player({ buttons: [follow()], login: [control({ text: "Log In" })] }),
        player({ buttons: [follow()], overlays: [control({ text: "Continue" })] }),
    ];
    for (const page of blocked) {
        assert.equal(page.run("partner_1", true), "#blocked");
        assert.ok(page.buttons.every(button => button.clicks === 0));
    }
    assert.equal(hidden.run("partner_1", true), "#absent", "hidden controls are absent");
    assert.equal(player({ buttons: [follow()] }).run("../partner_1", true), "#blocked", "invalid channel cannot broaden scope");
    assert.equal(player({ buttons: [follow()] }).run("partner_1", 1), "#blocked", "act requires literal true");
});
