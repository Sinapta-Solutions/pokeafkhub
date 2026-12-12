// Idleterino: FIND_CHEST in the same account's Twitch popout. Rust owns the
// 500 ms polling, queue and retry guard. Never click from a delayed JS callback.
async (find, readBalance, channel, href, token, label) => {
    const offer = find(channel, href, token);
    if (typeof offer === 'string' || offer.label !== label) return '#withdrawn';
    const { button, summary } = offer;
    const before = readBalance();
    // Only a fresh, itemized response from the points panel can confirm a bonus.
    // Chat messages, a changed total or disappearance of the button are not receipts.
    const responses = () => [...summary.querySelectorAll('[role="status"],[role="alert"],[aria-live="polite"]')]
        .filter(node => node.getClientRects().length && getComputedStyle(node).visibility === 'visible')
        .map(node => (node.innerText || '').trim().slice(0, 128));
    const previous = new Set(responses());
    let amount = '', conflict = false;
    const inspect = () => {
        for (const text of responses()) {
            if (previous.has(text)) continue;
            const match = /^(?:you (?:have )?claimed \+?(\d+) bonus points|voc[eê] (?:resgatou|coletou) \+?(\d+) pontos de b[oô]nus)[.!]?$/iu.exec(text);
            if (!match) continue;
            const points = match[1] || match[2];
            if (amount && amount !== points) conflict = true;
            amount = points;
        }
    };
    const observer = new MutationObserver(inspect);
    observer.observe(summary, { subtree: true, childList: true, characterData: true, attributes: true });
    try {
        button.click();
        inspect();
        await new Promise(resolve => setTimeout(resolve, 3000));
        inspect();
        const current = find(channel, href, token);
        if (current !== '#absent' || !summary.isConnected || conflict || !amount) return '#unconfirmed';
        return JSON.stringify({before, after: readBalance(), amount});
    } finally {
        observer.disconnect();
    }
}
