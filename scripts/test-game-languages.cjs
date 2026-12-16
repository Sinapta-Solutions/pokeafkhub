"use strict";

const assert = require("node:assert/strict");
const { spawnSync } = require("node:child_process");
const fs = require("node:fs");
const { tmpdir } = require("node:os");
const path = require("node:path");
const { pathToFileURL } = require("node:url");
const test = require("node:test");

const source = file => fs.readFileSync(path.join(__dirname, "../extension", file), "utf8");

test("seven game languages in a disposable Chromium document", () => {
    const tmp = fs.mkdtempSync(path.join(tmpdir(), "pokehub-locales-"));
    try {
        const html = path.join(tmp, "fixture.html");
        const fixture = fs.readFileSync(path.join(__dirname, "game-languages.fixture.js"), "utf8");
        const mockChrome = `
            const messages = [], pulses = new Map();
            let receive;
            const chrome = { runtime: { id: "fake", getURL: file => "mock://" + file,
                getManifest: () => ({background:{service_worker:"worker.js"}}),
                sendMessage: async message => { messages.push(message); return { ok: true }; },
                onMessage: { addListener: callback => { receive = callback; } } } };
            window.setInterval = (callback, delay) => { pulses.set(delay, callback); };
        `;
        // file: has an opaque origin. The fixture keeps the real script's document and account validation.
        const content = source("content.js").replace('"https://pokeafk.io"', "location.origin")
            // The disposable page supplies the same proof object as Chromium's pointer callback.
            .replace('if (!input.isTrusted) return;', 'if (!input.isTrusted && !input.fixtureMouse) return;');
        fs.writeFileSync(html, `<!doctype html><meta charset="utf-8"><main></main><pre></pre>
            <script>${mockChrome}</script><script>${source("shop.js")}</script><script>${source("sales.js")}</script>
            <script>${source("live-discovery.js")}</script>
            <script>${content}</script><script>${fixture}</script>`);
        const result = spawnSync(process.env.POKEHUB_TEST_CHROMIUM || "chromium", [
            "--headless", "--disable-gpu", "--disable-background-networking",
            "--host-resolver-rules=MAP * ~NOTFOUND", "--no-first-run", "--no-default-browser-check",
            `--user-data-dir=${path.join(tmp, "profile")}`,
            "--virtual-time-budget=1800000", "--dump-dom", pathToFileURL(html).href,
        ], { encoding: "utf8", timeout: 45000, maxBuffer: 8 * 1024 * 1024 });
        assert.ifError(result.error);
        assert.equal(result.status, 0, result.stderr);
        const report = result.stdout.match(/<pre[^>]*>[\s\S]*?<\/pre>/)?.[0];
        assert.match(report || "", /data-status="pass"/, report || result.stderr);
        console.log(report.replace(/<\/?pre[^>]*>/g, "").trim());
    } finally {
        fs.rmSync(tmp, { recursive: true, force: true });
    }
});

test("a new game document preserves safe market deferral", () => {
    const tmp = fs.mkdtempSync(path.join(tmpdir(), "pokehub-reconnect-"));
    try {
        const html = path.join(tmp, "fixture.html");
        const fixture = fs.readFileSync(path.join(__dirname, "market-reconnect.fixture.js"), "utf8");
        const mockChrome = `const messages = []; let receive;
            const chrome = {runtime:{id:"fake", getURL:file=>"mock://"+file,
                getManifest:()=>({background:{service_worker:"worker.js"}}),
                sendMessage:async message=>{messages.push(message);return {ok:true}},
                onMessage:{addListener:callback=>{receive=callback}}}};
            window.setInterval=()=>0;`;
        const content = source("content.js").replace('"https://pokeafk.io"', "location.origin");
        fs.writeFileSync(html, `<!doctype html><meta charset="utf-8"><main></main><pre></pre>
            <script>${mockChrome}</script><script>${source("shop.js")}</script><script>${source("sales.js")}</script>
            <script>${content}</script><script>${fixture}</script>`);
        const result = spawnSync(process.env.POKEHUB_TEST_CHROMIUM || "chromium", [
            "--headless", "--disable-gpu", "--disable-background-networking", "--no-first-run",
            "--no-default-browser-check", `--user-data-dir=${path.join(tmp, "profile")}`,
            "--virtual-time-budget=120000", "--dump-dom", pathToFileURL(html).href,
        ], {encoding:"utf8", timeout:30000, maxBuffer:2 * 1024 * 1024});
        assert.ifError(result.error);
        assert.equal(result.status, 0, result.stderr);
        const report = result.stdout.match(/<pre[^>]*>[\s\S]*?<\/pre>/)?.[0];
        assert.match(report || "", /data-status="pass"/, report || result.stderr);
        console.log(report.replace(/<\/?pre[^>]*>/g, "").trim());
    } finally {
        fs.rmSync(tmp, {recursive:true, force:true});
    }
});
