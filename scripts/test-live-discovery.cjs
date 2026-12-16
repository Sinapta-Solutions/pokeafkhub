"use strict";

const assert = require("node:assert/strict");
const fs = require("node:fs");
const path = require("node:path");
const vm = require("node:vm");

const root = path.join(__dirname, "..");
const source = fs.readFileSync(path.join(root, "extension/live-discovery.js"), "utf8");
const content = fs.readFileSync(path.join(root, "extension/content.js"), "utf8");
const worker = fs.readFileSync(path.join(root, "extension/worker.js"), "utf8");
const manifest = JSON.parse(fs.readFileSync(path.join(root, "extension/manifest.json"), "utf8"));
const context = { URL };
context.globalThis = context;
vm.runInNewContext(source, context, { filename: "extension/live-discovery.js" });

const href = "https://pokeafk.io/";
const plain = value => JSON.parse(JSON.stringify(value));

class FakeNode {
    constructor({ tagName = "DIV", className = "", win = null, label = "" } = {}) {
        this.tagName = tagName;
        this.className = className;
        this.classList = { contains: name => this.className.split(/\s+/u).includes(name) };
        this.dataset = win ? { win } : {};
        this.ariaLabel = label;
        this.visible = true;
        this.isConnected = true;
    }

    matches(selector) {
        return selector === 'section.capture-compact[data-win="bag"]'
            && this.tagName === "SECTION"
            && this.classList.contains("capture-compact")
            && this.dataset.win === "bag";
    }

    querySelectorAll() { return []; }
    getBoundingClientRect() { return { left: 20, top: 20, width: 20, height: 20 }; }
}

class FakeButton extends FakeNode {
    constructor(x, y) {
        super({ tagName: "BUTTON" });
        this.x = x;
        this.y = y;
        this.disabled = false;
        this.onClick = null;
    }

    click() { this.onClick?.(); }
    getBoundingClientRect() { return { left: this.x, top: this.y, width: 20, height: 20 }; }
}

class FakeRoot extends FakeNode {
    constructor(platform, contents, onClose) {
        super({ tagName: "SECTION", className: "sheet", win: "liveBonus" });
        this.dataset.lb = platform;
        this.children = [];
        this.close = new FakeButton(430, 20);
        this.dialog = new FakeNode({ className: "", label: "BÔNUS DE LIVE" });
        this.dialog.ariaModal = true;
        this.live = contents.live.length ? new FakeLive(contents.live) : null;
        this.empty = contents.empty ? new FakeNode() : null;
        this.children.push(this.close, this.dialog);
        if (this.live) this.children.push(this.live, ...this.live.anchors);
        if (this.empty) this.children.push(this.empty);
        this.close.onClick = () => onClose(this);
    }

    contains(node) { return node === this || this.children.includes(node); }

    querySelector(selector) {
        if (selector === ".lb-sl-live") return this.live;
        if (selector === ".lb-sl-none" || selector === ".lb-none") return this.empty;
        return null;
    }

    querySelectorAll(selector) {
        return selector === 'button.close[aria-label="Fechar"]' ? [this.close] : [];
    }
}

class FakeLive extends FakeNode {
    constructor(urls) {
        super({ className: "lb-sl-live" });
        this.anchors = urls.map(href => Object.assign(new FakeNode({ tagName: "A" }), { href }));
    }

    querySelectorAll(selector) { return selector === "a.lb-pc[href]" ? this.anchors : []; }
}

class FakeDocument {
    constructor() {
        this.visibilityState = "visible";
        this.location = { href };
        this.character = "Atlas";
        this.current = true;
        this.drawerOpen = false;
        this.modal = null;
        this.modalWrapper = null;
        this.capture = new FakeNode({ tagName: "SECTION", className: "capture-compact", win: "bag" });
        this.otherWindows = [];
        this.blockers = [];
        this.opened = [];
        this.closed = [];
        this.tabsOpened = 0;
        this.partners = {
            twitch: Array.from({ length: 8 }, (_, index) => `https://www.twitch.tv/twitch${index + 1}`),
            kick: Array.from({ length: 6 }, (_, index) => `https://kick.com/kick-${index + 1}`),
        };
        this.mode = "normal";
        this.focusTarget = new FakeNode();
        this.focusTarget.focus = () => { this.activeElement = this.focusTarget; };
        this.activeElement = this.focusTarget;
        this.scroll = { x: 13, y: 27 };
        this.buttons = { twitch: new FakeButton(100, 700), kick: new FakeButton(140, 700) };
        for (const platform of ["twitch", "kick"]) {
            this.buttons[platform].onClick = () => {
                this.opened.push(platform);
                this.activeElement = this.buttons[platform];
                this.scroll = { x: 0, y: 0 };
                const invalid = this.mode === `invalid:${platform}`
                    ? ["https://bad.example/channel"] : this.partners[platform];
                const live = ["empty", `unknown:${platform}`].includes(this.mode) ? [] : invalid;
                const empty = this.mode === "empty";
                const panel = new FakeRoot(platform, { live, empty }, closed => {
                    this.closed.push(platform);
                    if (this.mode !== `close-fails:${platform}`) {
                        this.modal = null;
                        this.modalWrapper = null;
                        closed.isConnected = false;
                    }
                });
                if (this.mode !== `missing:${platform}`) {
                    this.modal = panel;
                    this.modalWrapper = new FakeNode({ className: "modal open" });
                    this.modalWrapper.contains = node => node === panel || panel.contains(node);
                    this.modalWrapper.querySelectorAll = selector => selector === '[data-win="liveBonus"]' ? [panel] : [];
                    if (this.mode === `identity-change:${platform}`) this.character = "Changed";
                    if (this.mode === "late-reopen") {
                        setTimeout(() => this.installModal(new FakeRoot("kick", {
                            live: this.partners.kick,
                            empty: false,
                        }, late => {
                            this.closed.push("kick");
                            this.modal = null;
                            this.modalWrapper = null;
                            late.isConnected = false;
                        })), platform === "twitch" ? 150 : 350);
                    }
                }
            };
        }
    }

    installModal(panel) {
        this.modal = panel;
        this.modalWrapper = new FakeNode({ className: "modal open" });
        this.modalWrapper.contains = node => node === panel || panel.contains(node);
        this.modalWrapper.querySelectorAll = selector => selector === '[data-win="liveBonus"]' ? [panel] : [];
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
        if (selector === "[data-win]") return [this.capture, ...this.otherWindows, ...(this.modal ? [this.modal] : [])];
        if (selector === '[data-win="liveBonus"]') return this.modal ? [this.modal] : [];
        if (selector === ".modal.open") return this.modalWrapper ? [this.modalWrapper] : [];
        if (selector === '.modal.open, dialog[open], [aria-modal="true"], [data-win].open, .toast.show') {
            return [...this.blockers, ...(this.modalWrapper ? [this.modalWrapper] : []), ...(this.modal ? [this.modal.dialog] : [])];
        }
        if (selector === '[aria-modal="true"], dialog[open]') {
            return [...this.blockers.filter(node => node.ariaModal), ...(this.modal ? [this.modal.dialog] : [])];
        }
        return [];
    }
}

function fixture() {
    const document = new FakeDocument();
    const scanner = context.PokeafkLiveDiscovery.create();
    const scope = {
        document,
        href,
        location: document.location,
        token: "document-1",
        character: "Atlas",
        viewport: { width: 900, height: 760 },
        window: {
            get scrollX() { return document.scroll.x; },
            get scrollY() { return document.scroll.y; },
            scrollTo: (x, y) => { document.scroll = { x, y }; },
        },
        isVisible: node => node.visible !== false && node.isConnected !== false,
        isCurrentDocument: () => document.current,
        readCharacter: () => document.character,
        hubDrawerOpen: () => document.drawerOpen,
        now: () => 1000,
    };
    const request = () => ({
        action: "live_discovery",
        step: "catalog",
        scan_id: "123-456",
        document_href: href,
        document_token: "document-1",
    });
    return { document, scanner, scope, request };
}

function testOffPanelSnapshotIsUnknownAndHasNoSideEffects() {
    const f = fixture();
    const focus = f.document.activeElement;
    const result = f.scanner.scanCatalog(f.request(), f.scope);
    assert.equal(result.status, "catalog");
    assert.equal(result.restored, true);
    assert.deepEqual(plain(result.unknown_platforms), ["twitch", "kick"]);
    assert.deepEqual(plain(result.twitch), []);
    assert.deepEqual(plain(result.kick), []);
    assert.deepEqual(f.document.opened, []);
    assert.deepEqual(f.document.closed, []);
    assert.equal(f.document.modal, null);
    assert.equal(f.document.activeElement, focus);
    assert.deepEqual(f.document.scroll, { x: 13, y: 27 });
    assert.equal(f.document.tabsOpened, 0);
}

function testVisiblePanelsAreReadOnlyAndEmptyDiffersFromUnknown() {
    const empty = fixture();
    const emptyPanel = new FakeRoot("twitch", { live: [], empty: true }, () => {});
    empty.document.installModal(emptyPanel);
    const emptySnapshot = empty.scanner.readCatalogPanel(empty.scope);
    assert.equal(emptySnapshot.state, "verified");
    assert.deepEqual(plain(emptySnapshot.urls), []);
    const emptyResult = empty.scanner.scanCatalog(empty.request(), empty.scope);
    assert.deepEqual(plain(emptyResult.unknown_platforms), ["kick"]);
    assert.deepEqual(plain(emptyResult.twitch), []);
    assert.equal(empty.document.modal, emptyPanel);
    assert.deepEqual(empty.document.opened, []);
    assert.deepEqual(empty.document.closed, []);

    const unknown = fixture();
    const unknownPanel = new FakeRoot("twitch", { live: [], empty: false }, () => {});
    unknown.document.installModal(unknownPanel);
    assert.throws(
        () => unknown.scanner.readCatalogPanel(unknown.scope),
        error => unknown.scanner.diagnosticCode(error) === "live_discovery.panel.read.twitch",
    );
    assert.equal(unknown.document.modal, unknownPanel);
    assert.deepEqual(unknown.document.closed, []);

    const invalid = fixture();
    const invalidPanel = new FakeRoot("kick", { live: ["https://bad.example/channel"], empty: false }, () => {});
    invalid.document.installModal(invalidPanel);
    assert.throws(
        () => invalid.scanner.readCatalogPanel(invalid.scope),
        error => invalid.scanner.diagnosticCode(error) === "live_discovery.panel.read.kick",
    );
    assert.equal(invalid.document.modal, invalidPanel);
    assert.deepEqual(invalid.document.closed, []);
}

function testManualPanelAndUnrelatedWindowsAreNeverClosed() {
    for (const blocker of [
        new FakeNode({ className: "modal open" }),
        Object.assign(new FakeNode(), { ariaModal: true }),
        Object.assign(new FakeNode(), { open: true }),
        new FakeNode({ className: "toast show" }),
    ]) {
        const f = fixture();
        f.document.blockers.push(blocker);
        const result = f.scanner.scanCatalog(f.request(), f.scope);
        assert.deepEqual(plain(result.unknown_platforms), ["twitch", "kick"]);
        assert.deepEqual(f.document.opened, []);
        assert.deepEqual(f.document.closed, []);
        assert.ok(f.document.blockers.includes(blocker));
    }

    const unrelatedWindow = fixture();
    const report = new FakeNode({ tagName: "SECTION", className: "away-report open", win: "away" });
    unrelatedWindow.document.otherWindows.push(report);
    const unknown = unrelatedWindow.scanner.scanCatalog(unrelatedWindow.request(), unrelatedWindow.scope);
    assert.deepEqual(plain(unknown.unknown_platforms), ["twitch", "kick"]);
    assert.ok(unrelatedWindow.document.otherWindows.includes(report));
    assert.deepEqual(unrelatedWindow.document.opened, []);

    const manual = fixture();
    const existing = new FakeRoot("twitch", { live: manual.document.partners.twitch, empty: false }, () => {});
    manual.document.installModal(existing);
    const result = manual.scanner.scanCatalog(manual.request(), manual.scope);
    assert.deepEqual(plain(result.twitch), manual.document.partners.twitch);
    assert.deepEqual(plain(result.unknown_platforms), ["kick"]);
    assert.equal(manual.document.modal, existing);
    assert.deepEqual(manual.document.closed, []);
    assert.deepEqual(manual.document.opened, []);

    const expandedCapture = fixture();
    expandedCapture.document.otherWindows.push(new FakeNode({ className: "capture-panel open", win: "bag" }));
    const blocked = expandedCapture.scanner.scanCatalog(expandedCapture.request(), expandedCapture.scope);
    assert.deepEqual(plain(blocked.unknown_platforms), ["twitch", "kick"]);
    assert.deepEqual(expandedCapture.document.opened, []);
    assert.deepEqual(expandedCapture.document.closed, []);
}

function testDiagnosticCodesAreFixedAndSuppressErrorText() {
    const f = fixture();
    const stale = f.request();
    stale.document_href = "https://private.example/path?token=secret";
    assert.throws(
        () => f.scanner.scanCatalog(stale, f.scope),
        error => error.message === "A leitura do painel de lives não foi confirmada."
            && f.scanner.diagnosticCode(error) === "live_discovery.request.invalid",
    );

    const changed = fixture();
    changed.document.character = "Changed";
    assert.throws(
        () => changed.scanner.readCatalogPanel(changed.scope),
        error => changed.scanner.diagnosticCode(error) === "live_discovery.scope.account_changed",
    );

    const hidden = fixture();
    hidden.document.visibilityState = "hidden";
    assert.throws(
        () => hidden.scanner.readCatalogPanel(hidden.scope),
        error => hidden.scanner.diagnosticCode(error) === "live_discovery.game.hidden",
    );
}

function testDisconnectedHiddenStaleAndBusyGameDoNoWork() {
    for (const mutate of [
        document => { document.character = ""; },
        document => { document.visibilityState = "hidden"; },
        document => { document.current = false; },
    ]) {
        const f = fixture();
        mutate(f.document);
        assert.throws(() => f.scanner.readCatalogPanel(f.scope));
        assert.deepEqual(f.document.opened, []);
    }

    const drawer = fixture();
    drawer.document.drawerOpen = true;
    assert.deepEqual(plain(drawer.scanner.scanCatalog(drawer.request(), drawer.scope).unknown_platforms), ["twitch", "kick"]);

    const staleDocument = fixture();
    const staleRequest = staleDocument.request();
    staleRequest.document_token = "old-document";
    assert.throws(
        () => staleDocument.scanner.scanCatalog(staleRequest, staleDocument.scope),
        error => staleDocument.scanner.diagnosticCode(error) === "live_discovery.request.invalid",
    );
    assert.deepEqual(staleDocument.document.opened, []);
}

function testCaptureCompactAndActualModalWrapperAreReadSafely() {
    const f = fixture();
    const root = new FakeRoot("kick", { live: f.document.partners.kick, empty: false }, () => {});
    f.document.installModal(root);
    const result = f.scanner.scanCatalog(f.request(), f.scope);
    assert.equal(result.restored, true);
    assert.deepEqual(plain(result.kick), f.document.partners.kick);
    assert.deepEqual(plain(result.unknown_platforms), ["twitch"]);
    assert.deepEqual(f.document.opened, []);
    assert.deepEqual(f.document.closed, []);
    assert.equal(f.document.modal, root);
    assert.equal(f.document.capture.isConnected, true);
}

function testRemembersOnlyFreshPanelsFromTheSameDocument() {
    const f = fixture();
    let now = 1_000;
    f.scope.now = () => now;
    for (const platform of ["twitch", "kick"]) {
        const panel = new FakeRoot(platform,
            { live: f.document.partners[platform], empty: false }, () => {});
        f.document.installModal(panel);
        f.scanner.observeCatalog(f.scope);
        f.document.modal = null;
        f.document.modalWrapper = null;
        panel.isConnected = false;
    }
    let result = f.scanner.scanCatalog(f.request(), f.scope);
    assert.deepEqual(plain(result.unknown_platforms), []);
    assert.deepEqual(plain(result.twitch), f.document.partners.twitch);
    assert.deepEqual(plain(result.kick), f.document.partners.kick);
    now += 120_001;
    result = f.scanner.scanCatalog(f.request(), f.scope);
    assert.deepEqual(plain(result.unknown_platforms), ["twitch", "kick"]);

    const panel = new FakeRoot("kick", { live: f.document.partners.kick, empty: false }, () => {});
    f.document.installModal(panel);
    f.scanner.observeCatalog(f.scope);
    f.document.modal = null;
    f.document.modalWrapper = null;
    f.scope.token = "document-new";
    result = f.scanner.scanCatalog({ ...f.request(), document_token: "document-new" }, f.scope);
    assert.deepEqual(plain(result.unknown_platforms), ["twitch", "kick"]);
    assert.deepEqual(f.document.opened, []);
    assert.deepEqual(f.document.closed, []);
}

function testCatalogProtocolIsBoundedAndInstalledBeforeContent() {
    const scripts = manifest.content_scripts.find(script => script.js.includes("content.js")).js;
    assert.ok(scripts.indexOf("live-discovery.js") < scripts.indexOf("content.js"));
    const event = { addListener() {} };
    const chrome = {
        runtime: { onMessage: event, onInstalled: event, onStartup: event },
        tabs: { onUpdated: event, onRemoved: event, query: async () => [] },
    };
    const valid = vm.runInNewContext(worker + "\nvalidRequestEnvelope", { chrome, URL });
    const request = { ...fixture().request(), origin: "https://pokeafk.io" };
    const accepts = fields => valid({ id: 1, character: "Atlas", request: { ...request, ...fields } });
    assert.equal(accepts({}), true);
    for (const fields of [{ step: "open" }, { document_token: "" }, { document_href: "invalid" },
        { scan_id: "!" }, { extra: true }]) assert.equal(accepts(fields), false);
    assert.match(content, /request\.step === "catalog" && hasExactKeys\(request, \[\.\.\.base, \.\.\.documents\]\)/u);
    assert.match(content, /typeof request\.scan_id !== "string"/u);
    assert.match(source, /anchors\.length > 64/u);
    assert.match(source, /const readCatalogPanel = scope =>/u);
    assert.doesNotMatch(source, /\.click\(/u);
}

async function testDelayedPanelRefreshDoesNotLeaveAnUnownedModal() {
    const f = fixture();
    f.document.mode = "late-reopen";
    const result = f.scanner.scanCatalog(f.request(), f.scope);
    assert.equal(result.restored, true);
    await new Promise(resolve => setTimeout(resolve, 400));
    assert.equal(f.document.modal, null, "off-panel reads must not trigger yC(s) refreshes");
    assert.deepEqual(f.document.opened, []);

    const user = fixture();
    user.document.mode = "late-reopen";
    user.scanner.scanCatalog(user.request(), user.scope);
    user.document.buttons.twitch.click();
    await new Promise(resolve => setTimeout(resolve, 400));
    assert.equal(user.document.modal.dataset.lb, "kick");
    assert.deepEqual(user.document.closed, []);
}

async function testPassiveTwitchPartners() {
    const attributes = new Map();
    const trainer = { textContent: "Atlas" };
    const document = {
        querySelector: () => trainer,
        documentElement: {
            setAttribute(key, value) { attributes.set(key, JSON.parse(value)); },
            removeAttribute(key) { attributes.delete(key); },
        },
    };
    let calls = 0, data, now = 5000;
    const window = {
        fetch: async () => {
            calls++;
            return { ok: true, url: href, clone: () => ({ json: async () => data }) };
        },
        setTimeout(fn) { now += 10; fn(); },
    };
    vm.runInNewContext(fs.readFileSync(path.join(root, "extension/live-source.js"), "utf8"),
        { window, document, location: new URL(href), URL, Date: { now: () => now } });
    const observe = async (partners, open = true, switchTo = null) => {
        data = { open, partners };
        const before = calls;
        const response = window.fetch("/api/auth/live/links", { method: "POST" });
        if (switchTo) trainer.textContent = switchTo;
        await response;
        await new Promise(setImmediate);
        assert.equal(calls, before + 1, "only the game's original request");
        return attributes.get("data-pokehub-twitch-partners");
    };
    const offline = { platform: "twitch", login: "Idle_1", live: false };
    const mix = [offline, { ...offline, login: "IDLE_1" }, { ...offline, login: "Live", live: true, viewers: 4 },
        { platform: "kick", login: "other", live: true }, ...["", "a-b", "a/b", "K", "a".repeat(26), null]
            .map(login => ({ ...offline, login }))];
    assert.deepEqual(await observe(mix), { owner: "Atlas", at: 5000, channels: ["idle_1", "live"] });
    assert.deepEqual(attributes.get("data-pokehub-live-catalog").channels, [["twitch", "live", 4], ["kick", "other", null]]);
    assert.equal((await observe(Array.from({ length: 65 }, (_, i) => ({ ...offline, login: "c" + i })))).channels.length, 64);
    assert.equal(await observe(mix, false), undefined);
    assert.equal(await observe([], true), undefined);
    assert.equal(await observe(mix, true, "Luna"), undefined);
}

async function run() {
    await testPassiveTwitchPartners();
    {
        const f = fixture();
        let now = 100_000;
        f.scope.now = () => now;
        const feed = JSON.stringify({owner: "Atlas", at: 50_000, channels: [["twitch", "alpha", 5]]});
        f.document.documentElement = { getAttribute: () => feed };
        const request = { ...f.request(), scan_id: "feedv1-123-456" };
        assert.deepEqual(plain(f.scanner.scanCatalog(request, f.scope).platform_captured_at), {
            twitch: 50_000, kick: 50_000, feed: 50_000,
        });
        assert.deepEqual(plain(f.scanner.scanCatalog(f.request(), f.scope).platform_captured_at ?? null), { twitch: 50_000, kick: 50_000 });
        now += 20_000;
        assert.deepEqual(plain(f.scanner.scanCatalog(f.request(), f.scope).platform_captured_at ?? null), { twitch: 50_000, kick: 50_000 }, "re-reading must not renew the feed");
        now = 229_999;
        assert.equal(f.scanner.scanCatalog(request, f.scope).platform_captured_at.feed, 50_000);
        now += 1;
        assert.deepEqual(plain(f.scanner.scanCatalog(request, f.scope).platform_captured_at), {});
    }
    {
        const f = fixture();
        let now = 1_000;
        f.scope.now = () => now;
        const panel = new FakeRoot("kick", {live: f.document.partners.kick, empty: false}, () => {});
        f.document.installModal(panel);
        assert.deepEqual(plain(f.scanner.scanCatalog(f.request(), f.scope).platform_captured_at), {kick: 1_000});
        now += 60_000;
        assert.deepEqual(plain(f.scanner.scanCatalog(f.request(), f.scope).platform_captured_at), {kick: 1_000}, "re-reading unchanged panel must not renew it");
        const reopened = new FakeRoot("kick", {live: f.document.partners.kick, empty: false}, () => {});
        f.document.installModal(reopened);
        assert.deepEqual(plain(f.scanner.scanCatalog(f.request(), f.scope).platform_captured_at), {kick: 1_000}, "reopening the same data must not renew it");
        now += 60_001;
        const expired = f.scanner.scanCatalog(f.request(), f.scope);
        assert.deepEqual(plain(expired.unknown_platforms), ["twitch", "kick"]);
        assert.deepEqual(plain(expired.platform_captured_at), {});
    }
    {
        const f = fixture();
        let now = 100_000;
        f.scope.now = () => now;
        const feed = JSON.stringify({owner: "Atlas", at: 50_000, channels: [["twitch", "old", 5], ["kick", "kept", 7]]});
        f.document.documentElement = {getAttribute: () => feed};
        const panel = new FakeRoot("twitch", {live: ["https://www.twitch.tv/new"], empty: false}, () => {});
        f.document.installModal(panel);
        let result = f.scanner.scanCatalog(f.request(), f.scope);
        assert.deepEqual(plain(result.twitch), ["https://www.twitch.tv/new"]);
        assert.deepEqual(plain(result.kick), ["https://kick.com/kept"]);
        assert.deepEqual(plain(result.platform_captured_at), {twitch:100_000, kick:50_000});
        const mixed = f.scanner.scanCatalog({ ...f.request(), scan_id: "feedv1-123-456" }, f.scope);
        assert.deepEqual(plain(mixed.platform_captured_at), {twitch:100_000, kick:50_000, feed:50_000});
        now += 10_000;
        result = f.scanner.scanCatalog(f.request(), f.scope);
        assert.deepEqual(plain(result.platform_captured_at), {twitch:100_000, kick:50_000}, "same panel and feed retain their own ages");
    }
    testOffPanelSnapshotIsUnknownAndHasNoSideEffects();
    testVisiblePanelsAreReadOnlyAndEmptyDiffersFromUnknown();
    testManualPanelAndUnrelatedWindowsAreNeverClosed();
    testDiagnosticCodesAreFixedAndSuppressErrorText();
    testDisconnectedHiddenStaleAndBusyGameDoNoWork();
    testCaptureCompactAndActualModalWrapperAreReadSafely();
    testRemembersOnlyFreshPanelsFromTheSameDocument();
    testCatalogProtocolIsBoundedAndInstalledBeforeContent();
    await testDelayedPanelRefreshDoesNotLeaveAnUnownedModal();
    console.log("Live catalog fixtures passed.");
}

run().catch(error => {
    console.error(error);
    process.exitCode = 1;
});
