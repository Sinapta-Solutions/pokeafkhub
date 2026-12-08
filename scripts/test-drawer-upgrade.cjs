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

async function until(probe, description) {
    const deadline = Date.now() + 8000;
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
    '<style>i{display:inline-block;width:6px;height:6px}</style><div class="hud-player">' +
    '<button class="hud-trainer-name" data-act="trainer">Treinador de Teste</button>' +
    '<button data-act="liveBonus" data-lb-hud="twitch">Twitch<i class="hud-live-ok"></i><i class="hud-live-now"></i></button></div>';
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
    const prefs = path.join(profile, "Default/Preferences");
    const devtools = path.join(profile, "DevToolsActivePort");
    let browser;
    let server;
    const sockets = [];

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
        return {page, read, click};
    }

    async function verifyDrawer(ui, quantity, loot, previousQuantity, previousLoot = true) {
        await until(async () => (await readJson(statusFile)).connected,
            "The native host did not receive the trainer identity");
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
        server = https.createServer({key:await fs.readFile(key),cert:await fs.readFile(cert)}, (_,response) => {
            response.writeHead(200, {"Content-Type":"text/html; charset=utf-8"}).end(html);
        });
        server.listen(0, "127.0.0.1");
        await once(server, "listening");
        const port = server.address().port;
        await fs.mkdir(path.dirname(installed));
        if (previous) {
            await fs.cp(previous, installed, {recursive:true});
        } else {
            const archive = execFileSync("git", ["archive", legacyRevision, "extension"], {
                cwd: path.join(__dirname, ".."), maxBuffer: 8 * 1024 * 1024,
            });
            execFileSync("tar", ["-xf", "-", "-C", path.dirname(installed)], {input:archive});
        }
        await verifyDrawer(await startBrowser(port, spki), 10, true);
        await closeBrowser();
        console.log("Previous extension saved both preferences.");

        const pref = await readJson(prefs);
        assert.equal(pref.extensions.settings[extensionId].path, installed);
        const old = installed + "-before";
        const next = installed + "-next";
        await fs.rename(installed, old);
        await fs.cp(extension, next, {recursive:true});
        await fs.rename(next, installed);
        await fs.rm(statusFile, {force:true});
        const ui = await startBrowser(port, spki);
        await verifyDrawer(ui, 100, false, 10);
        assert.equal(await ui.read("input[data-sale=loot]", "return this.checked"), false);
        const target = await browser.connection.send("Target.getTargets");
        const entry = (await readJson(path.join(extension, "manifest.json"))).background.service_worker;
        assert.ok(target.targetInfos.some(info => info.type === "service_worker" &&
            info.url === "chrome-extension://" + extensionId + "/" + entry), "upgraded worker entry did not start");
        await until(async () => (await readJson(statusFile)).live?.twitch === "eligible", "new worker did not forward Lives HUD");
        if (process.env.POKEHUB_DRAWER_SCREENSHOT) {
            const {data} = await ui.page.send("Page.captureScreenshot", {format:"png"});
            await fs.writeFile(process.env.POKEHUB_DRAWER_SCREENSHOT, Buffer.from(data, "base64"));
        }
        await closeBrowser();
        // Exercise the mixed version separately, even when Chromium discarded its old cache.
        const manifestPath = path.join(installed, "manifest.json");
        const manifest = await readJson(manifestPath);
        const legacyEntry = (await readJson(path.join(old, "manifest.json"))).background.service_worker;
        manifest.background.service_worker = legacyEntry;
        await fs.writeFile(manifestPath, JSON.stringify(manifest));
        await fs.copyFile(path.join(old, legacyEntry), path.join(installed, legacyEntry));
        await fs.rm(statusFile, {force:true});
        const mixed = await startBrowser(port, spki);
        await verifyDrawer(mixed, 10, true, 100, false);
        assert.equal((await readJson(statusFile)).live?.twitch, "unknown");
    } finally {
        await closeBrowser();
        if (server) server.close();
        if (process.env.POKEHUB_DRAWER_KEEP_FIXTURE) console.log("Fixture:",temp);
        else await fs.rm(temp, {recursive:true,force:true});
    }
});
