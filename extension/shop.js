const normalize = text => (text || "").replace(/\s+/g, " ").trim();
const int = value => Number.isSafeInteger(value) && value >= 0;
const uiText = text => normalize(text?.normalize("NFKC"));
const uiDigits = "[0-9]+(?:[., ][0-9]+)*";
const uiInteger = text => {
    const value = uiText(text);
    if (!/^(?:[0-9]+|[0-9]{1,3}([., ])[0-9]{3}(?:\1[0-9]{3})*)$/.test(value)) return null;
    const parsed = Number(value.replace(/[., ]/g, ""));
    return int(parsed) ? parsed : null;
};
const onlyUiInteger = text => {
    const value = uiText(text);
    const matches = [...value.matchAll(new RegExp(uiDigits, "g"))];
    if (matches.length !== 1 || /[-−+]$/.test(value.slice(0, matches[0].index).trimEnd())) return null;
    return uiInteger(matches[0][0]);
};
const moneyToken = "(?:₽\\s*(" + uiDigits + ")|(" + uiDigits + ")\\s*₽)";
const uiAmount = text => {
    const match = uiText(text).match(new RegExp("^" + moneyToken + "$"));
    return match ? uiInteger(match[1] ?? match[2]) : null;
};
const priceAtEnd = text => {
    const match = uiText(text).match(new RegExp("^(.*?)" + moneyToken + "[?]?$"));
    if (!match || /[₽+−-]$/.test(match[1].trimEnd()) || match[1].includes("₽")) return null;
    const amount = uiInteger(match[2] ?? match[3]);
    return amount === null ? null : { beforePrice: match[1].trimEnd(), amount };
};
const shown = element => element.getClientRects().length > 0
    && getComputedStyle(element).visibility === "visible"
    && !element.closest('[aria-hidden="true"]');
const enabled = element => !element.matches(":disabled") && !element.closest('[aria-disabled="true"],[inert]');
const label = element => {
    const references = normalize(element.getAttribute("aria-labelledby"));
    if (references) return normalize(references.split(" ").map(id => document.getElementById(id)?.innerText).join(" "));
    return normalize(element.getAttribute("aria-label") || element.innerText || element.title);
};
const exactly = (matches, message) => {
    if (matches.length !== 1) throw new Error(message);
    return matches[0];
};
const until = async (predicate, message, milliseconds = 6000) => {
    const deadline = performance.now() + milliseconds;
    while (performance.now() < deadline) {
        const result = predicate();
        if (result) return result;
        await new Promise(resolve => setTimeout(resolve, 120));
    }
    throw new Error(message);
};
const sameOrigin = origin => {
    if (location.origin !== origin) throw new Error("O painel saiu do PokéAFK.");
};
const screenCovered = "A tela do jogo está cobrindo o controle esperado.";
const noticeCovered = "O aviso do jogo ainda está cobrindo a tela.";
const marketUnavailable = "O Poké Mart ainda não está disponível.";
const eventNotices = "aside:is(#coliseum-live, #tournament-call, #tournament-wo, #tournament-entries, #moltres-call)";
const gameNotice = ".win-toast.show, .zk[data-zk], aside.social-toasts, " + eventNotices;
const noticeClose = [
    "aside.social-toasts article.st-card button[data-st-close]",
    "aside:is(#coliseum-live, #tournament-call, #tournament-wo) > button.coliseum-close",
    "aside#tournament-entries button.coliseum-watch-action.is-on",
    "aside#moltres-call .mc-head > button.mc-x",
].join(", ");
class CoveredControl extends Error {}
class NoticeCovered extends CoveredControl {}
const pointFor = (element, origin, scroll = true) => {
    checkHubCharacter?.();
    sameOrigin(origin);
    if (!shown(element) || !enabled(element)) throw new Error("O controle esperado está indisponível.");
    const notices = new Set();
    for (const block of scroll ? ["nearest", "center"] : [null]) {
        if (block) element.scrollIntoView({ block, inline: "nearest", behavior: "instant" });
        const bounds = element.getBoundingClientRect();
        const left = Math.max(0, bounds.left);
        const right = Math.min(innerWidth, bounds.right);
        const top = Math.max(0, bounds.top);
        const bottom = Math.min(innerHeight, bounds.bottom);
        if (left >= right || top >= bottom) continue;

        for (const dy of [0.5, 0.25, 0.75]) {
            for (const dx of [0.5, 0.25, 0.75]) {
                const x = left + (right - left) * dx;
                const y = top + (bottom - top) * dy;
                const hit = document.elementFromPoint(x, y);
                if (!element.contains(hit)) {
                    const notice = hit?.closest('aside.social-toasts article.st-card, ' + eventNotices)
                        || hit?.closest(gameNotice);
                    if (notice) notices.add(notice);
                    continue;
                }
                const control = hit.closest('button,input,select,textarea,a[href],[role="button"],[role="tab"],[role="checkbox"]');
                if (control && control !== element && element.contains(control)) continue;
                return { x, y, width: innerWidth, height: innerHeight };
            }
        }
    }
    const Obstruction = notices.size ? NoticeCovered : CoveredControl;
    const name = label(element);
    const error = new Obstruction(name
        ? "Outro elemento está cobrindo “" + name.slice(0, 48) + "”."
        : screenCovered);
    error.notices = notices;
    throw error;
};
let checkHubCharacter;
const click = (element, origin) => {
    checkHubCharacter?.();
    pointFor(element, origin);
    element.click();
};
const textElements = (selector, predicate = () => true, root = document) =>
    [...root.querySelectorAll(selector)].filter(element => shown(element) && predicate(element));
// Other windows reuse .mart-mw and .mart-dock.
const heading = () => {
    const markets = textElements(".modal.open .sheet.mart-dock .mart-mw", market =>
        market.querySelector('.mart-tabs [data-mart-top][data-mart="buy"]')
        && market.querySelector('.mart-pane[data-scroll-key^="mart-"]'));
    if (markets.length > 1) throw new Error("Há mais de um Poké Mart aberto. Confira o jogo.");
    return markets[0];
};
const martBalance = () => {
    const market = heading();
    const wallet = exactly(market ? textElements(".mart-head .mw-money > span", undefined, market) : [],
        "O saldo do Poké Mart não apareceu.");
    const amount = uiAmount(wallet.textContent);
    if (amount === null) throw new Error("O saldo do Poké Mart não foi identificado.");
    return amount;
};
const buyTabs = (market = heading()) => market ? textElements('[data-mart="buy"][data-mart-top]', undefined, market) : [];
const buyPane = () => {
    const market = heading();
    const tabs = buyTabs(market);
    if (tabs.length !== 1 || tabs[0].getAttribute("aria-selected") !== "true") return null;
    const panes = textElements('.mart-pane[data-scroll-key="mart-buy"]', undefined, market);
    return panes.length === 1 ? panes[0] : null;
};
const itemKeys = new Map([
    ["Poké Ball", "poke-ball"], ["Great Ball", "great-ball"], ["Super Ball", "net-ball"],
    ["Ultra Ball", "ultra-ball"], ["AFK Ball", "afk-ball"], ["Poção", "potion"],
    ["Superpoção", "super-potion"], ["Hiperpoção", "hyper-potion"], ["Reviver", "revive"],
]);
const itemButtons = name => [...(buyPane()?.querySelectorAll('button[data-mart-sel]') || [])]
    .filter(button => shown(button) && button.dataset.martSel === itemKeys.get(name));
const itemData = element => {
    const quantity = exactly(textElements(".mart-item-tags > .mw-sub", undefined, element),
        "O estoque do item ficou ambíguo.");
    const stock = onlyUiInteger(quantity.textContent);
    const price = uiAmount(element.querySelector(".mart-price")?.textContent);
    if (stock === null || price === null) {
        throw new Error("O preço ou o estoque do item não foi identificado.");
    }
    return {
        stock, price, available: enabled(element) && !element.closest(".mart-item.locked"),
    };
};
const marketControl = '.hud-quick button.mart[data-act="shop"]';
const huntControl = '.hud-quick button.hunt[data-act="hunt"]';
const fishControl = '.hud-quick button.fish[data-act="fish"]';
const activeActivity = () => {
    const active = textElements(huntControl + ".on, " + fishControl + ".on");
    if (active.length > 1 || active[0]?.classList.contains("back")) {
        throw new Error("A atividade do treinador ficou ambígua. Confira o jogo.");
    }
    return active[0]?.dataset.act ?? null;
};
const activityReturn = kind => textElements(huntControl + ".back", button => {
    const rod = button.querySelector(".hud-act-rod");
    return !button.classList.contains("on") && rod !== null && rod.hidden === (kind === "hunt");
});
const returnDestination = button => normalize(button.title)
    .replace(/^(?:Voltar para |(?:Return|Back) to |Volver a |Retour (?:à|au|vers) |Zurück (?:nach|zu[mr]?) |Torna (?:a|al|alla) |返回\s*)/iu, "")
    .replace(/\s*\((?:pesca|fishing|pêche|angeln|钓鱼)\)$/iu, "");
const returnToGame = () => {
    const matches = textElements(huntControl + ".back");
    if (!matches.length) return null;
    const button = exactly(matches, "O retorno à atividade ficou ambíguo. Confira o jogo.");
    const rod = button.querySelector(".hud-act-rod");
    if (!rod || button.classList.contains("on")) throw new Error("A atividade de retorno não foi identificada.");
    // The title also includes the original destination. Preserve it across the close.
    const title = returnDestination(button);
    if (!title || title.length > 200) throw new Error("O destino de retorno à atividade não foi identificado.");
    return { name: rod.hidden ? "hunt" : "fish", title };
};
const validReturnTarget = value => value === null || (value && typeof value === "object"
    && Object.keys(value).sort().join(",") === "name,title"
    && ["hunt", "fish"].includes(value.name)
    && typeof value.title === "string" && value.title.length > 0 && value.title.length <= 200);

const marketActivityError = "A saída da caça ou pesca no Poké Mart não foi confirmada.";
const marketIdle = () => textElements(marketControl, enabled).length === 1
    && !activeActivity();
const marketOpen = () => heading() && textElements(".mart-mw", () => true).length === 1;
function requireMarketIdle(atMarket = true) {
    if (atMarket && !marketOpen()) throw new Error(marketUnavailable);
    if (!marketIdle()) throw new Error(marketActivityError);
}

const screenPending = "O jogo está com uma confirmação pendente.";
const screenChanged = "Uma interação mudou a tela durante a preparação.";
const screenPanel = "A tela do jogo tem um painel que precisa ser conferido.";
const returnErrors = {
    interrupted: "shop_return_interrupted",
    marketUnavailable: "shop_return_market_unavailable",
    activityActive: "shop_return_activity_active",
    panelOpen: "shop_return_panel_open",
    confirmationPending: "shop_return_confirmation_pending",
    reportOpen: "shop_return_report_open",
    controlMoved: "shop_return_control_moved",
    transitionActive: "shop_return_transition_active",
    cooldownActive: "shop_return_cooldown_active",
    offerStale: "shop_return_offer_stale",
};
function requireNoPendingMarket() {
    if (marketHasPending()) throw new Error(screenPending);
}
const protectedGame = '.battle-overlay, .evo, .arp-back, iframe[title="Survival"], .reconnect:not(.ok):not(.out)';
const screenPanels = () => textElements('.modal.open, .hud-settings-panel.open, dialog[open], [aria-modal="true"], ' + protectedGame);
let marketClosedForPc = false;
let returnTransition = null;
let huntReturnOffer = null;
let awayOffer = null;
const dismissedAway = new WeakSet();

async function observeScreen(check, failure, milliseconds = 1800, watchMotion = false, interruptedError = screenChanged) {
    const listener = new AbortController();
    let interrupted = false;
    const interrupt = event => {
        if (!event.isTrusted) return;
        interrupted ||= event.type !== "pointermove" || event.movementX !== 0 || event.movementY !== 0;
    };
    const options = { capture: true, signal: listener.signal };
    window.addEventListener("pointerdown", interrupt, options);
    window.addEventListener("keydown", interrupt, options);
    if (watchMotion) window.addEventListener("pointermove", interrupt, options);
    try {
        return await until(() => {
            checkHubCharacter?.();
            if (interrupted) throw new Error(interruptedError);
            return check();
        }, failure, milliseconds);
    } finally {
        listener.abort();
    }
}

function observeStableScreen(check, failure, pause) {
    let readySince = null;
    return observeScreen(() => {
        const result = check();
        const now = performance.now();
        readySince = result ? (readySince ?? now) : null;
        return readySince !== null && now - readySince >= pause && result;
    }, failure, 6000);
}

function closeBlockingNotice(origin, blocked, sent) {
    const controls = textElements(noticeClose, enabled).filter(button =>
        [...blocked.notices].some(container => !container.matches("aside.social-toasts")
            && container.contains(button)));
    for (const button of controls) {
        if (sent.has(button) || sent.size >= 6) continue;
        try {
            click(button, origin);
            sent.add(button);
            break;
        } catch (failure) {
            if (!(failure instanceof CoveredControl)) throw failure;
        }
    }
}

async function reachableControl(origin, read, waitForUnknown = false) {
    try {
        return read();
    } catch (error) {
        const notice = error instanceof NoticeCovered;
        if (!notice && !(waitForUnknown && error instanceof CoveredControl)) throw error;
        const panels = screenPanels();
        const sent = new Set();
        // FEAT 33 recorded a notice covering both HUD entries for 8,964 ms.
        return observeScreen(() => {
            const current = screenPanels();
            if (current.length !== panels.length || current.some((panel, index) => panel !== panels[index])) {
                throw new Error(screenChanged);
            }
            try {
                return read();
            } catch (blocked) {
                if (notice ? !(blocked instanceof NoticeCovered) : !(blocked instanceof CoveredControl)) throw blocked;
                if (notice) closeBlockingNotice(origin, blocked, sent);
                return false;
            }
        }, notice ? noticeCovered : screenCovered, notice ? 6500 : 10000);
    }
}

const pointAfterNotice = (element, origin) => {
    const pc = '.hud-topbar button[data-act="pc"]';
    const enteringPc = element.matches(pc);
    return reachableControl(origin, () => {
        if (enteringPc) {
            requireMarketIdle(false);
            requireNoPendingMarket();
            if (screenPanels().length || exactly(textElements(pc), screenChanged) !== element) {
                throw new Error(screenChanged);
            }
        }
        return pointFor(element, origin);
    }, enteringPc);
};

const screenDidNotClose = "O painel do jogo continuou aberto após clicar em Fechar.";

const awayPane = '.ha-widget.aw-widget > section.ha-pane.aw-pane[data-win="away"][role="dialog"]';
const awayBlockers = '.ha-pane, [role="dialog"], [role="alertdialog"], .mk-ask, .mart-confirm, '
    + '.mart-buy-confirm, .mart-batch-confirm, .mart-special, .pcx-sale-note, .mart-run, .mart-result';

function ordinaryAwayClose() {
    const pane = exactly(textElements(awayPane), screenPanel);
    const world = pane.closest(".hud.world-hud.hf-pane.hf-aw");
    const quick = world?.querySelectorAll(".scene > .hud-quick");
    if (!world || quick.length !== 1 || document.querySelectorAll(".hud-quick").length !== 1
        || getComputedStyle(quick[0]).visibility !== "hidden"
        || dismissedAway.has(pane) || pane.matches(".aw-back, [hidden]")
        || pane.querySelector('.aw-back, [data-away="receive"], [data-away]:not([data-away="close"], [data-away="ok"], [data-away="bag"])')
        || pane.querySelectorAll('[data-away="close"]').length !== 1
        || pane.querySelectorAll(':scope > .ha-actions > button[data-away="ok"]').length !== 1
        || marketHasPending() || heading() || screenPanels().length
        || textElements(awayBlockers).some(other => other !== pane)) throw new Error(screenPanel);
    return exactly(textElements(':scope > .ha-head > button.ha-close.aw-close[data-away="close"]',
        enabled, pane), screenPanel);
}

async function offerAwayClose(action, title) {
    if (!checkHubCharacter || marketClosedForPc) throw new Error(screenPanel);
    const button = ordinaryAwayClose();
    await observeStableScreen(() => {
        if (ordinaryAwayClose() !== button) throw new Error(screenChanged);
        return true;
    }, screenChanged, 360);
    const offer = { action, title, button, check: checkHubCharacter, at: performance.now() };
    awayOffer = offer;
    const cancel = event => {
        if (event.isTrusted) offer.interrupted = true;
    };
    const options = { capture: true, signal: AbortSignal.timeout(1000) };
    window.addEventListener("pointerdown", cancel, options);
    window.addEventListener("keydown", cancel, options);
    throw new Error("away_report_blocking");
}

async function closeAwayReport(offer, request) {
    offer.check();
    if (!checkHubCharacter || offer.interrupted || performance.now() - offer.at > 1000
        || ordinaryAwayClose() !== offer.button) throw new Error(screenChanged);
    const pane = offer.button.closest(awayPane);
    // Bind the click to the verified X. A replacement report may put a reward under the same point.
    pointFor(offer.button, request.origin);
    dismissedAway.add(pane);
    offer.button.click();
    await observeScreen(() => {
        requireNoPendingMarket();
        if (screenPanels().length || textElements(awayBlockers).some(other => other !== pane)) {
            throw new Error(screenChanged);
        }
        return (!pane.isConnected || pane.hidden) && textElements(marketControl, enabled).length === 1;
    }, screenDidNotClose);
    if (request.action === "leave") return { restored: false };
    const target = exactly(textElements(marketControl, enabled), screenChanged);
    return { pointer: pointFor(target, request.origin), resume: activeActivity(), return_to: returnToGame() };
}

async function prepareMarketScreen({ origin, desktop }) {
    if (desktop === "locate_after_panel_close") {
        await observeScreen(() => {
            requireNoPendingMarket();
            return screenPanels().length === 0;
        }, screenDidNotClose);
        return;
    }
    const dismissed = new Set();
    const dismissedNotices = new Set();
    let preceding;
    await observeScreen(() => {
        requireNoPendingMarket();
        const market = heading()?.closest(".modal.open");
        const panels = screenPanels().filter(panel => panel !== market);
        if (!panels.length) return true;
        if (marketClosedForPc || textElements(marketControl, enabled).length !== 1) {
            throw new Error(screenPanel);
        }
        if (preceding?.isConnected && shown(preceding)
            && panels.some(panel => panel.contains(preceding))) return false;
        const controls = new Set();
        for (const panel of panels) {
            if (panel.matches('[role="alertdialog"], .mk-ask, ' + protectedGame)
                || textElements(
                    '[role="alertdialog"], .mk-ask, [data-pc-select][aria-pressed="true"], '
                    + '.t5-pc.choosing, .t5-pc.swapping, .t5-pick, .pcx-swapband, [data-pc-swap-cancel], ' + protectedGame,
                    undefined, panel,
                ).length || textElements('button', enabled, panel).some(button =>
                    /^(?:confirm|aceit|accept|acept|bestät|conferm|确定|确认|yes$|sim$|sí$|oui$|ja$|sì$)/iu.test(label(button)))) {
                throw new Error(screenPanel);
            }
            const selector = panel.matches(".hud-settings-panel.open")
                ? 'button.hs-close[data-act="settings"]'
                : ':scope > button.close, :scope > .band > button.close, '
                    + ':scope > .sheet > .band > button.close, :scope > .sheet > button.close, '
                    + ':scope > button[aria-label="Fechar"], :scope > header > button[aria-label="Fechar"]';
            const close = textElements(selector, enabled, panel);
            if (close.length > 1) throw new Error(screenPanel);
            if (close.length === 1 && !dismissed.has(close[0])) controls.add(close[0]);
        }
        if (dismissed.size >= 6 || !controls.size) throw new Error(screenPanel);
        for (const close of controls) {
            try {
                click(close, origin);
                dismissed.add(close);
                preceding = close;
                return false;
            } catch (error) {
                if (!(error instanceof CoveredControl)) throw error;
                if (error instanceof NoticeCovered) closeBlockingNotice(origin, error, dismissedNotices);
            }
        }
        return false;
    }, screenDidNotClose, 6000);
}

async function marketEntry(origin) {
    return reachableControl(origin, () => {
        requireNoPendingMarket();
        if (screenPanels().length) throw new Error(screenChanged);
        const target = exactly(textElements(marketControl, enabled), "O controle de ida ao Poké Mart não está disponível.");
        return { target, pointer: pointFor(target, origin), resume: activeActivity(), return_to: returnToGame() };
    }, true);
}

async function openMart(request) {
    requireNoPendingMarket();
    if (request.desktop === "locate") returnTransition = null;
    if (request.desktop === "stock") {
        requireMarketIdle();
        return readMartStock(request.items);
    }
    if (request.desktop === "buy_tab") {
        requireMarketIdle();
        await until(() => buyTabs().length === 1, "O Poké Mart não mostrou a aba Comprar.");
        return reachableControl(request.origin, () => {
            requireNoPendingMarket();
            requireMarketIdle();
            const tab = exactly(buyTabs(), "O Poké Mart não mostrou a aba Comprar.");
            return tab.getAttribute("aria-selected") === "true"
                ? { selected: true }
                : { pointer: pointFor(tab, request.origin) };
        });
    }
    if (request.desktop === "wait") {
        await observeScreen(marketOpen, marketUnavailable, 18000);
        await until(() => marketOpen() && marketIdle(), marketActivityError);
        return { return_to: returnToGame(), stock: {} };
    }
    if (textElements(".aw-pane, [data-win=away]").length) {
        if (request.desktop === "locate") await offerAwayClose("open");
        throw new Error(screenPanel);
    }
    const preparation = await prepareMarketScreen(request);
    if (preparation) return preparation;
    const locate = request.desktop === "locate" || request.desktop === "locate_after_panel_close";
    marketClosedForPc = false;
    const opened = !heading();
    let resume = null;
    if (opened) {
        const { target, ...entry } = await marketEntry(request.origin);
        resume = entry.resume;
        if (locate) return entry;
        click(target, request.origin);
    }
    if (locate) return { opened: false };
    await observeScreen(marketOpen, marketUnavailable, 18000);
    await until(() => marketOpen() && marketIdle(), marketActivityError);
    if (request.items.length && !buyPane()) {
        const tab = await reachableControl(request.origin, () => {
            requireNoPendingMarket();
            requireMarketIdle();
            const button = exactly(buyTabs(), "O Poké Mart não mostrou a aba Comprar.");
            pointFor(button, request.origin);
            return button;
        });
        if (tab.getAttribute("aria-selected") !== "true") click(tab, request.origin);
    }
    const returnTarget = resume
        ? await until(returnToGame, "O jogo não confirmou o retorno disponível após abrir a loja.")
        : null;
    if (returnTarget && returnTarget.name !== resume) throw new Error("A atividade interrompida ficou ambígua.");
    return {
        opened,
        return_to: returnTarget,
        ...(request.items.length ? await readMartStock(request.items) : { stock: {} }),
    };
}

async function readMartStock(items) {
    await until(buyPane, "A aba Comprar do Poké Mart não abriu.");
    const rows = () => items.map(name => [name, itemButtons(name)]);
    const matches = await until(() => {
        const current = rows();
        return current.every(([, buttons]) => buttons.length === 1) && current;
    }, "O estoque dos itens selecionados não apareceu.").catch(error => {
        if (!buyPane()) throw new Error("A aba Comprar do Poké Mart ficou indisponível.");
        const invalid = rows().filter(([, buttons]) => buttons.length !== 1);
        if (!invalid.length) throw error;
        throw new Error("Itens sem identificação na aba Comprar: "
            + invalid.map(([name, matches]) => name + (matches.length ? " (duplicado)" : " (ausente)")).join(", ") + ".");
    });
    requireMarketIdle();
    const stock = Object.fromEntries(matches.map(([name, [button]]) => {
        try {
            return [name, itemData(button)];
        } catch (error) {
            throw new Error(name + ": " + error.message);
        }
    }));
    return { balance: martBalance(), stock };
}

function checkedItem({ name, before, quantity, total }) {
    if (!heading()) throw new Error("Abra o Poké Mart antes de repor.");
    const item = exactly(itemButtons(name), "O item deixou de ser identificável.");
    const actual = itemData(item);
    if (actual.stock !== before || !actual.available || actual.price * quantity !== total) {
        throw new Error("O estoque, o preço ou a disponibilidade mudou. Confira o item.");
    }
    return item;
}

const purchaseControls = (attribute, name) => {
    const key = itemKeys.get(name);
    const pane = buyPane();
    return key && pane ? textElements(`[${attribute}="${key}"]`, undefined, pane) : [];
};
const quantitySlider = name => {
    const matches = purchaseControls("data-mart-bar", name);
    if (matches.length > 1) throw new Error("O limite de compra do item ficou ambíguo.");
    return matches[0];
};
const visibleItemName = name => normalize(exactly(itemButtons(name), "O item deixou de ser identificável.")
    .querySelector(".mart-item-x > b")?.textContent);
const quoteReading = (quote, name) => {
    const price = priceAtEnd(quote);
    if (!price || !name) return null;
    const escapedName = uiText(name).replace(/[.*+?^${}()|[\]\\]/g, "\\$&");
    const match = price.beforePrice.match(new RegExp(
        "^(?:Comprar|Buy|Acheter|Kaufen|Acquistare|Comprare|购买)\\s*(" + uiDigits + ")\\s*×\\s*"
        + escapedName + "(?:\\s+(?:por|for|pour|für|per))?$", "iu"));
    return match ? { quantity: uiInteger(match[1]), amount: price.amount } : null;
};
const receiptForms = [
    [/^Comprou\s*/iu, /\. Obrigado!$/iu],
    [/^Bought\s*/iu, /\. (?:Thank you|Thanks)!$/iu],
    [/^Compraste\s*/iu, /\. ¡Gracias!$/iu],
    [/^Acheté\s*/iu, /\. Merci\s*!$/iu],
    [/^Gekauft:\s*/iu, /\. Danke!$/iu],
    [/^Acquistato\s*/iu, /\. Grazie!$/iu],
    [/^购买了\s*/u, /[。.]谢谢!$/u],
];
const hasReceipt = ({ name, quantity }) => {
    const names = [uiText(name), uiText(visibleItemName(name))];
    return textElements('[role="status"],[role="alert"],div,p,span', element => {
        const text = uiText(element.innerText);
        return receiptForms.some(([start, end]) => {
            if (!start.test(text) || !end.test(text)) return false;
            const [count, item, extra] = text.replace(start, "").replace(end, "").split("×");
            return extra === undefined && names.includes(normalize(item)) && uiInteger(count) === quantity;
        });
    }).length > 0;
};
const checkoutError = "A confirmação da compra não apareceu. Confira o estoque antes de repetir.";
const receiptError = "A compra pode ter sido aceita, mas o recibo não apareceu. Confira o estoque antes de repetir.";

async function preparePurchase(request) {
    const { name } = request;
    const price = itemData(checkedItem(request)).price;
    const slider = await until(() => quantitySlider(name), "O limite da compra não apareceu.");
    const max = Number(slider.getAttribute("aria-valuemax") || slider.getAttribute("max") || NaN);
    if (!int(max)) throw new Error("O limite da loja é desconhecido.");
    const quantity = Math.min(request.quantity, max);
    const total = price * quantity;
    const order = { ...request, quantity, total };
    requireNoPendingMarket();
    requireMarketIdle();
    if (!quantity) return { order };
    const input = exactly(purchaseControls("data-mart-qty", name), "O campo de quantidade não foi identificado.");
    checkHubCharacter?.();
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set.call(input, String(quantity));
    input.dispatchEvent(new Event("input", { bubbles: true }));
    const cart = () => {
        const matches = purchaseControls("data-mart-buy", name);
        const fields = purchaseControls("data-mart-qty", name);
        const range = quantitySlider(name);
        return fields.length === 1 && uiInteger(fields[0].value) === quantity
            && range && Number(range.value) === quantity && Number(range.max) >= quantity
            && matches.length === 1 && enabled(matches[0])
            && priceAtEnd(matches[0].textContent)?.amount === total && matches[0];
    };
    await observeStableScreen(cart, "O botão de compra não confirma o valor esperado.", 240);
    return reachableControl(request.origin, () => {
        requireNoPendingMarket();
        requireMarketIdle();
        checkedItem(request);
        const field = exactly(purchaseControls("data-mart-qty", name), "O campo de quantidade não foi identificado.");
        if (uiInteger(field.value) !== quantity) throw new Error("A loja ajustou a quantidade.");
        const button = cart();
        if (!button) throw new Error("O botão de compra não confirma o valor esperado.");
        return { order, button, pointer: pointFor(button, request.origin) };
    });
}

async function confirmation(request) {
    const { name, quantity, total } = request;
    const currentConfirmation = () => {
        const dialogs = textElements(".mart-buy-confirm");
        if (!dialogs.length) return null;
        const dialog = exactly(dialogs, "Há mais de uma confirmação de compra aberta.");
        return exactly(purchaseControls("data-mart-buy-yes", name).filter(button => dialog.contains(button)),
            "A confirmação da loja pertence a outro item.");
    };
    const next = await until(() => {
        const button = currentConfirmation();
        if (button) return button;
        const current = itemButtons(name);
        if (current.length === 1 && itemData(current[0]).stock === request.before + quantity
            && hasReceipt(request)) return "receipt";
        return false;
    }, checkoutError, 16000);
    if (next === "receipt") return null;
    return reachableControl(request.origin, () => {
        if (currentConfirmation() !== next) throw new Error("A confirmação da loja mudou.");
        const quote = next.closest(".mart-buy-confirm").querySelector("p");
        const summary = quoteReading(quote?.textContent, visibleItemName(name));
        if (summary?.quantity !== quantity || summary.amount !== total) {
            throw new Error("A confirmação da loja mostra outro item, quantidade ou valor.");
        }
        requireMarketIdle();
        return { button: next, pointer: pointFor(next, request.origin) };
    });
}

async function receivedStock(request) {
    const { name, before, quantity } = request;
    await until(() => hasReceipt(request), receiptError, 16000);
    await until(() => {
        const current = itemButtons(name);
        return current.length === 1 && itemData(current[0]).stock === before + quantity;
    }, "O recibo chegou, mas o estoque esperado não apareceu.");
    return { stock: before + quantity };
}

async function buy(request) {
    requireMarketIdle();
    if (!["confirm", "receipt"].includes(request.desktop)) requireNoPendingMarket();
    const { name, origin } = request;
    const selectItem = () => {
        requireNoPendingMarket();
        requireMarketIdle();
        const button = checkedItem(request);
        return quantitySlider(name) ? { advance: "cart" } : { button, pointer: pointFor(button, origin) };
    };
    switch (request.desktop) {
        case "item": {
            const item = await reachableControl(origin, selectItem);
            return item.button ? { pointer: item.pointer } : item;
        }
        case "cart": {
            const { order, pointer } = await preparePurchase(request);
            return { pointer, quantity: order.quantity };
        }
        case "confirm": {
            const next = await confirmation(request);
            return next ? { pointer: next.pointer } : receivedStock(request);
        }
        case "receipt":
            return receivedStock(request);
    }
    const item = await reachableControl(origin, selectItem);
    if (item.button) click(item.button, origin);
    const cart = await preparePurchase(request);
    if (!cart.order.quantity) return { stock: request.before, quantity: 0 };
    click(cart.button, origin);
    const next = await confirmation(cart.order);
    if (next) click(next.button, origin);
    return { ...await receivedStock(cart.order), quantity: cart.order.quantity };
}

const marketHasPending = () => textElements(
    '.mart-mw .mart-buy-confirm, .mart-mw .mart-batch-confirm, .mart-mw .mart-special, .mart-mw [data-mart-batch="stop"], .mart-mw [data-loot-yes]',
    () => true
).length;

async function finishPendingMarket(request) {
    const buyDialogs = textElements(".mart-mw .mart-buy-confirm");
    const saleDialogs = textElements(".mart-mw .mart-batch-confirm");
    if (buyDialogs.length + saleDialogs.length > 1) throw new Error("Há mais de uma confirmação de loja aberta.");
    if (buyDialogs.length && request.pending
        && request.pending.origin === request.origin) {
        const dialog = buyDialogs[0];
        const yes = exactly([...dialog.querySelectorAll("[data-mart-buy-yes]")].filter(shown),
            "A cotação da compra não mostrou o item esperado.");
        const quote = quoteReading(dialog.querySelector("p")?.textContent, visibleItemName(request.pending.name));
        if (yes.dataset.martBuyYes !== itemKeys.get(request.pending.name) || quote?.quantity !== request.pending.quantity
            || quote.amount !== request.pending.total) {
            throw new Error("A confirmação pendente não corresponde a esta compra.");
        }
        const cancel = exactly([...dialog.querySelectorAll("[data-mart-buy-no]")].filter(shown),
            "A cotação da compra não mostrou o botão para cancelar.");
        click(cancel, request.origin);
    }
    await until(() => !marketHasPending(), "A loja ainda está processando a operação.", 16000);
}

async function leaveMart(request) {
    const offer = huntReturnOffer;
    huntReturnOffer = null;
    const resume = request.resume ?? request.return_to?.name;
    const returning = Object.hasOwn(request, "return_to") || Object.hasOwn(request, "resume");
    if (resume && request.return_to && request.return_to.name !== resume) {
        throw new Error("A atividade de retorno é diferente da atividade interrompida.");
    }
    const resumeButton = (includeWaiting = false) => {
        const matches = activityReturn(resume);
        if (matches.length > 1) throw new Error("Há mais de um controle de retorno à atividade.");
        const button = matches[0];
        if (button && request.return_to && returnDestination(button) !== request.return_to.title) {
            throw new Error("O destino de retorno à atividade mudou.");
        }
        return button && (includeWaiting || enabled(button)) && button;
    };
    const hunt = resume === "hunt";
    const switching = () => textElements('.zone-fade.on, .zone-loading, input[type="password"], .cf-turnstile, #challenge-running').length;
    const returned = () => {
        if (heading()) return false;
        const offered = returnToGame();
        if (offered && request.return_to
            && (offered.name !== resume || offered.title !== request.return_to.title)) {
            returnTransition = null;
            throw new Error("O destino de retorno à atividade mudou.");
        }
        // Raids and guild wars also set .hunt.on, but hide and disable the Mart.
        return !offered && activeActivity() === resume
            && (!hunt || (!switching() && textElements(marketControl, enabled).length === 1))
            && (!request.return_to || (returnTransition?.name === resume
                && returnTransition.title === request.return_to.title));
    };
    // Only the game's own Mart return identifies the destination after a reload.
    const sameHunt = button => marketIdle() && !screenPanels().length && !marketHasPending()
        && !textElements(awayBlockers).length
        && returnToGame()?.name === "hunt" && resumeButton(true) === button;
    const readyHunt = button => enabled(button) && !button.classList.contains("wait")
        && !button.querySelector(".hud-act-n") && !switching();
    const huntContextError = button => {
        if (textElements(marketControl, enabled).length !== 1) return returnErrors.marketUnavailable;
        if (activeActivity()) return returnErrors.activityActive;
        if (screenPanels().length) return returnErrors.panelOpen;
        if (marketHasPending()) return returnErrors.confirmationPending;
        if (textElements(awayBlockers).length) return returnErrors.reportOpen;
        const offered = returnToGame();
        if (!offered || offered.name !== "hunt"
            || (request.return_to && offered.title !== request.return_to.title)) return returnErrors.offerStale;
        return resumeButton(true) === button ? null : returnErrors.controlMoved;
    };
    const huntReadinessError = button => switching() ? returnErrors.transitionActive
        : (!enabled(button) || button.classList.contains("wait") || button.querySelector(".hud-act-n"))
            ? returnErrors.cooldownActive : null;
    const position = button => {
        const { left, top, width, height } = button.getBoundingClientRect();
        return [left, top, width, height].join(",");
    };
    const samePoint = (a, b) => a?.x === b.x && a.y === b.y && a.width === b.width && a.height === b.height;
    const waitForHunt = (button, verifying) => {
        const dismissed = new Set();
        let since, last, bounds, previous, obstruction;
        const timeout = "O botão de retorno à atividade ficou indisponível.";
        // The server can still reject the first second after the HUD countdown disappears.
        const margin = verifying && returnTransition?.leavingMart ? 6000 : 1500;
        return observeScreen(() => {
            obstruction = undefined;
            if (verifying && returnTransition && returned()) return { restored: true };
            if (verifying && returnTransition && !returnToGame()) {
                since = undefined;
                return false;
            }
            button ??= resumeButton(true);
            if (!button) return false;
            if (!sameHunt(button)) throw new Error(!verifying
                ? huntContextError(button) ?? returnErrors.controlMoved : screenChanged);
            const now = performance.now();
            const current = position(button);
            if (bounds !== current || now - last > 500) since = undefined;
            bounds = current;
            last = now;
            if (!readyHunt(button)) {
                since = undefined;
                return false;
            }
            let pointer;
            try {
                pointer = pointFor(button, request.origin, false);
            } catch (error) {
                if (!(error instanceof CoveredControl)) throw error;
                obstruction = error;
                // A probe can also run while a trade is under review. It must never click.
                if (!verifying && error instanceof NoticeCovered) closeBlockingNotice(request.origin, error, dismissed);
                since = undefined;
                return false;
            }
            if (!samePoint(previous, pointer)) since = undefined;
            previous = pointer;
            since ??= now;
            if (now - since < margin) return false;
            if (!sameHunt(button)) throw new Error(!verifying
                ? huntContextError(button) ?? returnErrors.controlMoved : screenChanged);
            if (!readyHunt(button)) throw new Error(!verifying
                ? huntReadinessError(button) ?? returnErrors.transitionActive : screenChanged);
            if (position(button) !== bounds) throw new Error(!verifying ? returnErrors.controlMoved : screenChanged);
            return verifying ? { button, bounds, pointer } : { pointer };
        }, timeout, verifying ? 18000 : 24000, true, verifying ? screenChanged : returnErrors.interrupted).catch(error => {
            if (error.message !== timeout) throw error;
            throw obstruction ?? new Error(screenChanged);
        });
    };
    if (request.desktop === "probe") {
        return { ready: Boolean(heading()) && !marketHasPending() };
    }
    if (request.desktop === "locate" && returning) {
        returnTransition = null;
        if (hunt) huntReturnOffer = { closing: true, title: request.return_to?.title };
    }
    if (request.desktop === "verify") {
        if (!resume) throw new Error("A atividade que deve ser retomada não foi identificada.");
        if (returnTransition && request.return_to && (returnTransition.name !== resume
            || returnTransition.title !== request.return_to.title)) throw new Error(screenChanged);
        returnTransition?.check?.();
        if (hunt && !heading()) {
            const active = returned();
            if (!active && textElements(awayPane).length) await offerAwayClose("leave", request.return_to?.title);
            if (!active && returnTransition?.active) throw new Error(screenChanged);
            const button = resumeButton(true);
            const title = request.return_to?.title;
            if (button && !title) throw new Error("O destino original da Hunt não foi identificado.");
            // A pointer is only a location. The host alone records whether it was dispatched.
            if (button && sameHunt(button)) {
                const result = await waitForHunt(button, true);
                if (!result.restored) {
                    const offered = { ...result, title, check: checkHubCharacter, at: performance.now() };
                    huntReturnOffer = offered;
                    const options = { capture: true, signal: AbortSignal.timeout(1000) };
                    // The countdown can reappear and clear between the probe and native handoff.
                    const changes = new MutationObserver(records => {
                        if (records.some(record => record.type === "childList"
                            || record.oldValue !== button.getAttribute(record.attributeName))) offered.interrupted = true;
                    });
                    changes.observe(button, { childList: true, attributes: true, attributeOldValue: true,
                        attributeFilter: ["aria-disabled", "disabled", "class", "title"] });
                    options.signal.addEventListener("abort", () => changes.disconnect(), { once: true });
                    for (const type of ["pointerdown", "pointermove", "keydown"]) {
                        window.addEventListener(type, event => {
                            if (event.isTrusted) offered.interrupted = true;
                        }, options);
                    }
                    throw new Error("hunt_return_available");
                }
            }
        }
        if (request.return_to && !returnTransition) {
            throw new Error("O destino não foi validado antes do retorno à atividade.");
        }
        await until(returned, "O retorno à atividade não foi confirmado.");
        // A lost reply can be verified again only against the same live Hunt control.
        if (hunt && request.return_to) {
            const active = exactly(textElements(huntControl + ".on"), screenChanged);
            if (returnTransition.active && returnTransition.active !== active) throw new Error(screenChanged);
            returnTransition.active = active;
        } else {
            returnTransition = null;
        }
        return { restored: true, activity: resume, market_open: false, return_visible: false };
    }
    if (request.desktop === "after_close" && hunt && (!offer || offer.title !== request.return_to?.title)) {
        throw new Error(returnErrors.offerStale);
    }
    if (request.desktop === "after_close" && hunt && !offer.closing) {
        const checkOffer = () => {
            offer.check?.();
            if (offer.interrupted || performance.now() - offer.at > 1000) throw new Error(returnErrors.offerStale);
            if (!sameHunt(offer.button)) throw new Error(huntContextError(offer.button) ?? returnErrors.controlMoved);
            if (!readyHunt(offer.button)) throw new Error(huntReadinessError(offer.button) ?? returnErrors.transitionActive);
            if (position(offer.button) !== offer.bounds) throw new Error(returnErrors.controlMoved);
        };
        // A new obstruction consumes the offer. Only a fresh probe may clear it.
        checkOffer();
        const pointer = pointFor(offer.button, request.origin, false);
        if (!samePoint(offer.pointer, pointer)) throw new Error(returnErrors.controlMoved);
        checkOffer();
        returnTransition = { ...request.return_to, check: checkHubCharacter, leavingMart: true };
        return { pointer };
    }
    const title = heading();
    if (title && request.desktop !== "after_close") {
        if (returning) await finishPendingMarket(request);
        else requireNoPendingMarket();
        const close = exactly(textElements("button.close", undefined, title.closest(".sheet.mart-dock")),
            "Feche o Poké Mart pelo próprio jogo.");
        if (request.desktop === "locate") return { pointer: await pointAfterNotice(close, request.origin) };
        click(close, request.origin);
        await until(() => !heading(), "A loja permaneceu aberta.");
    }
    if (request.desktop === "locate") return { advance: "after_close" };
    if (request.desktop === "after_close") {
        await until(() => !heading(), "A loja permaneceu aberta.");
        if (!resume) return { restored: true };
        const activity = activeActivity();
        if (activity) {
            if (resume && activity === resume && !request.return_to) return { restored: true };
            throw new Error("Uma atividade já estava ativa antes do retorno.");
        }
        if (hunt) {
            if (!request.return_to) throw new Error("O destino original da Hunt não foi identificado.");
            const result = await waitForHunt(null, false);
            returnTransition = { ...request.return_to, check: checkHubCharacter, leavingMart: true };
            return result;
        }
        const button = await until(resumeButton, "O botão de retorno à atividade ficou indisponível.", 16000);
        const pointer = await pointAfterNotice(button, request.origin);
        returnTransition = { name: resume, title: request.return_to?.title ?? returnDestination(button),
            check: checkHubCharacter, leavingMart: hunt };
        return { pointer };
    }
    if (resume) {
        const back = await until(resumeButton, "O botão de retorno não reapareceu.");
        returnTransition = request.return_to ?? { name: resume, title: returnDestination(back) };
        click(back, request.origin);
        await until(returned, "O retorno à atividade não foi confirmado.");
        returnTransition = null;
    }
    return {};
}

async function openVote(request) {
    const pane = () => textElements(".vt[data-vt-state]", () => true)[0];
    if (request.desktop === "verify") {
        await until(pane, "A tela de votação do TopIdle não abriu.");
        return {};
    }
    if (pane()) return { ready: true };
    if (heading() || textElements(".modal.open", () => true).length) {
        throw new Error("Feche a janela aberta no jogo para votar.");
    }
    if (request.desktop === "menu") {
        const menu = await until(() => textElements('.hud-player button[data-act="playerMenu"]', enabled)[0],
            "O menu do treinador não está disponível.");
        return { pointer: menu.getAttribute("aria-expanded") === "true" ? null : pointFor(menu, request.origin) };
    }
    const pointer = await until(() => {
        const vote = textElements('#hud-pmenu.open button[data-act="vote"]', enabled)[0];
        if (!vote) return null;
        try {
            return pointFor(vote, request.origin);
        } catch {
            // The expanding menu can expose the button before it receives pointer input.
            return null;
        }
    }, "O botão do TopIdle não ficou disponível para clicar.", 2200);
    return { pointer };
}

async function run(request) {
    try {
        const offer = awayOffer;
        awayOffer = null;
        sameOrigin(request.origin);
        if (request.action !== "leave") huntReturnOffer = null;
        if (offer && offer.action === request.action
            && ((request.action === "open" && request.desktop === "locate_after_panel_close")
                || (request.action === "leave" && request.desktop === "after_close"
                    && request.resume === "hunt" && offer.title === request.return_to?.title))) {
            return JSON.stringify({ ok: await closeAwayReport(offer, request) });
        }
        if (request.action === "sale") {
            return JSON.stringify({ ok: await runSales(request) });
        }
        if (request.action === "leave" && request.desktop !== "probe") marketClosedForPc = false;
        const action = { open: openMart, buy, leave: leaveMart, vote: openVote }[request.action];
        return JSON.stringify({ ok: await action(request) });
    } catch (error) {
        if (!(error instanceof CoveredControl) || request.action === "vote") {
            return JSON.stringify({ error: error.message });
        }
        return JSON.stringify({ error: error instanceof NoticeCovered ? noticeCovered : screenCovered });
    }
}
