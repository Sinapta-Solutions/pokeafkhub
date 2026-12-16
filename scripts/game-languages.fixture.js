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
    while (reply.ok?.pc_click || reply.ok?.favorites || reply.ok?.pokemon_roster
        || (params.phase === "pc_collection" && reply.ok?.pokemon)) {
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
let box, modal, banner, hud, deferCartSlider = false, directCart = false, delayedPurchase = 0, hidePurchaseReceipt = false;
function coverHud() {
    root.insertAdjacentHTML("beforeend", `<aside style="position:fixed;inset:0;z-index:9999">
        <button class="close">Fechar</button><button>Ver</button></aside>`);
    const overlay = root.lastElementChild;
    overlay.onclick = () => { overlay.dataset.clicked = "yes"; };
    return overlay;
}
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
        equal(clicks, coverScreen ? [0, 1, 0] : [0, 0, 0], "only an obstructing notice was closed");
        expect(all[0].isConnected, "unrelated shiny notice was removed");
        for (const notice of all) notice.remove();
    };
}
async function stackHuntShinies(readOnly = false) {
    const back = $(".hunt.back");
    const { left, top, width, height } = back.getBoundingClientRect();
    const before = [boughtCount, soldCount, restoreCount];
    let destination;
    back.addEventListener("click", () => { destination = back.title; }, { once: true });
    const stack = document.createElement("aside");
    stack.className = "social-toasts";
    stack.setAttribute("aria-live", "polite");
    // Anchor the stack to the fixture HUD so the next card slides over the same control.
    stack.style.cssText = `position:fixed;z-index:9999;left:${left}px;top:${top}px;width:260px`;
    root.append(stack);
    const hits = [];
    const covering = () => document.elementFromPoint(left + width / 2, top + height / 2)?.closest(".st-card");
    for (const id of ["older", "newer"]) {
        const card = document.createElement("article");
        card.className = "st-card is-shiny is-big";
        card.setAttribute("role", "status");
        card.style.cssText = "position:relative;height:96px";
        card.innerHTML = `<small class="st-eyebrow">Shiny capturado!</small>
            <div class="st-x"><strong>${id}</strong><div class="st-acts">
            <button type="button" class="primary" data-st="0">Ver ficha</button></div></div>
            <button type="button" class="st-close" data-st-close aria-label="Fechar notificação"
                style="position:absolute;right:0;top:0">×</button>`;
        stack.prepend(card);
        const drop = () => {
            card.classList.add("out");
            setTimeout(() => card.remove(), 180);
        };
        const timer = setTimeout(drop, 8000);
        card.onclick = event => {
            hits.push(event.target.closest("[data-st-close]") && covering() === card ? id : "unsafe");
            clearTimeout(timer);
            drop();
        };
        expect(covering() === card, "new Shiny card must cover the Hunt return");
        if (id === "older") await new Promise(resolve => setTimeout(resolve, 60));
    }
    return () => {
        equal(hits, readOnly ? [] : ["newer", "older"], "probes are read-only and cleanup clicks only the two X buttons");
        equal(destination, current[7] + "Route A", "the original Hunt destination was clicked");
        expect(!stack.childElementCount && $(".hunt.on") && !$(".hunt.back"), "Hunt not restored after Shiny stack");
        equal([boughtCount, soldCount, restoreCount], [before[0], before[1], before[2] + 1],
            "Shiny recovery must return once without another transaction");
        stack.remove();
    };
}
const renderHud = () => {
    hud.innerHTML = `<div class="hud-player"><button class="hud-trainer-name" data-act="trainer">Évoli训练</button>
      <span class="hud-trainer-level">${current[0] === "zh-CN" ? "１２级" : "Lv. 12"}</span></div>
      <nav class="hud-topbar"><button data-act="pc">电脑</button></nav>
      <div class="hud-quick"><button class="mart" data-act="shop">M</button>
      <button class="hunt ${activity === "hunt" ? "on" : activity === "return" ? "back" : ""}" data-act="hunt"
        ${activity === "fish" ? "hidden" : ""} title="${activity === "hunt" ? "Iniciar ou parar a caça" : current[7] + "Route A"}"><span class="hud-act-rod" hidden>⌇</span>H</button>
      <button class="fish ${activity === "fish" ? "on" : ""}" data-act="fish" ${activity === "fish" ? "" : "hidden"}>F</button></div>
      <div class="ha-widget"><div class="ha-body"><div class="ha-tiles"><div class="ha-shiny"
        title="✦: ${group(12345)} ${current[8]} · ${group(2345)} ${current[9]}"><strong>12k</strong></div></div></div></div>
      <div class="target opponent"><span class="name" title="奇卡"></span><span class="lv">５０级</span></div>`;
    $("[data-act=shop]").onclick = () => { activity = "return"; renderHud(); renderMart("buy"); };
    const back = $(".hunt.back");
    if (back) back.onclick = () => { restoreCount++; activity = back.querySelector(".hud-act-rod").hidden ? "hunt" : "fish"; renderHud(); };
};
async function duringHuntCooldown(read, coverAfter = false) {
    const button = $(".hunt.back");
    const counter = document.createElement("span");
    counter.className = "hud-act-n";
    counter.textContent = "1s";
    let cleared;
    setTimeout(() => {
        button.classList.add("wait");
        button.setAttribute("aria-disabled", "true");
        button.append(counter);
    }, 240);
    setTimeout(() => button.setAttribute("aria-disabled", "false"), 480);
    setTimeout(() => button.classList.remove("wait"), 720);
    let overlay;
    const before = [boughtCount, soldCount, restoreCount];
    setTimeout(() => {
        counter.remove();
        if (coverAfter) {
            overlay = coverHud();
            setTimeout(() => { overlay.remove(); cleared = performance.now(); }, 400);
        } else cleared = performance.now();
    }, 960);
    const result = await read();
    if (coverAfter) {
        expect(overlay && !overlay.isConnected && !overlay.dataset.clicked, "unknown cover was touched");
        equal([boughtCount, soldCount, restoreCount], before, "waiting for a clear point repeated an action");
    }
    expect(cleared !== undefined && performance.now() - cleared >= 1500,
        "Hunt offered before the last cooldown signal had cleared for 1.5 seconds");
    return result;
}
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
    const mons = box.map(([id, name, tier, iv, classes = "", rawIv = iv, price = 50, nature = "Calma"]) => ({
        id, name, tier, iv, rawIv, shiny: classes.includes("shiny"), favorite: classes.includes("fav"),
        staff: classes.includes("staff"), tradeHold: classes.includes("trade") && !classes.includes("trade-only"),
        tradeOnly: classes.includes("trade-only"), zeroBid: classes.includes("zero-bid"),
        price: classes.includes("zero-bid") ? 0 : price, nature,
    }));
    const team = {id:"team", name:"Inicial", tier:1, iv:100, shiny:false, favorite:true};
    const selected = new Set();
    let filters = {}, expanded = false, selecting = false, page = 0, quote = null, receipt = "";
    const moves = [], pageMoves = [], modeStates = [];
    let marks = 0, closedAt = performance.now(), selectedAt = 0;
    const matches = () => mons.filter(mon => (!filters.tier || mon.tier === filters.tier)
        && (!filters.iv || mon.rawIv >= filters.iv) && (!filters.shiny || mon.shiny)
        && (!filters.fav || mon.favorite));
    const eligible = () => mons.filter(mon => selected.has(mon.id) && !mon.favorite && !mon.shiny
        && !mon.staff && !mon.tradeHold && !mon.zeroBid);
    const value = rows => rows.reduce((sum, mon) => sum + mon.price, 0);
    const button = (attrs, label, on = true) => '<button ' + attrs + (on ? '' : ' disabled') + '>' + label + '</button>';
    function select(filter, values) {
        return '<select aria-hidden="true" hidden data-pc-' + filter + '>' + values.map(n => '<option value="' + n + '"'
            + (Number(n) === (filters[filter] ?? 0) ? ' selected' : '') + '>' + n + '</option>').join('') + '</select>';
    }
    const show = () => {
        const results = matches();
        const pageRows = results.slice(page * 40, (page + 1) * 40);
        const pages = Math.ceil(results.length / 40);
        const activeCount = Object.values(filters).filter(Boolean).length;
        const card = mon => '<button class="t5-mon t' + mon.tier + (mon.favorite ? ' fav' : '') +
            (mon.shiny ? ' shiny' : '') + '" data-pc="' + mon.id + '"' +
            (selecting ? ' aria-pressed="' + selected.has(mon.id) + '"' : '') +
            '><span class="pcx-top"><strong>' + mon.name + '</strong></span><span class="pcx-iv"><b>' +
            group(mon.iv) + '%</b></span><span class="pcx-lv">Nv. 5</span>' +
            (selecting && !mon.shiny && !mon.favorite && mon.price && mode !== "missing-price"
                ? '<span class="pcx-price">' + money(mon.price + (mode === "wrong-card-price" ? 1 : 0)) + '</span>'
                : '<span class="pcx-nat">' + mon.nature + '</span>') +
            (mon.staff ? '<span class="pcx-held pcx-staff">Bloqueado</span>' : '') +
            (mon.tradeHold ? '<span class="pcx-held" title="' + (mode === "unknown-hold" ? 'Indisponível' : 'Trava da troca: fica no PC por mais 23h 10min') + '">23h 10min</span>' : '') +
            (mon.tradeOnly ? '<span class="pcx-held" title="Trava da troca: pode jogar, mas só pode ser trocado, anunciado ou enviado daqui a 2h">2h</span>' : '') +
            '</button>';
        const pager = pages > 1 ? '<span class="t5-pc-pages">' +
            button('data-pc-page="-1"', '←', page > 0) + '<b>' + (page + 1) + ' / ' + pages + '</b>' +
            button('data-pc-page="1"', '→', page + 1 < pages) + '</span>' : '';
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
                    (mode === "wrong-iv" ? 100 : mon.iv) + '%<b>' + money(mon.price) + '</b></li>').join('') +
                (specials.length > 8 ? '<li class="mart-more-li">e mais ' + (specials.length - 8) + '</li>' : '') +
                '</ul>' + button('data-mart-batch="all-in"','Vender todos') :
                '<strong>Vender ' + group(quote.sold.length) + ' Pokémon por ' + money(value(quote.sold) + (mode === "wrong-quote" ? 1 : 0)) +
                '?</strong><p><span>Até 1 hora.</span>' + (specials.length ? '<span>Inclui ' + specials.length + ' especiais (IV Tier 1).</span>' : '') +
                '</p><ul>' + quote.sold.slice(0, 6).map(mon =>
                    '<li>' + mon.name + ' · Nv. 5<b>' + money(mon.price) + '</b></li>').join('') +
                '</ul>' + button('data-mart-batch="yes"','Confirmar venda')) + '</section></section>';
        const sellable = eligible().length;
        const selection = selecting && !quote ? '<div class="pcx-selbar"><span class="pcx-count"><b>' + group(selected.size) +
            '</b></span>' + button('data-pcs="found"', 'Marcar filtrados (' + results.filter(mon => !selected.has(mon.id)).length + ')') +
            button('data-pcs="fav"', 'Favoritar') + button('data-pcs="sell"', sellable ?
                'Vender no Market (' + group(sellable) + ') por ' + money(value(eligible())) : 'Vender no Market', !!sellable) + '</div>' : '';
        openModal('<section class="t5-pc"><section data-pc-zone="party"><span class="t5-count">1/6</span>' + card(team) +
            '</section><section data-pc-zone="box"><span class="t5-count">' + group(mons.length) +
            '</span><div class="pcx-sum-c fav"><b>' + group(1 + mons.filter(mon => mon.favorite).length) + '</b></div>' +
            button('data-pc-filters aria-expanded="' + expanded + '"', 'Filtros' + (activeCount ? '<b class="t5-pc-fn">' + activeCount + '</b>' : '')) + pager +
            filterPanel + Object.keys(filters).filter(key => filters[key])
                .map(key => '<button data-pc-rmf="' + key + '"></button>').join('') + pageRows.map(card).join('') +
            pager +
            '</section>' + button('data-pc-select aria-pressed="' + selecting + '"', 'Selecionar') + selection + quotePanel +
            (receipt ? '<p class="pcx-sale-note"><span>' + receipt + '</span></p>' : '') + '</section>');
        const eligibleSlots = [...modal.querySelectorAll('[data-pc-zone="box"] .t5-mon')]
            .filter(card => !card.classList.contains("fav") && !card.classList.contains("shiny"));
        modeStates.push({selecting,
            nature: eligibleSlots.length > 0 && eligibleSlots.every(card => Boolean(card.querySelector(".pcx-nat"))),
            price: eligibleSlots.length > 0 && eligibleSlots.every(card => Boolean(card.querySelector(".pcx-price"))),
            ariaAbsent: !selecting && [...modal.querySelectorAll('[data-pc-zone="box"] .t5-mon')]
                .every(card => !card.hasAttribute("aria-pressed"))});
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
        for (const control of root.querySelectorAll('[data-pc-page]')) control.onclick = () => {
            const direction = Number(control.dataset.pcPage);
            if (direction === 1) moves.push({...filters});
            pageMoves.push({from:page + 1, direction});
            if (mode === "loading-page") return;
            if (mode === "duplicate-page") {
                show();
                return;
            }
            if (mode === "growth-on-page" && direction === 1 && !mons.some(mon => mon.id === "late-growth")) {
                mons.push({id:"late-growth", name:"Novo", tier:5, iv:50, rawIv:50, shiny:false, favorite:false});
            }
            page += mode === "wrong-page" && direction === 1 ? 2 : direction;
            show();
        };
        bind('[data-pcs="sell"]', () => { quote = {sold: eligible(), warned: false}; });
        for (const mon of pageRows) {
            bind('[data-pc="' + mon.id + '"]', () => { selected.has(mon.id) ? selected.delete(mon.id) : selected.add(mon.id); });
        }
        const sell = () => {
            const sold = mode === "partial-sale" ? quote.sold.slice(0, 1) : quote.sold;
            for (const mon of sold) mons.splice(mons.indexOf(mon), 1);
            receipt = "Vendeu " + group(sold.length) + " Pokémon por " + money(value(sold)) + ".";
            soldCount++;
            quote = null;
        };
        bind('[data-mart-batch="yes"]', () => { if (specials.length) quote.warned = true; else sell(); });
        bind('[data-mart-batch="all-in"]', sell);
    };
    show();
    return { moves, pageMoves, mons, modeStates, currentPage: () => page + 1, marks: () => marks };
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
    banner.textContent = "";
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
                const finish = () => {
                    if (hidePurchaseReceipt) return;
                    boughtCount++;
                    renderStock(stock + count);
                    banner.textContent = finishText(count);
                };
                if (directCart) {
                    if (delayedPurchase) setTimeout(finish, delayedPurchase);
                    else finish();
                    return;
                }
                $(".controls").insertAdjacentHTML("beforeend", `<div class="mart-buy-confirm"><p>${current[3]} ${group(count)}× ${item} ${current[4]} <b>${money(count * 2)}</b>?</p>
                  <button data-mart-buy-yes="potion">Y</button><button data-mart-buy-no>N</button></div>`);
                $("[data-mart-buy-yes]").onclick = () => {
                    $(".mart-buy-confirm").remove();
                    if (delayedPurchase) setTimeout(finish, delayedPurchase);
                    else finish();
                };
                $("[data-mart-buy-no]").onclick = () => $(".mart-buy-confirm").remove();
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
          <div class="mart-confirm-acts"><button data-loot-yes>Y</button><button data-loot-no>N</button></div></div>`);
        $(".mart-confirm-acts").insertAdjacentHTML("beforebegin",
            `<p class="mw-sub">Pó de Estrela ×${group(count - 1)}, Pepita ×${group(1)}</p>`);
        $("[data-loot-yes]").onclick = () => { soldCount++; renderLoot(0); };
        $("[data-loot-no]").onclick = () => $(".mart-confirm").remove();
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
const confirmInDocument = (documentToken, character,
    request = { action: "open", origin: location.origin, desktop: "stock", items: ["Poção"] }) =>
    new Promise(resolve => {
    receive({ type: "pokeafk.hub.shop.request", request: {
        ...request,
    }, documentToken, id: 21, character }, { id: "fake", url: "mock://worker.js" },
    response => setTimeout(() => resolve(response), 0));
});

async function verifyCollectionVisit(token) {
    const frame = () => messages.findLast(m => m.summary?.pc_counts !== undefined)?.summary;
    const sheet = (name, html) => {
        modal.hidden = false;
        modal.classList.add("open");
        modal.innerHTML = `<section class="sheet" data-win="${name}"><header class="band">
            <button class="close" aria-label="Fechar">×</button></header>${html}</section>`;
        $(".close").onclick = close;
    };
    const pc = $(".hud-topbar [data-act=pc]");
    pc.onclick = () => sheet("pc", `<button data-pc-filters aria-expanded="false">Filtros</button>
        <section data-pc-zone="party"><button class="t5-mon t1" data-pc="team">Equipe</button></section>
        <section data-pc-zone="box"><span class="t5-count">3</span>
        <button class="t5-mon t1" data-pc="a">A</button><button class="t5-mon t1" data-pc="b">B</button>
        <button class="t5-mon t2" data-pc="c">C</button></section>`);
    hud.insertAdjacentHTML("beforeend", '<button class="hud-pmenu-btn" data-act="playerMenu" aria-expanded="false">Menu</button><div id="hud-pmenu" hidden><button data-act="catchManage">Gerenciar captura</button></div>');
    const menu = $("#hud-pmenu");
    $(".hud-pmenu-btn").onclick = () => { menu.hidden = !menu.classList.toggle("open"); };
    const name = $(".target .name").title;
    let shiny = false, query = "", locked = false;
    const list = () => {
        sheet("capman", `<div class="cmg">
            <button data-cmg-tab="n" aria-selected="${!shiny}">Comum</button>
            <button data-cmg-tab="s" aria-selected="${shiny}">Shiny</button>
            <input data-cmg-q><select data-cmg-order><option>Ordem</option></select>
            <input type="checkbox" data-cmg-missing><input type="checkbox" data-cmg-all>
            <button class="cmg-tr" data-cmg-dex="3"><span class="cmg-mon-x"><strong>${name}</strong></span></button>
            </div>`);
        $("[data-cmg-q]").value = query;
        $("[data-cmg-q]").oninput = e => { query = e.target.value; };
        for (const tab of modal.querySelectorAll("[data-cmg-tab]")) {
            tab.onclick = () => { shiny = tab.dataset.cmgTab === "s"; list(); };
        }
        $(".cmg-tr").onclick = () => {
            const metric = (label, count) => `<div class="cmg-calc-metric"><span class="cmg-metric-label">${label}</span><strong>${count}</strong></div>`;
            sheet("capman", `<div class="cmg"><button data-cmg-back>Voltar</button>
                <div class="cmg-calc-panel${locked ? " cmg-calc-locked" : ""}"><div class="cmg-calc-hero ${shiny ? "shiny" : ""}">
                <span class="cmg-calc-number">#003</span><div class="cmg-calc-identity"><strong>${name}</strong></div></div>
                <details data-cmg-section="history"><summary>Histórico</summary>
                <div class="cmg-calc-history">${metric("Vistos", "1.245")}${metric("Capturados", "0")}</div>
                </details></div></div>`);
            $("[data-cmg-back]").onclick = list;
        };
    };
    $("[data-act=catchManage]").onclick = () => {
        $(".hud-pmenu-btn").click();
        list();
        setTimeout(list, 40);
    };
    const sampleStep = step => confirmInDocument(token, "Évoli训练", {
        action: "summary_effects", step, origin: location.origin,
        document_token: token, document_href: location.href,
    });
    const probe = () => sampleStep("open");
    equal(await probe(), { id: 21, ok: { done: true } }, "collection visit");
    const sample = frame();
    equal(sample?.collection_missing_calculator, false, "unlocked species history");
    equal(sample?.pc_counts, [2, 1], "PC excludes the team");
    equal(sample?.species_history, { name, seen: 1245, caught: 0 }, "current species Shiny history");
    expect(!shiny && !query && modal.hidden && menu.hidden, "collection visit restored the game");
    await new Promise(resolve => setTimeout(resolve, 61000));
    locked = true;
    await probe();
    equal(frame()?.collection_missing_calculator, true, "locked species history");
    equal(frame()?.species_history, null, "no counters published for locked history");
    expect(modal.hidden && menu.hidden, "locked sheet closed");

    await new Promise(resolve => setTimeout(resolve, 61000));
    let pages = 0;
    const slowPage = page => {
        pages++;
        sheet("pc", `<button data-pc-filters aria-expanded="false">Filtros</button>
            <div class="t5-pc-pages"><b>${page}/4</b><button data-pc-page="1">Next</button></div>
            <section data-pc-zone="box"><span class="t5-count">160</span>
            ${Array.from({length:40}, (_, i) => `<button class="t5-mon t1" data-pc="${page}-${i}">A</button>`).join("")}</section>`);
        $("[data-pc-page]").onclick = () => {
            if (page < 3) setTimeout(() => slowPage(page + 1), 1000);
        };
    };
    pc.onclick = () => slowPage(1);
    const slowStarted = Date.now();
    await probe();
    expect(Date.now() - slowStarted < 8000, "a slow direct visit must finish within the host reply budget");
    equal(pages, 3, "PC budget elapsed during pagination");
    expect(messages.some(m => m.type === "pokeafk.hub.dev.activity" && m.code === "summary_collection_pc_page"),
        "incomplete PC page has a scoped diagnostic");
    expect(modal.hidden, "PC closed after read deadline");
    equal(frame()?.pc_counts, null, "incomplete PC is unavailable");
    await new Promise(resolve => setTimeout(resolve, 61000));
    const normalMenu = $(".hud-pmenu-btn").onclick;
    $(".hud-pmenu-btn").onclick = null;
    pc.onclick = null;
    await probe();
    $(".hud-pmenu-btn").onclick = normalMenu;
    locked = false;
    pc.onclick = () => sheet("pc", '<section data-pc-zone="box"><span class="t5-count">0</span></section>');
    let reply = await probe();
    let dropRow = true, retried = false, repainted = false;
    let clicks = 0;
    while (reply.ok?.locate && clicks++ < 15) {
        if (retried && shiny && query === name && !repainted && $(".cmg-tr")) {
            // A fresh dexLog can rebuild the list while the host releases the overlay.
            list();
            repainted = true;
        }
        if (repainted && !shiny && !query && $(".cmg-tr")) list();
        const point = await sampleStep("point");
        expect(point.ok?.pointer, "collection location missing at " + clicks + JSON.stringify(point));
        const { x, y } = point.ok.pointer;
        const control = document.elementFromPoint(x,y);
        const input = new PointerEvent("pointerdown", { bubbles:true, button:0, isPrimary:true,
            pointerType:"mouse", clientX:x, clientY:y });
        Object.defineProperty(input, "fixtureMouse", { value: true });
        // Covered game windows can deliver the click after the host resumes the probe.
        const delayed = control.closest(".cmg-tr");
        if (delayed && dropRow) {
            dropRow = false;
            reply = await sampleStep("continue");
            expect(reply.ok?.locate, "a missed history click must trigger owned panel cleanup");
            continue;
        }
        setTimeout(() => {
            // The game replaces the trainer HUD as experience updates.
            let delivered = control;
            if (control.matches(".hud-pmenu-btn")) {
                delivered = control.cloneNode(true);
                delivered.onclick = control.onclick;
                control.replaceWith(delivered);
            }
            delivered.dispatchEvent(input);
            delivered.click();
        }, delayed ? 250 : 0);
        await new Promise(resolve => setTimeout(resolve, 120));
        reply = await sampleStep("continue");
        if (reply.ok?.done && !dropRow && !retried) {
            retried = true;
            expect(!Object.hasOwn(frame(), "species_history"), "lost click cannot reset the previous history");
            equal(frame()?.pc_counts, [0, 0], "PC survives an interrupted history read");
            expect(modal.hidden && menu.hidden && !shiny && !query, "missed click restored owned panel");
            await new Promise(resolve => setTimeout(resolve, 12000));
            reply = await probe();
            expect(reply.ok?.locate, "retry incomplete collection before the next minute");
            clicks = 0;
        }
    }
    equal(reply, { id: 21, ok: { done: true } }, "native visit");
    equal(frame()?.pc_counts, [0, 0], "native PC");
    equal(frame()?.species_history, { name, seen:1245, caught:0 }, "native species");
    expect(retried && repainted && clicks >= 7 && modal.hidden && menu.hidden && !shiny && !query, "native read restored panels");
    equal([boughtCount, soldCount, restoreCount], [0, 0, 0], "collection query left Hunt intact");
    renderHud();
}

async function verifyAwayRecovery() {
    const counters = [boughtCount, soldCount, restoreCount];
    const clicks = [];
    const request = (action, desktop, character = "Évoli训练") =>
        confirmInDocument(currentToken(), character, { action, desktop, origin: location.origin,
            ...(action === "open" ? { items: [] } : { resume: "hunt", return_to: null }) });
    const probe = () => request("leave", "verify");
    const dismiss = () => request("leave", "after_close");
    const style = document.createElement("style");
    style.textContent = ".hud.world-hud.hf-pane.hf-pane .scene>.hud-quick { visibility:hidden }";
    root.append(style);
    const show = (restore = true) => {
        renderHud();
        hud.className = "hud world-hud hunting hf-pane hf-aw";
        const scene = document.createElement("div");
        scene.className = "scene";
        hud.append(scene);
        scene.append($(".hud-quick"));
        hud.insertAdjacentHTML("beforeend", '<div class="ha-widget aw-widget">' +
            '<section class="ha-pane aw-pane" data-win="away" role="dialog" aria-label="Enquanto você estava fora">' +
            '<header class="ha-head"><button type="button" class="ha-close aw-close" data-away="close">×</button></header>' +
            '<div class="ha-body">Offline</div><footer class="ha-actions"><button data-away="bag">Bolsa</button>' +
            '<button class="ha-action" data-away="ok">OK</button></footer></section></div>');
        const pane = $(".aw-pane");
        pane.onclick = event => {
            clicks.push(event.target.dataset.away);
            if (event.target.dataset.away !== "close") return;
            pane.hidden = true;
            if (restore) hud.classList.remove("hf-pane", "hf-aw");
        };
        return pane;
    };
    const offer = async () => equal((await probe()).error, "away_report_blocking", "only offer a close");
    const refused = (reply, label) => equal(reply.error, "A tela do jogo tem um painel que precisa ser conferido.", label);
    let pane = show();
    hud.classList.remove("hf-pane");
    expect((await probe()).ok?.restored && !pane.hidden, "visible Hunt must leave report alone");
    pane = show();
    pane.classList.add("aw-back");
    refused(await probe(), "returned-hunt report offered");
    pane.classList.remove("aw-back");
    pane.querySelector('[data-away="ok"]').dataset.away = "receive";
    refused(await request("open", "locate"), "receive offered");
    pane = show();
    pane.querySelector(".aw-close").classList.remove("aw-close");
    refused(await probe(), "unknown X offered");
    pane = show();
    pane.after(pane.cloneNode(true));
    refused(await probe(), "ambiguous report offered");
    pane = show();
    openModal('<div role="alertdialog" class="mart-confirm">Confirmar</div>');
    refused(await probe(), "confirmation ignored");
    close();
    await offer();
    pane.querySelector(".aw-close").replaceWith(pane.querySelector(".aw-close").cloneNode(true));
    expect((await dismiss()).error, "replaced close button accepted");
    await offer();
    expect((await request("leave", "after_close", "Outra Conta")).error, "other account accepted");
    equal(clicks, [], "a probe or rejected handoff clicked the report");
    await offer();
    equal((await dismiss()).ok, { restored: false }, "report closure is not Hunt proof");
    expect((await probe()).ok?.restored, "fresh Hunt proof after closing the report");
    equal(clicks, ["close"], "only the ordinary X was clicked");
    show();
    equal((await request("open", "locate")).error, "away_report_blocking", "blocked Mart offered");
    at((await request("open", "locate_after_panel_close")).ok, "[data-act=shop]");
    show(false);
    equal((await request("open", "locate")).error, "away_report_blocking", "second blocked Mart");
    expect((await request("open", "locate_after_panel_close")).error, "hidden Mart accepted after close");
    equal(clicks, ["close", "close", "close"], "no reward, OK, bag or second dismissal");
    equal([boughtCount, soldCount, restoreCount], counters, "report recovery performed another action");
    style.remove();
    hud.className = "";
    renderHud();
}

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
        const liveDocumentToken = currentToken();
        const liveRequest = {
            action: "live_discovery",
            origin: location.origin,
            step: "catalog",
            scan_id: "live-account-check",
            document_href: location.href,
            document_token: liveDocumentToken,
        };
        const wrongLiveCharacter = await confirmInDocument(liveDocumentToken, "Conta Incorreta", {
            ...liveRequest,
        });
        equal(wrongLiveCharacter, { id: 21, error: "live_discovery.scope.account_changed" },
            "live account guard diagnostic");
        const staleLiveDocument = await confirmInDocument("stale-document", "Évoli训练", liveRequest);
        equal(staleLiveDocument, { id: 21, error: "live_discovery.scope.document_changed" },
            "live document guard diagnostic");
        await pulses.get(5000)();
        const summary = messages.findLast(message => message.type.endsWith("summary")).summary;
        equal([summary.hunt.shiny_seen, summary.hunt.shiny_caught, summary.hunt_target.level], [12345, 2345, 50], "summary");

        if (locale === "pt-BR") {
            equal(summary.missing_calculator, null, "closed Capture panel");
            await verifyCollectionVisit(liveDocumentToken);
            output.textContent += "collection visit and species history PASS\nnative PC and species controls PASS\n";
            await verifyAwayRecovery();
            openModal(`<div class="mc"><div class="mc-main"><div class="mc-hero" data-section="capture"></div>
                <div class="mc-page"><div class="mc-stats"><div class="mc-stat is-text has-art">
                <span class="mc-stat-art"><svg class="mc-calc-ic" aria-label="Calculadora Simples"></svg></span>
                <span class="mc-stat-x"><small>Sua calculadora</small><b>Nenhuma</b></span>
                </div></div></div></div></div>`);
            const calculator = async () => {
                await Promise.resolve();
                await pulses.get(5000)();
                return messages.findLast(message => message.type.endsWith("summary")).summary.missing_calculator;
            };
            equal(await calculator(), { character: "Évoli训练", document_token: liveDocumentToken }, "no calculator");
            $(".mc-stat-x b").textContent = "Simples";
            equal(await calculator(), null, "equipped calculator");
            $(".mc-stat-x b").textContent = "Nenhuma";
            $(".mc-stat-x small").textContent = "Outra informação";
            equal(await calculator(), null, "unrelated stat");
            close();
            const openScreen = (name, body = "") => {
                openModal(body);
                const root = modal.querySelector(".sheet");
                root.dataset.win = name;
                const button = root.querySelector("button.close");
                const band = document.createElement("div");
                band.className = "band";
                button.before(band);
                band.append(button);
                button.setAttribute("aria-label", "Fechar");
                return button;
            };
            const protectedPanel = async label => {
                equal((await ask("open", { desktop: "locate" })).error,
                    "A tela do jogo tem um painel que precisa ser conferido.", label);
                expect(modal.classList.contains("open"), "confirmation was closed");
                equal([activity, boughtCount, soldCount], ["hunt", 0, 0], label);
                close();
            };
            openScreen("market", '<div class="mk-ask" role="alertdialog" aria-modal="true">Confirmação</div>');
            await protectedPanel("keep an RMT confirmation");
            openScreen("bag", '<div class="t5-pc"><button data-pc-select aria-pressed="true">Seleção</button></div>');
            await protectedPanel("keep a pending selection");
            for (const selector of ["battle-overlay", "evo", "arp-back", "reconnect"]) {
                openScreen("guarded", '<div class="' + selector + '">Estado ativo</div>');
                await protectedPanel("keep active " + selector);
            }
            openScreen("survival", '<iframe title="Survival" style="width:100px;height:100px"></iframe>');
            await protectedPanel("keep active Survival");
            openScreen("unknown-prompt", '<div role="dialog"><button>Confirmar</button></div>');
            await protectedPanel("keep an unknown confirmation");
            openScreen("critical", '<div role="alertdialog" aria-modal="true">Confirmação</div>');
            root.insertAdjacentHTML("beforeend", `<aside class="social-toasts" style="position:fixed;inset:0;z-index:9999">
                <article class="st-card is-shiny" style="width:100%;height:100%"><button data-st-close>×</button></article></aside>`);
            const overCritical = root.lastElementChild;
            let criticalNoticeClicks = 0;
            overCritical.querySelector("button").onclick = () => { criticalNoticeClicks++; };
            await protectedPanel("keep a critical modal under a notification");
            equal(criticalNoticeClicks, 0, "critical modal takes priority over notice dismissal");
            expect(overCritical.isConnected, "notice over critical modal remains intact");
            overCritical.remove();
            let closed = 0;
            const first = openScreen("market", '<div class="mk-home">Mercado da comunidade</div>');
            first.onclick = () => {
                closed++;
                close();
                const second = openScreen("test-unknown", "<p>Outro painel de navegação</p>");
                second.onclick = () => { closed++; close(); };
            };
            const entry = await ok("open", { desktop: "locate" });
            equal(closed, 2, "close successive game panels using only their close controls");
            at(entry, "[data-act=shop]");
            equal([activity, boughtCount, soldCount], ["hunt", 0, 0], "prepare then locate, without a transaction");
            const panelClose = openScreen("market", '<div class="mk-home">Mercado da comunidade</div>');
            const bounds = panelClose.getBoundingClientRect();
            root.insertAdjacentHTML("beforeend", `<aside class="social-toasts" style="position:fixed;z-index:9999;left:${bounds.left}px;top:${bounds.top}px;width:${bounds.width}px;height:${bounds.height}px">
                <article class="st-card is-shiny" style="width:100%;height:100%"><button data-st-close style="position:absolute;inset:0">×</button></article></aside>`);
            const overClose = root.lastElementChild;
            let noticeCloses = 0;
            overClose.querySelector("button").onclick = () => { noticeCloses++; overClose.remove(); };
            let panelCloses = 0;
            panelClose.onclick = () => { panelCloses++; close(); };
            at(await ok("open", {desktop:"locate"}), "[data-act=shop]");
            equal([noticeCloses, panelCloses, boughtCount, soldCount], [1, 1, 0, 0],
                "only the notice covering the panel close is dismissed before retrying");
            const floating = coverHud();
            setTimeout(() => floating.remove(), 2100);
            at(await ok("open", { desktop: "locate" }), "[data-act=shop]");
            expect(!floating.isConnected && !floating.dataset.clicked, "wait out unknown overlay without clicking Fechar");
            const invasion = coverHud();
            invasion.id = "moltres-call";
            invasion.insertAdjacentHTML("afterbegin", '<div class="mc-head"><button class="mc-x">×</button></div>');
            invasion.querySelector(".mc-x").onclick = event => { event.stopPropagation(); invasion.remove(); };
            at(await ok("open", { desktop: "locate" }), "[data-act=shop]");
            expect(!invasion.isConnected && !invasion.dataset.clicked, "only dismiss the invasion through its header X");
        }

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

            const direct = { ...order, quantity: 1, total: 2 };
            directCart = true;
            delayedPurchase = 6500;
            renderStock(order.before);
            at(await ok("buy", { ...direct, desktop: "item" }), "[data-mart-sel]").click();
            at(await ok("buy", { ...direct, desktop: "cart" }), "[data-mart-buy]").click();
            equal(await ok("buy", { ...direct, desktop: "confirm" }), { stock: 12346 },
                "a delayed direct purchase is confirmed without another click");
            equal(boughtCount, 3, "direct checkout sends exactly once");
            directCart = false;
            delayedPurchase = 0;

            renderStock(order.before);
            at(await ok("buy", { ...order, desktop: "item" }), "[data-mart-sel]").click();
            at(await ok("buy", { ...order, desktop: "cart" }), "[data-mart-buy]").click();
            const leave = { resume:"hunt", return_to:observed.return_to };
            equal(await ok("leave", { ...leave, desktop:"probe" }), { ready:false },
                "checking the market leaves an open confirmation untouched");
            expect($(".mart-buy-confirm"), "probe did not cancel the player's quote");
            const pending = { name:order.name, quantity:order.quantity, total:order.total, origin:location.origin };
            expect((await ask("leave", { ...leave, pending:{...pending, total:1}, desktop:"locate" })).error,
                "a quote with different terms is never cancelled");
            expect($(".mart-buy-confirm"), "mismatched checkout remains untouched");
            at(await ok("leave", { ...leave, pending, desktop:"locate" }), ".close");
            expect(!$(".mart-buy-confirm"), "the routine can cancel its own matching quote before leaving");
            equal(boughtCount, 3, "recovery did not buy again");

            hidePurchaseReceipt = true;
            renderStock(order.before);
            at(await ok("buy", { ...order, desktop: "item" }), "[data-mart-sel]").click();
            at(await ok("buy", { ...order, desktop: "cart" }), "[data-mart-buy]").click();
            at(await ok("buy", { ...order, desktop: "confirm" }), "[data-mart-buy-yes]").click();
            expect((await ask("buy", { ...order, desktop: "receipt" })).error?.includes("o recibo não apareceu"),
                "a separate submit without receipt remains uncertain");
            hidePurchaseReceipt = false;
        }

        const leave = { resume: "hunt", return_to: observed.return_to };
        at(await ok("leave", { ...leave, desktop: "locate" }), ".close").click();
        if (locale === "pt-BR") {
            current = locales[1];
            renderHud();
            const afterClose = { ...leave, desktop: "after_close" };
            const beforeBlockedReturn = [boughtCount, soldCount, restoreCount];
            const blockedReturn = async (prepare, code, detail) => {
                await ok("leave", { ...leave, desktop: "locate" });
                const cleanup = prepare();
                try {
                    equal((await ask("leave", afterClose)).error, code, detail);
                } finally {
                    cleanup();
                }
            };
            await blockedReturn(() => {
                const martButton = $("[data-act=shop]");
                martButton.disabled = true;
                return () => { martButton.disabled = false; };
            }, "shop_return_market_unavailable", "disabled Mart blocks the normal return");
            await blockedReturn(() => {
                activity = "hunt";
                renderHud();
                return () => { activity = "return"; renderHud(); };
            }, "Uma atividade já estava ativa antes do retorno.", "an already active activity blocks a second return");
            await blockedReturn(() => {
                openModal("<div>Confirme no jogo</div>");
                return close;
            }, "shop_return_panel_open", "an open game panel blocks the normal return");
            await blockedReturn(() => {
                const pending = document.createElement("div");
                pending.innerHTML = '<div class="mart-mw"><div class="mart-special">Confirmação</div></div>';
                root.append(pending);
                return () => pending.remove();
            }, "shop_return_confirmation_pending", "a pending market action blocks the normal return");
            await blockedReturn(() => {
                const report = document.createElement("div");
                report.className = "ha-pane";
                root.append(report);
                return () => report.remove();
            }, "shop_return_report_open", "an open report blocks the normal return");
            const returnWithTrustedInput = async (type, input) => {
                await ok("leave", { ...leave, desktop: "locate" });
                const addEventListener = window.addEventListener;
                let handler;
                window.addEventListener = function (name, listener, options) {
                    if (name === type && options?.signal) handler = listener;
                    return addEventListener.call(this, name, listener, options);
                };
                try {
                    const pending = ask("leave", afterClose);
                    await new Promise(resolve => setTimeout(resolve, 0));
                    expect(typeof handler === "function", `the ${type} return guard was installed`);
                    handler({ ...input, type, isTrusted: true });
                    return await pending;
                } finally {
                    window.addEventListener = addEventListener;
                }
            };
            const stationaryReturn = await returnWithTrustedInput("pointermove", { movementX: 0, movementY: 0 });
            expect(stationaryReturn.ok?.pointer,
                `a stationary trusted pointer event does not interrupt the normal return (${stationaryReturn.error ?? JSON.stringify(stationaryReturn)})`);
            equal((await returnWithTrustedInput("pointermove", { movementX: 1, movementY: 0 })).error,
                "shop_return_interrupted", "trusted pointer movement still interrupts the normal return");
            equal((await returnWithTrustedInput("pointerdown", {})).error,
                "shop_return_interrupted", "trusted pointer press still interrupts the normal return");
            equal((await returnWithTrustedInput("keydown", {})).error,
                "shop_return_interrupted", "trusted key press still interrupts the normal return");
            equal([boughtCount, soldCount, restoreCount], beforeBlockedReturn,
                "return diagnostics did not buy, sell, or click the Hunt control");
            await ok("leave", { ...leave, desktop: "locate" });
        }
        const initialShinies = locale === "pt-BR" ? await stackHuntShinies() : null;
        const locateReturn = () => ok("leave", { ...leave, desktop: "after_close" });
        const returnButton = at(["en", "es"].includes(locale) ? await duringHuntCooldown(locateReturn, locale === "es")
            : await locateReturn(), ".hunt.back");
        if (locale === "en") {
            // A receipt is already confirmed, but the game still offers the same route after one click.
            const restore = returnButton.onclick;
            returnButton.onclick = () => { restoreCount++; };
            returnButton.click();
            equal((await ask("leave", { ...leave, desktop: "verify" })).error, "hunt_return_available",
                "a persistent return offer is not proof of an active Hunt");
            equal([boughtCount, soldCount, restoreCount], [1, 0, 1], "verification repeated an action");
            returnButton.onclick = () => {
                root.insertAdjacentHTML("beforeend", '<div class="zone-fade on">Travelling</div>');
                setTimeout(() => { $(".zone-fade").remove(); restore(); }, 720);
            };
            at(await locateReturn(), ".hunt.back").click();
        } else {
            returnButton.click();
        }
        await ok("leave", { ...leave, desktop: "verify" });
        equal(restoreCount, locale === "en" ? 2 : 1, "bounded return clicks");
        if (locale === "en") {
            expect((await ask("leave", { ...leave, desktop: "after_close" })).error, "third pointer after proof");
            equal([boughtCount, soldCount, restoreCount], [1, 0, 2], "fallback repeated a transaction");
        }
        initialShinies?.();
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
        const unknownProbe = { resume: "hunt", return_to: null, desktop: "verify" };
        const recoveryProbe = { ...unknownProbe, return_to: observed.return_to };
        equal(await ok("leave", unknownProbe), {
            restored: true, activity: "hunt", market_open: false, return_visible: false,
        }, "reconnect probe confirms Hunt without clicking");
        const returnsBeforeProbe = restoreCount;
        activity = "return";
        renderHud();
        const unknown = await ask("leave", unknownProbe);
        expect(unknown.error && unknown.error !== "hunt_return_available", "legacy pending adopted a new route");
        const probeButton = $(".hunt.back");
        const initialScroll = [scrollX, scrollY];
        let probeScrolls = 0;
        probeButton.scrollIntoView = () => { probeScrolls++; };
        try {
            equal((await ask("leave", recoveryProbe)).error, "hunt_return_available",
                "an available return is not an active Hunt, even with a target");
            equal(probeScrolls, 0, "a return probe must never scroll the game");
            equal([scrollX, scrollY], initialScroll, "return probe kept the scroll position");
        } finally {
            delete probeButton.scrollIntoView;
        }
        equal(restoreCount, returnsBeforeProbe, "Hunt probe did not click the return button");
        const resumeHunt = { ...recoveryProbe, desktop: "after_close" };
        $(".hunt.back").title = current[7] + "Route B";
        expect((await ask("leave", resumeHunt)).error, "changed destination accepted after probe");
        const retry = await ask("leave", recoveryProbe);
        expect(retry.error && retry.error !== "hunt_return_available", "second probe accepted Route B");
        const untitledRetry = await ask("leave", unknownProbe);
        expect(untitledRetry.error && untitledRetry.error !== "hunt_return_available", "null retry adopted Route B");
        expect((await ask("leave", resumeHunt)).error, "a consumed offer was reused");
        equal(restoreCount, returnsBeforeProbe, "changed destination was clicked");
        activity = "hunt";
        renderHud();
        $("[data-act=shop]").click();
        expect((await ask("leave", recoveryProbe)).error, "Hunt probe accepted an open Mart");
        expect(heading(), "Hunt probe did not close the Mart");
        equal(restoreCount, returnsBeforeProbe, "Hunt probe did not click while the Mart was open");
        $("button.close").click();
        const transactions = [boughtCount, soldCount];
        if (locale === "pt-BR") {
            equal((await duringHuntCooldown(() => ask("leave", recoveryProbe))).error,
                "hunt_return_available", "return before HUD change");
            $(".hunt.back").classList.add("wait");
            expect((await ask("leave", resumeHunt)).error, "cooldown reappeared after offer");
            $(".hunt.back").classList.remove("wait");
            equal((await ask("leave", recoveryProbe)).error, "hunt_return_available", "return before brief wait");
            $(".hunt.back").setAttribute("aria-disabled", "true");
            $(".hunt.back").setAttribute("aria-disabled", "false");
            await Promise.resolve();
            expect((await ask("leave", resumeHunt)).error, "a brief intervening cooldown reused an old offer");
            equal((await ask("leave", recoveryProbe)).error, "hunt_return_available", "return before movement");
            $(".hunt.back").style.transform = "translateX(5px)";
            equal((await ask("leave", resumeHunt)).error, "shop_return_control_moved",
                "a moved control invalidated the old return offer");
            $(".hunt.back").style.transform = "";
            equal((await ask("leave", recoveryProbe)).error, "hunt_return_available", "return before expiry");
            await new Promise(resolve => setTimeout(resolve, 1100));
            equal((await ask("leave", resumeHunt)).error, "shop_return_offer_stale",
                "expired offer yielded a pointer");
            equal((await ask("leave", recoveryProbe)).error, "hunt_return_available", "return after cooldown");
            $(".hunt.back").classList.remove("back");
            expect((await ask("leave", resumeHunt)).error, "ordinary Hunt toggle accepted as a return");
            renderHud();
            equal((await ask("leave", recoveryProbe)).error, "hunt_return_available", "return before modal");
            openModal('<div class="mart-confirm"><button>Confirmar</button></div>');
            expect((await ask("leave", resumeHunt)).error, "return accepted after a confirmation appeared");
            expect($(".mart-confirm"), "recovery dismissed a confirmation");
            close();
        }
        equal((await ask("leave", recoveryProbe)).error, "hunt_return_available", "return ready");
        if (locale === "pt-BR") {
            // Summary blocked native delivery after the pointer was located.
            at(await ok("leave", resumeHunt), ".hunt.back");
            $(".hunt.back").title = current[7] + "Route B";
            const otherRoute = await ask("leave", recoveryProbe);
            expect(otherRoute.error && otherRoute.error !== "hunt_return_available",
                "a blocked pointer authorized a different route");
            $(".hunt.back").title = current[7] + "Route A";
            equal((await ask("leave", recoveryProbe)).error, "hunt_return_available", "original route available");
            at(await ok("leave", resumeHunt), ".hunt.back");
            equal((await ask("leave", recoveryProbe)).error, "hunt_return_available",
                "same destination must be offered again before dispatch");
            equal(restoreCount, returnsBeforeProbe, "locating a blocked return clicked it");
        }
        const lateShinies = locale === "pt-BR" ? await stackHuntShinies(true) : null;
        if (lateShinies) {
            expect((await ask("leave", resumeHunt)).error, "late Shiny stack must invalidate the old offer");
            equal(restoreCount, returnsBeforeProbe, "stale offer clicked through a Shiny card");
            equal((await ask("leave", recoveryProbe)).error, "hunt_return_available",
                "the original Hunt needs a fresh offer after the obstruction");
        }
        at(await ok("leave", resumeHunt), ".hunt.back").click();
        const proof = await ok("leave", recoveryProbe);
        lateShinies?.();
        equal(proof, {
            restored: true, activity: "hunt", market_open: false, return_visible: false,
        }, "only the fresh post-return probe confirms Hunt");
        equal(await ok("leave", recoveryProbe), proof, "lost verification reply must be repeatable");
        expect((await ask("leave", resumeHunt)).error, "read-only proof yielded a second pointer");
        equal(restoreCount, returnsBeforeProbe + 1, "one explicit return");
        equal([boughtCount, soldCount], transactions, "Hunt recovery repeated a transaction");
        if (locale === "pt-BR") {
            renderHud();
            expect((await ask("leave", recoveryProbe)).error, "a replacement HUD reused an earlier Hunt proof");
            $("[data-act=shop]").hidden = true;
            $("[data-act=shop]").disabled = true;
            expect((await ask("leave", unknownProbe)).error, "raid or guild war accepted as a Hunt");
        }
        activity = "hunt";
        renderHud();
        expect((await ask("sale", { phase: "pc_locate" })).error.includes("saída da caça"),
            "PC accepted a character still hunting");
        const saleVisit = await ok("open", { desktop: "locate" });
        equal(saleVisit.resume, "hunt", "activity before selling");
        const marketButton = at(saleVisit, "[data-act=shop]");
        if (locale === "pt-BR") {
            const openMarket = marketButton.onclick;
            marketButton.onclick = () => setTimeout(openMarket, 13000);
        }
        marketButton.click();
        await ok("open", { desktop: "wait" });
        at(await sale("close_mart"), ".close").click();
        at(await sale("pc_locate"), "[data-act=pc]");
        if (locale === "pt-BR") {
            const status = coverHud();
            status.setAttribute("role", "status");
            status.replaceChildren();
            setTimeout(() => status.remove(), 320);
            at(await sale("pc_locate"), "[data-act=pc]");
            expect(!status.isConnected && !status.dataset.clicked, "wait for the status covering PC without clicking");
            const interrupted = coverHud();
            setTimeout(() => {
                activity = "hunt";
                $(".hunt").className = "hunt on";
                interrupted.remove();
            }, 240);
            expect((await ask("sale", { phase: "pc_locate" })).error?.includes("saída da caça"),
                "recheck activity before returning the PC pointer");
            expect(!interrupted.dataset.clicked, "no generic dismissal during PC entry");
            activity = "return";
            renderHud();
            const noticeOverPc = closeButton => {
                const { left, top, width, height } = $("[data-act=pc]").getBoundingClientRect();
                root.insertAdjacentHTML("beforeend", `<aside class="social-toasts" style="position:fixed;z-index:9999;left:${left}px;top:${top}px;width:${width}px;height:${height}px">
                    <article class="st-card is-shiny" style="width:100%;height:100%">${closeButton ? "<button data-st-close>×</button>" : ""}</article></aside>`);
                return root.lastElementChild;
            };
            const transient = noticeOverPc(false);
            setTimeout(() => transient.remove(), 5000);
            at(await sale("pc_locate"), "[data-act=pc]");
            expect(!transient.isConnected, "the flow waited for the blocking shiny notice to expire");
            root.insertAdjacentHTML("beforeend", `<aside class="social-toasts" style="position:fixed;right:0;bottom:0;width:20px;height:20px">
                <article class="st-card is-shiny"><button data-st-close>×</button></article></aside>`);
            const unrelated = root.lastElementChild;
            let unrelatedCloses = 0;
            unrelated.querySelector("button").onclick = () => { unrelatedCloses++; unrelated.remove(); };
            const dismissible = noticeOverPc(true);
            let closes = 0;
            const dismiss = dismissible.querySelector("[data-st-close]");
            dismiss.style.cssText = "position:absolute;inset:0";
            dismiss.onclick = () => { closes++; dismissible.remove(); };
            at(await sale("pc_locate"), "[data-act=pc]");
            equal(closes, 1, "the close button is the only action taken on an overlapping notice");
            equal(unrelatedCloses, 0, "unrelated shiny notice remains visible");
            expect(unrelated.isConnected, "unrelated notice was removed");
            unrelated.remove();
            const firstNotice = noticeOverPc(true);
            let repeatedCloses = 0;
            const bindNoticeClose = notice => {
                const button = notice.querySelector("[data-st-close]");
                button.style.cssText = "position:absolute;inset:0";
                button.onclick = () => {
                    repeatedCloses++;
                    notice.remove();
                    if (repeatedCloses === 1) bindNoticeClose(noticeOverPc(true));
                };
            };
            bindNoticeClose(firstNotice);
            at(await sale("pc_locate"), "[data-act=pc]");
            equal(repeatedCloses, 2, "successive obstructing notices are rechecked individually");
            const expiring = noticeOverPc(false);
            setTimeout(() => { expiring.remove(); bindNoticeClose(noticeOverPc(true)); }, 500);
            at(await sale("pc_locate"), "[data-act=pc]");
            equal(repeatedCloses, 3, "a new notice after a transient one is independently rechecked");
            let persistentCloses = 0;
            const repeatForever = notice => {
                const button = notice.querySelector("[data-st-close]");
                button.style.cssText = "position:absolute;inset:0";
                button.onclick = () => {
                    persistentCloses++;
                    notice.remove();
                    repeatForever(noticeOverPc(true));
                };
            };
            repeatForever(noticeOverPc(true));
            expect((await ask("sale", {phase:"pc_locate"})).error?.includes("aviso do jogo"),
                "persistent notice stops the operation instead of looping or clicking through");
            equal(persistentCloses, 6, "persistent notice retries are bounded");
            for (const notice of root.querySelectorAll("aside.social-toasts")) notice.remove();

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
            const beforeBlockedSale = soldCount;
            const failed = await ask("sale", { phase: "protect", ...protectSettings },
                checkpoint => afterStar.push(...checkpoint.favorites));
            expect(failed.error?.includes("filtros")
                && failed.error.includes("[PH-SALE-PC-FILTER-IV]"),
                "failed IV confirmation has a fixed diagnostic code");
            expect(changed.mons.find(mon => mon.id === "shiny").favorite, "Shiny was not favorited");
            equal(afterStar.map(({name, tier, shiny}) => [name, tier, shiny]),
                [["Shiny", 3, true]], "history survived a failure after confirmation");
            const rejectedAfterPartialProtection = await ask("sale", {phase:"pokemon_prepare"});
            expect(rejectedAfterPartialProtection.error?.includes("proteção"),
                "an inconclusive filter cannot authorize a sale");
            equal(soldCount, beforeBlockedSale, "inconclusive filter did not confirm a sale");
            at(await sale("pc_cleanup"), ".close").click();
            await sale("pc_closed");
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
        expect(historyFavorites.every(row => row.level === 5
            && (row.nature === undefined || row.nature === "Calma")),
            "favorites do not gain inferred or mismatched nature");
        const sellable = box.length - favorites.length;
        equal(await sale("pokemon_preview"), {count: sellable}, "read-only sale preview");
        equal(soldCount, 0, "preview caused a sale");
        at(await sale("pc_cleanup"), ".close").click();
        await sale("pc_closed");

        const pc = renderPc(locale === "pt-BR" ? "wrong-iv" : "normal");
        await sale("protect", protectSettings);
        const expectedByTier = [1, 2, 3, 4, 5].map(tier => pc.mons.filter(mon =>
            mon.tier === tier && !mon.favorite && !mon.shiny).length);
        const fullPageCount = Math.ceil(pc.mons.length / 40);
        const saleAnnouncements = locale === "pt-BR" ? showAnnouncements(true) : null;
        const preparedRoster = [];
        const prepared = await sale("pokemon_prepare", {}, ({pokemon_roster}) =>
            preparedRoster.push(...pokemon_roster));
        saleAnnouncements?.();
        equal(prepared.count, sellable, "full game selection excluding favorites");
        const expectedIds = pc.mons.filter(mon => !mon.favorite && !mon.shiny && !mon.staff)
            .map(mon => mon.id).sort();
        equal(preparedRoster.map(mon => mon.id).sort(), expectedIds,
            "complete multi-page roster has every eligible ID exactly once");
        equal(new Set(preparedRoster.map(mon => mon.id)).size, sellable,
            "repeated species do not duplicate card IDs");
        expect(preparedRoster.every(mon => !mon.favorite && !mon.shiny && !mon.staff
            && mon.price === 50 && (mon.nature === undefined || mon.nature === "Calma")),
        "prepared cards retain only observed nature and positive per-card price");
        expect(pc.modeStates.some(state => !state.selecting && state.nature && !state.price && state.ariaAbsent)
            && pc.modeStates.some(state => state.selecting && state.price && !state.nature),
        "the mutually exclusive card fields follow the real selection modes");
        expect(pc.currentPage() === 1, "the visible PC page is restored after scanning");
        at(prepared, '[data-pcs="sell"]').click();
        expect(!$(".pcx-selbar"), "the game hides its selection bar while a quote is open");
        const sellQuote = $(".mart-batch-confirm strong");
        const saleText = sellQuote.textContent;
        sellQuote.textContent = saleText.normalize("NFKC").replace(/\d/, digit => (Number(digit) + 1) % 10);
        expect((await ask("sale", { phase: "pokemon_confirm" })).error?.includes("quantidade e o valor"),
            "wrong Pokémon quote accepted");
        sellQuote.textContent = saleText;
        at(await sale("pokemon_confirm"), '[data-mart-batch="yes"]').click();
        equal(await sale("pokemon_result"), { special: true }, "special sale prompts again");
        expect(!$(".pcx-selbar"), "the selection bar stays hidden during the T1 special confirmation");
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
        const ambiguousT1 = {name:"T1 elegível", iv:94, tier:1, shiny:false, level:5};
        equal(pokemon.pokemon.filter(row => row.tier === 1).map(({id, ...row}) => row), locale === "pt-BR"
            ? [t1, ...Array.from({length: 7}, () => ambiguousT1)]
            : [t1], "only unambiguous T1 samples retain nature and price");
        expect(pokemon.pokemon.filter(row => row.name === ambiguousT1.name).every(row => !row.id),
            "ambiguous samples cannot assign a price to an individual card");
        equal(pokemon.lines[0], {name:"Évoli", quantity:1, level:5, price:50}, "regular sale quote lines");
        equal(pokemon.pokemon_price_hints, [{id:"t2-below", name:"T2 abaixo do limite", tier:2,
            iv:93, level:5, price:50}], "confirmed T2 price is preserved only for an exact roster match");
        expect(!pokemon.pokemon_price_hints.some(row => row.name === "Comum"),
            "a partial confirmation sample does not price indistinguishable common cards");
        const extra = [];
        const collection = await sale("pc_collection", {}, ({pokemon}) => extra.push(...pokemon));
        const detailed = preparedRoster;
        equal(collection, {
            in_pc: [3, 1],
            sold_without_details: expectedByTier.map((count, index) =>
                count - detailed.filter(row => row.tier === index + 1).length),
        }, "all tiers are counted, excluding fichas already recorded");
        if (locale === "pt-BR") {
            equal(collection.sold_without_details, [0, 0, 0, 0, 0],
                "the full roster leaves no tier-only remainder to count again");
        }
        equal(extra, [], "the complete roster is staged for the atomic receipt write");
        equal(preparedRoster.filter(row => row.tier === 1).length, expectedByTier[0],
            "all T1 cards, including quote rows hidden after the eighth, are scanned once");
        const t2 = preparedRoster.filter(row => row.tier === 2).map(({id, ...row}) => row);
        equal(t2, [{name:"T2 abaixo do limite", iv:93, tier:2, shiny:false, nature:"Calma",
            level:5, price:50}], "the full roster stores the observed per-card price");
        expect(preparedRoster.filter(row => row.tier > 2).length === expectedByTier.slice(2).reduce((sum, n) => sum + n, 0),
            "ordinary records are captured from every visible page");
        equal(pc.mons.map(mon => mon.id).sort(), favorites, "only the protected Pokémon remain");
        equal(preview.pageMoves.length, 0, "preview does not walk PC pages");
        equal(pc.pageMoves.length, 4 * (fullPageCount - 1),
            "both nature and price scans walk every page and restore the starting page");
        at(await sale("pc_cleanup"), ".close").click();
        await sale("pc_closed");
        if (locale === "pt-BR") {
            box = [["staff-t1", "Bloqueado", 1, 94, "staff"], ["eligible-t1", "T1", 1, 94]];
            renderPc();
            await sale("protect", protectSettings);
            const staffRoster = [];
            const staffPrepared = await sale("pokemon_prepare", {}, ({pokemon_roster}) =>
                staffRoster.push(...pokemon_roster));
            equal([staffPrepared.count, staffRoster.map(mon => mon.id)], [1, ["eligible-t1"]],
                "staff-locked T1 is excluded from the quote roster");
            at(staffPrepared, '[data-pcs="sell"]').click();
            expect(!$(".pcx-selbar"), "selection bar is hidden behind the T1 quote");
            at(await sale("pokemon_confirm"), '[data-mart-batch="yes"]').click();
            equal(await sale("pokemon_result"), {special:true}, "staff-locked T1 does not enter the special quote");
            at(await sale("pokemon_special"), '[data-mart-batch="all-in"]').click();
            const staffSale = await sale("pokemon_result");
            equal(staffSale.pokemon, [{
                name:"T1", iv:94, tier:1, shiny:false, level:5, nature:"Calma", id:"eligible-t1", price:50,
            }], "the eligible T1 detail and its confirmed special price stay linked once");
            equal(await sale("pc_collection"), {in_pc:[1,0], sold_without_details:[0,0,0,0,0]},
                "staff-locked T1 remains in the PC and is not counted as sold");
            at(await sale("pc_cleanup"), ".close").click();
            await sale("pc_closed");

            box = [["held", "Trava", 5, 50, "trade"], ["ordinary", "Comum", 5, 50]];
            renderPc();
            await sale("protect", protectSettings);
            const tradeRoster = [];
            const tradePrepared = await sale("pokemon_prepare", {}, ({pokemon_roster}) => tradeRoster.push(...pokemon_roster));
            equal([tradePrepared.count, tradeRoster.map(mon => mon.id)], [1, ["ordinary"]],
                "trade-locked card is excluded from the confirmed roster");
            at(await sale("pc_cleanup"), ".close").click();
            await sale("pc_closed");

            const previousSoldCount = soldCount;
            for (const lockedIndex of [0, 40, 80]) {
                box = Array.from({length: 81}, (_, index) => ["row-" + index, "Comum " + index, 5, 50]);
                box[lockedIndex] = ["held-" + lockedIndex, "Bloqueado", 1, 94, "trade"];
                box.push(["eligible-t1", "Elegível", 1, 94], ["favorite", "Favorito", 5, 50, "fav"],
                    ["shiny", "Brilhante", 5, 50, "shiny"], ["iv-protected", "IV protegido", 2, 95],
                    ["trade-only", "Outra trava", 5, 50, "trade-only"]);
                const pageTest = renderPc();
                await sale("protect", protectSettings);
                const roster = [];
                const prepared = await sale("pokemon_prepare", {}, ({pokemon_roster}) => roster.push(...pokemon_roster));
                const expectedIds = pageTest.mons.filter(mon => !mon.favorite && !mon.shiny && !mon.tradeHold)
                    .map(mon => mon.id);
                equal(roster.map(mon => mon.id), expectedIds, "confirmed IDs for locked page " + lockedIndex);
                expect(roster.some(mon => mon.id === "trade-only"), "trade-only lock must remain eligible");
                equal(prepared.count, expectedIds.length, "quoted count for locked page " + lockedIndex);
                at(prepared, '[data-pcs="sell"]').click();
                at(await sale("pokemon_confirm"), '[data-mart-batch="yes"]').click();
                equal(await sale("pokemon_result"), {special:true}, "eligible T1 needs special confirmation");
                at(await sale("pokemon_special"), '[data-mart-batch="all-in"]').click();
                const result = await sale("pokemon_result");
                equal(result.quantity, expectedIds.length, "confirmed sold count");
                equal(pageTest.mons.map(mon => mon.id).sort(),
                    ["held-" + lockedIndex, "favorite", "shiny", "iv-protected"].sort(),
                    "locked and protected cards remain");
                await sale("pc_collection");
                at(await sale("pc_cleanup"), ".close").click();
                await sale("pc_closed");
            }
            box = [["held", "Bloqueado", 5, 50, "trade"]];
            renderPc();
            await sale("protect", protectSettings);
            equal(await sale("pokemon_prepare"), {count:0}, "all trade-locked is a normal no-op");
            at(await sale("pc_cleanup"), ".close").click();
            await sale("pc_closed");
            soldCount = previousSoldCount;

            box = [["unknown", "Indisponível", 5, 50, "trade"], ["ordinary", "Comum", 5, 50]];
            renderPc("unknown-hold");
            await sale("protect", protectSettings);
            expect((await ask("sale", {phase:"pokemon_prepare"})).error?.includes("quantidade e o valor"),
                "unknown lock detail cannot be guessed from a generic badge");
            at(await sale("pc_cleanup"), ".close").click();
            await sale("pc_closed");

            box = [["zero", "Sem oferta", 5, 50, "zero-bid"],
                ["ordinary", "Comum", 5, 50]];
            renderPc();
            await sale("protect", protectSettings);
            const beforeMismatch = soldCount;
            const mismatched = await ask("sale", {phase:"pokemon_prepare"});
            expect(mismatched.error?.includes("quantidade e o valor"),
                "unknown zero bid makes the quote mismatch stop before confirmation");
            equal(soldCount, beforeMismatch, "eligibility mismatch never sells again");
            at(await sale("pc_cleanup"), ".close").click();
            await sale("pc_closed");

            box = [["missing-price", "Comum", 5, 50]];
            renderPc("missing-price");
            await sale("protect", protectSettings);
            const unpriced = [];
            const missingPrice = await sale("pokemon_prepare", {}, ({pokemon_roster}) => unpriced.push(...pokemon_roster));
            equal([missingPrice.count, unpriced.map(mon => [mon.id, mon.price ?? null])],
                [1, [["missing-price", null]]], "missing price alone does not prove the card is blocked");
            at(await sale("pc_cleanup"), ".close").click();
            await sale("pc_closed");

            box = [["price-only", "Preço", 5, 70]];
            renderPc("wrong-card-price");
            await sale("protect", protectSettings);
            const priceRoster = [];
            const pricePrepared = await sale("pokemon_prepare", {}, ({pokemon_roster}) =>
                priceRoster.push(...pokemon_roster));
            equal(priceRoster, [{
                id:"price-only", name:"Preço", iv:70, tier:5, shiny:false, nature:"Calma", level:5, price:51,
            }], "the two modes expose nature and a candidate price independently");
            equal(pricePrepared.amount, 50, "the card price is independent of the quoted total");
            at(await sale("pc_cleanup"), ".close").click();
            await sale("pc_closed");

            for (const mode of ["loading-page", "duplicate-page", "wrong-page", "growth-on-page"]) {
                box = Array.from({length:41}, (_, i) => ["page-" + i, "Comum", 5, 50]);
                const broken = renderPc(mode);
                await sale("protect", protectSettings);
                const beforeFailure = soldCount;
                const failedPage = await ask("sale", {phase:"pokemon_prepare"});
                expect(failedPage.error, mode + " must stop before the sale pointer");
                equal([soldCount, broken.mons.length],
                    [beforeFailure, mode === "growth-on-page" ? 42 : 41],
                    mode + " never confirms or repeats a sale");
                at(await sale("pc_cleanup"), ".close").click();
                await sale("pc_closed");
            }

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


        if (locale === "pt-BR") {
            const testId = "1-2-3", before = soldCount;
            const cancel = () => ask("sale", { phase: "loot_cancel", testId });
            expect(validSalesRequest({ action: "sale", origin: location.origin, phase: "loot_cancel", testId }),
                "missing owned loot cancellation");
            expect(!validSalesRequest({ action: "sale", origin: location.origin, phase: "loot_cancel" }),
                "accepted unscoped loot cancellation");
            for (const mode of ["expired", "not-sent", "replaced", "changed", "header", "document", "uncertain", "untrusted"]) {
                renderLoot(2);
                let changed = false;
                checkHubCharacter = () => { if (changed) throw new Error("stale document"); };
                const offer = await sale("loot_prepare", { testId });
                at(offer, "[data-loot=loot]").click();
                checkHubCharacter = undefined;
                // A headless fixture click is synthetic. Exercise the post-trusted-click binding separately.
                if (mode !== "untrusted") bindLootDialog(lootSale);
                if (mode === "not-sent" || mode === "uncertain") {
                    at(await sale("loot_confirm", { testId }), "[data-loot-yes]");
                }
                if (mode === "replaced") $(".mart-confirm").replaceWith($(".mart-confirm").cloneNode(true));
                if (mode === "changed") $(".mart-confirm p").textContent = "3 · loot ₽24690?";
                if (mode === "header") $(".mart-batch-h .mw-sub").textContent = "3 · loot";
                if (mode === "document") changed = true;
                if (mode === "uncertain") {
                    $("[data-loot-yes]").onclick = null;
                    $("[data-loot-yes]").click();
                }
                let cancelled = 0;
                $("[data-loot-no]").addEventListener("click", () => cancelled++);
                expect((await ask("sale", { phase: "loot_cancel", testId: "9-9-9" })).error, "foreign ticket");
                const reply = await cancel();
                const ours = mode === "expired" || mode === "not-sent";
                equal(cancelled, ours ? 1 : 0, "cancel scope " + mode);
                if (ours) {
                    expect(reply.ok?.cancelled && !marketHasPending(), "expired dialog still open");
                    at(await ok("leave", {desktop:"locate", resume:"hunt", return_to:{name:"hunt", title:"Route A"}}), ".close");
                } else expect(reply.error, "unsafe dialog accepted: " + mode);
                equal(soldCount, before, "cancellation sold loot");
            }

            const beforeBreakdown = soldCount;
            renderLoot(3);
            at(await sale("loot_prepare"), "[data-loot=loot]").click();
            $(".mart-confirm > .mw-sub").textContent = "Pedra do trovão ×2";
            await sale("loot_confirm");
            equal(lootSale.lines, undefined, "incomplete loot breakdown accepted");
            $("[data-loot-no]").click();
            equal(soldCount, beforeBreakdown, "incomplete loot breakdown changed inventory");
        }
        renderLoot(12345);
        at(await sale("loot_prepare"), "[data-loot=loot]").click();
        const lootQuote = $(".mart-confirm p");
        const lootText = lootQuote.textContent;
        lootQuote.textContent = lootText.replace("₽", "$");
        expect((await ask("sale", { phase: "loot_confirm" })).error, "wrong loot currency accepted");
        lootQuote.textContent = lootText;
        at(await sale("loot_confirm"), "[data-loot-yes]").click();
        const loot = await sale("loot_result");
        equal([loot.quantity, loot.amount, soldCount], [12345, 24690, locale === "pt-BR" ? 5 : 2], "loot receipt");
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
