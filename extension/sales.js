"use strict";

const salesPhases = new Set([
    "close_mart", "pc_locate", "protect", "pc_closed", "pc_cleanup", "sell_tab", "pokemon_tab", "loot_tab",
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
    const count = uiInteger(uiText(text).replace(/\s*\/\s*6$/, ""));
    if (count === null) throw new Error("Contagem do PC inválida.");
    return count;
}

function saleRoster(card) {
    const id = card.dataset.pc;
    const tiers = [...card.classList].filter(value => /^t[1-5]$/.test(value));
    const tier = tiers.length === 1 ? Number(tiers[0][1]) : NaN;
    const ivLabel = uiText(card.querySelector(".pcx-iv > b")?.textContent);
    const iv = ivLabel.endsWith("%") ? uiInteger(ivLabel.slice(0, -1)) : null;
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

function needsFavorite(mon, minimumIv) {
    const minimum = minimumIv[mon.tier - 1] ?? null;
    return mon.team || mon.perfect || mon.iv === 100 || mon.shiny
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
const pcCoverageChanged = "A cobertura da caixa do PC mudou durante a paginação.";
const pcNextNotReady = "O controle da próxima página do PC não estabilizou.";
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
            requireMarketIdle(false);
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
        if (reason && error.message === pcPageUnreadable) throw new Error(reason);
        throw error;
    }
}

function pcCoverageIssue(page, seen) {
    if (page.box.some(mon => seen.has(mon.id))) return pcPageRepeated;
    const count = seen.size + page.box.length;
    if (count > page.expected || (page.next && count >= page.expected)) return pcCoverageChanged;
    if ((!page.box.length && seen.size < page.expected) || (!page.next && count !== page.expected)) {
        return pcPageUnreadable;
    }
}

async function protectInPc({ origin, settings }) {
    const minimumIv = settings.minimum_iv.slice(0, 2);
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
    const contextIssue = current => {
        if (current.expected !== expected) return "O total da caixa do PC mudou durante a leitura.";
        if (pcRosterKey(current.team) !== teamKey) return "A equipe mudou durante a leitura do PC.";
    };
    const protectedIds = new Set();
    const newly = [];
    const newlyT1 = [];
    const pokemon = new Map();
    const inPc = [0, 0];
    const matchedInBox = [];
    for (;;) {
        const { all, box } = page;
        const rosterKey = pcRosterKey(all);
        const pageIssue = (current, phase) => contextIssue(current)
            || (pcRosterKey(current.all) !== rosterKey && phase);
        for (const mon of box) {
            seen.add(mon.id);
            pokemon.set(mon.id, mon);
            if (!mon.shiny && mon.tier <= 2) inPc[mon.tier - 1]++;
            if (needsFavorite(mon, minimumIv)) matchedInBox.push(mon.name + " T" + mon.tier + " " + mon.iv + "%");
        }
        for (const mon of all) {
            if (mon.favorite || needsFavorite(mon, minimumIv)) protectedIds.add(mon.id);
        }
        const candidates = all.filter(mon => !mon.favorite && needsFavorite(mon, minimumIv));
        const candidateIds = new Set(candidates.map(mon => mon.id));
        const favoritesIssue = current => current.all.some(mon => candidateIds.has(mon.id) && !mon.favorite)
            && "O jogo não confirmou todas as estrelas.";
        if (candidates.length) {
            const selecting = saleControl("[data-pc-select]", modal());
            if (selecting.getAttribute("aria-pressed") !== "false") throw new Error("Já há uma seleção aberta no PC.");
            click(selecting, origin);
            for (const mon of candidates) {
                const card = pcCard(mon.id);
                if (card.getAttribute("aria-pressed") !== "false") throw new Error("A seleção do PC mudou.");
                click(card, origin);
            }
            await waitForPcPage(modal, current => {
                const issue = pageIssue(current, "A página do PC mudou antes de favoritar.");
                if (issue) return issue;
                const selected = pcCards().filter(card => card.getAttribute("aria-pressed") === "true");
                if (!setMatches(selected.map(card => card.dataset.pc), candidateIds)
                    || current.all.some(mon => candidateIds.has(mon.id) && mon.favorite)) {
                    return "A seleção de favoritos do PC mudou antes de salvar.";
                }
            });
            requireMarketIdle(false);
            click(saleControl('[data-pcs="fav"]', modal()), origin);
            await waitForPcPage(modal, current =>
                pageIssue(current, "A página do PC mudou ao confirmar os favoritos.") || favoritesIssue(current));
            newly.push(...candidates.map(mon => mon.name + " T" + mon.tier + " " + mon.iv + "%"));
            newlyT1.push(...candidates.filter(mon => mon.tier === 1)
                .map(mon => ({ name: mon.name, iv: mon.iv, minimum_iv: minimumIv[0] })));
            const finish = saleControl("[data-pc-select]", modal());
            if (finish.getAttribute("aria-pressed") === "true") click(finish, origin);
        }
        const current = await waitForPcPage(modal, candidate =>
            pageIssue(candidate, "A página do PC mudou após a verificação dos favoritos.")
            || favoritesIssue(candidate) || (Boolean(candidate.next) !== Boolean(page.next) && pcNextNotReady));
        for (const mon of current.all) {
            if (mon.favorite) protectedIds.add(mon.id);
        }
        if (!current.next) break;
        click(current.next, origin);
        page = await waitForPcPage(modal, candidate => contextIssue(candidate) || pcCoverageIssue(candidate, seen));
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
    await until(() => saleElements(selector).length, "O Poké Mart não mostrou a aba da venda.");
    return reachableControl(origin, () => {
        requireMarketIdle();
        requireNoPendingMarket();
        const button = saleControl(selector);
        return { pointer: pointFor(button, origin) };
    });
}

async function preparePokemon(origin, preview) {
    if (!roster) throw new Error("A proteção do PC precisa ser verificada antes da seleção.");
    pokemonSale = null;
    pokemonSalePrice = null;
    await until(() => saleElements('.mart-mw .mart-sub [data-mart="mons"][aria-pressed="true"]').length === 1,
        "A aba de Pokémon não abriu.");
    requireMarketIdle();
    requireNoPendingMarket();
    const clearFilters = saleElements(".mart-mw [data-mart-fclear]")[0];
    if (clearFilters) click(clearFilters, origin);
    const mark = saleElements('.mart-mw [data-mart-batch="all"]');
    if (!mark.length) {
        if (!saleChecks().length) return { count: 0 };
        throw new Error("O jogo não mostrou a seleção em lote.");
    }
    const markAll = exactly(mark, "A seleção em lote ficou ambígua.");
    const count = uiInteger(uiText(markAll.textContent || label(markAll)).match(/\(([^()]*)\)$/)?.[1]);
    if (count === null) throw new Error("Contagem da venda inválida.");
    if (!count && !saleChecks().length) return { count: 0 };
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
            const quote = row.closest(".mart-mon:not(.is-asking)")?.querySelector("[data-mart-mon]");
            const amount = priceAtEnd(quote?.textContent)?.amount;
            if (quote?.dataset.martMon === row.dataset.martSelect && amount !== undefined) {
                pokemonPrices.set(row.dataset.martSelect, amount);
            }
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
    requireMarketIdle();
    requireNoPendingMarket();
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
        pokemonSalePrice = null;
        const quote = priceAtEnd(summary);
        if (!quote || onlyUiInteger(quote.beforePrice) !== ids.size) {
            throw new Error("A confirmação da venda não mostrou a quantidade e o valor esperados.");
        }
        pokemonSalePrice = quote.amount;
    } else if (pokemonSalePrice === null) {
        throw new Error("A venda especial está sem a confirmação do lote.");
    }
    return { pointer: pointFor(confirm, origin) };
}

async function pokemonResult() {
    const ids = pokemonSale;
    if (!ids?.size || pokemonSalePrice === null) throw new Error("Não há venda de Pokémon confirmada para conferir.");
    const result = await until(() => {
        if (!heading() || saleElements('.mart-mw .mart-sub [data-mart="mons"][aria-pressed="true"]').length !== 1
            || saleElements('.mart-mw .mart-pane[data-scroll-key="mart-mons"] .mart-mons').length !== 1) return false;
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
const lootCount = () => {
    const count = onlyUiInteger(saleControl(".mart-batch-h .mw-sub", lootBatch()).textContent);
    if (count === null) throw new Error("Contagem do lote de loot inválida.");
    return count;
};

function prepareLoot(origin) {
    requireNoPendingMarket();
    lootSale = null;
    lootSalePrice = null;
    const count = lootCount();
    if (count === 0) return { count };
    lootSale = count;
    return { count, pointer: pointFor(saleControl('[data-loot="loot"]', lootBatch()), origin) };
}

function confirmLoot(origin) {
    const count = lootSale;
    const quote = priceAtEnd(saleControl(".mart-confirm > p:first-of-type", lootBatch()).textContent);
    if (!count || !quote || onlyUiInteger(quote.beforePrice) !== count) {
        throw new Error("O jogo não mostrou o resumo do lote de loot.");
    }
    lootSalePrice = quote.amount;
    return { pointer: pointFor(saleControl("[data-loot-yes]", lootBatch()), origin) };
}

async function lootResult() {
    const count = lootSale;
    lootSale = null;
    if (!count || lootSalePrice === null) throw new Error("Não há lote de loot confirmado para conferir.");
    await until(() => lootCount() === 0, "O jogo ainda não confirmou todo o lote de loot.", 55000);
    const price = lootSalePrice;
    lootSalePrice = null;
    return { message: count + " itens de loot vendidos", quantity: count, amount: price };
}

async function runSales(request) {
    const pcPhase = ["pc_locate", "protect", "pc_closed"].includes(request.phase);
    if (request.phase !== "pc_cleanup") requireMarketIdle(!pcPhase);
    switch (request.phase) {
        case "close_mart": {
            const result = await leaveMart({ origin: request.origin, desktop: "locate" });
            marketClosedForPc = true;
            return result;
        }
        case "pc_locate":
            await until(() => !heading(), "O Poké Mart não fechou antes de abrir o PC.");
            requireMarketIdle(false);
            if (screenPanels().length) throw new Error(screenChanged);
            return { pointer: pointFor(saleControl('.hud-topbar button[data-act="pc"]'), request.origin) };
        case "pc_cleanup": {
            const pc = saleElements(".modal.open").filter(modal =>
                modal.querySelector('[data-pc-zone="box"]') && modal.querySelector('[data-pc-zone="party"]'));
            return pc.length ? { pointer: pointFor(saleControl("button.close", exactly(pc, pcPageUnreadable)),
                request.origin) } : {};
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
