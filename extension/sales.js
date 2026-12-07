"use strict";

const salesPhases = new Set([
    "preview_close_mart", "pc_locate", "preview_pc_locate", "protect", "pc_closed", "sell_tab", "pokemon_tab", "loot_tab",
    "pokemon_preview", "pokemon_prepare", "pokemon_checked", "pokemon_preview_done",
    "pokemon_confirm", "pokemon_special", "pokemon_result", "loot_prepare", "loot_confirm", "loot_result",
]);

function validSalesRequest(request) {
    const fields = Object.keys(request).sort().join(",");
    if (!salesPhases.has(request.phase)) return false;
    if (request.phase !== "protect") return fields === "action,origin,phase";
    const settings = request.settings;
    return fields === "action,origin,phase,settings" && settings
        && Object.keys(settings).sort().join(",") === "loot,minimum_iv,pokemon,shiny"
        && [settings.pokemon, settings.loot, settings.shiny].every(value => typeof value === "boolean")
        && Array.isArray(settings.minimum_iv) && settings.minimum_iv.length === 5
        && settings.minimum_iv.every((value, index) => value === null
            || (index < 2 && Number.isInteger(value) && value >= 0 && value <= 100));
}

function saleElements(selector, root = document) {
    return [...root.querySelectorAll(selector)].filter(shown);
}

function saleControl(selector, root = document) {
    return exactly(saleElements(selector, root), "Controle de venda indisponível: " + selector);
}

function saleCount(text) {
    const value = normalize(text).match(/^[\d.]+/);
    if (!value || !int(number(value[0]))) throw new Error("Contagem da venda inválida.");
    return number(value[0]);
}

function saleRoster(card) {
    const id = card.dataset.pc;
    const tier = Number(card.querySelector(".pcx-tier")?.textContent.match(/\b[1-5]\b/)?.[0]);
    const iv = Number(card.querySelector(".pcx-iv")?.title.match(/:\s*(\d+)%/)?.[1]);
    const name = normalize(card.querySelector(".pcx-top strong")?.textContent);
    if (!id || !name || !Number.isInteger(tier) || tier < 1 || tier > 5 || !int(iv) || iv > 100) {
        throw new Error("O PC não mostrou o tier e o IV de todos os Pokémon.");
    }
    return {
        id, tier, iv, name,
        nature: normalize(card.querySelector(".pcx-nat")?.textContent) || null,
        sprite: card.querySelector(".pcx-spr")?.getAttribute("src") || null,
        team: card.closest("[data-pc-zone]")?.dataset.pcZone === "party",
        favorite: card.classList.contains("fav"),
        shiny: card.classList.contains("shiny"),
        perfect: card.classList.contains("iv100"),
    };
}

function needsFavorite(mon, settings) {
    const minimum = settings.minimum_iv[mon.tier - 1];
    return mon.team || mon.perfect || mon.iv === 100 || (settings.shiny && mon.shiny)
        || (minimum !== null && mon.iv >= minimum);
}

const pcCards = () => saleElements(".t5-mon[data-pc]", saleControl(".modal.open"));
const pcCard = id => exactly(pcCards().filter(card => card.dataset.pc === id), "O Pokémon mudou no PC.");
const saleChecks = () => saleElements(".mart-mw [data-mart-select]");
const setMatches = (actual, expected) => actual.length === expected.size
    && new Set(actual).size === actual.length && actual.every(id => expected.has(id));
let roster = null;
let pokemonSelection = null;
let pokemonSale = null;
let pokemonSalePrice = null;
let pokemonPrices = new Map();
let lootSale = null;
let lootSalePrice = null;

const pcPageUnreadable = "O PC não mostrou uma página legível e estável.";
const pcBoxChanged = "A caixa do PC mudou durante a leitura.";
const pcPageRepeated = "O PC repetiu uma página.";

function readPcPage(modal) {
    const all = saleElements(".t5-mon[data-pc]", modal).map(saleRoster);
    const expected = saleCount(saleControl('[data-pc-zone="box"] .t5-count', modal).textContent);
    const teamCount = saleCount(saleControl('[data-pc-zone="party"] .t5-count', modal).textContent);
    const team = all.filter(mon => mon.team);
    if (team.length !== teamCount || new Set(all.map(mon => mon.id)).size !== all.length) {
        throw new Error(pcPageUnreadable);
    }
    const box = all.filter(mon => !mon.team);
    const next = saleElements('[data-pc-page="1"]', modal).find(enabled);
    return { all, expected, team, box, next };
}

function pcRosterKey(mons, includeFavorites = false) {
    return mons.map(mon => JSON.stringify([
        mon.id, mon.team, mon.tier, mon.iv, mon.shiny, mon.perfect, includeFavorites && mon.favorite,
    ])).sort().join("\n");
}

async function waitForPcPage(modal, check) {
    let key, unchangedSince, reason;
    try {
        return await until(() => {
            let page;
            try {
                page = readPcPage(modal());
            } catch {
                key = reason = undefined;
                return false;
            }
            const signature = JSON.stringify([page.expected, Boolean(page.next), pcRosterKey(page.all, true)]);
            const now = performance.now();
            // One new card can appear before the previous page has finished leaving.
            if (signature !== key) {
                key = signature;
                unchangedSince = now;
                reason = undefined;
            }
            if (now - unchangedSince < 240) return false;
            reason = check(page);
            return !reason && page;
        }, pcPageUnreadable);
    } catch (error) {
        if (reason) throw new Error(reason);
        throw error;
    }
}

function pcCoverageIssue(page, seen) {
    if (page.box.some(mon => seen.has(mon.id))) return pcPageRepeated;
    const count = seen.size + page.box.length;
    if (count > page.expected || (page.next && count >= page.expected)) return pcBoxChanged;
    if ((!page.box.length && seen.size < page.expected) || (!page.next && count !== page.expected)) {
        return pcPageUnreadable;
    }
}

async function protectInPc({ origin, settings }) {
    roster = null;
    pokemonSelection = null;
    pokemonSale = null;
    pokemonSalePrice = null;
    await until(() => saleElements('[data-pc-zone="box"]').length === 1, "O PC não abriu.");
    const modal = () => saleControl(".modal.open");
    const clear = saleElements("[data-pc-clear]", modal())[0];
    if (clear) click(clear, origin);
    const seen = new Set();
    let page = await waitForPcPage(modal, candidate => pcCoverageIssue(candidate, seen));
    const { expected } = page;
    const teamKey = pcRosterKey(page.team);
    const protectedIds = new Set();
    const newly = [];
    const newlyT1 = [];
    const pokemon = new Map();
    const inPc = [0, 0];
    const matchedInBox = [];
    for (;;) {
        const { all, box } = page;
        const rosterKey = pcRosterKey(all);
        const samePage = candidate =>
            candidate.expected === expected && pcRosterKey(candidate.all) === rosterKey;
        for (const mon of box) {
            seen.add(mon.id);
            pokemon.set(mon.id, mon);
            if (!mon.shiny && mon.tier <= 2) inPc[mon.tier - 1]++;
            if (needsFavorite(mon, settings)) matchedInBox.push(mon.name + " T" + mon.tier + " " + mon.iv + "%");
        }
        for (const mon of all) {
            if (mon.favorite || needsFavorite(mon, settings)) protectedIds.add(mon.id);
        }
        const candidates = all.filter(mon => !mon.favorite && needsFavorite(mon, settings));
        if (candidates.length) {
            const selecting = saleControl("[data-pc-select]", modal());
            if (selecting.getAttribute("aria-pressed") !== "false") throw new Error("Já há uma seleção aberta no PC.");
            click(selecting, origin);
            for (const mon of candidates) {
                const card = pcCard(mon.id);
                if (card.getAttribute("aria-pressed") !== "false") throw new Error("A seleção do PC mudou.");
                click(card, origin);
            }
            const selected = pcCards().filter(card => card.getAttribute("aria-pressed") === "true");
            if (!setMatches(selected.map(card => card.dataset.pc), new Set(candidates.map(mon => mon.id)))) {
                throw new Error("O PC selecionou Pokémon fora da proteção.");
            }
            if (!samePage(readPcPage(modal()))) throw new Error(pcBoxChanged);
            click(saleControl('[data-pcs="fav"]', modal()), origin);
            await waitForPcPage(modal, current => {
                if (!samePage(current)) return pcBoxChanged;
                const favorites = new Set(current.all.filter(mon => mon.favorite).map(mon => mon.id));
                if (candidates.some(mon => !favorites.has(mon.id))) return "O jogo não confirmou todas as estrelas.";
            });
            newly.push(...candidates.map(mon => mon.name + " T" + mon.tier + " " + mon.iv + "%"));
            newlyT1.push(...candidates.filter(mon => mon.tier === 1)
                .map(mon => ({ name: mon.name, iv: mon.iv, minimum_iv: settings.minimum_iv[0] })));
            const finish = saleControl("[data-pc-select]", modal());
            if (finish.getAttribute("aria-pressed") === "true") click(finish, origin);
        }
        const current = readPcPage(modal());
        if (!samePage(current) || Boolean(current.next) !== Boolean(page.next)) throw new Error(pcBoxChanged);
        for (const mon of current.all) {
            if (mon.favorite) protectedIds.add(mon.id);
        }
        if (!current.next) break;
        click(current.next, origin);
        page = await waitForPcPage(modal, candidate => {
            if (candidate.expected !== expected || pcRosterKey(candidate.team) !== teamKey) return pcBoxChanged;
            return pcCoverageIssue(candidate, seen);
        });
    }
    if (seen.size !== expected) throw new Error("O PC mostrou " + seen.size + " de " + expected + " Pokémon.");
    roster = { seen, protectedIds, pokemon, inPc };
    const examples = (newly.length ? newly : matchedInBox).slice(0, 4).join(", ");
    return {
        pointer: pointFor(saleControl("button.close", modal()), origin),
        message: protectedIds.size + " protegidos · " + newly.length + " novos favoritos"
            + (examples ? " (" + examples + ")" : ""),
        favorites: newlyT1,
        in_pc: inPc,
    };
}

async function marketTab(origin, selector) {
    if (!heading()) throw new Error("O Poké Mart precisa estar aberto.");
    const button = await until(() => saleElements(selector)[0], "O Poké Mart não mostrou a aba da venda.");
    return { pointer: pointFor(button, origin) };
}

async function preparePokemon(origin, preview) {
    if (!roster) throw new Error("A proteção do PC precisa ser verificada antes da seleção.");
    pokemonSale = null;
    pokemonSalePrice = null;
    await until(() => saleElements('.mart-mw .mart-sub [data-mart="mons"][aria-pressed="true"]').length === 1,
        "A aba de Pokémon não abriu.");
    const clearFilters = saleElements(".mart-mw [data-mart-fclear]")[0];
    if (clearFilters) click(clearFilters, origin);
    const mark = saleElements('.mart-mw [data-mart-batch="all"]')[0];
    if (!mark) {
        if (!saleChecks().length) return { count: 0 };
        throw new Error("O jogo não mostrou a seleção em lote.");
    }
    const count = saleCount(normalize(label(mark)).replace(/^Marcar todos\s*\(/i, ""));
    if (!count) return { count: 0 };
    for (let more; (more = saleElements(".mart-mw [data-mart-more]")[0]);) {
        const previousCount = saleChecks().length;
        click(more, origin);
        if (saleChecks().length <= previousCount) throw new Error("O jogo não mostrou o restante do lote.");
    }
    const checks = saleChecks();
    const ids = new Set(checks.map(row => row.dataset.martSelect));
    if (checks.length !== count || ids.size !== count || checks.some(row => row.checked || !enabled(row))) {
        throw new Error("A lista do Poké Mart não corresponde à seleção esperada.");
    }
    if ([...ids].some(id => !roster.seen.has(id) || roster.protectedIds.has(id))) {
        throw new Error("O lote contém um Pokémon protegido ou fora do PC conferido.");
    }
    if (!preview) {
        pokemonPrices = new Map();
        for (const row of checks) {
            const label = row.closest(".mart-mon")?.querySelector("[data-mart-mon]")?.textContent;
            const quote = normalize(label).match(new RegExp("^VENDER ₽\\s*(" + digits + ")$", "u"));
            const value = quote ? number(quote[1]) : NaN;
            if (int(value)) pokemonPrices.set(row.dataset.martSelect, value);
        }
    }
    pokemonSelection = { ids, preview };
    return { count, pointer: pointFor(saleControl('.mart-mw [data-mart-batch="all"]'), origin) };
}

async function checkedPokemon(origin) {
    const selection = pokemonSelection;
    pokemonSelection = null;
    if (!selection) throw new Error("Não há lote de Pokémon em preparação.");
    const { ids, preview } = selection;
    await until(() => setMatches(saleChecks().filter(row => row.checked).map(row => row.dataset.martSelect), ids),
        "A seleção do jogo mudou.");
    if (!preview) pokemonSale = ids;
    return { pointer: pointFor(saleControl(preview ? '.mart-mw [data-mart-batch="clear"]'
        : '.mart-mw [data-mart-batch="ask"]'), origin) };
}

function confirmPokemon(origin, special = false) {
    const ids = pokemonSale;
    if (!ids?.size || !setMatches(saleChecks().filter(row => row.checked).map(row => row.dataset.martSelect), ids)) {
        throw new Error("O lote de Pokémon mudou antes da confirmação.");
    }
    const confirm = saleControl(special ? '.mart-mw .mart-special [data-mart-batch="all-in"]'
        : '.mart-mw .mart-batch-confirm [data-mart-batch="yes"]');
    if (!special) {
        const summary = normalize(confirm.closest(".mart-batch-confirm")?.querySelector("strong")?.textContent);
        const quoted = summary.match(new RegExp("^Vender (" + digits + ") Pokémon por ₽\\s*(" + digits + ")\\?$"));
        if (quoted && number(quoted[1]) === ids.size && int(number(quoted[2]))) {
            pokemonSalePrice = number(quoted[2]);
        }
    }
    return { pointer: pointFor(confirm, origin) };
}

async function pokemonResult() {
    const ids = pokemonSale;
    if (!ids?.size) throw new Error("Não há venda de Pokémon para conferir.");
    const result = await until(() => {
        if (saleElements('.mart-mw .mart-special [data-mart-batch="all-in"]').length === 1) return "special";
        const pending = saleElements('.mart-mw [data-mart-batch="stop"], .mart-mw .mart-batch-confirm');
        return !pending.length && saleChecks().every(row => !ids.has(row.dataset.martSelect)) && "done";
    }, "O jogo não confirmou a venda de todo o lote. Confira o Poké Mart.", 55000);
    if (result === "special") return { special: true };
    pokemonSale = null;
    const price = pokemonSalePrice;
    pokemonSalePrice = null;
    const hasPrices = price !== null && [...ids].every(id => pokemonPrices.has(id))
        && [...ids].reduce((total, id) => total + pokemonPrices.get(id), 0) === price;
    const pokemon = [...ids].map(id => {
        const { name, tier, iv, shiny, nature, sprite } = roster.pokemon.get(id);
        if (!shiny && tier <= 2) roster.inPc[tier - 1]--;
        return { name, tier, iv, shiny, nature, sprite, price: hasPrices ? pokemonPrices.get(id) : null };
    });
    return { message: ids.size + " Pokémon vendidos", quantity: ids.size, amount: price,
        pokemon, in_pc: roster.inPc };
}

const lootBatch = () => saleControl(".mart-mw .mart-batches > .mart-batch:first-child");
const lootCount = () => saleCount(saleControl(".mart-batch-h .mw-sub", lootBatch()).textContent);

function prepareLoot(origin) {
    lootSale = null;
    lootSalePrice = null;
    const count = lootCount();
    if (count === 0) return { count };
    lootSale = count;
    return { count, pointer: pointFor(saleControl('[data-loot="loot"]', lootBatch()), origin) };
}

function confirmLoot(origin) {
    const count = lootSale;
    const quote = normalize(saleControl(".mart-confirm > p:first-of-type", lootBatch()).textContent);
    if (!count || !new RegExp("^Vender " + count.toLocaleString("pt-BR").replace(/\./g, "\\.") + " itens? por ₽").test(quote)) {
        throw new Error("O jogo não mostrou o resumo do lote de loot.");
    }
    const quoted = quote.match(new RegExp("por ₽\\s*(" + digits + ")"));
    if (quoted && int(number(quoted[1]))) lootSalePrice = number(quoted[1]);
    return { pointer: pointFor(saleControl("[data-loot-yes]", lootBatch()), origin) };
}

async function lootResult() {
    const count = lootSale;
    lootSale = null;
    if (!count) throw new Error("Não há lote de loot para conferir.");
    await until(() => lootCount() === 0, "O jogo ainda não confirmou todo o lote de loot.", 55000);
    const price = lootSalePrice;
    lootSalePrice = null;
    return { message: count + " itens de loot vendidos", quantity: count, amount: price };
}

async function runSales(request) {
    switch (request.phase) {
        case "preview_close_mart": {
            if (!heading()) return { opened: false };
            if (buttons("SIM, COMPRAR").length || saleElements(
                '.mart-mw .mart-batch-confirm, .mart-mw .mart-special, .mart-mw [data-mart-batch="stop"], .mart-mw [data-loot-yes]'
            ).length) {
                throw new Error("Conclua a operação aberta na loja antes de checar.");
            }
            return { opened: true, ...await leaveMart({ origin: request.origin, desktop: "locate" }) };
        }
        case "preview_pc_locate":
        case "pc_locate": {
            if (request.phase === "preview_pc_locate") {
                await until(() => !heading(), "O Poké Mart não fechou antes de abrir o PC.");
            }
            if (saleElements(".modal.open").length) throw new Error("Feche o painel aberto no jogo para conferir a proteção.");
            return { pointer: pointFor(exactly(buttons("PC"), "O botão PC não está disponível."), request.origin) };
        }
        case "protect": return protectInPc(request);
        case "pc_closed":
            await until(() => !saleElements('[data-pc-zone="box"]').length, "O PC permaneceu aberto.");
            return {};
        case "sell_tab": return marketTab(request.origin, '.mart-mw [data-mart="sell"][data-mart-top]');
        case "pokemon_tab": return marketTab(request.origin, '.mart-mw .mart-sub [data-mart="mons"]');
        case "loot_tab": return marketTab(request.origin, '.mart-mw .mart-sub [data-mart="sell"]');
        case "pokemon_preview": return preparePokemon(request.origin, true);
        case "pokemon_prepare": return preparePokemon(request.origin, false);
        case "pokemon_checked": return checkedPokemon(request.origin);
        case "pokemon_preview_done":
            await until(() => !saleChecks().some(row => row.checked), "A seleção de teste permaneceu aberta.");
            return {};
        case "pokemon_confirm": return confirmPokemon(request.origin);
        case "pokemon_special": return confirmPokemon(request.origin, true);
        case "pokemon_result": return pokemonResult();
        case "loot_prepare": return prepareLoot(request.origin);
        case "loot_confirm": return confirmLoot(request.origin);
        case "loot_result": return lootResult();
        default: throw new Error("Etapa de vendas desconhecida.");
    }
}
