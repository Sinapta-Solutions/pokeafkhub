// The pokéAFK offers in each official popout have localized prices and exact durations.
// The catalogue path only opens the points centre, never a reward card or a chest.
(href, step, expected) => {
    if (window !== top || location.href !== href) return '#scope';
    const visible = n => !!n && n.getClientRects().length > 0 &&
        getComputedStyle(n).visibility === 'visible';
    const one = list => list.length === 1 ? list[0] : null;
    const active = n => visible(n) && !n.disabled &&
        !n.closest('[inert],[hidden],[aria-disabled="true"],[aria-hidden="true"],form,a[href]');
    const value = n => (n?.textContent ?? '').replace(/\s+/gu, ' ').trim();
    const money = n => {
        const text = value(n);
        if (!/^(?:[1-9]\d{0,8}|[1-9]\d{0,2}(?:([.,])\d{3})(?:\1\d{3})?)$/.test(text)) return null;
        return Number(text.replace(/[.,]/g, ''));
    };
    if ([...document.querySelectorAll('[role="alertdialog"],[data-a-target="login-button"],dialog[open]')].some(visible))
        return '#blocked';
    const center = one([...document.querySelectorAll('.community-points-summary,[data-test-selector="community-points-summary"]')]);
    if (!center) return '#waiting';
    const dialogs = [...document.querySelectorAll('[role="dialog"]')].filter(visible);
    if (!dialogs.length) {
        if (step !== 'open') return '#waiting';
        const button = one([...center.querySelectorAll('button')].filter(n => {
            const title = n.getAttribute('aria-label') || '';
            return active(n) && /pontos|points|recompensa|reward/i.test(title) &&
                !/claim|colet|resgat|redeem|bonus|bônus|compr|buy|collect/i.test(title) &&
                !n.querySelector('.claimable-bonus__icon') && !n.closest('.claimable-bonus');
        }));
        if (!button) return '#waiting';
        button.click();
        return '#opened';
    }
    const dialog = one(dialogs);
    const panel = dialog && one([...dialog.querySelectorAll('.reward-center__content')]);
    if (!panel) return '#blocked';
    const intro = [...panel.querySelectorAll('button')].filter(n => active(n) &&
        /^(get started|começar|vamos começar|entendi|got it)!?$/i.test(value(n)) && !n.dataset.aTarget);
    if (intro.length) {
        if (step !== 'list' || intro.length !== 1 || panel.querySelector('input,textarea,select,form,.rewards-list')
            || panel.querySelectorAll('img').length !== 1 || panel.querySelectorAll('button').length > 3
            || !/Bits/i.test(panel.textContent) || !/Pontos do canal|Channel Points/i.test(panel.textContent))
            return '#blocked';
        intro[0].click();
        return '#intro';
    }
    const lists = [...panel.querySelectorAll('.rewards-list')].filter(visible);
    if (lists.length !== 1) return '#waiting';
    const offers = [];
    for (const tile of lists[0].children) {
        const labels = [...tile.querySelectorAll('p')].filter(n => !n.childElementCount && !n.closest('button') && visible(n));
        const text = value(one(labels));
        const match = /^pokeafk \+10% (Drop|XP|Captura|Capture) · (1|3|5|10)h$/i.exec(text);
        if (!match) continue;
        const button = one([...tile.querySelectorAll('button')]);
        const tag = button && one([...button.querySelectorAll('.reward-icon__cost')]);
        const cost = money(tag);
        if (!cost || !visible(tag) || tile.querySelector('[class*="bits-"],[data-a-target*="bits"],a[href],form,textarea,input'))
            return '#invalid';
        const kind = {drop: 'drop', xp: 'xp', captura: 'capture', capture: 'capture'}[match[1].toLowerCase()];
        offers.push({ kind, hours: Number(match[2]), cost, title: text, available: !!active(button) });
    }
    if (!lists[0].children.length) return '#waiting';
    return JSON.stringify(offers);
}
