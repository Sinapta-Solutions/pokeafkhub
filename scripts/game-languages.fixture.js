/* Runs only in the disposable Chromium document created by test-game-languages.cjs. */
const locales = [
    ["pt-BR", "Poção", "Marcar todos", "Comprar", "por", "Comprou", ". Obrigado!", "Voltar para ", "vistos", "capturados"],
    ["en", "Potion", "Select all", "Buy", "for", "Bought", ". Thank you!", "Back to ", "seen", "caught"],
    ["es", "Poción", "Marcar todo", "Comprar", "por", "Compraste", ". ¡Gracias!", "Volver a ", "vistos", "capturados"],
    ["fr", "Potion", "Tout sélectionner", "Acheter", "pour", "Acheté", ". Merci !", "Retour vers ", "vus", "capturés"],
    ["de", "Trank", "Alle auswählen", "Kaufen", "für", "Gekauft:", ". Danke!", "Zurück zu ", "gesehen", "gefangen"],
    ["it", "Pozione", "Seleziona tutto", "Acquistare", "per", "Acquistato", ". Grazie!", "Torna a ", "visti", "catturati"],
    ["zh-CN", "伤药", "全选", "购买", "", "购买了", "。谢谢！", "返回", "已见", "已捕获"],
];

const root = document.querySelector("main");
const output = document.querySelector("pre");
const $ = selector => root.querySelector(selector);
const expect = (condition, detail) => {
    if (!condition) throw new Error(detail);
};
const equal = (actual, expected, detail) => expect(
    JSON.stringify(actual) === JSON.stringify(expected), detail + ": " + JSON.stringify(actual));
const ask = async (action, params = {}) => JSON.parse(await run({ action, origin: location.origin, ...params }));
const ok = async (action, params) => {
    const reply = await ask(action, params);
    expect(!reply.error, action + " " + JSON.stringify(params) + ": " + reply.error);
    return reply.ok;
};
const sale = (phase, params) => ok("sale", { phase, ...params });
const at = (reply, selector) => {
    const element = $(selector);
    const hit = document.elementFromPoint(reply.pointer.x, reply.pointer.y);
    expect(element?.contains(hit), "wrong pointer, expected " + selector);
    return element;
};

let item, group, money, current, activity, finishText, boughtCount, soldCount, restoreCount;
let box, modal, banner, hud;
function showAnnouncements(coverScreen = false) {
    const position = coverScreen ? "inset:0;z-index:9999" : "right:0;bottom:0";
    root.insertAdjacentHTML("beforeend", `<aside class="social-toasts" style="position:fixed;right:0;top:0">
      <article class="st-card is-shiny" role="status">Shiny visto
        <button data-st>Ver Shiny</button><button data-st-close>×</button></article></aside>
      <aside id="coliseum-live" style="position:fixed;${position}">Torneio ao vivo
        <button class="coliseum-watch-action">Assistir</button><button class="coliseum-close">×</button></aside>`);
    const all = [$(".social-toasts .st-card"), $("#coliseum-live")];
    const clicks = [0, 0, 0];
    for (const [index, notice] of all.entries()) {
        notice.lastElementChild.onclick = () => {
            clicks[index]++;
            setTimeout(() => notice.remove(), 180);
        };
        notice.firstElementChild.onclick = () => clicks[2]++;
    }
    return () => {
        equal(clicks, [1, 1, 0], "only the two close buttons were clicked");
        expect(all.every(notice => !notice.isConnected), "announcements stayed on screen");
    };
}
const renderHud = () => {
    hud.innerHTML = `<div class="hud-player"><button class="hud-trainer-name" data-act="trainer">Évoli训练</button>
      <span class="hud-trainer-level">${current[0] === "zh-CN" ? "１２级" : "Lv. 12"}</span></div>
      <nav class="hud-topbar"><button data-act="pc">电脑</button></nav>
      <div class="hud-quick"><button class="mart" data-act="shop">M</button>
      <button class="hunt ${activity === "hunt" ? "on" : activity === "return" ? "back" : ""}" data-act="hunt"
        ${activity === "fish" ? "hidden" : ""} title="${current[7]}Route A"><span class="hud-act-rod" hidden>⌇</span>H</button>
      <button class="fish ${activity === "fish" ? "on" : ""}" data-act="fish" ${activity === "fish" ? "" : "hidden"}>F</button></div>
      <div class="ha-widget"><div class="ha-body"><div class="ha-tiles"><div class="ha-shiny"
        title="✦: ${group(12345)} ${current[8]} · ${group(2345)} ${current[9]}"><strong>12k</strong></div></div></div></div>
      <div class="target opponent"><span class="name" title="奇卡"></span><span class="lv">５０级</span></div>`;
    $("[data-act=shop]").onclick = () => { activity = "return"; renderHud(); renderMart("buy"); };
    const back = $(".hunt.back");
    if (back) back.onclick = () => { restoreCount++; activity = back.querySelector(".hud-act-rod").hidden ? "hunt" : "fish"; renderHud(); };
};
function close() {
    modal.hidden = true;
    modal.classList.remove("open");
    modal.innerHTML = "";
}
function openModal(html, mart = false) {
    modal.hidden = false;
    modal.classList.add("open");
    modal.innerHTML = `<div class="sheet ${mart ? "mart-dock" : ""}"><button class="close">×</button>${html}</div>`;
    modal.querySelector(".close").onclick = close;
}
const renderPc = () => {
    const percent = current[0] === "zh-CN" ? "％" : "%";
    openModal(`<section data-pc-zone="party"><span class="t5-count">０/６</span></section>
      <section data-pc-zone="box"><span class="t5-count">${group(box.length)}</span>
      ${box.map(([id, name, tier, iv, classes = ""]) => `<button class="t5-mon t${tier} ${classes}" data-pc="${id}" aria-pressed="false">
        <span class="pcx-top"><strong>${name}</strong></span>
        <span class="pcx-iv" title="Localized tooltip"><span class="pcx-tier">一级</span><b>${group(iv)}${percent}</b></span>
      </button>`).join("")}</section>
      <button data-pc-select aria-pressed="false">✓</button><button data-pcs="fav">★</button>`);
    const select = $("[data-pc-select]");
    const selecting = () => select.getAttribute("aria-pressed") === "true";
    select.onclick = () => select.setAttribute("aria-pressed", String(!selecting()));
    for (const card of modal.querySelectorAll("[data-pc]")) {
        card.onclick = () => {
            if (selecting()) card.setAttribute("aria-pressed", "true");
        };
    }
    $('[data-pcs="fav"]').onclick = () => {
        for (const card of modal.querySelectorAll('[data-pc][aria-pressed="true"]')) {
            card.classList.add("fav");
            card.setAttribute("aria-pressed", "false");
        }
    };
};
function renderMart(tab, pane = "") {
    openModal(`<div class="mart-mw">
       <div class="mart-head"><span class="mw-money" title="Localized"><span>${money(123456)}</span></span></div>
       <nav class="mart-tabs"><button data-mart="buy" data-mart-top aria-selected="${tab === "buy"}">B</button>
         <button data-mart="sell" data-mart-top aria-selected="${tab !== "buy"}">S</button></nav>
       <nav class="mart-sub"><button data-mart="mons" aria-pressed="${tab === "mons"}">P</button>
         <button data-mart="sell" aria-pressed="${tab === "sell"}">L</button></nav>
       <section class="mart-pane" data-scroll-key="mart-${tab}">${pane}</section></div>`, true);
    if (tab === "buy") renderStock(12345);
}
function renderStock(stock) {
    $(".mart-pane").innerHTML = `<article class="mart-item"><button data-mart-sel="potion">
       <span class="mart-item-x"><b>${item}</b></span><span class="mart-item-tags"><span class="mw-sub">${current[0] === "zh-CN" ? "持有" : "· "}${group(stock)}</span></span>
       <span class="mart-price">${money(2)}</span></button><div class="controls"></div></article>`;
    $("[data-mart-sel]").onclick = () => {
        $(".controls").innerHTML = `<input type="range" data-mart-bar="potion" max="2000"><input data-mart-qty="potion">
          <button data-mart-buy="potion">B</button>`;
        $("[data-mart-qty]").oninput = event => {
            const count = Number(event.target.value);
            const button = $("[data-mart-buy]");
            button.textContent = current[3] + " " + money(count * 2);
            button.onclick = () => {
                $(".controls").insertAdjacentHTML("beforeend", `<div class="mart-buy-confirm"><p>${current[3]} ${group(count)}× ${item} ${current[4]} <b>${money(count * 2)}</b>?</p>
                  <button data-mart-buy-yes="potion">Y</button></div>`);
                $("[data-mart-buy-yes]").onclick = () => {
                    boughtCount++;
                    renderStock(stock + count);
                    banner.textContent = finishText(count);
                };
            };
        };
    };
}
function renderPokemon(id = "demo") {
    renderMart("mons", `<button data-mart-batch="all">${current[2]}（1）</button>
      <button data-mart-batch="ask">?</button><button data-mart-batch="clear">C</button>
      <div class="mart-mons"><article class="mart-mon"><input type="checkbox" data-mart-select="${id}">
      <button data-mart-mon="${id}">S ${money(12345)}</button></article></div>`);
    $("[data-mart-batch=all]").onclick = () => { $("[data-mart-select]").checked = true; };
    $("[data-mart-batch=clear]").onclick = () => { $("[data-mart-select]").checked = false; };
    $("[data-mart-batch=ask]").onclick = () => {
        $(".mart-pane").insertAdjacentHTML("beforeend", `<section class="mart-batch-confirm"><strong>P 1 Pokémon ${money(12345)}?</strong>
          <button data-mart-batch="yes">Y</button></section>`);
        $("[data-mart-batch=yes]").onclick = () => {
            const complete = () => {
                soldCount++;
                $(".mart-batch-confirm").remove();
                $(".mart-mons").innerHTML = "<p>∅</p>";
            };
            if (current[0] === "de") {
                const dialog = $(".mart-batch-confirm");
                dialog.classList.add("mart-special");
                dialog.innerHTML = '<button data-mart-batch="all-in">Ja</button>';
                $("[data-mart-batch=all-in]").onclick = complete;
            } else {
                complete();
            }
        };
    };
}
function renderLoot(count) {
    renderMart("sell", `<div class="mart-batches"><section class="mart-batch">
      <header class="mart-batch-h"><span class="mw-sub">${group(count)} · loot</span><button data-loot="loot">L</button></header>
      </section><section class="mart-batch"><button data-loot="stones">S</button></section></div>`);
    $("[data-loot=loot]").onclick = () => {
        $(".mart-batch").insertAdjacentHTML("beforeend", `<div class="mart-confirm"><p>L ${group(count)} · loot <b>${money(24690)}</b>?</p>
          <button data-loot-yes>Y</button></div>`);
        $("[data-loot-yes]").onclick = () => { soldCount++; renderLoot(0); };
    };
}
const waitFor = async predicate => {
    for (let i = 0; i < 10; i++) {
        const result = predicate();
        if (result) return result;
        await new Promise(resolve => setTimeout(resolve, 10));
    }
    throw new Error("message did not arrive");
};
const identity = () => messages.findLast(message => message.type.endsWith("identity") && message.token === currentToken());
const currentToken = () => messages.findLast(message => message.type.endsWith("ready")).token;
const verifyIdentity = async () => {
    pulses.get(1500)();
    const result = await waitFor(identity);
    equal([result.character, result.level], ["Évoli训练", 12], "identity");
    return result;
};
const confirmInDocument = (documentToken, character) => new Promise(resolve => {
    receive({ type: "pokeafk.hub.shop.request", request: {
        action: "open", origin: location.origin, desktop: "stock", items: ["Poção"],
    }, documentToken, id: 21, character }, { id: "fake", url: "mock://worker.js" },
    response => setTimeout(() => resolve(response), 0));
});

(async () => {
    for (const row of locales) {
        current = row;
        const [locale, name] = row;
        document.documentElement.lang = locale;
        item = name;
        group = count => {
            const rendered = new Intl.NumberFormat(locale).format(count);
            return locale === "zh-CN"
                ? rendered.replace(/[0-9]/g, digit => String.fromCharCode(0xff10 + Number(digit))).replaceAll(",", "，")
                : rendered;
        };
        money = amount => ["fr", "de", "it"].includes(locale) ? group(amount) + " ₽" : "₽" + group(amount);
        finishText = count => current[5] + " " + group(count) + "× " + item + current[6];
        root.innerHTML = '<header id="hud"></header><section class="modal" hidden></section><p role="status"></p>';
        [hud, modal, banner] = [$("#hud"), $(".modal"), $("[role=status]")];
        activity = "hunt";
        boughtCount = soldCount = restoreCount = 0;
        box = [
            ["demo", "Évoli", 1, 94],
            ["safe", "妙蛙种子", 1, 86, "shiny fav"],
            ["shiny", "Shiny", 3, 30, "shiny"],
            ["t1-perfect", "T1 IV perfeito", 1, 100],
            ["t4-perfect", "T4 IV perfeito", 4, 100],
            ["t1-minimum", "T1 no limite", 1, 95],
            ["t2-minimum", "T2 no limite", 2, 94],
            ["t2-below", "T2 abaixo do limite", 2, 93],
        ];
        renderHud();
        await verifyIdentity();
        pulses.get(5000)();
        const summary = messages.findLast(message => message.type.endsWith("summary")).summary;
        equal([summary.hunt.shiny_seen, summary.hunt.shiny_caught, summary.hunt_target.level], [12345, 2345, 50], "summary");

        const initialAnnouncements = showAnnouncements();
        const open = await ok("open", { desktop: "locate" });
        initialAnnouncements();
        equal(open.resume, "hunt", "activity before Mart");
        at(open, "[data-act=shop]").click();
        const observed = await ok("open", { desktop: "wait" });
        equal(observed.return_to, { name: "hunt", title: "Route A" }, "return target");
        const stock = await ok("open", { desktop: "stock", items: ["Poção"] });
        equal(stock, { balance: 123456, stock: { "Poção": { stock: 12345, price: 2, available: true } } }, "stock");
        const stockTag = $(".mart-item-tags > .mw-sub");
        const stockText = stockTag.textContent;
        stockTag.textContent = "1,23.456";
        expect((await ask("open", { desktop: "stock", items: ["Poção"] })).error, "mixed groups accepted");
        stockTag.textContent = stockText;
        equal([boughtCount, soldCount], [0, 0], "checking stock is read-only");
        const order = { name: "Poção", before: 12345, quantity: 1234, total: 2468 };
        at(await ok("buy", { ...order, desktop: "item" }), "[data-mart-sel]").click();
        const cartAnnouncements = locale === "pt-BR" ? showAnnouncements(true) : null;
        at(await ok("buy", { ...order, desktop: "cart" }), "[data-mart-buy]").click();
        cartAnnouncements?.();
        const quote = $(".mart-buy-confirm p");
        const original = quote.textContent;
        quote.textContent = original.replace(item, item + " X");
        expect((await ask("buy", { ...order, desktop: "confirm" })).error, "wrong item quote accepted");
        quote.textContent = original.replace(money(2468), money(2469));
        expect((await ask("buy", { ...order, desktop: "confirm" })).error, "wrong price quote accepted");
        quote.textContent = original;
        if (locale === "pt-BR") {
            root.insertAdjacentHTML("beforeend", '<div class="zk" data-zk style="position:fixed;inset:0;z-index:9999">Aviso sem X</div>');
            const blocker = $(".zk");
            equal((await ask("buy", { ...order, desktop: "confirm" })).error,
                "O aviso do jogo ainda está cobrindo a tela.", "announcement physically blocks confirmation");
            equal(boughtCount, 0, "no purchase while covered");
            setTimeout(() => {
                quote.textContent = original.replace(money(2468), money(2469));
                blocker.style.cssText = "position:fixed;right:0;bottom:0";
            }, 480);
            expect((await ask("buy", { ...order, desktop: "confirm" })).error.includes("outro item, quantidade ou valor"),
                "quote change during wait was accepted");
            current = locales[1];
            document.documentElement.lang = "en";
            item = current[1];
            $(".mart-item-x b").textContent = item;
            quote.textContent = "Buy 1,234× Potion for ₽2,468?";
        }
        at(await ok("buy", { ...order, desktop: "confirm" }), "[data-mart-buy-yes]").click();
        equal(await ok("buy", { ...order, desktop: "receipt" }), { stock: 13579 }, "receipt");
        equal(boughtCount, 1, "purchase count");
        if (locale === "pt-BR") {
            renderStock(order.before);
            at(await ok("buy", { ...order, desktop: "item" }), "[data-mart-sel]").click();
            const slider = $("[data-mart-bar]");
            slider.max = "0";
            equal(await ok("buy", { ...order, desktop: "cart" }), { quantity: 0 }, "zero balance has no cart click");
            equal(boughtCount, 1, "zero balance did not buy");
            slider.max = "3";
            const cart = await ok("buy", { ...order, desktop: "cart" });
            equal(cart.quantity, 3, "cart applies the live balance limit");
            at(cart, "[data-mart-buy]").click();
            expect((await ask("buy", { ...order, desktop: "confirm" })).error, "old quantity was accepted");
            const partial = { ...order, quantity: 3, total: 6 };
            at(await ok("buy", { ...partial, desktop: "confirm" }), "[data-mart-buy-yes]").click();
            equal(await ok("buy", { ...partial, desktop: "receipt" }), { stock: 12348 }, "partial receipt");
            equal(boughtCount, 2, "partial purchase count");
        }

        const leave = { resume: "hunt", return_to: observed.return_to };
        at(await ok("leave", { ...leave, desktop: "locate" }), ".close").click();
        if (locale === "pt-BR") {
            current = locales[1];
            renderHud();
        }
        at(await ok("leave", { ...leave, desktop: "after_close" }), ".hunt.back").click();
        await ok("leave", { ...leave, desktop: "verify" });
        equal(restoreCount, 1, "return click");
        current = row;
        document.documentElement.lang = locale;
        item = name;
        activity = "return";
        renderHud();
        $(".hunt.back .hud-act-rod").hidden = false;
        const fish = { resume: "fish", return_to: { name: "fish", title: "Route A" } };
        expect((await ask("leave", { resume: "hunt", return_to: fish.return_to, desktop: "after_close" })).error,
            "fish and hunt disagreement accepted");
        at(await ok("leave", { ...fish, desktop: "after_close" }), ".hunt.back").click();
        await ok("leave", { ...fish, desktop: "verify" });

        activity = "hunt";
        renderHud();
        expect((await ask("sale", { phase: "pc_locate" })).error.includes("saída da caça"),
            "PC accepted a character still hunting");
        const saleVisit = await ok("open", { desktop: "locate" });
        equal(saleVisit.resume, "hunt", "activity before selling");
        at(saleVisit, "[data-act=shop]").click();
        await ok("open", { desktop: "wait" });
        at(await sale("close_mart"), ".close").click();
        at(await sale("pc_locate"), "[data-act=pc]");
        renderPc();
        const protectedPc = await sale("protect", { settings: {
            pokemon: true, loot: true, shiny: false, minimum_iv: [95, 94, null, null, null],
        } });
        const favorites = [...modal.querySelectorAll("[data-pc].fav")].map(card => card.dataset.pc);
        equal(favorites, ["safe", "shiny", "t1-perfect", "t4-perfect", "t1-minimum", "t2-minimum"],
            "favorites for " + locale);
        equal(protectedPc.in_pc, [3, 2], "covered box for " + locale);
        at(protectedPc, ".close").click();
        await sale("pc_closed");
        at(await ok("open", { desktop: "locate" }), "[data-act=shop]").click();
        equal((await ok("open", { desktop: "wait" })).return_to, { name: "hunt", title: "Route A" },
            "return target still present after PC");

        for (const id of favorites) {
            renderPokemon(id);
            expect((await ask("sale", { phase: "pokemon_preview" })).error?.includes("protegido"),
                "protected row was eligible: " + id);
        }
        renderPokemon();
        at(await sale("pokemon_preview"), "[data-mart-batch=all]").click();
        at(await sale("pokemon_checked"), "[data-mart-batch=clear]").click();
        await sale("pokemon_preview_done");
        equal(soldCount, 0, "preview caused a sale");
        const saleAnnouncements = locale === "pt-BR" ? showAnnouncements(true) : null;
        at(await sale("pokemon_prepare"), "[data-mart-batch=all]").click();
        saleAnnouncements?.();
        at(await sale("pokemon_checked"), "[data-mart-batch=ask]").click();
        const sellQuote = $(".mart-batch-confirm strong");
        const saleText = sellQuote.textContent;
        sellQuote.textContent = saleText.replace(" 1 ", " 2 ");
        expect((await ask("sale", { phase: "pokemon_confirm" })).error, "wrong Pokémon quantity accepted");
        sellQuote.textContent = saleText;
        at(await sale("pokemon_confirm"), "[data-mart-batch=yes]").click();
        if (locale === "de") {
            equal(await sale("pokemon_result"), { special: true }, "special sale prompts again");
            at(await sale("pokemon_special"), "[data-mart-batch=all-in]").click();
        }
        const pokemon = await sale("pokemon_result");
        equal([pokemon.quantity, pokemon.amount, pokemon.pokemon[0].price, pokemon.in_pc], [1, 12345, 12345, [2, 2]],
            "Pokémon receipt / summary figures");
        equal([pokemon.pokemon[0].tier, pokemon.pokemon[0].iv], [1, 94], "eligible tier and IV for " + locale);

        renderLoot(12345);
        at(await sale("loot_prepare"), "[data-loot=loot]").click();
        const lootQuote = $(".mart-confirm p");
        const lootText = lootQuote.textContent;
        lootQuote.textContent = lootText.replace("₽", "$");
        expect((await ask("sale", { phase: "loot_confirm" })).error, "wrong loot currency accepted");
        lootQuote.textContent = lootText;
        at(await sale("loot_confirm"), "[data-loot-yes]").click();
        const loot = await sale("loot_result");
        equal([loot.quantity, loot.amount, soldCount], [12345, 24690, 2], "loot receipt");
        output.textContent += locale + " PASS\n";
    }

    const old = currentToken();
    history.replaceState({}, "", "#after-navigation");
    const observed = await verifyIdentity();
    expect(observed.token !== old, "navigation reused the previous document token");
    renderMart("buy");
    expect((await confirmInDocument(old, "Évoli训练")).error.includes("página"), "stale navigation accepted");
    expect((await confirmInDocument(observed.token, "Another Trainer")).error.includes("conta"), "wrong account accepted");
    const verified = await confirmInDocument(observed.token, "Évoli训练");
    expect(verified.ok, JSON.stringify(verified));
    equal(verified.ok.stock["Poção"].stock, 12345, "new document accepted");
    output.textContent += "navigation PASS\n";
    output.dataset.status = "pass";
})().catch(error => {
    output.textContent += error.stack;
    output.dataset.status = "fail";
});
