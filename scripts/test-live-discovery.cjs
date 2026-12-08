"use strict";

const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const source = fs.readFileSync(path.join(__dirname, "../extension/live-discovery.js"), "utf8");
const worker = fs.readFileSync(path.join(__dirname, "../extension/worker.js"), "utf8");
const manifest = JSON.parse(fs.readFileSync(path.join(__dirname, "../extension/manifest.json"), "utf8"));
const context = { URL };
context.globalThis = context;
vm.runInNewContext(source, context, { filename: "extension/live-discovery.js" });

const href = "https://pokeafk.io/";
const plain = value => JSON.parse(JSON.stringify(value));

class FakeButton {
    constructor(x, y) {
        this.visible = true;
        this.disabled = false;
        this.isConnected = true;
        this.markers = [];
        this.x = x;
        this.y = y;
    }

    addMarker(name, visible = true) {
        this.markers.push({ name, visible, isConnected: true });
    }

    querySelectorAll(selector) {
        const name = selector === ".hud-live-ok" ? "hud-live-ok"
            : selector === ".hud-live-now" ? "hud-live-now" : null;
        return name ? this.markers.filter(marker => marker.name === name) : [];
    }

    getBoundingClientRect() {
        return { left: this.x, top: this.y, width: 20, height: 20 };
    }
}

class FakeRoot {
    constructor(platform, contents) {
        this.dataset = { lb: platform };
        this.platform = platform;
        this.visible = true;
        this.isConnected = true;
        this.children = [];
        this.close = new FakeButton(430, 20);
        this.live = contents.live.length ? new FakeLive(contents.live) : null;
        this.empty = contents.empty ? { visible: true, isConnected: true } : null;
        this.dialog = { visible: true, isConnected: true };
        this.children.push(this.close, this.dialog);
        if (this.live) this.children.push(this.live, ...this.live.anchors);
        if (this.empty) this.children.push(this.empty);
    }

    contains(node) {
        return node === this || this.children.includes(node);
    }

    querySelector(selector) {
        if (selector === ".lb-sl-live") return this.live;
        if (selector === ".lb-sl-none" || selector === ".lb-none") return this.empty;
        if (selector === 'button.close[aria-label="Fechar"]') return this.close;
        return null;
    }

    querySelectorAll(selector) {
        if (selector === 'button.close[aria-label="Fechar"]') return [this.close];
        return [];
    }
}

class FakeLive {
    constructor(urls) {
        this.visible = true;
        this.isConnected = true;
        this.anchors = urls.map((href, index) => ({
            href,
            visible: true,
            isConnected: true,
            getBoundingClientRect: () => ({ left: index * 24, top: 20, width: 20, height: 20 }),
        }));
    }

    querySelectorAll(selector) {
        return selector === "a.lb-pc[href]" ? this.anchors : [];
    }
}

class FakeDocument {
    constructor() {
        this.visibilityState = "visible";
        this.location = { href };
        this.character = "Atlas";
        this.current = true;
        this.drawerOpen = false;
        this.modal = null;
        this.buttons = {
            twitch: new FakeButton(100, 700),
            kick: new FakeButton(140, 700),
        };
    }

    elementFromPoint(x, y) {
        const candidates = [...Object.values(this.buttons), ...(this.modal ? [this.modal.close] : [])];
        return candidates.find(element => {
            const rect = element.getBoundingClientRect();
            return rect.left + rect.width / 2 === x && rect.top + rect.height / 2 === y;
        }) || null;
    }

    querySelectorAll(selector) {
        if (selector === 'button[data-act="liveBonus"][data-lb-hud="twitch"]') return [this.buttons.twitch];
        if (selector === 'button[data-act="liveBonus"][data-lb-hud="kick"]') return [this.buttons.kick];
        if (selector === "[data-win]") return this.modal ? [this.modal] : [];
        if (selector === '[data-win="liveBonus"]') return this.modal ? [this.modal] : [];
        if (selector === '[role="dialog"][aria-modal="true"]') return this.modal ? [this.modal.dialog] : [];
        return [];
    }
}

function fixture() {
    const document = new FakeDocument();
    const scanner = context.PokeafkLiveDiscovery.create();
    let now = 1000;
    const scope = {
        document,
        href,
        location: document.location,
        token: "document-1",
        character: "Atlas",
        viewport: { width: 900, height: 760 },
        isVisible: node => node.visible !== false && node.isConnected !== false,
        isCurrentDocument: () => document.current,
        readCharacter: () => document.character,
        hubDrawerOpen: () => document.drawerOpen,
        now: () => now,
    };
    const request = (step, platform, platforms) => ({
        action: "live_discovery",
        step,
        scan_id: "123-456",
        ...(platform ? { platform } : {}),
        ...(step === "start" && platforms ? { platforms } : {}),
        ...(step === "start" ? {} : { document_href: href, document_token: "document-1" }),
    });
    const show = (platform, urls = [], empty = false) => {
        document.modal = new FakeRoot(platform, { live: urls, empty });
    };
    return { document, request, scanner, scope, show, setNow: value => { now = value; } };
}

function testBothPlatformsDeduplicateAndCapVisibleLiveLinks() {
    const f = fixture();
    const start = f.scanner.handle(f.request("start"), f.scope);
    assert.equal(start.status, "target");
    assert.deepEqual(plain(start.pointer), { x: 110, y: 710, width: 900, height: 760 });

    f.show("twitch", [
        "https://www.twitch.tv/Alpha",
        "https://www.twitch.tv/alpha/",
        "https://www.twitch.tv/Beta",
        "https://www.twitch.tv/Third",
    ]);
    const twitch = f.scanner.handle(f.request("read", "twitch"), f.scope);
    assert.equal(twitch.status, "verified");
    assert.deepEqual(plain(twitch.channels), [
        "https://www.twitch.tv/alpha",
        "https://www.twitch.tv/beta",
    ]);
    assert.ok(twitch.close_pointer);

    f.document.modal = null;
    const kickTarget = f.scanner.handle(f.request("next", "twitch"), f.scope);
    assert.equal(kickTarget.status, "target");
    assert.equal(kickTarget.platform, "kick");
    f.show("kick", ["https://kick.com/Kick-One", "https://kick.com/Kick_Two"]);
    const kick = f.scanner.handle(f.request("read", "kick"), f.scope);
    assert.equal(kick.status, "verified");
    assert.deepEqual(plain(kick.channels), [
        "https://kick.com/kick-one",
        "https://kick.com/kick_two",
    ]);

    f.document.modal = null;
    const complete = f.scanner.handle(f.request("finish"), f.scope);
    assert.equal(complete.status, "complete");
    assert.equal(complete.restored, true);
    assert.deepEqual(plain(complete.twitch), plain(twitch.channels));
    assert.deepEqual(plain(complete.kick), plain(kick.channels));
}

function testHudEligibilityUsesOnlyVisibleLinkedAndLiveMarkers() {
    const f = fixture();
    f.document.buttons.twitch.addMarker("hud-live-ok");
    f.document.buttons.twitch.addMarker("hud-live-now");
    f.document.buttons.kick.addMarker("hud-live-ok");
    f.document.buttons.twitch.ariaLabel = "misleading: offline";
    assert.deepEqual(plain(f.scanner.readHudSignal(f.scope)), {
        twitch: "eligible",
        kick: "not_eligible",
    });

    f.document.buttons.twitch.visible = false;
    f.document.buttons.kick.addMarker("hud-live-now");
    assert.deepEqual(plain(f.scanner.readHudSignal(f.scope)), {
        twitch: "unknown",
        kick: "eligible",
    });

    f.document.querySelectorAll = () => [];
    assert.deepEqual(plain(f.scanner.readHudSignal(f.scope)), {
        twitch: "unknown",
        kick: "unknown",
    });
}

function testAutoCanScanOnlyTheEligiblePlatform() {
    const f = fixture();
    const start = f.scanner.handle(f.request("start", null, ["twitch"]), f.scope);
    assert.equal(start.status, "target");
    assert.equal(start.platform, "twitch");
    f.show("twitch", ["https://www.twitch.tv/partner"]);
    assert.equal(f.scanner.handle(f.request("read", "twitch"), f.scope).status, "verified");
    assert.equal(f.scanner.handle(f.request("verify_close", "twitch"), f.scope).status, "close");
    f.document.modal = null;
    const result = f.scanner.handle(f.request("finish"), f.scope);
    assert.equal(result.status, "complete");
    assert.deepEqual(plain(result.twitch), ["https://www.twitch.tv/partner"]);
    assert.deepEqual(plain(result.kick), []);
}

function testVerifiedNoPartnersIsDifferentFromUnknownPanel() {
    const empty = fixture();
    empty.scanner.handle(empty.request("start"), empty.scope);
    empty.show("twitch", [], true);
    const noLive = empty.scanner.handle(empty.request("read", "twitch"), empty.scope);
    assert.equal(noLive.status, "verified");
    assert.deepEqual(plain(noLive.channels), []);
    empty.document.modal = null;
    const noPartners = empty.scanner.handle(empty.request("next", "twitch"), empty.scope);
    assert.equal(noPartners.status, "target");
    empty.show("kick", [], true);
    assert.equal(empty.scanner.handle(empty.request("read", "kick"), empty.scope).status, "verified");
    empty.document.modal = null;
    const completeEmpty = empty.scanner.handle(empty.request("finish"), empty.scope);
    assert.equal(completeEmpty.status, "complete");
    assert.deepEqual(plain(completeEmpty.twitch), []);
    assert.deepEqual(plain(completeEmpty.kick), []);

    const stale = fixture();
    stale.scanner.handle(stale.request("start"), stale.scope);
    stale.show("twitch", [], false);
    const unknown = stale.scanner.handle(stale.request("read", "twitch"), stale.scope);
    assert.equal(unknown.status, "unrecognized");
    assert.deepEqual(Object.keys(plain(unknown)).sort(), [
        "close_pointer", "document_href", "document_token", "platform", "scan_id", "status",
    ]);
    assert.ok(unknown.close_pointer, "recognized live panel can be safely closed after an unknown list");
    stale.document.modal = null;
    const kickTarget = stale.scanner.handle(stale.request("next", "twitch"), stale.scope);
    assert.equal(kickTarget.platform, "kick", "the scan still checks the second platform");
    stale.show("kick", [], false);
    assert.equal(stale.scanner.handle(stale.request("read", "kick"), stale.scope).status, "unrecognized");
    stale.document.modal = null;
    const restoredUnknown = stale.scanner.handle(stale.request("finish"), stale.scope);
    assert.equal(restoredUnknown.status, "unknown");
    assert.equal(restoredUnknown.restored, true);
    assert.equal(restoredUnknown.scan_id, "123-456");
}

function testIdentityOrDocumentChangeNeverBecomesAnEmptyResult() {
    const f = fixture();
    f.scanner.handle(f.request("start"), f.scope);
    f.show("twitch", [], true);
    f.document.character = "Different Trainer";
    assert.throws(() => f.scanner.handle(f.request("read", "twitch"), f.scope), /conta mudou/u);
    assert.equal(f.document.modal.platform, "twitch", "unknown scope is left untouched");
    assert.throws(() => f.scanner.handle(f.request("read", "twitch"), f.scope), /expirou/u);

    const changed = fixture();
    changed.scanner.handle(changed.request("start"), changed.scope);
    changed.document.location.href = "https://pokeafk.io/jogo";
    assert.throws(() => changed.scanner.handle(changed.request("read", "twitch"), changed.scope), /página/u);
}

function testExpiredScanStateDoesNotBlockANewOneShot() {
    const f = fixture();
    f.scanner.handle(f.request("start"), f.scope);
    f.setNow(21_001);
    assert.equal(f.scanner.handle(f.request("start"), f.scope).status, "target");
}

function testInvalidHostAndOpenDrawerAbortWithoutOpeningOrClosingAnything() {
    const invalid = fixture();
    invalid.scanner.handle(invalid.request("start"), invalid.scope);
    invalid.show("twitch", ["https://example.org/channel"]);
    const result = invalid.scanner.handle(invalid.request("read", "twitch"), invalid.scope);
    assert.equal(result.status, "unrecognized");

    const drawer = fixture();
    drawer.document.drawerOpen = true;
    assert.throws(() => drawer.scanner.handle(drawer.request("start"), drawer.scope), /Feche/u);
    assert.equal(drawer.document.modal, null);
}

function testDiscoveryScriptIsInstalledBeforeContentInBothPaths() {
    const scripts = manifest.content_scripts.find(script => script.matches.includes("https://pokeafk.io/*")).js;
    assert.ok(scripts.includes("live-discovery.js") && scripts.includes("content.js"));
    assert.ok(scripts.indexOf("live-discovery.js") < scripts.indexOf("content.js"));
    assert.ok(scripts.indexOf("drawer.js") < scripts.indexOf("live-discovery.js"));
    assert.match(worker, /files:\s*\[[^\]]*"drawer\.js",\s*"live-discovery\.js",\s*"content\.js"/su);
    assert.match(worker, /typeof request\.scan_id !== "string"/u,
        "the native request boundary rejects non-string IDs before regex validation");
    assert.doesNotMatch(source, /\.lb-backdrop/u,
        "the fixture matches the generic liveBonus window without a sibling backdrop assumption");
}

testBothPlatformsDeduplicateAndCapVisibleLiveLinks();
testHudEligibilityUsesOnlyVisibleLinkedAndLiveMarkers();
testAutoCanScanOnlyTheEligiblePlatform();
testVerifiedNoPartnersIsDifferentFromUnknownPanel();
testIdentityOrDocumentChangeNeverBecomesAnEmptyResult();
testExpiredScanStateDoesNotBlockANewOneShot();
testInvalidHostAndOpenDrawerAbortWithoutOpeningOrClosingAnything();
testDiscoveryScriptIsInstalledBeforeContentInBothPaths();
console.log("Live discovery fixtures passed.");
