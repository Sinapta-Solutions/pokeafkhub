"use strict";

const assert = require("node:assert/strict");
const { spawnSync } = require("node:child_process");
const fs = require("node:fs");
const { tmpdir } = require("node:os");
const path = require("node:path");
const { pathToFileURL } = require("node:url");
const vm = require("node:vm");
const test = require("node:test");

const origin = "https://pokeafk.io";
const source = file => fs.readFileSync(path.join(__dirname, "../extension", file), "utf8");

test("preview checks every eligible Pokémon when the batch control is in English", async () => {
    const row = {
        dataset: { martSelect: "demo" },
        checked: false,
        matches: () => false,
        closest: () => null,
    };
    const mark = {
        textContent: "Select all (1)",
        getAttribute: key => key === "aria-label" ? "Select all (1)" : null,
        matches: () => false,
        closest: () => null,
        getClientRects: () => [{}],
        scrollIntoView: () => {},
        getBoundingClientRect: () => ({ top: 0, left: 0, right: 100, bottom: 100 }),
        contains: node => node === mark,
    };
    const context = vm.createContext({
        document: {
            elementFromPoint: () => mark,
            querySelectorAll: selector => {
                if (selector.startsWith(".modal.open")) return [{ ...mark, querySelector: () => mark }];
                if (selector === ".mart-mw" || selector === '.hud-quick button.mart[data-act="shop"]') return [mark];
                return [];
            },
        },
        mark, row, origin, performance, location: { origin }, innerWidth: 800, innerHeight: 600,
        getComputedStyle: () => ({ visibility: "visible" }),
    });
    vm.runInContext(source("shop.js") + source("sales.js") + `
        roster = { seen: new Set(["demo"]), protectedIds: new Set() };
        saleElements = selector => {
            if (selector.includes('[aria-pressed="true"]')) return [{}];
            if (selector.includes('[data-mart-batch="all"]')) return [mark];
            if (selector.includes("[data-mart-select]")) return [row];
            return [];
        };
    `, context);
    const response = JSON.parse(await vm.runInContext(
        'run({ action: "sale", origin, phase: "pokemon_preview" })', context));
    assert.equal(response.error, undefined);
    assert.equal(response.ok.count, 1);
});

test("seven game languages in a disposable Chromium document", () => {
    const tmp = fs.mkdtempSync(path.join(tmpdir(), "pokehub-locales-"));
    try {
        const html = path.join(tmp, "fixture.html");
        const fixture = fs.readFileSync(path.join(__dirname, "game-languages.fixture.js"), "utf8");
        const mockChrome = `
            const messages = [], pulses = new Map();
            let receive;
            const chrome = { runtime: { id: "fake", getURL: file => "mock://" + file,
                sendMessage: async message => { messages.push(message); return { ok: true }; },
                onMessage: { addListener: callback => { receive = callback; } } } };
            window.setInterval = (callback, delay) => { pulses.set(delay, callback); };
        `;
        // file: has an opaque origin. The fixture keeps the real script's document and account validation.
        const content = source("content.js").replace('"https://pokeafk.io"', "location.origin");
        fs.writeFileSync(html, `<!doctype html><meta charset="utf-8"><main></main><pre></pre>
            <script>${mockChrome}</script><script>${source("shop.js")}</script><script>${source("sales.js")}</script>
            <script>${content}</script><script>${fixture}</script>`);
        const result = spawnSync(process.env.POKEHUB_TEST_CHROMIUM || "chromium", [
            "--headless", "--disable-gpu", "--disable-background-networking",
            "--host-resolver-rules=MAP * ~NOTFOUND", "--no-first-run", "--no-default-browser-check",
            `--user-data-dir=${path.join(tmp, "profile")}`,
            "--virtual-time-budget=120000", "--dump-dom", pathToFileURL(html).href,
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
