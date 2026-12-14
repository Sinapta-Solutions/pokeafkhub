// Idleterino watchRedemptions. Observe only the existing chat purchase, never submit one.
(() => {
    'use strict';
    const local = __PK_LOCAL__ && location.origin === 'http://127.0.0.1:18766';
    const route = location.pathname.match(local ? /^\/popout\/(\w+)\/chat\.html$/ : /^\/popout\/(\w+)\/chat$/);
    const bridge = window.webkit?.messageHandlers?.pokehubChatReceipt;
    if (!route || !bridge || (!local && location.origin !== 'https://www.twitch.tv')) return;
    const slug = route[1];
    const href = location.href;
    const endpoint = local ? location.origin + '/gql' : 'https://gql.twitch.tv/gql';
    const send = bridge.postMessage.bind(bridge);
    const serialize = JSON.stringify;
    const report = event => {
        if (location.href === href) send('__PK_RECEIPT_KEY__' + serialize(event));
    };
    const parse = JSON.parse;
    const original = window.fetch;
    const documentId = crypto.randomUUID();
    let serial = 0;

    function orders(body) {
        if (typeof body !== 'string' || body.length > 262144 || !body.includes('RedeemCustomReward')) return [];
        const request = parse(body);
        const batch = Array.isArray(request);
        const operations = batch ? request : [request];
        const found = [];
        for (const [index, op] of operations.entries()) {
            if (op?.operationName !== 'RedeemCustomReward') continue;
            const input = op.variables?.input;
            if (typeof input?.title !== 'string' || !Number.isSafeInteger(input.cost) || input.cost <= 0) continue;
            if (input.channelLogin != null && input.channelLogin !== slug) continue;
            const title = input.title.trim().replace(/\s+/g, ' ');
            const match = /^pokeafk \+10% (Drop|XP|Captura|Capture) · (1|3|5|10)h$/i.exec(title);
            if (!match) continue;
            const kind = {drop:'drop', xp:'xp', captura:'capture', capture:'capture'}[match[1].toLowerCase()];
            const offer = { title, cost: input.cost, kind, hours: Number(match[2]), available: true };
            const id = documentId + '-' + (++serial);
            report({phase:'start', id, order: {slug, offer}});
            found.push({id, index, batch, count: operations.length});
        }
        return found;
    }

    function finish(found, data) {
        for (const {id, index, batch, count} of found) {
            const entry = batch === Array.isArray(data) && (batch ? data.length === count && data[index] : data);
            const redeemed = entry?.data?.redeemCustomReward;
            const ok = !!redeemed && typeof redeemed === 'object' && !Array.isArray(redeemed)
                && redeemed.error === null && (entry.errors == null || (Array.isArray(entry.errors) && !entry.errors.length));
            report({phase:'end', id, ok});
        }
    }

    window.fetch = function (resource, options) {
        const result = original.apply(this, arguments);
        try {
            const url = resource instanceof Request ? resource.url : resource;
            if (typeof options?.body !== 'string' || options.method?.toUpperCase() !== 'POST'
                || new URL(url, href).href !== endpoint) return result;
            const found = orders(options.body);
            if (found.length) {
                result.then(r => r.ok && !r.redirected && r.url === endpoint ? r.clone().json() : null)
                    .then(data => finish(found, data), () => finish(found, null));
            }
        } catch {
            // An unrecognized payload cannot confirm an order. Leave the page's fetch untouched.
        }
        return result;
    };
})();
