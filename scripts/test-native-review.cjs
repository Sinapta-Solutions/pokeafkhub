"use strict";
const assert = require("node:assert/strict");
const { execFileSync, spawn } = require("node:child_process");
const fs = require("node:fs/promises");
const os = require("node:os");
const path = require("node:path");
const { randomUUID } = require("node:crypto");
const { setTimeout: wait } = require("node:timers/promises");
const test = require("node:test");
const host = process.argv[2];
const previousHost = process.env.POKEHUB_PREVIOUS_HUB;
const controlType = "pokeafk.hub.control";
const origin = "chrome-extension://nfhekdjmacjhgnpdjmafikijidkkamhp/";

async function until(probe, label) {
    for (let i=0; i<150; i++) {
        try { const value = await probe(); if (value) return value; } catch {}
        await wait(100);
    }
    throw new Error(label);
}

test("native host updates Lives document on the same account and clears it on exit", {timeout:20000}, async () => {
    assert.ok(host, "provide the candidate native executable");
    const dir = await fs.mkdtemp(path.join(os.tmpdir(), "pk-live-authority-"));
    const authorityPath = path.join(dir, "conta-1-autoridade-lives.json");
    const child = spawn(host, [origin], {
        env: {...process.env, POKEAFK_HUB_ACCOUNT:"1", POKEAFK_HUB_AUTOMATION_DIR:dir},
        stdio:["pipe","ignore","ignore"]
    });
    const exited = new Promise(resolve => {
        child.once("exit", (code, signal) => resolve({code, signal}));
        child.once("error", error => resolve({error}));
    });
    child.stdin.on("error", () => {});
    const href = "https://pokeafk.io/";
    const publish = (character, token) => {
        const payload = Buffer.from(JSON.stringify({
            type:"pokeafk.hub.account.identity", character, email:null, href, token
        }));
        const header = Buffer.alloc(4);
        header.writeUInt32LE(payload.length);
        child.stdin.write(Buffer.concat([header, payload]));
    };
    const read = () => fs.readFile(authorityPath, "utf8").then(JSON.parse);
    try {
        publish("fixture", "document-a");
        const a = await until(async () => {
            const current = await read();
            return current?.token === "document-a" && current;
        }, "native host did not publish document A");
        assert.deepEqual(a, {character:"fixture", session:`${child.pid}:1`, href, token:"document-a"});
        publish("fixture", "document-b");
        const b = await until(async () => {
            const current = await read();
            return current?.token === "document-b" && current;
        }, "native host did not publish document B");
        assert.deepEqual(b, {...a, token:"document-b"});
        publish(null, "document-b");
        await until(async () => await read() === null, "identity loss left document authorized");
        publish("fixture", "document-c");
        await until(async () => (await read())?.token === "document-c", "native host did not publish document C");
        child.stdin.end();
        assert.deepEqual(await Promise.race([exited, wait(3000, "timeout", {ref:false})]), {code:0, signal:null});
        await assert.rejects(fs.access(authorityPath), {code:"ENOENT"});
    } finally {
        if (child.exitCode === null && child.signalCode === null) child.kill("SIGKILL");
        await exited;
        await fs.rm(dir, {recursive:true, force:true});
    }
});

test("native review remains blocked until a successful read-only verification", {timeout:60000}, async () => {
    assert.ok(host, "provide the candidate native executable");
    const tmp = await fs.mkdtemp(path.join(os.tmpdir(), "pk-review-"));
    const dir = path.join(tmp, "automacao");
    await fs.mkdir(dir);
    let child;
    let buffer = Buffer.alloc(0);
    const replies = new Map();
    const actions = [];
    let probeReady = true;
    let holdReturn = false;
    let heldReturnId;
    let changeIdentityOnProbe = false;
    let responseError;
    const send = value => {
        const data = Buffer.from(JSON.stringify(value));
        const head = Buffer.alloc(4); head.writeUInt32LE(data.length);
        child.stdin.write(Buffer.concat([head, data]));
    };
    async function stop() {
        if (!child) return;
        child.stdin.end();
        if (!await Promise.race([child.exited, wait(3000, false)])) {
            child.kill("SIGKILL");
            await child.exited;
        }
        child = null;
    }
    async function start(executable=host) {
        child = spawn(executable, [origin], {env:{...process.env, POKEAFK_HUB_ACCOUNT:"1", POKEAFK_HUB_AUTOMATION_DIR:dir}, stdio:["pipe","pipe","pipe"]});
        child.exited = new Promise(resolve => { child.once("exit", () => resolve(true)); child.once("error", () => resolve(true)); });
        child.stderr.resume();
        child.stdout.on("data", chunk => {
            buffer = Buffer.concat([buffer, chunk]);
            while (buffer.length >= 4 && buffer.length >= 4 + buffer.readUInt32LE(0)) {
                const length = buffer.readUInt32LE(0);
                const frame = JSON.parse(buffer.subarray(4,4+length)); buffer = buffer.subarray(4+length);
                if (frame.type === controlType) {
                    const pending = replies.get(frame.id);
                    if (pending) { replies.delete(frame.id); pending(frame); }
                    continue;
                }
                if (typeof frame.id !== "number" || !frame.request) continue;
                const request = frame.request;
                actions.push({action:request.action, desktop:request.desktop ?? null});
                let ok;
                if (request.action === "open" && request.desktop === "locate") ok = {opened:false};
                else if (request.action === "open" && request.desktop === "wait") ok = {return_to:{name:"hunt", title:"fixture"}};
                else if (request.action === "open" && request.desktop === "buy_tab") ok = {selected:true};
                else if (request.action === "open" && request.desktop === "stock") ok = {balance:100, stock:{"Poké Ball":{stock:0,price:1,available:true},"Poção":{stock:0,price:1,available:true}}};
                else if (request.action === "leave" && request.desktop === "probe") {
                    if (changeIdentityOnProbe) {
                        changeIdentityOnProbe = false;
                        send({type:"pokeafk.hub.account.identity",character:"other",email:null});
                    }
                    ok = {ready:probeReady};
                }
                else if (request.action === "leave" && request.desktop === "locate") ok = {advance:"after_close"};
                else if (request.action === "leave" && request.desktop === "after_close") ok = {restored:true};
                else if (request.action === "leave" && request.desktop === "verify") {
                    if (holdReturn) { heldReturnId = frame.id; continue; }
                    if (!probeReady) { send({id:frame.id,error:"confirmation still pending"}); continue; }
                    ok = {restored:true,activity:"hunt",market_open:false,return_visible:false};
                }
                else { responseError = `unexpected ${request.action}/${request.desktop}`; send({id:frame.id,error:"unexpected fixture request"}); continue; }
                send({id:frame.id,ok});
            }
        });
        send({type:"pokeafk.hub.account.identity",character:"fixture",email:null});
        const status = await until(async () => {
            const status = JSON.parse(await fs.readFile(path.join(dir,"conta-1-status.json"),"utf8"));
            return status.connected && status.session && status;
        }, "native identity did not connect");
        return status.session;
    }
    async function call(session, request, character="fixture") {
        const id = randomUUID();
        const answer = new Promise((resolve,reject) => {
            const timer = setTimeout(() => {replies.delete(id);reject(new Error("native control timeout"));}, 7000);
            replies.set(id, value => {clearTimeout(timer);resolve(value);});
        });
        send({type:controlType,id,session,character,request});
        return answer;
    }
    try {
        for (const routine of ["purchase", "sale"]) {
            const initial = {fixture:{
                paused:true,review:routine,enabled:false,sales_enabled:false,sale_completed:true,
                sales:{pokemon:false,loot:true,shiny:true,minimum_iv:[null,null,null,null,null]},
                prefs:{hours:2,ball_kind:0,ball_target:7,potion_kind:0,potion_target:0,revive_target:0}
            }};
            await fs.writeFile(path.join(dir,"identidades.json"), JSON.stringify(initial));
            actions.length = 0; buffer = Buffer.alloc(0); probeReady = true; responseError = undefined;
            let session = await start();
            const before = await call(session,{action:"state"});
            assert.equal(before.ok.paused,true);
            assert.equal(before.ok.review,routine);
            assert.ok((await call(session,{action:"auto",routine,enabled:true})).error);
            assert.ok((await call("stale",{action:"review",routine})).error);
            assert.ok((await call(session,{action:"review",routine},"other")).error);
            assert.equal(actions.length,0,"no game action before explicit review");
            changeIdentityOnProbe = true;
            assert.equal((await call(session,{action:"review",routine})).ok.paused,true);
            await until(async () => {
                const status=JSON.parse(await fs.readFile(path.join(dir,"conta-1-status.json"),"utf8"));
                return status.connected && status.character === "other";
            }, "identity did not change during review");
            const changed = JSON.parse(await fs.readFile(path.join(dir,"identidades.json"),"utf8")).fixture;
            assert.equal(changed.paused,true); assert.equal(changed.review,routine);
            assert.ok(actions.every(action => ["open","leave"].includes(action.action)));
            await stop();
            await fs.writeFile(path.join(dir,"identidades.json"), JSON.stringify(initial));
            actions.length = 0;
            session = await start();
            probeReady = false;
            const pending = await call(session,{action:"review",routine});
            assert.equal(pending.ok.paused,true);
            await until(async () => {
                const status=JSON.parse(await fs.readFile(path.join(dir,"conta-1-status.json"),"utf8"));
                return actions.some(action => action.desktop === "probe") && !status.busy && status.failed;
            }, "pending confirmation did not fail closed");
            let blocked = JSON.parse(await fs.readFile(path.join(dir,"identidades.json"),"utf8")).fixture;
            assert.equal(blocked.paused,true); assert.equal(blocked.review,routine); assert.equal(blocked.return_pending,true);
            assert.ok(actions.every(action => ["open","leave"].includes(action.action)));
            await stop();
            holdReturn = true;
            heldReturnId = undefined;
            session = await start();
            await until(() => heldReturnId !== undefined, "return check did not start on reconnect");
            const stillBlocked = await call(session,{action:"state"});
            assert.equal(stillBlocked.ok.busy,true);
            assert.equal(stillBlocked.ok.paused,true); assert.equal(stillBlocked.ok.review,routine);
            assert.equal(stillBlocked.ok.return_pending,true);
            assert.ok((await call(session,{action:"review",routine})).error);
            holdReturn = false;
            send({id:heldReturnId,error:"confirmation still pending"});
            const afterCheck = await until(async () => {
                const {ok} = await call(session,{action:"state"});
                return !ok.busy && ok;
            }, "return check did not finish");
            assert.equal(afterCheck.paused,true);
            assert.equal(afterCheck.review,routine);
            assert.equal(afterCheck.return_pending,true);
            await stop();
            blocked.return_pending = false;
            await fs.writeFile(path.join(dir,"identidades.json"), JSON.stringify({fixture:blocked}));
            actions.length = 0; probeReady = true;
            session = await start();
            const requested = await call(session,{action:"review",routine});
            assert.equal(requested.ok.paused,true,"request alone must not clear review");
            const status = await until(async () => {
                const status=JSON.parse(await fs.readFile(path.join(dir,"conta-1-status.json"),"utf8"));
                return actions.some(action => action.desktop === "probe") && !status.busy && !status.paused && status;
            }, "review did not complete");
            assert.equal(status.failed,false);
            assert.equal(responseError,undefined);
            assert.ok(actions.some(action => action.desktop === "probe"));
            assert.ok(actions.every(action => ["open","leave"].includes(action.action)),"review may not buy, sell, approve or favorite");
            let saved = JSON.parse(await fs.readFile(path.join(dir,"identidades.json"),"utf8")).fixture;
            assert.equal(saved.paused,false); assert.equal(saved.review,undefined);
            assert.equal(saved.enabled,false); assert.equal(saved.sales_enabled,false);
            assert.equal(saved.prefs.ball_target,7); assert.equal(saved.sales.loot,true);
            await stop();
            session = await start();
            const reloaded = await call(session,{action:"state"});
            assert.equal(reloaded.ok.paused,false);
            assert.equal(reloaded.ok.enabled,false); assert.equal(reloaded.ok.sales_enabled,false);
            assert.equal(reloaded.ok.prefs.ball_target,7); assert.equal(reloaded.ok.sales.loot,true);
            // Enabling Auto schedules an immediate run. Keep the seat busy across
            // restart so a failed synthetic transaction cannot disable Auto first.
            const seat = await fs.open(path.join(dir, "seat-job.lock"), "a", 0o600);
            try {
                execFileSync("flock", ["-n", "3"], {stdio:["ignore","ignore","pipe",seat.fd]});
                const beforeAuto = actions.length;
                const enabled = await call(session,{action:"auto",routine,enabled:true});
                assert.equal(enabled.ok[routine === "purchase" ? "enabled" : "sales_enabled"],true);
                saved = JSON.parse(await fs.readFile(path.join(dir,"identidades.json"),"utf8")).fixture;
                assert.equal(saved[routine === "purchase" ? "enabled" : "sales_enabled"],true);
                await stop();
                session = await start();
                const enabledReloaded = await call(session,{action:"state"});
                assert.equal(enabledReloaded.ok[routine === "purchase" ? "enabled" : "sales_enabled"],true);
                const disabled = await call(session,{action:"auto",routine,enabled:false});
                assert.equal(disabled.ok[routine === "purchase" ? "enabled" : "sales_enabled"],false);
                assert.equal(actions.length,beforeAuto,"queued Auto must not start a game operation");
            } finally {
                await seat.close();
            }
            await stop();
        }
        if (previousHost) {
            await fs.writeFile(path.join(dir,"identidades.json"), JSON.stringify({fixture:{
                paused:true,review:"purchase",enabled:false,sales_enabled:false
            }}));
            actions.length=0;
            const session=await start(previousHost);
            const rejected=await call(session,{action:"review",routine:"purchase"});
            assert.ok(rejected.error, "old native must reject the new request");
            const saved=JSON.parse(await fs.readFile(path.join(dir,"identidades.json"),"utf8")).fixture;
            assert.equal(saved.paused,true); assert.equal(saved.review,"purchase");
            assert.equal(actions.length,0);
            await stop();
        }
    } finally {
        await stop();
        await fs.rm(tmp,{recursive:true,force:true});
    }
});
