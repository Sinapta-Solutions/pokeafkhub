(()=>{
    const visible = e => !!e && e.getClientRects().length > 0 && getComputedStyle(e).visibility === 'visible';
    const popout = location.pathname.startsWith('/popout/');
    const signedOut = [...document.querySelectorAll('[data-a-target="login-button"]')]
        .some(node => visible(node) && node.closest('header,nav,[role="banner"]'));
    if (signedOut) return '#twitch_signin';
    const rooms = popout ? [document] : [...document.querySelectorAll('.right-column .chat-shell .chat-room')].filter(visible);
    if (rooms.length !== 1) return '#summary';
    const chat = rooms[0];
    const panels = [...chat.querySelectorAll('.community-points-summary, [data-test-selector="community-points-summary"]')];
    const route = location.origin === 'https://www.twitch.tv'
        && location.pathname.match(/^\/popout\/([a-z0-9_]{1,25})\/chat$/i);
    if (route && panels.length > 1) return '#ambiguous';
    if (route && panels.length === 1) {
        const panel = panels[0];
        // The rendered string can be 1.2K or hidden. Use only the points component's
        // current channel and integer. Its alternate can still hold the old balance.
        const key = Object.keys(panel).find(k => k.startsWith('__reactFiber$'));
        if (key) {
            const path = [];
            for (let n = panel[key]; n && path.length < 768; n = n.return) path.push(n);
            let node = path.pop()?.stateNode?.current;
            let points, disabled = false, member = 0;
            const details = /*channel-details*/false;
            const slug = route[1].toLowerCase();
            while (node && path.length) {
                const child = path.pop();
                let next = node.child;
                for (let i = 0; next && next !== child && next !== child.alternate && i < 128; i++)
                    next = next.sibling;
                if (!next || (next !== child && next !== child.alternate)) return '#scope';
                node = next;
                if (path.length > 12) continue;
                const p = node.memoizedProps;
                if (!p || typeof p.channelLogin !== 'string') continue;
                if (p.channelLogin.toLowerCase() !== slug) return '#scope';
                if (p.isChannelPointsEnabled === false) {
                    disabled = true;
                    continue;
                }
                if (!Object.hasOwn(p, 'balance')) continue;
                if (details) {
                    const tier = p.subscriptionBenefit?.tier;
                    if (tier === '1000' || tier === 1000) member = 1;
                    else if (tier === '2000' || tier === 2000) member = 2;
                    else if (tier === '3000' || tier === 3000) member = 3;
                    else if (!member && (p.isSubscribed === true || p.isSubscriber === true)) member = 4;
                }
                if (p.isChannelPointsEnabled !== true || !Number.isSafeInteger(p.balance)
                    || p.balance < 0 || p.balance > 2147483647) return '#invalid_number';
                if (points !== undefined && points !== p.balance) return '#ambiguous';
                points = p.balance;
            }
            if (node?.stateNode !== panel) return '#scope';
            if (disabled) return points === undefined ? '#disabled' : '#ambiguous';
            // An anonymous component also starts at zero while the viewer is loading.
            if (points === 0) return '#value_missing';
            if (points !== undefined) return details ? JSON.stringify([points, member]) : String(points);
        }
    }
    const summaries = panels.filter(visible);
    if (summaries.length !== 1) return '#summary';
    const nodes = [...summaries[0].querySelectorAll('[data-test-selector="copo-balance-string"]')];
    const balances = nodes.filter(visible);
    if (!balances.length) return nodes.length ? '#twitch_hidden' : '#value_missing';
    if (balances.length !== 1) return '#ambiguous';
    const value = (balances[0].innerText ?? '').trim().slice(0, 27);
    if (/^[0-9.,]+\s*(?:k|m|mil)$/iu.test(value)) return '#twitch_compact';
    return value.startsWith('#') ? '#invalid_number' : value;
})()
