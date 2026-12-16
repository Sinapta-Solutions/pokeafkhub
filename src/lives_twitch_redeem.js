// Idleterino 0.3.90 platforms/twitch.js:714–804. The price in the grid opens
// details. Only the distinct, new confirmation in the same dialog can spend.
(href, order, phase, nonce) => {
    const {title, cost} = order;
    const visible = n => !!n && n.getClientRects().length && getComputedStyle(n).visibility === 'visible';
    const text = n => (n?.textContent ?? '').replace(/\s+/gu, ' ').trim();
    const only = nodes => nodes.length === 1 ? nodes[0] : null;
    const prices = new Set([String(cost), cost.toLocaleString('pt-BR'), cost.toLocaleString('en-US')]);
    const confirmation = b => prices.has(text(b).replace(/^(?:resgatar|redeem)\s*/iu, ''));
    const safe = b => visible(b) && b.tagName === 'BUTTON' && !b.disabled &&
        !b.closest('[inert],[hidden],[aria-disabled="true"],[aria-hidden="true"],form,a[href]') &&
        !b.querySelector('input,textarea,a[href],[class*="bits-"],[data-a-target*="bits"]') &&
        !/bits|subscrip|subscribe|inscri|gift|present|compra|buy|\$|€|cash/i.test(b.getAttribute('aria-label') || '');
    const state = globalThis.__hubReward;
    if (top !== window || location.href !== href || !/^https:\/\/www\.twitch\.tv\/popout\/[a-z0-9_]{1,25}\/chat\?darkpopout$/.test(href)
         || [...document.querySelectorAll('[data-a-target="login-button"],dialog[open],[role="alertdialog"]')].some(visible))
        return '#blocked';
    const notices = () => [...document.querySelectorAll('[role="status"],[role="alert"],[data-a-target="toast-message"]')].filter(visible).map(text);
    if (phase === 'receipt') {
        if (!state || !state.sent || nonce !== state.nonce) return '#blocked';
        const fresh = notices().some(line => !state.prior.includes(line) && line.length < 240 &&
            line.includes(title) && /\b(resgatou|resgate confirmado|resgatad[ao]|redeemed|redemption successful)\b/i.test(line) &&
            !/erro|error|fail|não|nao|not |recus|cancel|indispon|unable|cannot|sem saldo/i.test(line));
        return fresh ? '#receipt' : '#waiting';
    }
    const dialog = only([...document.querySelectorAll('[role="dialog"]')].filter(visible));
    const panel = dialog && only([...dialog.querySelectorAll('.reward-center__content')].filter(visible));
    if (!panel || panel.querySelector('input,textarea,select,form,[contenteditable=true],[class*="bits-"],[data-a-target*="bits"]'))
        return '#blocked';
    if (phase === 'detail') {
        if (state) return '#blocked';
        const list = only([...panel.querySelectorAll('.rewards-list')].filter(visible));
        if (!list) return '#blocked';
        const match = only([...list.children].filter(card => [...card.querySelectorAll('p')].some(n =>
            !n.closest('button') && visible(n) && text(n) === title)));
        const button = match && only([...match.querySelectorAll('button')]);
        const amount = button && only([...button.querySelectorAll('.reward-icon__cost')].filter(visible));
        if (!safe(button) || !amount || !prices.has(text(amount))) return '#blocked';
        globalThis.__hubReward = {nonce, dialog, buttons: new Set(document.querySelectorAll('button')), title, cost};
        button.click();
        return '#detail';
    }
    if (!state) return '#document';
    if (dialog !== state.dialog) return '#dialog';
    if (state.nonce !== nonce || state.sent || state.title !== title || state.cost !== cost)
        return '#blocked';
    const heading = only([...panel.querySelectorAll('span,p,h1,h2,h3,h4,[role="heading"],div')].filter(n =>
        visible(n) && !n.childElementCount && !n.closest('.rewards-list,button') && text(n) === title));
    if (!heading) return '#waiting';
    const candidates = [...panel.querySelectorAll('button')].filter(b =>
        !state.buttons.has(b) && !b.closest('.rewards-list') && safe(b) && confirmation(b));
    const button = only(candidates);
    if (!button) return '#waiting';
    if (phase === 'check') {
        state.button = button;
        return '#ready';
    }
    if (phase !== 'send' || state.button !== button) return '#blocked';
    state.prior = notices();
    state.sent = true;
    button.click();
    return '#sent';
}
