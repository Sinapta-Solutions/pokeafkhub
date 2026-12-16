/* Disposable document only. Reload happens before any transaction. */
const output = document.querySelector("pre");
const root = document.querySelector("main");
const assert = (ok, message) => { if (!ok) throw new Error(message); };
const token = () => messages.findLast(message => message.type.endsWith("ready"))?.token;
const ask = (documentToken, character = "Fixture") => new Promise(resolve => receive({
    type:"pokeafk.hub.shop.request", id:1, documentToken, character,
    request:{action:"open", origin:location.origin, items:[], desktop:"locate"},
}, {id:"fake", url:"mock://worker.js"}, response => setTimeout(() => resolve(response), 0)));

(async () => {
    const previous = sessionStorage.getItem("previous-token");
    if (!previous) {
        assert(token(), "initial document token missing");
        sessionStorage.setItem("previous-token", token());
        location.reload();
        return;
    }
    sessionStorage.removeItem("previous-token");
    assert(token() && token() !== previous, "reload did not create a new document token");
    root.innerHTML = `<div class="hud-player"><button class="hud-trainer-name" data-act="trainer">Fixture</button></div>
        <div class="hud-quick"><button class="mart" data-act="shop">Mart</button>
        <button class="hunt on" data-act="hunt">Caça</button></div>`;
    let marketClicks = 0, closeClicks = 0;
    root.querySelector(".mart").onclick = () => { marketClicks++; };
    assert((await ask(previous)).error.includes("página"), "old document request accepted");
    assert((await ask(token(), "Outra conta")).error.includes("conta"), "different identity accepted");

    const panel = () => {
        root.insertAdjacentHTML("beforeend", '<div class="modal open"><div class="sheet"><button class="close">Fechar</button></div></div>');
        return root.lastElementChild;
    };
    let persistent = panel();
    persistent.querySelector(".close").onclick = () => { closeClicks++; };
    const blocked = await ask(token());
    assert(blocked.error?.includes("continuou aberto"), "persistent panel did not defer: " + JSON.stringify(blocked));
    assert(closeClicks === 1 && marketClicks === 0 && persistent.isConnected, "persistent panel was retried or market clicked");
    persistent.remove();

    let reappeared = 0;
    const reappear = () => {
        const next = panel();
        next.querySelector(".close").onclick = () => { reappeared++; next.remove(); reappear(); };
    };
    reappear();
    assert((await ask(token())).error?.includes("painel"), "reappearing panel did not defer");
    assert(reappeared === 6 && marketClicks === 0, "panel recovery exceeded its bound");
    root.querySelector(".modal.open").remove();

    root.insertAdjacentHTML("beforeend", '<aside class="social-toasts"><article class="st-card is-shiny" role="status">Shiny<button data-st-close>×</button></article></aside>');
    const notice = root.lastElementChild;
    const ready = await ask(token());
    assert(ready.ok?.resume === "hunt" && ready.ok.pointer, "new document did not retain Hunt origin");
    assert(notice.isConnected && marketClicks === 0, "incidental notice was lost or a market action was sent");
    output.dataset.status = "pass";
    output.textContent = "reload, identity, persistent panels, notice and Hunt PASS";
})().catch(error => { output.dataset.status = "fail"; output.textContent = error.stack; });
