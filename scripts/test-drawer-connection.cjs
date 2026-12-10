"use strict";

const assert = require("node:assert/strict");
const fs = require("node:fs");
const { spawnSync } = require("node:child_process");
const { tmpdir } = require("node:os");
const path = require("node:path");
const { pathToFileURL } = require("node:url");
const test = require("node:test");

const fixture = pathToFileURL(path.join(__dirname, "../tests/fixtures/operation-toasts.html")).href;
const failureTitle = "Não foi possível conectar ao Hub";

test("connection toast distinguishes welcome, update recovery, and a persistent outage", () => {
    const temp = fs.mkdtempSync(path.join(tmpdir(), "pokehub-drawer-connection-"));
    try {
        for (const [variant, showWarning] of [
            ["welcome", false],
            ["reconnecting", false],
            ["login-then-offline", true],
            ["offline", true],
        ]) {
            const result = spawnSync(process.env.POKEHUB_TEST_CHROMIUM || "chromium", [
                "--headless", "--disable-gpu", "--disable-background-networking",
                "--host-resolver-rules=MAP * ~NOTFOUND", "--no-first-run", "--no-default-browser-check",
                `--user-data-dir=${path.join(temp, variant)}`,
                "--virtual-time-budget=11000", "--dump-dom", `${fixture}?verify&variant=${variant}`,
            ], { encoding: "utf8", timeout: 25000 });

            assert.ifError(result.error);
            assert.equal(result.status, 0, result.stderr);
            const report = result.stdout.match(/<pre id="fixture-report">([^<]+)<\/pre>/);
            assert.ok(report, `${variant}: missing fixture result`);
            const toast = JSON.parse(report[1]);
            assert.equal(toast.hidden, !showWarning, variant);
            if (showWarning) {
                assert.equal(toast.title, failureTitle, variant);
                assert.equal(toast.role, "alert", variant);
            } else {
                assert.equal(toast.titleUpdates, 0, variant);
            }
            if (variant === "login-then-offline") {
                const early = result.stdout.match(/data-early-toast="([^"]+)"/);
                assert.ok(early, "missing check during the connection grace period");
                assert.equal(JSON.parse(early[1].replaceAll("&quot;", '"')).hidden, true);
            }
        }
    } finally {
        fs.rmSync(temp, { recursive: true, force: true });
    }
});

test("game error toast stays at the bottom left of the quadrant with the drawer on either side", () => {
    const temp = fs.mkdtempSync(path.join(tmpdir(), "pokehub-drawer-toast-"));
    try {
        for (const variant of ["error", "error-left"]) {
            const result = spawnSync(process.env.POKEHUB_TEST_CHROMIUM || "chromium", [
                "--headless", "--disable-gpu", "--disable-background-networking",
                "--host-resolver-rules=MAP * ~NOTFOUND", "--no-first-run",
                `--user-data-dir=${path.join(temp, variant)}`,
                "--virtual-time-budget=2500", "--dump-dom", `${fixture}?verify&variant=${variant}`,
            ], { encoding: "utf8", timeout: 25000 });
            assert.ifError(result.error);
            assert.equal(result.status, 0, result.stderr);
            const report = result.stdout.match(/<pre id="fixture-report">([^<]+)<\/pre>/);
            assert.ok(report, `${variant}: missing fixture result`);
            const toast = JSON.parse(report[1]);
            assert.equal(toast.hidden, false, variant);
            assert.equal(toast.left, 12, variant);
            assert.equal(toast.bottom, toast.viewportHeight - 12, variant);
        }
    } finally {
        fs.rmSync(temp, { recursive: true, force: true });
    }
});
