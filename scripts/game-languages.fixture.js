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
const ask = async (action, params = {}, progress = () => {}) => {
    const invoke = args => run({ action, origin: location.origin, ...args }).then(JSON.parse);
    let reply = await invoke(params);
    while (reply.ok?.pc_click || reply.ok?.favorites || (params.phase === "pc_collection" && reply.ok?.pokemon)) {
        if (reply.ok.pc_click) {
            const { x, y } = reply.ok.pc_click;
            const button = document.elementFromPoint(x, y)?.closest("button");
            expect(button, "missing PC pointer target");
            button.click();
        } else {
            progress(reply.ok);
            if (reply.ok.message) return reply; // Older Hub returns favorites in the final reply.
        }
        reply = await invoke({ phase: "pc_step" });
    }
    return reply;
};
const ok = async (action, params, progress) => {
    const reply = await ask(action, params, progress);
    expect(!reply.error, action + " " + JSON.stringify(params) + ": " + reply.error);
    return reply.ok;
};
const sale = (phase, params, progress) => ok("sale", { phase, ...params }, progress);
const at = (reply, selector) => {
    const element = $(selector);
    const hit = document.elementFromPoint(reply.pointer.x, reply.pointer.y);
    expect(element?.contains(hit), "wrong pointer, expected " + selector);
    return element;
};

let item, group, money, current, activity, finishText, boughtCount, soldCount, restoreCount;
let box, modal, banner, hud, deferCartSlider = false;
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
function renderPc(mode = "normal") {
    const mons = box.map(([id, name, tier, iv, classes = "", rawIv = iv]) => ({
        id, name, tier, iv, rawIv, shiny: classes.includes("shiny"), favorite: classes.includes("fav"),
    }));
    const team = {id:"team", name:"Inicial", tier:1, iv:100, shiny:false, favorite:true};
    const selected = new Set();
    let filters = {}, expanded = false, selecting = false, page = 0, quote = null, receipt = "";
    const moves = [];
    let marks = 0, closedAt = performance.now(), selectedAt = 0;
    const matches = () => mons.filter(mon => (!filters.tier || mon.tier === filters.tier)
        && (!filters.iv || mon.rawIv >= filters.iv) && (!filters.shiny || mon.shiny)
        && (!filters.fav || mon.favorite));
    const eligible = () => mons.filter(mon => selected.has(mon.id) && !mon.favorite && !mon.shiny);
    const value = count => 50 * count;
    const button = (attrs, label, on = true) => '<button ' + attrs + (on ? '' : ' disabled') + '>' + label + '</button>';
    function select(filter, values) {
        return '<select aria-hidden="true" hidden data-pc-' + filter + '>' + values.map(n => '<option value="' + n + '"'
            + (Number(n) === (filters[filter] ?? 0) ? ' selected' : '') + '>' + n + '</option>').join('') + '</select>';
    }
    const show = () => {
        const results = matches();
        const pageRows = results.slice(page * 40, (page + 1) * 40);
        const activeCount = Object.values(filters).filter(Boolean).length;
        const card = mon => '<button class="t5-mon t' + mon.tier + (mon.favorite ? ' fav' : '') +
            (mon.shiny ? ' shiny' : '') + '" data-pc="' + mon.id + '" aria-pressed="' + selected.has(mon.id) +
            '"><span class="pcx-top"><strong>' + mon.name + '</strong></span><span class="pcx-iv"><b>' +
            group(mon.iv) + '%</b></span><span class="pcx-lv">Nv. 5</span><span class="pcx-nat">Calma</span></button>';
        const filterPanel = expanded ? '<div id="pc-filters">' +
            select('tier', mode === "limited-tiers" ? ['', 1, 2] : ['', 1, 2, 3, 4, 5]) +
            select('iv', ['',50,60,70,80,90,100]) + ['shiny','fav'].map(key => button(
                'data-pc-' + key + ' aria-pressed="' + Boolean(filters[key]) + '"', key)).join('') +
            (activeCount ? button('data-pc-clear','Limpar filtros') : '') +
            button('data-pc-filters-done','Ver ' + group(results.length) + ' Pokémon') + '</div>' : '';
        const specials = quote?.sold.filter(mon => mon.tier === 1) ?? [];
        const quotePanel = !quote ? '' : '<section class="pcx-sale"><section class="mart-batch-confirm' +
            (quote.warned ? ' mart-special' : '') + '">' + (quote.warned ?
                '<strong>Atenção: ' + specials.length + ' Pokémon especiais nesta venda</strong><ul>' +
                specials.slice(0,8).map(mon => '<li><span></span>' + mon.name + ' · Nv. 5 · IV ' +
                    (mode === "wrong-iv" ? 100 : mon.iv) + '%<b>' + money(50) + '</b></li>').join('') +
                (specials.length > 8 ? '<li class="mart-more-li">e mais ' + (specials.length - 8) + '</li>' : '') +
                '</ul>' + button('data-mart-batch="all-in"','Vender todos') :
                '<strong>Vender ' + group(quote.sold.length) + ' Pokémon por ' + money(value(quote.sold.length) + (mode === "wrong-quote" ? 1 : 0)) +
                '?</strong><p><span>Até 1 hora.</span>' + (specials.length ? '<span>Inclui ' + specials.length + ' especiais (IV Tier 1).</span>' : '') +
                '</p><ul>' + quote.sold.slice(0, 6).map(mon =>
                    '<li>' + mon.name + ' · Nv. 5<b>' + money(50) + '</b></li>').join('') +
                '</ul>' + button('data-mart-batch="yes"','Confirmar venda')) + '</section></section>';
        const sellable = eligible().length;
        const selection = selecting && !quote ? '<div class="pcx-selbar"><span class="pcx-count"><b>' + group(selected.size) +
            '</b></span>' + button('data-pcs="found"', 'Marcar filtrados (' + results.filter(mon => !selected.has(mon.id)).length + ')') +
            button('data-pcs="fav"', 'Favoritar') + button('data-pcs="sell"', sellable ?
                'Vender no Market (' + group(sellable) + ') por ' + money(value(sellable)) : 'Vender no Market', !!sellable) + '</div>' : '';
        openModal('<section class="t5-pc"><section data-pc-zone="party"><span class="t5-count">1/6</span>' + card(team) +
            '</section><section data-pc-zone="box"><span class="t5-count">' + group(mons.length) +
            '</span><div class="pcx-sum-c fav"><b>' + group(1 + mons.filter(mon => mon.favorite).length) + '</b></div>' +
            button('data-pc-filters aria-expanded="' + expanded + '"', 'Filtros' + (activeCount ? '<b class="t5-pc-fn">' + activeCount + '</b>' : '')) +
            filterPanel + Object.keys(filters).filter(key => filters[key])
                .map(key => '<button data-pc-rmf="' + key + '"></button>').join('') + pageRows.map(card).join('') +
            (results.length > 40 ? button('data-pc-page="1"', 'Próxima', (page + 1) * 40 < results.length) : '') +
            '</section>' + button('data-pc-select aria-pressed="' + selecting + '"', 'Selecionar') + selection + quotePanel +
            (receipt ? '<p class="pcx-sale-note"><span>' + receipt + '</span></p>' : '') + '</section>');
        for (const key of ["tier", "iv"]) {
            const field = $("[data-pc-" + key + "]");
            if (field) field.onchange = () => {
                if (mode === "later-protection-fails" && key === "iv") return;
                filters[key] = Number(field.value);
                page = 0;
                show();
            };
        }
        const bind = (selector, callback) => {
            const target = $(selector);
            if (target) target.onclick = () => { callback(); show(); };
        };
        $("[data-pc-filters]").onclick = () => {
            expanded = !expanded;
            if (mode === "slow-selection") setTimeout(show, 180);
            else show();
        };
        bind("[data-pc-clear]", () => { filters = {}; page = 0; });
        bind("[data-pc-filters-done]", () => { expanded = false; closedAt = performance.now(); });
        for (const key of ["fav", "shiny"]) {
            bind("[data-pc-" + key + "]", () => { filters[key] = !filters[key]; page = 0; });
        }
        $("[data-pc-select]").onclick = () => {
            if (mode === "slow-selection" && performance.now() - closedAt < 1700) return;
            selecting = !selecting;
            selected.clear();
            const renderSelection = () => { selectedAt = performance.now(); show(); };
            if (mode === "slow-selection" && selecting) setTimeout(renderSelection, 2300);
            else renderSelection();
        };
        bind('[data-pcs="fav"]', () => {
            for (const mon of mons) if (selected.has(mon.id) && mode !== "stars-fail") mon.favorite = true;
        });
        const mark = $('[data-pcs="found"]');
        if (mark) mark.onclick = () => {
            if (mode === "slow-selection" && performance.now() - selectedAt < 800) return;
            marks++;
            for (const mon of mode === "short-selection" ? results.slice(1) : results) selected.add(mon.id);
            // The client can retain the previous modal DOM until its pending repaint runs.
            if (mode === "deferred-selection" || mode === "slow-selection") setTimeout(show, 240);
            else show();
        };
        bind('[data-pc-page="1"]', () => { moves.push({...filters}); page++; });
        bind('[data-pcs="sell"]', () => { quote = {sold: eligible(), warned: false}; });
        for (const mon of pageRows) {
            bind('[data-pc="' + mon.id + '"]', () => { selected.has(mon.id) ? selected.delete(mon.id) : selected.add(mon.id); });
        }
        const sell = () => {
            const sold = mode === "partial-sale" ? quote.sold.slice(0, 1) : quote.sold;
            for (const mon of sold) mons.splice(mons.indexOf(mon), 1);
            receipt = "Vendeu " + group(sold.length) + " Pokémon por " + money(value(sold.length)) + ".";
            soldCount++;
            quote = null;
        };
        bind('[data-mart-batch="yes"]', () => { if (specials.length) quote.warned = true; else sell(); });
        bind('[data-mart-batch="all-in"]', sell);
    };
    show();
    return { moves, mons, marks: () => marks };
}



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
        $(".controls").innerHTML = `<input type="range" data-mart-bar="potion" min="0" max="2000" value="1"><input data-mart-qty="potion" value="1">
          <button data-mart-buy="potion">B</button>`;
        $("[data-mart-qty]").oninput = event => {
            const count = Number(event.target.value);
            const button = $("[data-mart-buy]");
            const slider = $("[data-mart-bar]");
            if (deferCartSlider) setTimeout(() => { slider.value = String(count); }, 450);
            else slider.value = String(count);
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
function renderLoot(count) {
    renderMart("sell", `<div class="mart-batches"><section class="mart-batch">
      <header class="mart-batch-h"><span class="mw-sub">${group(count)} · loot</span><button data-loot="loot">L</button></header>
      </section><section class="mart-batch"><button data-loot="stones">S</button></section></div>`);
    $("[data-loot=loot]").onclick = () => {
        $(".mart-batch").insertAdjacentHTML("beforeend", `<div class="mart-confirm"><p>L ${group(count)} · loot <b>${money(24690)}</b>?</p>
          <button data-loot-yes>Y</button></div>`);
        $(".mart-confirm button").insertAdjacentHTML("beforebegin",
            `<p class="mw-sub">Pó de Estrela ×${group(count - 1)}, Pepita ×${group(1)}</p>`);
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
            deferCartSlider = true;
            const cart = await ok("buy", { ...order, desktop: "cart" });
            deferCartSlider = false;
            equal(cart.quantity, 3, "cart applies the live balance limit");
            equal(slider.value, "3", "cart waited for the slider and the quote to agree");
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
        if (locale === "pt-BR") {
            const originalBox = box;
            box = [
                ["watch", "Shiny", 2, 5, "shiny"],
                ["perfect", "Perfeito", 1, 100],
                ["existing", "Favorito", 5, 50, "fav"],
                ...Array.from({length: 2277}, (_, i) => ["bulk" + i, "Comum",
                    i < 120 ? 1 : 5, i < 100 ? 90 : i < 120 ? 89 : 50, "", i === 0 ? 89.6 : undefined]),
            ];
            const exactThreshold = { settings: {
                pokemon: true, loot: true, shiny: true, minimum_iv: [90, null, null, null, null],
            } };
            const large = renderPc("slow-selection");
            await sale("protect", exactThreshold);
            equal(await sale("pokemon_preview"), {count: 2177}, "large box at native T1 90% with slow selection");
            equal(large.mons.filter(mon => mon.favorite).length, 103, "all protected groups kept");
            expect(large.mons.find(mon => mon.id === "bulk0").favorite, "visible IV 90 escaped the tier protection");
            equal(large.marks(), 3, "native bulk marking for shiny, perfect IV and the final lot");
            equal(large.moves, Array.from({length: 6}, () => ({tier: 1})),
                "pagination stayed inside the narrow Tier 1 filter");
            at(await sale("pc_cleanup"), ".close").click();
            await sale("pc_closed");

            box = [["eligible", "Comum", 5, 50], ["eligible2", "Comum", 5, 50]];
            const short = renderPc("short-selection");
            await sale("protect", exactThreshold);
            const rejected = await ask("sale", {phase: "pokemon_prepare"});
            expect(rejected.error?.includes("Marcar filtrados"), "incomplete native selection authorized a sale");
            equal([short.marks(), soldCount], [1, 0], "incomplete selection was neither repeated nor sold");
            at(await sale("pc_cleanup"), ".close").click();
            await sale("pc_closed");
            box = originalBox;
        }
        const protectSettings = { settings: {
            pokemon: true, loot: true, shiny: false, minimum_iv: [95, 94, null, null, null],
        } };
        const favorites = ["safe", "shiny", "t1-perfect", "t4-perfect", "t1-minimum", "t2-minimum"].sort();
        if (locale === "pt-BR") {
            renderPc("stars-fail");
            expect((await ask("sale", { phase: "protect", ...protectSettings })).error.includes("favoritos"),
                "missing stars must stop before selling");
            expect((await ask("sale", { phase: "pokemon_prepare" })).error.includes("proteção"),
                "unprotected box must never authorize a sale");
            const afterStar = [];
            const changed = renderPc("later-protection-fails");
            const failed = await ask("sale", { phase: "protect", ...protectSettings },
                checkpoint => afterStar.push(...checkpoint.favorites));
            expect(failed.error?.includes("filtros"), "later filter did not fail");
            expect(changed.mons.find(mon => mon.id === "shiny").favorite, "Shiny was not favorited");
            equal(afterStar.map(({name, tier, shiny}) => [name, tier, shiny]),
                [["Shiny", 3, true]], "history survived a failure after confirmation");
            box.push(...Array.from({length: 2272}, (_, i) => i < 9
                ? ["special" + i, "T1 elegível", 1, 94] : ["common" + i, "Comum", 5, 50]));
            box.push(["late-t3", "Machop", 3, 50], ["late-t4", "Doduo", 4, 50]);
        }
        const preview = renderPc();
        const historyFavorites = [];
        const protection = await sale("protect", protectSettings, ({favorites}) => historyFavorites.push(...favorites));
        equal(preview.mons.filter(mon => mon.favorite).map(mon => mon.id).sort(), favorites, "protected Pokémon");
        expect(protection.message.startsWith("6 protegidos"), "favorite count");
        equal(protection.in_pc, [locale === "pt-BR" ? 13 : 4, 2], "tier totals before sale");
        equal(historyFavorites.map(({tier}) => tier), [3, 1, 4, 1, 2],
            "favorite history includes mandatory protection and tier thresholds");
        expect(historyFavorites.every(row => row.level === 5 && row.nature === "Calma"), "favorite card metadata");
        const sellable = box.length - favorites.length;
        equal(await sale("pokemon_preview"), {count: sellable}, "read-only sale preview");
        equal(soldCount, 0, "preview caused a sale");
        at(await sale("pc_cleanup"), ".close").click();
        await sale("pc_closed");

        const pc = renderPc(locale === "pt-BR" ? "wrong-iv" : "normal");
        await sale("protect", protectSettings);
        const expectedByTier = [1, 2, 3, 4, 5].map(tier => pc.mons.filter(mon =>
            mon.tier === tier && !mon.favorite && !mon.shiny).length);
        const saleAnnouncements = locale === "pt-BR" ? showAnnouncements(true) : null;
        const prepared = await sale("pokemon_prepare");
        saleAnnouncements?.();
        equal(prepared.count, sellable, "full game selection excluding favorites");
        at(prepared, '[data-pcs="sell"]').click();
        const sellQuote = $(".mart-batch-confirm strong");
        const saleText = sellQuote.textContent;
        sellQuote.textContent = saleText.normalize("NFKC").replace(/\d/, digit => (Number(digit) + 1) % 10);
        expect((await ask("sale", { phase: "pokemon_confirm" })).error?.includes("quantidade e o valor"),
            "wrong Pokémon quote accepted");
        sellQuote.textContent = saleText;
        at(await sale("pokemon_confirm"), '[data-mart-batch="yes"]').click();
        equal(await sale("pokemon_result"), { special: true }, "special sale prompts again");
        if (locale === "pt-BR") {
            expect((await ask("sale", { phase: "pokemon_special" })).error?.includes("proteção"),
                "protected special was accepted");
            for (const item of modal.querySelectorAll(".mart-special li:not(.mart-more-li)")) {
                item.innerHTML = item.innerHTML.replace("IV 100%", "IV 94%");
            }
            const remainder = $(".mart-special .mart-more-li");
            const original = remainder.textContent;
            remainder.textContent = "e mais 40";
            expect((await ask("sale", { phase: "pokemon_special" })).error?.includes("quantidade e o valor"),
                "mismatched remainder accepted");
            remainder.textContent = original;
        }
        at(await sale("pokemon_special"), '[data-mart-batch="all-in"]').click();
        const pokemon = await sale("pokemon_result");
        equal([pokemon.quantity, pokemon.amount], [sellable, sellable * 50], "PC receipt totals");
        const t1 = {name:"Évoli", iv:94, tier:1, shiny:false, level:5, nature:"Calma", price:50};
        equal(pokemon.pokemon.filter(row => row.tier === 1), locale === "pt-BR"
            ? [t1, ...Array.from({length: 7}, () => ({...t1, name:"T1 elegível"}))]
            : [t1], "T1 record uses the card nature and confirmation price");
        equal(pokemon.lines[0], {name:"Évoli", quantity:1, level:5, price:50}, "regular sale quote lines");
        const extra = [];
        const collection = await sale("pc_collection", {}, ({pokemon}) => extra.push(...pokemon));
        const detailed = [...pokemon.pokemon, ...extra];
        equal(collection, {
            in_pc: [3, 1],
            sold_without_details: expectedByTier.map((count, index) =>
                count - detailed.filter(row => row.tier === index + 1).length),
        }, "all tiers are counted, excluding fichas already recorded");
        if (locale === "pt-BR") {
            equal(collection.sold_without_details.slice(2, 4), [1, 1], "off-page T3 and T4 are counted");
            expect(collection.sold_without_details[4] > 2000, "off-page T5 counts were lost");
        }
        equal(extra.filter(row => row.tier === 1).length, locale === "pt-BR" ? 2 : 0,
            "T1 omitted by the quote come from the verified roster");
        const t2 = pokemon.pokemon.filter(row => row.tier === 2);
        equal(t2, [{name:"T2 abaixo do limite", iv:93, tier:2, shiny:false, nature:"Calma",
            level:5, ...(locale !== "pt-BR" ? {price:50} : {})}], "confirmed T2 sale stores nature and a verified price");
        expect(pokemon.pokemon.some(row => row.name === "Comum") === (locale === "pt-BR"),
            "ordinary sold Pokémon on the selected page are recorded without walking unfiltered pages");
        expect([...extra, ...pokemon.pokemon.filter(row => row.tier > 2)].every(row => !("price" in row)),
            "no invented individual price");
        equal(pc.mons.map(mon => mon.id).sort(), favorites, "only the protected Pokémon remain");
        equal([preview.moves.length, pc.moves.length], [0, 0], "no unfiltered PC pagination even with 57 pages");
        at(await sale("pc_cleanup"), ".close").click();
        await sale("pc_closed");
        if (locale === "pt-BR") {
            box = [["limited", "Comum", 5, 50]];
            renderPc("limited-tiers");
            await sale("protect", protectSettings);
            at(await sale("pokemon_prepare"), '[data-pcs="sell"]').click();
            at(await sale("pokemon_confirm"), '[data-mart-batch="yes"]').click();
            equal((await sale("pokemon_result")).quantity, 1, "unavailable extra filters do not block a verified sale");
            equal(await sale("pc_collection"), {
                in_pc: [0, 0], sold_without_details: [0, 0],
            }, "unavailable tiers are not emitted as zero additional sales");
            at(await sale("pc_cleanup"), ".close").click();
            await sale("pc_closed");
            box = [["one", "Comum", 5, 50], ["two", "Comum", 5, 50]];
            const partial = renderPc("partial-sale");
            await sale("protect", protectSettings);
            at(await sale("pokemon_prepare"), '[data-pcs="sell"]').click();
            at(await sale("pokemon_confirm"), '[data-mart-batch="yes"]').click();
            equal(await sale("pokemon_result"),
                {message:"1 Pokémon vendidos", quantity:1, amount:50, partial:true}, "confirmed partial sale receipt");
            equal(partial.mons.length, 1, "partial sale left a Pokémon unsold");
            at(await sale("pc_cleanup"), ".close").click();
            await sale("pc_closed");
        }
        at(await ok("open", { desktop: "locate" }), "[data-act=shop]").click();
        equal((await ok("open", { desktop: "wait" })).return_to, { name: "hunt", title: "Route A" },
            "return target still present after PC");


        renderLoot(12345);
        at(await sale("loot_prepare"), "[data-loot=loot]").click();
        const lootQuote = $(".mart-confirm p");
        const lootText = lootQuote.textContent;
        lootQuote.textContent = lootText.replace("₽", "$");
        expect((await ask("sale", { phase: "loot_confirm" })).error, "wrong loot currency accepted");
        lootQuote.textContent = lootText;
        at(await sale("loot_confirm"), "[data-loot-yes]").click();
        const loot = await sale("loot_result");
        equal([loot.quantity, loot.amount, soldCount], [12345, 24690, locale === "pt-BR" ? 4 : 2], "loot receipt");
        equal(loot.lines, [{name:"Pó de Estrela", quantity:12344}, {name:"Pepita", quantity:1}], "loot breakdown");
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
