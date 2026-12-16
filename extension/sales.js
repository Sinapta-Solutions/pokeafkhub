"use strict";

const salesPhases = new Set([
    "close_mart", "pc_locate", "protect", "pc_step", "pc_collection", "pc_closed", "pc_cleanup", "sell_tab", "loot_tab",
    "pokemon_preview", "pokemon_prepare",
    "pokemon_confirm", "pokemon_special", "pokemon_result", "loot_prepare", "loot_confirm", "loot_result",
]);
// shortcut: the visible PC pager has 40 cards per page; update if the game changes its layout.
const pcPageSize = 40;
const pokemonRosterChunk = 64;
const positivePrice = value => Number.isSafeInteger(value) && value > 0;

function validSalesRequest(request) {
    const fields = Object.keys(request).sort().join(",");
    if (request.phase === "loot_cancel" || request.testId !== undefined) {
        return ["loot_prepare", "loot_confirm", "loot_cancel"].includes(request.phase)
            && fields === "action,origin,phase,testId" && typeof request.testId === "string"
            && /^\d{1,10}-\d{1,20}-\d{1,20}$/.test(request.testId);
    }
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
    if (!id || id.length > 128 || /\p{Cc}/u.test(id) || !name || name.length > 96
        || /\p{Cc}/u.test(name) || !Number.isInteger(tier) || tier < 1 || tier > 5 || !int(iv) || iv > 100) {
        throw new Error("O PC não mostrou o tier e o IV de todos os Pokémon.");
    }
    const nature = normalize(card.querySelector(".pcx-nat")?.textContent);
    const sprite = card.querySelector("img.pcx-spr")?.getAttribute("src");
    return {
        id, tier, iv, name,
        level: onlyUiInteger(card.querySelector(".pcx-lv")?.textContent) || undefined,
        nature: nature && nature.length <= 64 && !/\p{Cc}/u.test(nature) ? nature : undefined,
        sprite: sprite && sprite.length <= 512
            && /^\/v\/[a-f\d]{10}\/assets\/mon\/front\/[a-z\d_-]{1,36}\.png$/iu.test(sprite) ? sprite : undefined,
        shiny: card.classList.contains("shiny"),
        favorite: card.classList.contains("fav"),
        staff: Boolean(card.querySelector(".pcx-staff")),
        held: Boolean(card.querySelector('.pcx-held[title^="Trava da troca: fica no PC por mais "]')),
    };
}

const pcModal = () => saleControl('.modal.open:has([data-pc-zone="box"])');
const pcControl = selector => saleControl(selector, pcModal());
const pcSalePanel = () => pcControl(".pcx-sale");
const boxCards = () => saleElements('[data-pc-zone="box"] .t5-mon[data-pc]', pcModal());
const protectionError = "A proteção do PC precisa ser verificada antes da seleção.";
const boxChanged = "A caixa, a equipe ou os favoritos mudaram durante a venda.";
const filtersError = "O PC não confirmou os filtros de proteção.";
const filterCodes = Object.freeze({
    count: "PH-SALE-PC-FILTER-COUNT",
    panelOpen: "PH-SALE-PC-FILTER-PANEL-OPEN",
    panelClose: "PH-SALE-PC-FILTER-PANEL-CLOSE",
    clear: "PH-SALE-PC-FILTER-CLEAR",
    control: "PH-SALE-PC-FILTER-CONTROL",
    option: "PH-SALE-PC-FILTER-OPTION",
    tier: "PH-SALE-PC-FILTER-TIER",
    iv: "PH-SALE-PC-FILTER-IV",
    shiny: "PH-SALE-PC-FILTER-SHINY",
    fav: "PH-SALE-PC-FILTER-FAVORITE",
    pagination: "PH-SALE-PC-PAGINATION",
    roster: "PH-SALE-PC-ROSTER",
    rosterSize: "PH-SALE-PC-ROSTER-SIZE",
});
const filterMessage = code => filtersError + " [" + code + "]";
const filterFailure = code => new Error(filterMessage(code));
const filterMessageFor = name => filterMessage(filterCodes[name] || filterCodes.control);
const selectionError = "A seleção do PC não corresponde ao lote esperado.";
const quoteError = "O PC não confirmou a quantidade e o valor da venda.";
const receiptErrorPc = "O PC não confirmou toda a venda. Confira o resultado antes de repetir.";
let pcProtection = null;
let pcFlow = null;
let pcOrder = null;
let lootSale = null;

function pcSnapshot() {
    const total = saleCount(pcControl('[data-pc-zone="box"] .t5-count').textContent);
    const teamCount = saleCount(pcControl('[data-pc-zone="party"] .t5-count').textContent);
    const team = saleElements('[data-pc-zone="party"] .t5-mon[data-pc]', pcModal())
        .map(card => ({ id: card.dataset.pc, favorite: card.classList.contains("fav") }));
    const favorites = saleCount(pcControl(".pcx-sum-c.fav b").textContent) - team.filter(mon => mon.favorite).length;
    if (team.length !== teamCount || team.some(mon => !mon.id) || new Set(team.map(mon => mon.id)).size !== teamCount
        || favorites < 0 || favorites > total) throw new Error(boxChanged);
    return { total, favorites, team: JSON.stringify(team.map(mon => [mon.id, mon.favorite])) };
}

function verifyPc(previous, current, total = previous.total, favorites = previous.favorites) {
    if (current.total !== total || current.team !== previous.team || current.favorites !== favorites) {
        throw new Error(boxChanged);
    }
}

const pcFilterButton = () => pcControl('button[data-pc-filters]');
const pcFiltersOpen = () => pcFilterButton().getAttribute("aria-expanded") === "true";
const pcFilterCount = () => onlyUiInteger(pcControl("#pc-filters [data-pc-filters-done]").textContent);
const pcActiveFilters = () => readActiveFilters(pcFilterButton());
const pcSelecting = () => pcControl("[data-pc-select]").getAttribute("aria-pressed") === "true";
const pcSelected = () => {
    const counters = saleElements(".pcx-selbar .pcx-count > b", pcModal());
    return counters.length === 1 ? saleCount(counters[0].textContent) : null;
};

function readActiveFilters(button) {
    const badge = button.querySelector(".t5-pc-fn");
    if (!badge) return 0;
    const count = uiInteger(badge.textContent);
    if (!count) throw filterFailure(filterCodes.count);
    return count;
}

const pcFilterPanelReady = open => pcFiltersOpen() === open
    && saleElements("#pc-filters", pcModal()).length === Number(open);

async function* openPcFilters(origin) {
    if (!pcFiltersOpen()) yield { pc_click: await pointAfterNotice(pcFilterButton(), origin) };
    await observeStableScreen(() => pcFilterPanelReady(true), filterMessage(filterCodes.panelOpen), 240);
}

async function* closePcFilters(origin) {
    if (pcFiltersOpen()) yield { pc_click: await pointAfterNotice(pcControl("#pc-filters [data-pc-filters-done]"), origin) };
    await observeStableScreen(() => pcFilterPanelReady(false), filterMessage(filterCodes.panelClose), 240);
}

async function* clearPcFilters(origin) {
    if (pcActiveFilters()) {
        yield* openPcFilters(origin);
        yield { pc_click: await pointAfterNotice(pcControl("#pc-filters [data-pc-clear]"), origin) };
        await observeStableScreen(() => !pcActiveFilters(), filterMessage(filterCodes.clear), 240);
    }
    yield* closePcFilters(origin);
}

async function* setPcFilter(origin, name, value) {
    const toggle = typeof value === "boolean";
    const selector = '#pc-filters ' + (toggle ? 'button' : 'select') + '[data-pc-' + name + ']';
    // The game's visible dropdown wraps the underlying select and sets aria-hidden on it.
    const read = () => toggle ? saleElements(selector, pcModal()) : [...pcModal().querySelectorAll(selector)];
    const field = exactly(read(), filterMessage(filterCodes.control));
    const applied = input => toggle ? input?.getAttribute("aria-pressed") === String(value)
        : input?.value === String(value);
    if (!applied(field)) {
        if (toggle) yield { pc_click: await pointAfterNotice(field, origin) };
        else {
            if (field.disabled || ![...field.options].some(option => !option.disabled && option.value === String(value))) {
                throw filterFailure(filterCodes.option);
            }
            checkHubCharacter?.();
            sameOrigin(origin);
            field.value = String(value);
            field.dispatchEvent(new Event("change", { bubbles: true }));
        }
    }
    await observeStableScreen(() => {
        if (!pcFilterPanelReady(true)) return false;
        const fields = read();
        const chip = pcModal().querySelector('[data-pc-rmf="' + name + '"]');
        return fields.length === 1 && applied(fields[0]) && Boolean(chip) === Boolean(value)
            && pcFilterCount() !== null;
    }, filterMessageFor(name), 240);
}

async function* selectPc(origin, snapshot) {
    await observeStableScreen(() => pcFilterPanelReady(false), filterMessage(filterCodes.panelClose), 2000);
    if (pcSelecting()) throw new Error(selectionError);
    requireMarketIdle(false);
    verifyPc(snapshot, pcSnapshot());
    yield { pc_click: await pointAfterNotice(pcControl("[data-pc-select]"), origin) };
    await observeStableScreen(() => pcSelecting() && pcSelected() === 0,
        "O PC não confirmou o início da seleção.", 1000);
}

async function* selectFiltered(origin, count) {
    const button = pcControl('[data-pcs="found"]');
    if (onlyUiInteger(button.textContent) !== count) {
        throw new Error("A contagem de Marcar filtrados difere do lote esperado.");
    }
    yield { pc_click: await pointAfterNotice(button, origin) };
    await observeStableScreen(() => pcSelecting() && pcSelected() === count,
        "O PC não confirmou a quantidade selecionada por Marcar filtrados.", 1000);
}

function pcPageInfo(total) {
    const pages = Math.ceil(total / pcPageSize);
    const statuses = saleElements(".t5-pc-pages > b", pcModal()).map(status => {
        const parts = uiText(status.textContent).split(/\s*\/\s*/u);
        if (parts.length !== 2) return null;
        const page = onlyUiInteger(parts[0]);
        const count = onlyUiInteger(parts[1]);
        return page && count ? { page, pages: count } : null;
    });
    if (!statuses.length) {
        if (pages === 1) return { page: 1, pages };
        throw filterFailure(filterCodes.pagination);
    }
    const current = statuses[0];
    if (!current || current.pages !== pages || current.page < 1 || current.page > pages
        || statuses.some(status => !status || status.page !== current.page || status.pages !== current.pages)) {
        throw filterFailure(filterCodes.pagination);
    }
    return current;
}

function pcPageButton(direction, info) {
    const canMove = direction < 0 ? info.page > 1 : info.page < info.pages;
    const buttons = saleElements('[data-pc-page="' + direction + '"]', pcModal());
    if (buttons.length > 2 || (canMove && !buttons.length)
        || buttons.some(button => enabled(button) !== canMove)) throw filterFailure(filterCodes.pagination);
    return canMove ? buttons[0] : null;
}

function verifyBoxView(snapshot, selecting) {
    verifyPc(snapshot, pcSnapshot());
    if (pcSelecting() !== selecting || (selecting && pcSelected() !== snapshot.total)
        || pcActiveFilters() || pcFiltersOpen()) {
        throw new Error(selectionError);
    }
}

function verifySelectedBox(snapshot) {
    verifyBoxView(snapshot, true);
}

async function* movePcPage(origin, snapshot, direction, target, expectedIds, previousIds = null, selecting = true) {
    const info = pcPageInfo(snapshot.total);
    if (target !== info.page + direction) throw filterFailure(filterCodes.pagination);
    const button = pcPageButton(direction, info);
    if (!button) throw filterFailure(filterCodes.pagination);
    yield { pc_click: await pointAfterNotice(button, origin) };
    await observeScreen(() => {
        try {
            const next = pcPageInfo(snapshot.total);
            const cards = boxCards();
            const ids = cards.map(card => card.dataset.pc);
            const rows = Math.min(pcPageSize, snapshot.total - (target - 1) * pcPageSize);
            const pageMatches = expectedIds
                ? JSON.stringify(ids) === JSON.stringify(expectedIds)
                : previousIds ? JSON.stringify(ids) !== JSON.stringify(previousIds)
                    : ids.every(id => !snapshot.seenIds.has(id));
            return next.page === target && next.pages === Math.ceil(snapshot.total / pcPageSize)
                && cards.length === rows && pageMatches && ids.every(Boolean);
        } catch {
            return false;
        }
    }, filterMessage(filterCodes.pagination), 6000);
    verifyBoxView(snapshot, selecting);
}

async function* scanBox(origin, snapshot, { selecting, quotedCount, natures }) {
    verifyBoxView(snapshot, selecting);
    const pages = Math.ceil(snapshot.total / pcPageSize);
    let info = pcPageInfo(snapshot.total);
    const startPage = info.page;
    const seen = new Set();
    const roster = [];
    const details = new Map();
    const pageIds = [];
    const transitionSnapshot = { ...snapshot, seenIds: seen };
    while (info.page > 1) {
        const oldIds = boxCards().map(card => card.dataset.pc);
        yield* movePcPage(origin, transitionSnapshot, -1, info.page - 1, null, oldIds, selecting);
        info = pcPageInfo(snapshot.total);
    }
    if (info.pages !== pages) throw filterFailure(filterCodes.pagination);
    for (let page = 1; page <= pages; page++) {
        if (info.page !== page || info.pages !== pages) throw filterFailure(filterCodes.pagination);
        pcPageButton(-1, info);
        pcPageButton(1, info);
        verifyBoxView(snapshot, selecting);
        const cards = boxCards();
        const expected = Math.min(pcPageSize, snapshot.total - (page - 1) * pcPageSize);
        if (cards.length !== expected) throw filterFailure(filterCodes.roster);
        const ids = [];
        for (const card of cards) {
            const id = card.dataset.pc;
            const pressed = card.getAttribute("aria-pressed");
            if (!id || seen.has(id) || (selecting
                ? pressed !== "true" : pressed !== null && pressed !== "false")) {
                throw new Error(selectionError);
            }
            const mon = saleRoster(card);
            if (selecting) {
                const nature = natures.get(mon.id);
                if (!nature || nature.name !== mon.name || nature.tier !== mon.tier || nature.iv !== mon.iv
                    || nature.level !== mon.level || nature.held !== mon.held) throw new Error(selectionError);
                mon.nature = nature.nature;
                const price = uiAmount(card.querySelector(".pcx-price")?.textContent);
                if (positivePrice(price)) mon.price = price;
                if (!mon.favorite && !mon.shiny && !mon.staff && !mon.held) roster.push(mon);
            } else {
                details.set(mon.id, mon);
            }
            seen.add(mon.id);
            ids.push(mon.id);
        }
        pageIds[page - 1] = ids;
        verifyBoxView(snapshot, selecting);
        if (page < pages) {
            yield* movePcPage(origin, transitionSnapshot, 1, page + 1, null, null, selecting);
            info = pcPageInfo(snapshot.total);
        }
    }
    if (seen.size !== snapshot.total) throw filterFailure(filterCodes.roster);
    if (selecting && roster.length !== quotedCount) throw new Error(quoteError);
    while (info.page > startPage) {
        const target = info.page - 1;
        yield* movePcPage(origin, transitionSnapshot, -1, target, pageIds[target - 1], null, selecting);
        info = pcPageInfo(snapshot.total);
    }
    verifyBoxView(snapshot, selecting);
    return selecting ? roster : details;
}

// The game's IV filter compares the raw value. Protection uses the IV shown on the card.
async function* scanTier(origin, tier, count, minimum = null) {
    const seen = new Set();
    const roster = [];
    const chosen = [];
    let page = boxCards();
    while (seen.size < count) {
        if (!page.length || seen.size + page.length > count) throw filterFailure(filterCodes.roster);
        for (const card of page) {
            const mon = saleRoster(card);
            if ((tier && mon.tier !== tier) || seen.has(mon.id)) throw filterFailure(filterCodes.roster);
            seen.add(mon.id);
            if (minimum === null) {
                roster.push(mon);
                continue;
            }
            if (mon.favorite || mon.iv < minimum) continue;
            const live = exactly(boxCards().filter(candidate => candidate.dataset.pc === mon.id), selectionError);
            const pressed = live.getAttribute("aria-pressed");
            if (pressed !== null && pressed !== "false") throw new Error(selectionError);
            yield { pc_click: await pointAfterNotice(live, origin) };
            await observeScreen(() => boxCards().some(candidate => candidate.dataset.pc === mon.id
                && candidate.getAttribute("aria-pressed") === "true"), selectionError);
            chosen.push(mon);
        }
        if (seen.size < count) {
            const next = saleElements('[data-pc-page="1"]', pcModal()).find(enabled);
            if (!next) throw filterFailure(filterCodes.pagination);
            yield { pc_click: await pointAfterNotice(next, origin) };
            page = await observeScreen(() => {
                const cards = boxCards();
                return cards.length && cards.every(card => !seen.has(card.dataset.pc)) && cards;
            }, filterMessage(filterCodes.pagination), 6000);
        }
    }
    if (minimum === null) return roster;
    if (pcSelected() !== chosen.length) throw new Error(selectionError);
    return chosen;
}

async function* protectFilter(origin, snapshot, { tier, minimum, shiny }) {
    yield* openPcFilters(origin);
    if (tier) yield* setPcFilter(origin, "tier", tier);
    else if (shiny) yield* setPcFilter(origin, "shiny", true);
    else yield* setPcFilter(origin, "iv", 100);
    const exact = !tier;
    const count = pcFilterCount();
    if (count === null || count > snapshot.total) throw filterFailure(filterCodes.count);
    verifyPc(snapshot, pcSnapshot());
    if (count === 0) {
        yield* clearPcFilters(origin);
        return { count, added: 0 };
    }

    let roster;
    if (tier === 1) {
        yield* closePcFilters(origin);
        roster = yield* scanTier(origin, tier, count);
    }
    if (tier && (minimum === null || minimum === 100)) {
        yield* clearPcFilters(origin);
        return { count, roster, added: 0 };
    }
    if (roster && roster[0].id !== boxCards()[0]?.dataset.pc) {
        yield* openPcFilters(origin);
        yield* setPcFilter(origin, "tier", "");
        yield* setPcFilter(origin, "tier", tier);
        if (pcFilterCount() !== count) throw filterFailure(filterCodes.tier);
    }

    let details = [];
    let added;
    if (exact) {
        yield* setPcFilter(origin, "fav", true);
        const existing = pcFilterCount();
        if (existing === null || existing > count) throw filterFailure(filterCodes.count);
        added = count - existing;
        if (!added) {
            yield* clearPcFilters(origin);
            return { count, added: 0 };
        }
        yield* setPcFilter(origin, "fav", false);
        if (!pcFiltersOpen() || pcFilterCount() !== count) throw filterFailure(filterCodes.fav);
    }
    yield* closePcFilters(origin);
    if (exact) {
        const cards = yield* scanTier(origin, null, count);
        details = cards.filter(mon => !mon.favorite);
    }
    yield* selectPc(origin, snapshot);
    if (exact) {
        yield* selectFiltered(origin, count);
    } else {
        details = yield* scanTier(origin, tier, count, minimum);
        added = details.length;
    }
    if (added) {
        verifyPc(snapshot, pcSnapshot());
        yield { pc_click: await pointAfterNotice(pcControl('[data-pcs="fav"]'), origin) };
        await observeScreen(() => {
            requireMarketIdle(false);
            const current = pcSnapshot();
            if (current.favorites > snapshot.favorites + added) throw new Error(boxChanged);
            verifyPc(snapshot, current, snapshot.total, current.favorites);
            return current.favorites === snapshot.favorites + added;
        }, "O jogo não confirmou todos os favoritos.", 15000);
        if (details.length !== added) throw new Error(protectionError);
        for (let start = 0; start < details.length; start += 64) {
            yield { favorites: details.slice(start, start + 64).map(mon => ({
                ...pokemonDetail(mon), minimum_iv: shiny ? undefined : minimum,
            })) };
        }
    }
    yield { pc_click: await pointAfterNotice(pcControl("[data-pc-select]"), origin) };
    await observeScreen(() => !pcSelecting(), "O PC não confirmou o fim da seleção.");
    if (exact) {
        yield* openPcFilters(origin);
        yield* setPcFilter(origin, "fav", true);
        if (pcFilterCount() !== count) throw new Error(protectionError);
    }
    yield* clearPcFilters(origin);
    return { count, roster, added };
}

function pokemonDetail({ name, iv, tier, shiny, nature, level, sprite, price }) {
    return { name, iv, tier, shiny, nature, level: level ?? undefined, sprite,
        price: positivePrice(price) ? price : undefined };
}

async function* protectInPc({ origin, settings }) {
    pcProtection = pcOrder = null;
    await observeStableScreen(() => saleElements('.modal.open [data-pc-zone="box"]').length === 1,
        "O PC não abriu.", 1000);
    const snapshot = pcSnapshot();
    const minimumIv = settings.minimum_iv.slice(0, 2);
    if (!snapshot.total) {
        pcProtection = { ...snapshot, minimumIv, tierOne: [] };
        return { message: "0 protegidos · 0 novos favoritos", in_pc: [0, 0] };
    }
    if (pcSelecting() || saleElements(".pcx-sale .mart-confirm, .pcx-sale .mart-run", pcModal()).length) {
        throw new Error("Já há uma seleção ou confirmação aberta no PC.");
    }
    yield* clearPcFilters(origin);
    const inPc = [0, 0];
    let tierOne = [];
    let added = 0;
    const filters = [{ shiny: true }, { minimum: 100 },
        ...minimumIv.map((minimum, index) => ({ tier: index + 1, minimum }))];
    for (const filter of filters) {
        const result = yield* protectFilter(origin, { ...snapshot, favorites: snapshot.favorites + added }, filter);
        added += result.added;
        if (filter.tier) inPc[filter.tier - 1] = result.count;
        if (result.roster) tierOne = result.roster;
    }
    verifyPc(snapshot, pcSnapshot(), snapshot.total, snapshot.favorites + added);
    pcProtection = { ...snapshot, favorites: snapshot.favorites + added, minimumIv, tierOne, inPc };
    return { message: pcProtection.favorites + " protegidos · " + added + " novos favoritos", in_pc: inPc };
}

async function* readTierCounts(origin, snapshot, tiers) {
    if (!snapshot.total) return tiers.map(() => 0);
    const counts = [];
    yield* clearPcFilters(origin);
    for (const tier of tiers) {
        yield* openPcFilters(origin);
        yield* setPcFilter(origin, "tier", tier);
        const count = pcFilterCount();
        if (count === null || count > snapshot.total) throw filterFailure(filterCodes.count);
        counts.push(count);
        yield* clearPcFilters(origin);
    }
    verifyPc(snapshot, pcSnapshot());
    return counts;
}

async function* readAdditionalTiers(origin, snapshot, firstTiers) {
    try {
        const additional = yield* readTierCounts(origin, snapshot, [3, 4, 5]);
        const total = firstTiers.concat(additional).reduce((sum, count) => sum + count, 0);
        return total <= snapshot.total ? additional : [];
    } catch (error) {
        if (!error.message?.startsWith(filtersError + " [PH-SALE-PC-")) throw error;
        // Older layouts may lack these options. Resume only with the box and filters verified.
        yield* clearPcFilters(origin);
        verifyPc(snapshot, pcSnapshot());
        return [];
    }
}

function soldTierRemainder(before, after, detailed, sold, soldTierOne) {
    const known = after.map((count, index) => before[index] - count);
    if (known[0] !== soldTierOne) return;
    for (const length of known.length === 5 ? [5, 2] : [2]) {
        const measured = known.slice(0, length);
        const accounted = measured.concat(detailed.slice(length)).reduce((total, count) => total + count, 0);
        if (accounted <= sold && measured.every((count, index) => int(count) && count >= detailed[index])) {
            return measured.map((count, index) => count - detailed[index]);
        }
    }
}

async function* readPcCollection(origin) {
    if (!pcProtection) throw new Error(protectionError);
    const snapshot = pcSnapshot();
    verifyPc(pcProtection, snapshot);
    const extra = pcProtection.extra ?? [];
    for (let start = 0; start < extra.length; start += 64) {
        yield { pokemon: extra.slice(start, start + 64) };
    }
    const counts = yield* readTierCounts(origin, snapshot, [1, 2]);
    const additional = pcProtection.additionalTiers.length
        ? yield* readAdditionalTiers(origin, snapshot, counts) : [];
    const detailed = pcProtection.detailedTiers.slice();
    for (const { tier } of extra) {
        detailed[tier - 1]++;
    }
    return { in_pc: counts, sold_without_details: soldTierRemainder(
        pcProtection.inPc.concat(pcProtection.additionalTiers), counts.concat(additional),
        detailed, pcProtection.sold, pcProtection.soldTierOne) };
}


function saleQuote(text) {
    const cleaned = uiText(text).replace(/[.!?]$/, "");
    const quote = priceAtEnd(cleaned);
    const count = quote && onlyUiInteger(quote.beforePrice);
    if (!count || !quote.amount) throw new Error(quoteError);
    return { count, amount: quote.amount };
}

const quoteRowText = row => uiText([...row.childNodes].filter(node => node.nodeType === Node.TEXT_NODE)
    .map(node => node.textContent).join(""));

async function* preparePokemon(origin, preview) {
    if (!pcProtection) throw new Error(protectionError);
    pcOrder = null;
    verifyPc(pcProtection, pcSnapshot());
    if (!pcProtection.total || pcProtection.total === pcProtection.favorites) return { count: 0 };
    if (pcActiveFilters() || pcFiltersOpen() || pcSelecting()) throw new Error(selectionError);
    if (!preview) pcProtection.additionalTiers = yield* readAdditionalTiers(origin, pcProtection, pcProtection.inPc);
    let natures = null;
    if (!preview) natures = yield* scanBox(origin, pcProtection, { selecting: false });
    yield* selectPc(origin, pcProtection);
    yield* selectFiltered(origin, pcProtection.total);
    verifyPc(pcProtection, pcSnapshot());
    if (pcActiveFilters() || pcFiltersOpen()) throw new Error(selectionError);
    const button = pcControl('[data-pcs="sell"]');
    if (!enabled(button)) return { count: 0 };
    const { count, amount } = saleQuote(button.textContent);
    if (count > pcProtection.total - pcProtection.favorites) throw new Error(quoteError);
    if (preview) return { count };
    const visible = yield* scanBox(origin, pcProtection, { selecting: true, quotedCount: count, natures });
    const currentButton = pcControl('[data-pcs=\"sell\"]');
    const currentQuote = saleQuote(currentButton.textContent);
    if (!enabled(currentButton) || currentQuote.count !== count || currentQuote.amount !== amount) {
        throw new Error(quoteError);
    }
    pcOrder = { count, amount, visible };
    const encoder = new TextEncoder();
    for (let start = 0; start < visible.length; start += pokemonRosterChunk) {
        verifySelectedBox(pcProtection);
        const pokemon_roster = visible.slice(start, start + pokemonRosterChunk)
            .map(mon => ({ id: mon.id, ...pokemonDetail(mon) }));
        if (encoder.encode(JSON.stringify({ pokemon_roster })).byteLength >= 128 * 1024) {
            throw filterFailure(filterCodes.rosterSize);
        }
        yield { pokemon_roster };
    }
    return reachableControl(origin, () => {
        verifySelectedBox(pcProtection);
        const sellButton = pcControl('[data-pcs="sell"]');
        const finalQuote = saleQuote(sellButton.textContent);
        if (!enabled(sellButton) || finalQuote.count !== count || finalQuote.amount !== amount) {
            throw new Error(quoteError);
        }
        return { count, amount, pointer: pointFor(sellButton, origin) };
    });
}

async function confirmPokemon(origin, special = false) {
    if (!pcOrder || !pcProtection) throw new Error(quoteError);
    const selector = special ? ".pcx-sale .mart-special" : ".pcx-sale .mart-batch-confirm:not(.mart-special)";
    await observeScreen(() => saleElements(selector, pcModal()).length === 1, quoteError, 6000);
    return reachableControl(origin, () => pokemonConfirmation(origin, special));
}

function pokemonConfirmation(origin, special) {
    verifyPc(pcProtection, pcSnapshot());
    const selected = pcSelected();
    if (selected !== null && selected !== pcProtection.total) throw new Error(selectionError);
    if (pcOrder.visible.length !== pcOrder.count
        || new Set(pcOrder.visible.map(mon => mon.id)).size !== pcOrder.count) throw new Error(selectionError);
    if (pcActiveFilters()) throw new Error(selectionError);
    if (!special) {
        const dialog = saleControl(".mart-batch-confirm:not(.mart-special)", pcSalePanel());
        const quote = saleQuote(saleControl("strong", dialog).textContent);
        if (quote.count !== pcOrder.count || quote.amount !== pcOrder.amount) throw new Error(quoteError);
        const messages = saleElements("p > span", dialog);
        const count = messages.length === 2 ? onlyUiInteger(uiText(messages[1].textContent).replace(/tier\s*1/iu, "")) : 0;
        const scannedTierOne = pcOrder.visible.filter(mon => mon.tier === 1).length;
        if (count === null || count !== scannedTierOne || count > quote.count || messages.length > 2) {
            throw new Error(quoteError);
        }
        pcOrder.special = count;
        pcOrder.lines = saleElements("li:not(.mart-more-li)", dialog).slice(0, 6).flatMap(row => {
            const text = quoteRowText(row);
            const edge = text.lastIndexOf(" · ");
            const level = edge < 0 ? null : onlyUiInteger(text.slice(edge + 3));
            const price = uiAmount(row.querySelector(":scope > b")?.textContent);
            return level && positivePrice(price) ? [{name: text.slice(0, edge), quantity: 1, level, price}] : [];
        });
        return { pointer: pointFor(saleControl('[data-mart-batch="yes"]', dialog), origin) };
    }

    const dialog = saleControl(".mart-special", pcSalePanel());
    const count = onlyUiInteger(saleControl("strong", dialog).textContent);
    const rows = saleElements("li:not(.mart-more-li)", dialog);
    const remaining = saleElements(".mart-more-li", dialog);
    if (!count || count !== pcOrder.special
        || count !== pcOrder.visible.filter(mon => mon.tier === 1).length
        || rows.length !== Math.min(count, 8)
        || remaining.length !== Number(count > 8)
        || (count > 8 && onlyUiInteger(remaining[0].textContent) !== count - 8)) throw new Error(quoteError);
    const candidates = pcProtection.tierOne.filter(mon => !mon.favorite && !mon.shiny && !mon.staff && !mon.held
        && mon.iv < (pcProtection.minimumIv[0] ?? 100));
    const sampleCounts = new Map();
    let rosterMatches = candidates.length === count;
    const tierOne = rows.map(row => {
        const text = quoteRowText(row);
        const match = text.match(/^(.+)\s*·\s*([^·]+)\s*·\s*IV\s*([0-9]{1,3})%$/iu);
        const iv = match ? Number(match[3]) : NaN;
        if (!match || !int(iv) || iv >= 100 || iv >= (pcProtection.minimumIv[0] ?? 100)) {
            throw new Error(protectionError);
        }
        const name = match[1].trim();
        const level = onlyUiInteger(match[2]);
        const same = mon => uiText(mon.name) === name && mon.iv === iv && (level === null || mon.level === level);
        const matches = candidates.filter(same);
        const key = JSON.stringify([name, iv, level]);
        const seen = (sampleCounts.get(key) ?? 0) + 1;
        if (!matches.length || seen > matches.length) rosterMatches = false;
        const candidate = matches.length === 1 && level !== null ? matches[0] : null;
        const price = uiAmount(row.querySelector(":scope > b")?.textContent);
        return { name, iv, tier: 1, shiny: false, level: level ?? undefined,
            nature: candidate?.nature, sprite: candidate?.sprite, id: candidate?.id,
            price: candidate && positivePrice(price) ? price : undefined };
    });
    if (!rosterMatches) throw new Error(protectionError);
    const pointer = pointFor(saleControl('[data-mart-batch="all-in"]', dialog), origin);
    pcOrder.tierOne = tierOne;
    pcOrder.specialAccepted = true;
    return { pointer };
}

function visibleSoldPriceHints(order) {
    if (order.visible.length !== order.count || !order.lines?.length) return [];
    const cards = new Map();
    const lines = new Map();
    const key = (name, level) => uiText(name) + "\u0000" + level;
    for (const mon of order.visible) {
        if (!mon.level) continue;
        const id = key(mon.name, mon.level);
        cards.set(id, [...(cards.get(id) ?? []), mon]);
    }
    for (const line of order.lines) {
        if (!line.level) continue;
        const id = key(line.name, line.level);
        lines.set(id, [...(lines.get(id) ?? []), line]);
    }
    return [...cards].flatMap(([id, monsters]) => {
        const samples = lines.get(id) ?? [];
        if (samples.length !== monsters.length || !samples.length
            || samples.some(line => !positivePrice(line.price) || line.price !== samples[0].price)) return [];
        return monsters.filter(mon => mon.tier > 1).map(mon => ({
            id: mon.id, name: mon.name, tier: mon.tier, iv: mon.iv, level: mon.level, price: samples[0].price,
        }));
    });
}

async function pokemonResult() {
    if (!pcOrder || !pcProtection) throw new Error(quoteError);
    return until(() => {
        const modal = pcModal();
        if (!pcOrder.specialAccepted && saleElements(".pcx-sale .mart-special", modal).length) {
            return { special: true };
        }
        if (saleElements(".pcx-sale .mart-run, .pcx-sale .mart-batch-confirm", modal).length) return false;
        const receipt = saleElements(".pcx-sale-note > span:first-child", modal)[0];
        if (!receipt || !/^Vendeu\b/iu.test(uiText(receipt.textContent))) return false;
        const { count, amount } = saleQuote(receipt.textContent);
        if (count > pcOrder.count || amount > pcOrder.amount
            || (count === pcOrder.count && amount !== pcOrder.amount)) throw new Error(receiptErrorPc);
        const partial = count < pcOrder.count;
        const current = pcSnapshot();
        const remaining = pcProtection.total - count;
        if (current.total > remaining && current.total <= pcProtection.total) return false;
        verifyPc(pcProtection, current, remaining);
        const pokemon = partial ? undefined : (pcOrder.tierOne ?? []);
        const lines = partial ? undefined : pcOrder.lines;
        const priceHints = partial ? undefined : visibleSoldPriceHints(pcOrder);
        const detailedTiers = [0, 0, 0, 0, 0];
        if (!partial) for (const { tier } of pcOrder.visible) detailedTiers[tier - 1]++;
        pcProtection = { ...pcProtection, total: remaining, sold: count,
            soldTierOne: partial ? null : pcOrder.special, detailedTiers, extra: [] };
        pcOrder = null;
        return { message: count + " Pokémon vendidos", quantity: count, amount, pokemon, lines,
            pokemon_price_hints: priceHints,
            partial: partial || undefined };
    }, receiptErrorPc, 75000);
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

const lootBatch = () => saleControl(".mart-mw .mart-batches > .mart-batch:first-child");
const lootCount = () => {
    const count = onlyUiInteger(saleControl(".mart-batch-h .mw-sub", lootBatch()).textContent);
    if (count === null) throw new Error("Contagem do lote de loot inválida.");
    return count;
};

async function prepareLoot(origin, testId) {
    requireNoPendingMarket();
    lootSale = null;
    const count = lootCount();
    if (count === 0) return { count };
    const button = saleControl('[data-loot="loot"]', lootBatch());
    const pointer = await pointAfterNotice(button, origin);
    const order = { count };
    lootSale = order;
    if (testId) {
        order.testId = testId;
        order.check = checkHubCharacter;
        // The game's click handler renders its dialog synchronously on this exact button.
        button.addEventListener("click", event => {
            if (event.isTrusted && event.button === 0 && lootSale === order) bindLootDialog(order);
        }, { once: true });
    }
    return { count, pointer };
}

function bindLootDialog(order) {
    const dialogs = saleElements(".mart-mw .mart-confirm");
    const dialog = dialogs[0];
    if (dialogs.length !== 1 || !dialog.closest(".mart-mw .mart-batches > .mart-batch:first-child")) return;
    const yes = saleElements(".mart-confirm-acts > button[data-loot-yes]", dialog);
    const no = saleElements(".mart-confirm-acts > button[data-loot-no]", dialog);
    if (yes.length !== 1 || no.length !== 1 || yes[0] === no[0]) return;
    order.dialog = { dialog, yes: yes[0], no: no[0], text: dialog.textContent };
    dialog.addEventListener("click", () => { order.dialog = null; }, { capture: true, once: true });
}

function ownedLootDialog(testId) {
    const order = lootSale;
    const owned = order?.dialog;
    if (!testId || order?.testId !== testId || !owned || !order.check) throw new Error(screenChanged);
    order.check();
    const { dialog, yes, no, text } = owned;
    const quote = priceAtEnd(saleControl("p:first-of-type", dialog).textContent);
    if (marketHasPending() !== 1 || saleControl(".mart-mw .mart-confirm") !== dialog
        || !lootBatch().contains(dialog) || dialog.textContent !== text
        || lootCount() !== order.count || !quote || onlyUiInteger(quote.beforePrice) !== order.count
        || saleControl("[data-loot-yes]", dialog) !== yes || saleControl("[data-loot-no]", dialog) !== no
        || no.matches("[data-loot-yes]")) throw new Error(screenChanged);
    return owned;
}

async function confirmLoot(origin, testId) {
    await observeStableScreen(() => saleElements("[data-loot-yes]", lootBatch()).length === 1,
        "O jogo não mostrou o resumo do lote de loot.", 240);
    return reachableControl(origin, () => {
        if (testId || lootSale?.testId) ownedLootDialog(testId);
        return lootConfirmation(origin);
    });
}

function lootConfirmation(origin) {
    const count = lootSale?.count;
    const quote = priceAtEnd(saleControl(".mart-confirm > p:first-of-type", lootBatch()).textContent);
    if (!count || !quote || onlyUiInteger(quote.beforePrice) !== count) {
        throw new Error("O jogo não mostrou o resumo do lote de loot.");
    }
    const text = uiText(lootBatch().querySelector(".mart-confirm > p.mw-sub")?.textContent);
    const pattern = new RegExp("(?:^|,\\s*)(.+?)\\s*×\\s*(" + uiDigits + ")(?=,\\s|$)", "gu");
    const rows = [...text.matchAll(pattern)];
    const lines = rows.map(([, name, quantity]) => ({ name, quantity: onlyUiInteger(quantity) }));
    Object.assign(lootSale, { amount: quote.amount, lines: rows.map(row => row[0]).join("") === text
        && lines.every(row => row.quantity > 0) && lines.reduce((total, row) => total + row.quantity, 0) === count
        ? lines : undefined });
    return { pointer: pointFor(saleControl("[data-loot-yes]", lootBatch()), origin) };
}

async function lootResult() {
    const order = lootSale;
    lootSale = null;
    if (!order?.count || !int(order.amount)) throw new Error("Não há lote de loot confirmado para conferir.");
    await until(() => lootCount() === 0, "O jogo ainda não confirmou todo o lote de loot.", 55000);
    return { message: order.count + " itens de loot vendidos", quantity: order.count, amount: order.amount, lines: order.lines };
}

async function nextPcStep() {
    if (!pcFlow) throw new Error("Não há uma etapa do PC em andamento.");
    try {
        const step = await pcFlow.next();
        if (step.done) pcFlow = null;
        return step.value;
    } catch (error) {
        pcFlow = null;
        throw error;
    }
}

async function runSales(request) {
    const pcPhase = ["pc_locate", "protect", "pc_step", "pc_collection", "pc_closed"].includes(request.phase) || request.phase.startsWith("pokemon_");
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
            return { pointer: await pointAfterNotice(saleControl('.hud-topbar button[data-act="pc"]'), request.origin) };
        case "pc_cleanup": {
            pcFlow = null;
            const pc = saleElements(".modal.open").filter(modal =>
                modal.querySelector('[data-pc-zone="box"]') && modal.querySelector('[data-pc-zone="party"]'));
            if (pc.length) await until(() => !saleElements(".pcx-sale .mart-run", pc[0]).length,
                "O PC ainda está processando a venda.", 16000);
            return pc.length ? { pointer: await pointAfterNotice(saleControl("button.close",
                exactly(pc, "O PC não mostrou uma janela legível.")),
                request.origin) } : {};
        }
        case "protect":
            pcFlow = protectInPc(request);
            return nextPcStep();
        case "pc_collection":
            pcFlow = readPcCollection(request.origin);
            return nextPcStep();
        case "pc_step":
            return nextPcStep();
        case "pc_closed":
            await until(() => !saleElements('[data-pc-zone="box"]').length, "O PC permaneceu aberto.");
            return {};
        case "sell_tab": return marketTab(request.origin, '.mart-mw [data-mart="sell"][data-mart-top]');
        case "loot_tab": return marketTab(request.origin, '.mart-mw .mart-sub [data-mart="sell"]');
        case "pokemon_preview":
        case "pokemon_prepare":
            pcFlow = preparePokemon(request.origin, request.phase === "pokemon_preview");
            return nextPcStep();
        case "pokemon_confirm": return confirmPokemon(request.origin);
        case "pokemon_special": return confirmPokemon(request.origin, true);
        case "pokemon_result": return pokemonResult();
        case "loot_prepare": return prepareLoot(request.origin, request.testId);
        case "loot_confirm": return confirmLoot(request.origin, request.testId);
        case "loot_cancel": {
            const { no } = ownedLootDialog(request.testId);
            lootSale = null;
            click(no, request.origin);
            await until(() => !marketHasPending(), screenPending);
            return { cancelled: true };
        }
        case "loot_result": return lootResult();
        default: throw new Error("Etapa de vendas desconhecida.");
    }
}
