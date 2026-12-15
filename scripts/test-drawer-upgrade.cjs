"use strict";

const assert = require("node:assert/strict");
const { execFileSync, spawn } = require("node:child_process");
const fs = require("node:fs/promises");
const https = require("node:https");
const os = require("node:os");
const path = require("node:path");
const { X509Certificate, createHash } = require("node:crypto");
const { once } = require("node:events");
const { setTimeout: wait } = require("node:timers/promises");
const test = require("node:test");

const extension = path.resolve(process.env.POKEHUB_DRAWER_EXTENSION || path.join(__dirname, "../extension"));
const origin = "https://pokeafk.io";
const extensionId = "nfhekdjmacjhgnpdjmafikijidkkamhp";
const chromium = process.env.POKEHUB_TEST_CHROMIUM || "chromium";
const hub = process.argv[2];
const previous = process.env.POKEHUB_DRAWER_PREVIOUS_EXTENSION;
const legacyRevision = "aa16ef21d3af5e32e9f7033efb1d3a5ea3eb4261";

async function until(probe, description, timeout = 8000) {
    const deadline = Date.now() + timeout;
    let error;
    while (Date.now() < deadline) {
        try {
            const result = await probe();
            if (result) return result;
        } catch (caught) { error = caught; }
        await wait(100);
    }
    throw new Error(description, {cause: error});
}

async function cdp(url) {
    const socket = new WebSocket(url);
    await once(socket, "open");
    const requests = new Map();
    let next = 0;
    socket.addEventListener("message", ({data}) => {
        const frame = JSON.parse(data);
        const request = requests.get(frame.id);
        if (!request) return;
        requests.delete(frame.id);
        clearTimeout(request.timer);
        if (frame.error) request.reject(new Error(frame.error.message));
        else request.resolve(frame.result);
    });
    return {
        send(method, params) {
            return new Promise((resolve, reject) => {
                const id = ++next;
                const timer = setTimeout(() => {
                    requests.delete(id);
                    reject(new Error(method + " timed out"));
                }, 5000);
                requests.set(id, {resolve, reject, timer});
                socket.send(JSON.stringify({id, method, params}));
            });
        },
        close() { socket.close(); },
    };
}

const html = '<!doctype html><meta charset="utf-8"><title>PokéHUB drawer fixture</title>' +
    '<style>i{display:inline-block;width:6px;height:6px}.modal.open{display:block}</style><div class="hud-player">' +
    '<button class="hud-trainer-name" data-act="trainer">Treinador de Teste</button>' +
    '<button data-act="liveBonus" data-lb-hud="twitch">Twitch<i class="hud-live-ok"></i><i class="hud-live-now"></i></button>' +
    '<button data-act="liveBonus" data-lb-hud="kick">Kick<i class="hud-live-ok"></i><i class="hud-live-now"></i></button></div>' +
    `<script>
    window.fixtureRefreshCatalog = function (enabled, count) {
        return fetch('/api/auth/live/links', {method:'POST', body:JSON.stringify({enabled, count})});
    };
    document.addEventListener('click', event => {
        const button = event.target.closest('button[data-lb-hud]');
        if (button) {
            const platform = button.dataset.lbHud;
            const host = platform === 'twitch' ? 'www.twitch.tv' : 'kick.com';
            const count = platform === 'twitch' ? 8 : 6;
            const modal = document.createElement('div');
            modal.className = 'modal open';
            modal.innerHTML = '<section data-win="liveBonus" data-lb="' + platform + '">' +
                '<div class="lb-sl-live">' + Array.from({length:count}, (_, i) =>
                    '<a class="lb-pc" href="https://' + host + '/fixture' + (i + 1) + '">Canal</a>').join('') +
                '</div><button data-fixture-close>Fechar</button></section>';
            document.body.append(modal);
        }
        if (event.target.matches('[data-fixture-close]')) event.target.closest('.modal').remove();
    });
    </script>`;
const offlineGameMarkup = '<div class="hud world-hud hf-pane hf-aw" style="position:fixed;inset:0;z-index:5">' +
    '<div class="scene" style="position:fixed;inset:0"><div class="hud-quick" style="position:fixed;left:16px;top:80px;display:flex;gap:12px;visibility:visible">' +
    '<button class="hunt on" data-act="hunt" title="Rota de Teste" style="width:140px;height:42px">Hunt ativa</button>' +
    '<button class="mart" data-act="shop" style="width:140px;height:42px">Poké Mart</button>' +
    '</div></div></div>';
const offlineGameHtml = html + offlineGameMarkup;
const readJson = async file => JSON.parse(await fs.readFile(file, "utf8"));
const quote = value => "'" + value.replaceAll("'", "'\"'\"'") + "'";

test("drawer saves Buying and Selling in an existing profile after an update", {timeout: 90000}, async () => {
    assert.ok(hub, "usage: node scripts/test-drawer-upgrade.cjs /path/to/pokeafk-hub");
    const bin = await fs.realpath(hub);
    const temp = await fs.mkdtemp(path.join(os.tmpdir(), "pokehub-drawer-upgrade-"));
    const state = path.join(temp, "automacao");
    const profile = path.join(temp, "chrome-app/conta-1");
    const installed = path.join(temp, "hub-update/extension");
    const statusFile = path.join(state, "conta-1-status.json");
    const controls = path.join(state, "identidades.json");
    const trainer = "Treinador de Teste";
    const prefs = path.join(profile, "Default/Preferences");
    const devtools = path.join(profile, "DevToolsActivePort");
    let browser;
    let server;
    let serveOfflineGameFixture = false;
    const sockets = [];

    // The test fixture must use the same mailbox lock and terminal-before-remove order as the host.
    function catalogFixture(operation, ticket) {
        const script = `
            const fs = require('node:fs');
            const path = require('node:path');
            const [dir, op, raw] = process.argv.slice(1);
            const ticket = JSON.parse(raw);
            const file = suffix => path.join(dir, 'conta-1-buscar-lives' + suffix + '.json');
            const write = (target, value) => {
                const tmp = target + '.' + process.pid + '.fixture';
                fs.writeFileSync(tmp, JSON.stringify(value), {mode:0o600});
                fs.renameSync(tmp, target);
            };
            if (op === 'request') {
                if (fs.existsSync(file('')) || fs.existsSync(file('-resultado'))) throw Error('mailbox occupied');
                write(file('-dono'), ticket);
                write(file(''), ticket);
            } else {
                const result = JSON.parse(fs.readFileSync(file('-resultado'), 'utf8'));
                if (result.id !== ticket.id || result.account !== ticket.account || result.session !== ticket.session)
                    throw Error('unexpected catalog result');
                write(file('-concluido'), ticket.id);
                fs.unlinkSync(file('-resultado'));
            }
        `;
        execFileSync('flock', ['-x', path.join(state, 'conta-1-buscar-lives.lock'),
            process.execPath, '-e', script, state, operation, JSON.stringify(ticket)], {timeout:5000});
    }

    async function closeBrowser() {
        if (!browser) return;
        if (browser.child.exitCode === null && browser.child.signalCode === null) {
            if (browser.connection) await browser.connection.send("Browser.close").catch(() => {});
            else browser.child.kill("SIGTERM");
            const closed = await Promise.race([browser.exit.then(() => true), wait(3000, false, {ref:false})]);
            if (!closed) browser.child.kill("SIGKILL");
            await browser.exit;
        }
        for (const socket of sockets.splice(0)) socket.close();
        browser = null;
    }

    async function startBrowser(port, spki) {
        await fs.rm(devtools, {force: true});
        const child = spawn(chromium, ["--headless", "--disable-gpu", "--disable-background-networking",
            "--no-first-run", "--no-default-browser-check", "--remote-debugging-port=0",
            "--no-proxy-server",
            "--user-data-dir=" + profile, "--window-size=900,650",
            "--load-extension=" + installed,
            "--ignore-certificate-errors-spki-list=" + spki,
            "--host-resolver-rules=MAP pokeafk.io 127.0.0.1:" + port + ", MAP * ~NOTFOUND",
            "about:blank"], {stdio: "ignore"});
        const exit = new Promise(resolve => { child.once("exit", resolve); child.once("error", resolve); });
        browser = {child, exit};
        const debugPort = await until(async () => Number((await fs.readFile(devtools, "utf8")).split("\n")[0]),
            "Chromium did not start");
        const local = "http://127.0.0.1:" + debugPort;
        const version = await fetch(local + "/json/version").then(r => r.json());
        const connection = await cdp(version.webSocketDebuggerUrl);
        sockets.push(connection);
        browser.connection = connection;
        const tabs = await fetch(local + "/json/list").then(r => r.json());
        const page = await cdp(tabs.find(tab => tab.type === "page").webSocketDebuggerUrl);
        sockets.push(page);
        await page.send("Emulation.setEmulatedMedia", {features:[{name:"prefers-reduced-motion",value:"reduce"}]});
        await page.send("Page.navigate", {url: origin + "/"});
        const root = await until(async () => {
            const {root} = await page.send("DOM.getDocument", {depth: -1, pierce: true});
            const elements = root.children?.find(node => node.nodeName === "HTML")?.children || [];
            for (const element of elements) {
                for (const shadow of element.shadowRoots || []) {
                    const found = await page.send("DOM.querySelector", {nodeId: shadow.nodeId, selector: "section#hub-restock"});
                    if (found.nodeId) return shadow.nodeId;
                }
            }
        }, "Drawer did not mount");
        const read = async (selector, body) => {
            const {nodeId} = await page.send("DOM.querySelector", {nodeId: root, selector});
            assert.ok(nodeId, selector);
            const node = await page.send("DOM.resolveNode", {nodeId});
            const result = await page.send("Runtime.callFunctionOn", {
                objectId: node.object.objectId, functionDeclaration: "function() {" + body + "}", returnByValue: true,
            });
            if (result.exceptionDetails) throw new Error(result.exceptionDetails.text);
            return result.result.value;
        };
        const click = async selector => {
            const [x, y] = await read(selector, "const r = this.getBoundingClientRect(); return [r.x+r.width/2,r.y+r.height/2]");
            await page.send("Input.dispatchMouseEvent", {type:"mousePressed", x, y, button:"left", clickCount:1});
            await page.send("Input.dispatchMouseEvent", {type:"mouseReleased", x, y, button:"left", clickCount:1});
        };
        return {page, read, click, local};
    }

    async function verifyDrawer(ui, quantity, loot, previousQuantity, previousLoot = true) {
        await until(async () => (await readJson(statusFile)).connected,
            "The native host did not receive the trainer identity");
        // The bridge may report connected before the drawer has applied its first layout.
        await until(() => ui.read("button.handle", `
            const r = this.getBoundingClientRect();
            return !this.disabled && r.width > 0 && r.height > 0 &&
                this.contains(this.getRootNode().elementFromPoint(r.x + r.width / 2, r.y + r.height / 2));
        `), "Drawer handle did not become clickable");
        await ui.click("button.handle");
        await until(() => ui.read("button.handle", "return this.getAttribute('aria-expanded') === 'true'"), "Drawer failed to open");
        await until(() => ui.read("section.drawer", "return this.classList.contains('open') && !this.classList.contains('building')"), "Drawer transition did not finish");
        await wait(230);
        if (previousQuantity !== undefined) {
            await until(() => ui.read("input[data-sale=loot]", "return this.checked === " + previousLoot),
                "Selling preference did not survive restart");
        }
        await ui.click("#tab-buy");
        await until(() => ui.read("#page-buy", "return !this.hidden"), "Buying did not open");
        const field = "[data-field=ball_target]";
        await until(() => ui.read(field, "return !this.disabled"), "Buying controls stayed disabled");
        if (previousQuantity !== undefined) {
            assert.equal(await ui.read(field, "return this.value"), String(previousQuantity));
        }
        await ui.click(field);
        await ui.page.send("Input.dispatchKeyEvent", {type:"keyDown", key:"a", code:"KeyA", modifiers:2, windowsVirtualKeyCode:65});
        await ui.page.send("Input.dispatchKeyEvent", {type:"keyUp", key:"a", code:"KeyA", modifiers:2, windowsVirtualKeyCode:65});
        await ui.page.send("Input.insertText", {text:String(quantity)});
        assert.equal(await ui.read(field, "return this.value"), String(quantity));
        await ui.click("#tab-buy");
        await until(async () => (await readJson(controls))["Treinador de Teste"]?.prefs?.ball_target === quantity,
            "Buying target did not persist");
        await until(() => ui.read("[data-field=ball_target]", "return this.value === '" + quantity + "'"),
            "Buying target did not update on screen");
        await ui.click("#tab-sell");
        await until(() => ui.read("#page-sell", "return !this.hidden"), "Selling did not open");
        await until(() => ui.read("input[data-sale=loot]", "return !this.disabled"), "Selling controls stayed disabled");
        if (await ui.read("input[data-sale=loot]", "return this.checked") !== loot) await ui.click("input[data-sale=loot]");
        await until(() => ui.read("input[data-sale=loot]", "return this.checked === " + loot), "Selling control did not update on screen");
        await until(async () => (await readJson(controls))["Treinador de Teste"]?.sales?.loot === loot,
            "Selling preference did not persist");
        assert.equal(await ui.read(".auto", "return this.getAttribute('aria-pressed')"), "false");
    }

    try {
        await fs.mkdir(path.join(profile, "NativeMessagingHosts"), {recursive:true});
        await fs.mkdir(state, {mode:0o700});
        const host = path.join(profile, "NativeMessagingHosts", "pokeafk-hub");
        await fs.writeFile(host, "#!/bin/sh\nexport POKEAFK_HUB_ACCOUNT=1 POKEAFK_HUB_AUTOMATION_DIR=" +
            quote(state) + "\nexec " + quote(bin) + ' "$@"\n', {mode:0o700});
        await fs.writeFile(path.join(profile, "NativeMessagingHosts/io.pokeafk.hub.json"), JSON.stringify({
            name:"io.pokeafk.hub", description:"Disposable drawer test", path:host, type:"stdio",
            allowed_origins:["chrome-extension://" + extensionId + "/"],
        }));
        const cert = path.join(temp, "cert.pem");
        const key = path.join(temp, "key.pem");
        execFileSync("openssl", ["req","-x509","-newkey","rsa:2048","-nodes","-days","1","-subj","/CN=pokeafk.io",
            "-keyout",key,"-out",cert], {stdio:"ignore"});
        const spki = createHash("sha256").update(new X509Certificate(await fs.readFile(cert)).publicKey
            .export({type:"spki",format:"der"})).digest("base64");
        server = https.createServer({key:await fs.readFile(key),cert:await fs.readFile(cert)}, async (request,response) => {
            if (request.url === "/api/auth/live/links") {
                let body = "";
                for await (const chunk of request) body += chunk;
                const { enabled, count } = JSON.parse(body);
                const partners = ["twitch", "kick"].flatMap(platform =>
                    Array.from({length: platform === "twitch" ? 8 : 6}, (_, i) => ({
                        platform, login: "fixture" + (i + 1), live: enabled, viewers: count + i,
                    })));
                response.writeHead(200, {"Content-Type":"application/json"}).end(JSON.stringify({
                    open: true, partners, links: [{ login: "private-fixture" }],
                }));
                return;
            }
            response.writeHead(200, {"Content-Type":"text/html; charset=utf-8"})
                .end(serveOfflineGameFixture ? offlineGameHtml : html);
        });
        server.listen(0, "127.0.0.1");
        await once(server, "listening");
        const port = server.address().port;
        await fs.mkdir(path.dirname(installed));
        const previousVersion = previous ? (await readJson(path.join(previous, "manifest.json"))).version : null;
        if (previous) {
            await fs.cp(previous, installed, {recursive:true});
            console.log("Predecessor extension from exact installed package:", previousVersion);
        } else {
            const archive = execFileSync("git", ["archive", legacyRevision, "extension"], {
                cwd: path.join(__dirname, ".."), maxBuffer: 8 * 1024 * 1024,
            });
            execFileSync("tar", ["-xf", "-", "-C", path.dirname(installed)], {input:archive});
        }
        // The previous extension still uses the current host, so give this disposable identity a provisional proof.
        await fs.writeFile(controls, JSON.stringify({[trainer]:{sale_completed:true}}), {mode:0o600});
        const oldUi = await startBrowser(port, spki);
        await verifyDrawer(oldUi, 10, true);
        if (previousVersion === "0.2.39") {
            await oldUi.click("button.handle");
            await until(() => oldUi.read("button.handle", "return this.getAttribute('aria-expanded') === 'false'"), "Old drawer did not close");
            const refreshed = await oldUi.page.send("Runtime.evaluate", { expression:"fixtureRefreshCatalog(true,1200).then(r => r.ok)", returnByValue:true, awaitPromise:true });
            assert.equal(refreshed.result.value, true);
            const oldStatus = await readJson(statusFile);
            const oldTicket = {id:"old-catalog-fixture", account:1, session:oldStatus.session,
                document_href:oldStatus.document_href, document_token:oldStatus.document_token,
                expires:Math.floor(Date.now()/1000)+40};
            catalogFixture("request", oldTicket);
            const oldCatalog = await until(async () => readJson(path.join(state, "conta-1-buscar-lives-resultado.json")), "Old catalog did not finish");
            assert.equal(oldCatalog.status, "failed", "an old extension cannot prove observation freshness");
            assert.deepEqual(oldCatalog.twitch, []);
            assert.deepEqual(oldCatalog.kick, []);
            catalogFixture("consume", oldTicket);
            console.log("Old extension catalog fails closed without observation timestamps.");
        }
        await closeBrowser();
        const previousControls = await readJson(controls);
        assert.equal(previousControls[trainer]?.sale_completed, true,
            "The current host did not preserve the disposable previous-sale proof");
        assert.equal(previousControls[trainer]?.prefs?.ball_target, 10,
            "The previous extension's purchase preference was not persisted");
        delete previousControls[trainer].sale_completed;
        await fs.writeFile(controls, JSON.stringify(previousControls), {mode:0o600});
        assert.equal((await readJson(controls))[trainer]?.sale_completed, undefined,
            "The provisional proof must be removed before testing the upgraded extension");
        console.log("Previous extension saved both preferences.");

        const pref = await readJson(prefs);
        assert.equal(pref.extensions.settings[extensionId].path, installed);
        const old = installed + "-before";
        const next = installed + "-next";
        await fs.rename(installed, old);
        await fs.cp(extension, next, {recursive:true});
        await fs.rename(next, installed);
        await fs.rm(statusFile, {force:true});
        const verifyCapture = process.env.POKEHUB_TEST_WINDOW_CAPTURE === "1";
        const capture = action => JSON.parse(execFileSync(bin, ["--capture-windows", action, "1"], {
            env: {...process.env, POKEAFK_HUB_STATE: temp}, encoding:"utf8", timeout:5000,
        }));
        const run = verifyCapture ? capture("start") : null;
        let ui = await startBrowser(port, spki);
        await until(async () => (await readJson(statusFile)).connected,
            "The upgraded native host did not receive the trainer identity");
        await until(() => ui.read("button.handle", `
            const r = this.getBoundingClientRect();
            return !this.disabled && r.width > 0 && r.height > 0 &&
                this.contains(this.getRootNode().elementFromPoint(r.x + r.width / 2, r.y + r.height / 2));
        `), "Upgraded drawer handle did not become clickable");
        await ui.click("button.handle");
        await until(() => ui.read("button.handle", "return this.getAttribute('aria-expanded') === 'true'"),
            "Upgraded drawer failed to open");
        await until(() => ui.read("section.drawer", "return this.classList.contains('open') && !this.classList.contains('building')"),
            "Upgraded drawer transition did not finish");
        await wait(230);
        await ui.click("#tab-buy");
        await until(() => ui.read("#page-buy", "return !this.hidden"), "Buying did not open before the sale");
        const purchaseField = "[data-field=ball_target]";
        await until(() => ui.read(purchaseField, "return this.disabled"),
            "Purchase editing was enabled before the first confirmed sale");
        assert.equal(await ui.read(purchaseField, "return this.value"), "10",
            "The previous extension's purchase preference should remain visible while locked");
        const controlsBeforeSale = await readJson(controls);
        assert.ok(controlsBeforeSale[trainer], "The previous extension did not persist the synthetic trainer");
        assert.equal(controlsBeforeSale[trainer].prefs?.ball_target, 10,
            "The synthetic trainer's previous purchase preference was not persisted");
        assert.notEqual(controlsBeforeSale[trainer]?.sale_completed, true,
            "The synthetic trainer must not already have a confirmed sale");
        await closeBrowser();
        // Seed proof only in the disposable identity file used by this synthetic test.
        controlsBeforeSale[trainer] = {...controlsBeforeSale[trainer], sale_completed:true};
        await fs.writeFile(controls, JSON.stringify(controlsBeforeSale), {mode:0o600});
        assert.equal((await readJson(controls))[trainer]?.sale_completed, true,
            "Synthetic sale proof must belong to the exact fixture identity");
        await fs.rm(statusFile, {force:true});
        ui = await startBrowser(port, spki);
        await verifyDrawer(ui, 100, false, 10);
        assert.equal(await ui.read("input[data-sale=loot]", "return this.checked"), false);
        const workerTarget = await until(async () => (await fetch(ui.local + "/json/list").then(r => r.json()))
            .find(target => target.type === "service_worker" && target.url.startsWith("chrome-extension://" + extensionId + "/")),
            "extension worker did not start");
        const worker = await cdp(workerTarget.webSocketDebuggerUrl);
        sockets.push(worker);
        // Observe the initial document before deliberately invalidating the worker's identity.
        const journal = async () => (await fs.readFile(run.file, "utf8")).trim().split("\n").map(line => JSON.parse(line));
        if (run) {
            await until(async () => (await journal()).some(row => row.events?.some(event => event.event === "document_start")),
                "The installed MV3 observer did not reach the native recorder", 22000);
        }
        const previousSession = (await readJson(statusFile)).session;
        const restoredDocument = await worker.send("Runtime.evaluate", {
            expression: `(async () => {
                const tab = await uniqueGameTab();
                const before = await currentDocumentId(tab);
                const tabHasDocumentId = Object.hasOwn(await chrome.tabs.get(tab.id), "documentId");
                documentSessions.clear();
                clearIdentity();
                await prepareExistingTab();
                const restored = documentSessions.get(tab.id);
                return { tabHasDocumentId, before, restored: restored?.documentId ?? null };
            })()`, returnByValue: true, awaitPromise: true,
        });
        assert.equal(restoredDocument.result.value.tabHasDocumentId, false);
        assert.ok(restoredDocument.result.value.before);
        assert.equal(restoredDocument.result.value.restored, restoredDocument.result.value.before,
            "worker state recovery must preserve the real document identity");
        await until(async () => {
            const current = await readJson(statusFile);
            return current.connected === true && current.session !== previousSession && current.document_token;
        }, "Native host did not reconnect after worker state recovery");
        const request = {id: 123, character: "Treinador de Teste", request: {
            action: "live_discovery", origin, step: "catalog", scan_id: "fixture-1",
            document_href: origin + "/", document_token: "fixture-document",
        }};
        const validation = await worker.send("Runtime.evaluate", {
            expression: "validRequestEnvelope(" + JSON.stringify(request) + ")", returnByValue: true,
        });
        assert.equal(validation.result.value, true, "upgraded worker must accept live catalog requests");
        await ui.click("button.handle");
        await until(() => ui.read("button.handle", "return this.getAttribute('aria-expanded') === 'false'"),
            "Drawer failed to close before catalog capture");
        const evaluate = async expression => (await ui.page.send("Runtime.evaluate", {
            expression, returnByValue: true, awaitPromise: true,
        })).result.value;
        assert.equal(await evaluate("fixtureRefreshCatalog(true, 1200).then(r => r.ok)"), true);
        const source = await until(() => evaluate("document.documentElement.getAttribute('data-pokehub-live-catalog')"),
            "Game response was not observed from document_start");
        assert.ok(!source.includes("private-fixture"), "linked account data must never enter the catalog");
        assert.equal(await evaluate("document.querySelector('[data-win=liveBonus]') === null"), true);
        const status = await readJson(statusFile);
        const ticket = {id: "feedv1-catalog-fixture-1", account: 1, session: status.session,
            document_href: status.document_href, document_token: status.document_token,
            expires: Math.floor(Date.now() / 1000) + 40};
        catalogFixture("request", ticket);
        const catalog = await until(async () => readJson(path.join(state, "conta-1-buscar-lives-resultado.json")),
            "Catalog request did not complete after upgrade");
        assert.equal(catalog.status, "complete", `catalog sizes: twitch=${catalog.twitch.length}, kick=${catalog.kick.length}`);
        assert.deepEqual(catalog.twitch, Array.from({length:8}, (_, i) => `https://www.twitch.tv/fixture${i + 1}`));
        assert.deepEqual(catalog.kick, Array.from({length:6}, (_, i) => `https://kick.com/fixture${i + 1}`));
        assert.equal(catalog.viewers["https://www.twitch.tv/fixture1"], 1200);
        assert.equal(catalog.viewers["https://kick.com/fixture6"], 1205);
        const feedAt = JSON.parse(source).at;
        assert.deepEqual(catalog.platform_captured_at, {twitch: feedAt, kick: feedAt, feed: feedAt});
        catalogFixture("consume", ticket);
        const target = await browser.connection.send("Target.getTargets");
        const entry = (await readJson(path.join(extension, "manifest.json"))).background.service_worker;
        assert.ok(target.targetInfos.some(info => info.type === "service_worker" &&
            info.url === "chrome-extension://" + extensionId + "/" + entry), "upgraded worker entry did not start");
        await until(async () => (await readJson(statusFile)).live?.twitch === "eligible", "new worker did not forward Lives HUD");
        if (process.env.POKEHUB_DRAWER_SCREENSHOT) {
            const {data} = await ui.page.send("Page.captureScreenshot", {format:"png"});
            await fs.writeFile(process.env.POKEHUB_DRAWER_SCREENSHOT, Buffer.from(data, "base64"));
        }
        if (run) {
            const overlays = async () => (await journal()).flatMap(row => row.events || []).filter(row => row.event === "overlay");
            assert.equal(run.deadline_ms - run.start_ms, 86400000);
            await evaluate(`(() => {
                document.body.insertAdjacentHTML("beforeend",
                    '<div class=hud-quick style="position:fixed;left:120px;top:70px"><button class=mart data-act=shop>Mart</button></div>' +
                    '<div class=hud-topbar style="position:fixed;left:480px;top:70px"><button data-act=pc>PC</button></div>' +
                    '<aside id=moltres-call style="position:fixed;left:60px;top:40px;width:280px;height:180px;z-index:30000;background:orange">' +
                    '<div class=mc-head><button title="Fixture-secret-name" class=mc-x aria-label=Fechar style="position:absolute;right:4px;top:4px">×</button></div>' +
                    '<p>Fixture-secret-message</p></aside>' +
                    '<aside class=social-toasts style="position:fixed;right:16px;bottom:32px;z-index:30000"><article class="st-card st-shiny">' +
                    '<button data-st-close>Fechar</button>Fixture-secret-social</article></aside>' +
                    '<aside id=dynamic-fixture style="position:fixed;right:20px;top:200px;width:100px;height:60px;z-index:22000"><button aria-label=Cancelar></button></aside>');
                window.captureFixtureClicks = 0;
                for (const el of document.querySelectorAll("#moltres-call button, aside.social-toasts button, #dynamic-fixture button"))
                    el.onclick = () => window.captureFixtureClicks++;
            })()`);
            const invasion = await until(async () => (await overlays()).find(row => row.kind === "invasion" && row.phase === "open"),
                "Invasion wasn't recorded");
            assert.ok(invasion.controls.some(button => button.action === "close" && button.enabled && button.exposed &&
                button.rect[0] > invasion.rect[0]));
            assert.deepEqual(invasion.covers, [{target:"mart", points:9, tested:9}]);
            await until(async () => (await journal()).some(row => row.photo &&
                ["queued", "queue_full", "frame_unavailable"].includes(row.photo.state)),
                "Overlay openings did not reach the native photo path");
            await until(async () => (await journal()).some(row => row.event === "photo" && row.reason && !row.file),
                "Outside the Hub compositor an attempted photo must leave an explicit, safe failure");

            await until(async () => (await overlays()).some(row => row.kind === "shiny" && !row.covers.length),
                "The unobstructing Shiny notice wasn't recorded");
            await until(async () => (await overlays()).some(row => row.kind === "floating" &&
                row.controls.some(control => control.action === "cancel")), "An unknown floating window wasn't recorded");
            await evaluate(`(() => {
                const card = document.querySelector("aside.social-toasts article.st-card");
                card.className = "st-card is-shiny is-big";
                const rect = card.getBoundingClientRect();
                const hunt = document.createElement("button");
                hunt.className = "hunt back";
                hunt.dataset.act = "hunt";
                hunt.textContent = "Hunt";
                Object.assign(hunt.style, {
                    position:"fixed", left:rect.left + "px", top:rect.top + "px",
                    width:rect.width + "px", height:rect.height + "px", zIndex:20000
                });
                hunt.onclick = () => window.captureFixtureClicks++;
                document.querySelector(".hud-quick").append(hunt);
            })()`);
            await until(async () => (await overlays()).some(row => row.kind === "shiny" &&
                row.covers.some(item => item.target === "hunt_return" && item.points === 9 && item.tested === 9)),
                "The current Shiny card did not register its obstruction of the Hunt return");
            assert.equal(await evaluate("window.captureFixtureClicks"), 0);
            await evaluate("document.querySelector('#moltres-call').hidden = true; document.querySelector('aside.social-toasts').remove()");
            await until(async () => {
                const events = await overlays();
                return events.some(row => row.kind === "invasion" && row.phase === "close" && row.key === invasion.key)
                    && events.some(row => row.kind === "shiny" && row.phase === "close");
            }, "The observer did not record CSS hiding and DOM removal");
            await ui.page.send("Page.reload");
            await until(async () => (await journal()).some(row => row.document === 2 &&
                row.coverage_gap?.reason === "document_changed" &&
                row.events?.some(event => event.event === "document_start")),
                "The observer did not resume on a replacement document", 22000);
            assert.equal(capture("status").deadline_ms, run.deadline_ms);
            assert.equal(capture("stop").active, false);
            assert.doesNotMatch(await fs.readFile(run.file, "utf8"), /Fixture-secret|Treinador de Teste/);
            assert.equal((await journal()).at(-1).reason, "stopped");
            assert.equal((await fs.stat(run.file)).mode & 0o777, 0o600);
            console.log("Window capture passed with the real extension, native bridge, reload and private JSONL.");
        }
        if (process.env.POKEHUB_TEST_OFFLINE === "1") {
            const offlineAuto = path.join(state, "offline-auto.json");
            const savedControls = await fs.readFile(controls);
            let savedOfflineAuto = null;
            try { savedOfflineAuto = await fs.readFile(offlineAuto); }
            catch (error) { if (error.code !== "ENOENT") throw error; }
            const writeFixtureJson = async (file, value) => {
                const temporary = file + "." + process.pid + ".fixture";
                await fs.writeFile(temporary, JSON.stringify(value), {mode:0o600});
                await fs.rename(temporary, file);
            };
            const evaluatePage = async expression => {
                const result = await ui.page.send("Runtime.evaluate", {
                    expression, returnByValue:true, awaitPromise:true,
                });
                if (result.exceptionDetails) throw new Error(result.exceptionDetails.text);
                return result.result.value;
            };
            const pageTarget = async () => (await fetch(ui.local + "/json/list").then(response => response.json()))
                .find(target => target.type === "page");
            const offlineUrl = new RegExp("^chrome-extension://" + extensionId + "/offline\\.html#[0-9a-f]{32}/7$");
            const setAway = (away, visit) => writeFixtureJson(offlineAuto, {
                enabled:[true,false,false,false], away, visit,
            });

            try {
                await ui.page.send("Page.navigate", {url:"about:blank"});
                await until(async () => await evaluatePage("location.href === 'about:blank'"),
                    "The disposable game tab did not reset");
                await ui.page.send("Page.navigate", {url:origin + "/#play"});
                await until(async () => await evaluatePage("location.href === " + JSON.stringify(origin + "/#play")
                    + " && document.readyState === 'complete'"), "The fresh game fixture did not load");
                await evaluatePage("document.body.insertAdjacentHTML('beforeend', " + JSON.stringify(offlineGameMarkup) + ")");
                assert.equal(await evaluatePage(`document.querySelectorAll(".hud-quick button.hunt.on[data-act='hunt']").length === 1
                    && document.querySelector(".hud-quick button.hunt.on[data-act='hunt']").getClientRects().length > 0
                    && document.querySelectorAll(".modal.open,[aria-modal='true'],dialog[open]").length === 0`), true,
                    "The fixture must expose one visible active Hunt without blocking UI");
                let firstStatus = await until(async () => {
                    const current = await readJson(statusFile);
                    return current.connected && current.character === trainer && current.document_token ? current : null;
                }, "The native host did not identify the fresh Hunt fixture");
                const gameTarget = await pageTarget();
                assert.equal(gameTarget?.url, origin + "/#play");

                // A closed panel needs a real visit. A user's dialog must never be reused or closed.
                const installMechanicsFixture = async ({playerDialog = false} = {}) => evaluatePage(`(() => {
                    const launcher = document.createElement("button");
                    launcher.className = "ha-launch mc-launch";
                    launcher.innerText = "MECÂNICAS";
                    document.body.append(launcher);
                    window.visits = [];
                    launcher.onclick = () => {
                        visits.push("open");
                        const modal = document.createElement("div");
                        modal.className = "modal";
                        modal.innerHTML = '<div class="mechanics-frame"><div class="sheet win" data-win="mechanics" role="dialog">' +
                            '<div class="band"><button class="close" aria-label="Fechar">X</button></div>' +
                            '<div class="body"><button class="mc-rail-i" data-mc-go="boosts">Boosts</button></div></div></div>';
                        modal.querySelector(".close").onclick = () => { visits.push("close"); modal.remove(); };
                        modal.querySelector("[data-mc-go]").onclick = () => {
                            visits.push("boosts");
                            modal.querySelector(".body").innerHTML = '<div class="mc-mults">' +
                                ["XP de treinador","XP de Pokémon","Drop nas hunts","Captura","Shiny"].map((label,i) =>
                                    '<div class="mc-mult"><small>' + label + '</small><b>×1.' + (i+1) +
                                    '</b><span class="mc-mult-sum">Teste</span></div>').join("") + '</div>';
                        };
                        queueMicrotask(() => requestAnimationFrame(() => {
                            document.body.append(modal);
                            if (window.blockMechanicsDuringOpen) {
                                const blocker = document.createElement("section");
                                blocker.className = "hud-auto-panel open";
                                blocker.dataset.fixture = "mechanics-blocker";
                                blocker.textContent = "Auto";
                                document.body.append(blocker);
                            }
                            requestAnimationFrame(() => modal.classList.add("open"));
                        }));
                    };
                    ${playerDialog ? 'document.body.insertAdjacentHTML("beforeend", \'<dialog open>Janela do jogador</dialog>\');' : ""}
                })()`);
                await installMechanicsFixture({playerDialog:true});
                await wait(5200);
                assert.deepEqual(await evaluatePage("[visits.length, !!document.querySelector('dialog[open]')]"), [0, true]);
                await evaluatePage(`document.querySelector('dialog').outerHTML = '<section class="hud-auto-panel open">Auto</section>'`);
                await wait(5200);
                assert.deepEqual(await evaluatePage("[visits.length, !!document.querySelector('.hud-auto-panel.open')]"), [0, true],
                    "Mechanics must not close the player's Auto panel");
                if (process.env.POKEHUB_TEST_DEV_DIAGNOSTICS === "1") {
                    const log = await fs.readFile(path.join(state, "atividade", "eventos.jsonl"), "utf8");
                    assert.match(log, /"event":"summary_effects_panel"/);
                    assert.match(log, /"event":"summary_effects_settings"/);
                }
                await evaluatePage("window.blockMechanicsDuringOpen = true; document.querySelector('.hud-auto-panel').remove()");
                await until(() => evaluatePage(`visits.length === 1 && document.querySelector('.modal.open')
                    && document.querySelector('.hud-auto-panel[data-fixture="mechanics-blocker"]')`),
                    "A delayed Mechanics mount did not retain the new Auto blocker");
                await wait(350);
                assert.deepEqual(await evaluatePage(`[visits, !!document.querySelector('.modal.open [data-win="mechanics"]'),
                    !!document.querySelector('.hud-auto-panel[data-fixture="mechanics-blocker"]')]`), [["open"], true, true],
                    "A blocker appearing during the delayed mount must prevent both tab clicks and closing");
                if (process.env.POKEHUB_TEST_DEV_DIAGNOSTICS === "1") {
                    const log = await fs.readFile(path.join(state, "atividade", "eventos.jsonl"), "utf8");
                    assert.doesNotMatch(log, /"event":"summary_effects_mechanics_unavailable"/);
                }
                const blockedStatus = await readJson(statusFile);
                await evaluatePage("document.querySelector('.modal').remove(); document.querySelector('.hud-auto-panel[data-fixture=mechanics-blocker]').remove()");
                await ui.page.send("Page.navigate", {url:"about:blank"});
                await until(async () => await evaluatePage("location.href === 'about:blank'"),
                    "The disposable game tab did not reset after the delayed blocker check");
                await ui.page.send("Page.navigate", {url:origin + "/#play"});
                await until(async () => await evaluatePage("location.href === " + JSON.stringify(origin + "/#play")
                    + " && document.readyState === 'complete'"), "The fresh game fixture did not reload");
                await evaluatePage("document.body.insertAdjacentHTML('beforeend', " + JSON.stringify(offlineGameMarkup) + ")");
                firstStatus = await until(async () => {
                    const current = await readJson(statusFile);
                    return current.connected && current.character === trainer && current.document_token
                        && current.document_token !== blockedStatus.document_token ? current : null;
                }, "The native host did not identify the reloaded Hunt fixture");
                assert.equal((await pageTarget())?.id, gameTarget.id, "The mechanics retry must keep the same game tab");
                await installMechanicsFixture();
                const refreshed = await until(async () => {
                    const sample = await readJson(path.join(state, "resumo-1-jogo.json"));
                    return sample.effects?.length === 5 && sample;
                }, "Closed Mechanics did not supply all five effects to the native summary", 12000);
                assert.deepEqual(refreshed.effects.map(effect => effect.value), ["×1.1","×1.2","×1.3","×1.4","×1.5"]);
                assert.deepEqual(await evaluatePage("visits"), ["open","boosts","close"]);
                assert.equal(await evaluatePage("document.querySelector('.modal.open') === null"), true);
                console.log("Closed Mechanics supplied five current values without disturbing an existing dialog.");
                await setAway(true, 1);
                const firstOffline = await until(async () => {
                    const target = await pageTarget();
                    const current = await readJson(statusFile);
                    return target?.url?.match(offlineUrl) && current.connected === false
                        ? {target, status:current} : null;
                }, "Leaving the game did not disconnect into the offline card", 18000);
                assert.equal(firstOffline.target.id, gameTarget.id, "Offline must replace the game in the same tab");
                assert.match(await evaluatePage("document.body.innerText"), /Voltar ao jogo/);

                serveOfflineGameFixture = true;
                const button = await evaluatePage(`(() => {
                    const element = [...document.querySelectorAll("button")]
                        .find(candidate => candidate.textContent.trim() === "Voltar ao jogo");
                    if (!element) return null;
                    const rect = element.getBoundingClientRect();
                    return rect.width > 0 && rect.height > 0 ? [rect.x + rect.width / 2, rect.y + rect.height / 2] : null;
                })()`);
                assert.ok(button, "The offline card must expose a visible Voltar ao jogo button");
                await ui.page.send("Input.dispatchMouseEvent", {type:"mousePressed", x:button[0], y:button[1], button:"left", clickCount:1});
                await ui.page.send("Input.dispatchMouseEvent", {type:"mouseReleased", x:button[0], y:button[1], button:"left", clickCount:1});
                const manualWake = await until(async () => {
                    const target = await pageTarget();
                    const current = await readJson(statusFile);
                    return target?.id === gameTarget.id && target.url === origin + "/#play"
                        && current.connected && current.character === trainer
                        && current.document_token && current.document_token !== firstStatus.document_token
                        ? {target, status:current} : null;
                }, "Voltar ao jogo did not reconnect the same character with fresh status", 18000);
                await wait(900);
                const stayedOnline = await readJson(statusFile);
                assert.equal(stayedOnline.connected, true, "A manual wake must stay online while away remains true");
                assert.equal(stayedOnline.character, trainer);
                assert.equal(stayedOnline.document_token, manualWake.status.document_token);

                await setAway(false, 2);
                await wait(600);
                await setAway(true, 2);
                const secondOffline = await until(async () => {
                    const target = await pageTarget();
                    const current = await readJson(statusFile);
                    return target?.url?.match(offlineUrl) && current.connected === false
                        ? {target, status:current} : null;
                }, "The next away visit did not return to the offline card", 18000);
                assert.equal(secondOffline.target.id, gameTarget.id, "The second offline transition must reuse the same tab");
                assert.match(await evaluatePage("document.body.innerText"), /Voltar ao jogo/);

                const control = JSON.parse(savedControls.toString("utf8"));
                control[trainer] = {...(control[trainer] || {}), enabled:true,
                    purchase_due:Math.floor(Date.now() / 1000) - 5};
                await writeFixtureJson(controls, control);
                const autoWake = await until(async () => {
                    const target = await pageTarget();
                    const current = await readJson(statusFile);
                    return target?.id === gameTarget.id && target.url === origin + "/#play"
                        && current.connected && current.character === trainer
                        && current.document_token && current.document_token !== manualWake.status.document_token
                        ? {target, status:current} : null;
                }, "An expired enabled purchase did not wake the same game character", 22000);
                assert.ok(autoWake.status.session, "The automatic wake must publish a fresh native session");
                console.log("Offline account disconnected, manual wake stayed online, and an expired purchase woke the synthetic game.");
            } finally {
                // Stop the synthetic wake before restoring the settings used by the mixed-version test.
                await closeBrowser();
                serveOfflineGameFixture = false;
                await fs.writeFile(controls, savedControls, {mode:0o600});
                if (savedOfflineAuto) await fs.writeFile(offlineAuto, savedOfflineAuto, {mode:0o600});
                else await fs.rm(offlineAuto, {force:true});
            }
        }
        await closeBrowser();
        // Exercise the mixed version separately, even when Chromium discarded its old cache.
        const manifestPath = path.join(installed, "manifest.json");
        const manifest = await readJson(manifestPath);
        const legacyEntry = (await readJson(path.join(old, "manifest.json"))).background.service_worker;
        const legacyWorker = await fs.readFile(path.join(old, "worker.js"), "utf8");
        const legacySupportsLiveHud = /liveHud:\s*true/u.test(legacyWorker);
        manifest.background.service_worker = legacyEntry;
        await fs.writeFile(manifestPath, JSON.stringify(manifest));
        await fs.copyFile(path.join(old, legacyEntry), path.join(installed, legacyEntry));
        await fs.rm(statusFile, {force:true});
        const mixed = await startBrowser(port, spki);
        await verifyDrawer(mixed, 10, true, 100, false);
        const expectedLive = legacySupportsLiveHud ? "eligible" : "unknown";
        await until(async () => (await readJson(statusFile)).live?.twitch === expectedLive,
            "mixed worker did not report the expected Lives HUD state");
    } finally {
        await closeBrowser();
        if (server) server.close();
        if (process.env.POKEHUB_DRAWER_KEEP_FIXTURE) console.log("Fixture:",temp);
        else await fs.rm(temp, {recursive:true,force:true});
    }
});
