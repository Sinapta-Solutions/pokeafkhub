const normalize = text => (text || "").replace(/\s+/g, " ").trim();
const digits = "[0-9]+(?:\\.[0-9]{3})*";
const number = text => Number(text.replaceAll(".", ""));
const int = value => Number.isSafeInteger(value) && value >= 0;
const shown = element => element.getClientRects().length > 0
    && getComputedStyle(element).visibility === "visible"
    && !element.closest('[aria-hidden="true"]');
const enabled = element => !element.matches(":disabled") && !element.closest('[aria-disabled="true"],[inert]');
const label = element => {
    const references = normalize(element.getAttribute("aria-labelledby"));
    if (references) return normalize(references.split(" ").map(id => document.getElementById(id)?.innerText).join(" "));
    return normalize(element.getAttribute("aria-label") || element.innerText || element.title);
};
const buttons = (name, root = document) => [...root.querySelectorAll('button,[role="button"],[role="tab"]')]
    .filter(element => shown(element) && label(element).toUpperCase() === name.toUpperCase());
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
class CoveredControl extends Error {}
const pointFor = (element, origin) => {
    checkHubCharacter?.();
    sameOrigin(origin);
    if (!shown(element) || !enabled(element)) throw new Error("O controle esperado está indisponível.");
    for (const block of ["nearest", "center"]) {
        element.scrollIntoView({ block, inline: "nearest", behavior: "instant" });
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
                if (!element.contains(hit)) continue;
                const control = hit.closest('button,input,select,textarea,a[href],[role="button"],[role="tab"],[role="checkbox"]');
                if (control && control !== element && element.contains(control)) continue;
                return { x, y, width: innerWidth, height: innerHeight };
            }
        }
    }
    const name = label(element);
    throw new CoveredControl(name
        ? "Outro elemento está cobrindo “" + name.slice(0, 48) + "”."
        : "Outro elemento está cobrindo o controle esperado.");
};
let checkHubCharacter;
const click = (element, origin) => {
    checkHubCharacter?.();
    pointFor(element, origin);
    element.click();
};
const heading = () => [...document.querySelectorAll('h1,h2,h3,h4,h5,h6,[role="heading"]')]
    .find(element => shown(element) && /^poké mart$/i.test(label(element)));
const martBalance = () => {
    const wallet = exactly(textElements('.mart-mw .mart-head .mw-money[title="Seu dinheiro"] > span',
        () => true), "O saldo do Poké Mart não apareceu.");
    const amount = normalize(wallet.innerText).match(new RegExp("^₽\\s*(" + digits + ")$"));
    if (!amount || !int(number(amount[1]))) throw new Error("O saldo do Poké Mart não foi identificado.");
    return number(amount[1]);
};
const buyTabs = () => textElements('.mart-mw [data-mart="buy"][data-mart-top]', () => true);
const buyPane = () => {
    if (!buyTabs().some(tab => tab.getAttribute("aria-selected") === "true")) return null;
    return textElements('.mart-mw .mart-pane[data-scroll-key="mart-buy"]', () => true)[0];
};
const itemButtons = name => [...(buyPane()?.querySelectorAll('button[data-mart-sel]') || [])]
    .filter(button => shown(button) && normalize(button.querySelector(".mart-item-x > b")?.textContent) === name);
const itemData = element => {
    const tags = [...element.querySelectorAll(".mart-item-tags .mw-sub")];
    const quantityPattern = new RegExp("^tem\\s+(" + digits + ")$", "i");
    const quantity = tags.map(tag => normalize(tag.textContent).match(quantityPattern)).find(Boolean);
    const priceText = normalize(element.querySelector(".mart-price")?.textContent);
    const cost = priceText.match(new RegExp("^₽\\s*(" + digits + ")$"));
    if (!quantity || !cost || !int(number(quantity[1])) || !int(number(cost[1]))) {
        throw new Error("O preço ou o estoque do item não foi identificado.");
    }
    return {
        stock: number(quantity[1]),
        price: number(cost[1]),
        available: enabled(element) && !/treinador\s+nv\./i.test(label(element)),
    };
};
const textElements = (selector, predicate) =>
    [...document.querySelectorAll(selector)].filter(element => shown(element) && predicate(element));
const noticeClose = [
    "aside.social-toasts article.st-card button[data-st-close]",
    "aside:is(#coliseum-live, #tournament-call, #tournament-wo) > button.coliseum-close",
    "aside#tournament-entries button.coliseum-watch-action.is-on",
    "aside#moltres-call .mc-head > button.mc-x",
].join(", ");

async function dismissGameNotices(origin) {
    const controls = () => textElements(noticeClose, enabled);
    if (!controls().length) return;
    const sent = new Set();
    const listener = new AbortController();
    const options = { capture: true, signal: listener.signal };
    let interrupted = false;
    const interrupt = event => { interrupted ||= event.isTrusted; };
    window.addEventListener("pointerdown", interrupt, options);
    window.addEventListener("keydown", interrupt, options);
    const deadline = performance.now() + 1200;
    try {
        await until(() => {
            checkHubCharacter?.();
            if (interrupted) throw new Error("Uma interação mudou a tela durante a preparação.");
            for (const button of controls()) {
                if (sent.has(button) || !shown(button) || !enabled(button)) continue;
                try {
                    click(button, origin);
                    sent.add(button);
                } catch (error) {
                    if (!(error instanceof CoveredControl)) throw error;
                }
            }
            return !controls().length || performance.now() >= deadline;
        }, "O aviso do jogo ainda está cobrindo a tela.", 1800);
    } finally {
        listener.abort();
    }
}

const returnToGame = () => {
    const matches = ["VOLTAR À HUNT", "VOLTAR À PESCA"].flatMap(name => buttons(name));
    if (matches.length !== 1 || !matches[0].title.startsWith("Voltar para ")) return null;
    return { name: label(matches[0]), title: matches[0].title };
};

async function openMart(request) {
    if (request.desktop === "stock") return readMartStock(request.items);
    if (request.desktop === "buy_tab") {
        const tab = await until(() => {
            const tabs = buyTabs();
            return tabs.length === 1 && tabs[0];
        }, "O Poké Mart não mostrou a aba Comprar.");
        return tab.getAttribute("aria-selected") === "true"
            ? { selected: true }
            : { pointer: pointFor(tab, request.origin) };
    }
    if (request.desktop === "wait") {
        await until(heading, "O Poké Mart não abriu.");
        return { return_to: returnToGame(), stock: {} };
    }
    const opened = !heading();
    if (opened) {
        const market = exactly(buttons("Poke Market"), "Entre no jogo ou abra o Poké Mart para consultar o estoque.");
        if (request.desktop === "locate") {
            const resume = buttons("PARAR CAÇA").length === 1 ? "hunt"
                : buttons("PARAR PESCA").length === 1 ? "fish" : null;
            return { pointer: pointFor(market, request.origin), resume };
        }
        click(market, request.origin);
        await until(heading, "O Poké Mart não abriu.");
    }
    if (request.desktop === "locate") return { opened: false };
    if (request.items.length && !buyPane()) {
        const tab = exactly(buyTabs(), "O Poké Mart não mostrou a aba Comprar.");
        if (tab.getAttribute("aria-selected") !== "true") click(tab, request.origin);
    }
    return {
        opened,
        return_to: opened ? returnToGame() : null,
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

const quantityLabel = name => "Quantidade de " + name;
const quantitySlider = name => textElements('input[type="range"],[role="slider"]',
    element => label(element) === quantityLabel(name))[0];
const hasReceipt = ({ name, quantity }) => {
    const expected = "Comprou " + quantity.toLocaleString("pt-BR") + "× " + name + ". Obrigado!";
    return textElements('[role="status"],[role="alert"],div,p,span',
        element => normalize(element.innerText) === expected).length > 0;
};
const receiptError = "Compra enviada. O recibo não apareceu. Confira o estoque antes de repetir.";

async function preparePurchase(request) {
    const { name } = request;
    const price = itemData(checkedItem(request)).price;
    const slider = await until(() => quantitySlider(name), "O limite da compra não apareceu.");
    const max = Number(slider.getAttribute("aria-valuemax") || slider.getAttribute("max") || NaN);
    if (!int(max)) throw new Error("O limite da loja é desconhecido.");
    if (buttons("SIM, COMPRAR").length) throw new Error("Há outra confirmação de compra aberta.");
    const quantity = Math.min(request.quantity, max);
    const total = price * quantity;
    const order = { ...request, quantity, total };
    if (!quantity) return { order };
    const input = exactly(textElements('input:not([type="range"])', element => label(element) === quantityLabel(name)),
        "O campo de quantidade não foi identificado.");
    Object.getOwnPropertyDescriptor(HTMLInputElement.prototype, "value").set.call(input, String(quantity));
    input.dispatchEvent(new Event("input", { bubbles: true }));
    if (normalize(input.value).replaceAll(".", "") !== String(quantity)) throw new Error("A loja ajustou a quantidade.");
    const purchase = await until(() => {
        const matches = buttons("COMPRAR ₽" + total.toLocaleString("pt-BR"));
        return matches.length === 1 && enabled(matches[0]) && matches[0];
    }, "O botão de compra não confirma o valor esperado.");
    if (buttons("SIM, COMPRAR").length) throw new Error("Há outra confirmação de compra aberta.");
    checkedItem(request);
    return { order, purchase };
}

async function confirmation(request) {
    const { name, quantity, total } = request;
    const next = await until(() => {
        if (hasReceipt(request)) return "receipt";
        const matches = buttons("SIM, COMPRAR");
        return matches.length === 1 && matches[0];
    }, receiptError);
    if (next === "receipt") return null;
    let summary;
    for (let parent = next.parentElement, i = 0; parent && i < 5; parent = parent.parentElement, i++) {
        summary = normalize(parent.innerText).match(new RegExp(
            "Comprar\\s+(" + digits + ")×\\s+(.+?)\\s+por\\s+₽\\s*(" + digits + ")"));
        if (summary) break;
    }
    if (!summary || number(summary[1]) !== quantity || summary[2] !== name || number(summary[3]) !== total) {
        throw new Error("A confirmação da loja mostra outro item, quantidade ou valor.");
    }
    return next;
}

async function receivedStock(request) {
    const { name, before, quantity } = request;
    await until(() => hasReceipt(request), receiptError);
    await until(() => {
        const current = itemButtons(name);
        return current.length === 1 && itemData(current[0]).stock === before + quantity;
    }, "O recibo chegou, mas o estoque esperado não apareceu.");
    return { stock: before + quantity };
}

async function buy(request) {
    const { name, origin } = request;
    switch (request.desktop) {
        case "item": {
            const item = checkedItem(request);
            return quantitySlider(name) ? { advance: "cart" } : { pointer: pointFor(item, origin) };
        }
        case "cart": {
            const { order, purchase } = await preparePurchase(request);
            return order.quantity ? { pointer: pointFor(purchase, origin), quantity: order.quantity } : { quantity: 0 };
        }
        case "confirm": {
            const next = await confirmation(request);
            return next ? { pointer: pointFor(next, origin) } : receivedStock(request);
        }
        case "receipt":
            return receivedStock(request);
    }
    const item = checkedItem(request);
    if (!quantitySlider(name)) click(item, origin);
    const cart = await preparePurchase(request);
    if (!cart.order.quantity) return { stock: request.before, quantity: 0 };
    click(cart.purchase, origin);
    const next = await confirmation(cart.order);
    if (next) click(next, origin);
    return { ...await receivedStock(cart.order), quantity: cart.order.quantity };
}

async function leaveMart(request) {
    const resumeLabel = request.resume === "fish" ? "VOLTAR À PESCA" : "VOLTAR À HUNT";
    const resumeButtons = () => textElements('button,[role="button"]', button =>
        label(button).toUpperCase() === resumeLabel || normalize(button.innerText).toUpperCase() === resumeLabel);
    if (request.desktop === "verify") {
        await until(() => !heading() && !resumeButtons().length, "O retorno à atividade não foi confirmado.");
        return {};
    }
    const title = heading();
    if (title && request.desktop !== "after_close") {
        let close;
        for (let region = title.parentElement, i = 0; region && i < 8; region = region.parentElement, i++) {
            const matches = buttons("Fechar", region);
            if (matches.length === 1) {
                close = matches[0];
                break;
            }
        }
        if (!close) throw new Error("Feche o Poké Mart pelo próprio jogo.");
        if (request.desktop === "locate") return { pointer: pointFor(close, request.origin) };
        click(close, request.origin);
        await until(() => !heading(), "A loja permaneceu aberta.");
    }
    if (request.desktop === "locate") return { advance: "after_close" };
    if (request.desktop === "after_close") {
        await until(() => !heading(), "A loja permaneceu aberta.");
        if (!request.resume) return {};
        const button = await until(() => {
            const matches = resumeButtons();
            return matches.length === 1 && enabled(matches[0]) && matches[0];
        }, "O botão de retorno à atividade ficou indisponível.", 16000);
        return { pointer: pointFor(button, request.origin) };
    }
    if (request.return_to) {
        const buttonsForReturn = () => buttons(request.return_to.name)
            .filter(button => button.title === request.return_to.title);
        const back = await until(() => {
            const matches = buttonsForReturn();
            return matches.length === 1 && matches[0];
        }, "O botão de retorno não reapareceu.");
        click(back, request.origin);
        await until(() => !buttonsForReturn().length && !heading(), "O retorno à atividade não foi confirmado.");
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
        sameOrigin(request.origin);
        if (request.action === "open" && !["stock", "wait"].includes(request.desktop)
            || request.action === "buy" && request.desktop !== "receipt"
            || request.action === "sale" && !["pokemon_result", "loot_result", "pc_closed", "pokemon_preview_done"].includes(request.phase)
            || request.action === "leave" && request.desktop !== "verify") {
            await dismissGameNotices(request.origin);
        }
        if (request.action === "sale") return JSON.stringify({ ok: await runSales(request) });
        const action = { open: openMart, buy, leave: leaveMart, vote: openVote }[request.action];
        return JSON.stringify({ ok: await action(request) });
    } catch (error) {
        return JSON.stringify({ error: error.message });
    }
}
