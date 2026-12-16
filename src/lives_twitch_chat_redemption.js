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

    function orders(body, requestId) {
        if (typeof body !== 'string' || body.length > 262144 || !body.includes('RedeemCustomReward')) return [];
        const request = parse(body);
        const batch = Array.isArray(request);
        const operations = batch ? request : [request];
        const found = [];
        for (const [index, op] of operations.entries()) {
            if (op?.operationName !== 'RedeemCustomReward') continue;
            const input = op.variables?.input;
            if (typeof input?.title !== 'string' || !Number.isSafeInteger(input.cost)
                || input.cost <= 0 || input.cost > 999999999) continue;
            if (input.channelLogin != null && input.channelLogin !== slug) continue;
            const title = input.title.trim().replace(/\s+/g, ' ');
            const match = /^pokeafk \+10% (Drop|XP|Captura|Capture) · (1|3|5|10)h$/i.exec(title);
            if (!match) continue;
            const kind = {drop:'drop', xp:'xp', captura:'capture', capture:'capture'}[match[1].toLowerCase()];
            const offer = { title, cost: input.cost, kind, hours: Number(match[2]), available: true };
            const id = documentId + '-' + (++serial);
            report({phase:'start', id, request:requestId, order: {slug, offer}});
            found.push({id, index, batch, count: operations.length});
        }
        return found;
    }

    function hasErrors(value) {
        return value.error != null || (value.errors != null && (!Array.isArray(value.errors) || value.errors.length > 0));
    }

    function confirmed(entry) {
        if (!entry?.data || typeof entry.data !== 'object' || Array.isArray(entry.data) || hasErrors(entry)
            || (entry.extensions?.operationName != null && entry.extensions.operationName !== 'RedeemCustomReward')
            || (entry.operationName != null && entry.operationName !== 'RedeemCustomReward')) return false;
        // Idleterino 0.3.90:455–496 accepts aliases. Require a unique receipt in this operation.
        const keys = Object.keys(entry.data).filter(key => /redeem/i.test(key));
        if (keys.length !== 1) return false;
        const field = entry.data[keys[0]];
        if (!field || typeof field !== 'object' || Array.isArray(field) || hasErrors(field)) return false;
        if (field.error === null) return true;
        const id = field.redemption?.id;
        return typeof id === 'string' && id.trim().length > 0;
    }

    async function observe(result, pending, replyUrl) {
        // Clone before the page consumes the response, even if the Request body is still being read.
        const reply = await result.then(r => r.ok && !r.redirected && r.url === replyUrl ? r.clone() : null)
            .catch(() => null);
        const found = await pending;
        if (!found.length) return;
        let data;
        try {
            data = await reply?.json();
        } catch {
            // A malformed response ends the pending orders without confirmation.
        }
        for (const {id, index, batch, count} of found) {
            const entry = batch === Array.isArray(data) && (batch ? data.length === count && data[index] : data);
            report({phase:'end', id, ok:confirmed(entry)});
        }
    }

    window.fetch = function (resource, options) {
        let pending, replyUrl;
        try {
            const request = resource instanceof Request ? resource : null;
            if ((options?.method ?? request?.method)?.toUpperCase() === 'POST') {
                // Twitch labels requests with a fragment, which Fetch omits from the response URL.
                const url = new URL(request?.url ?? resource, href);
                url.hash = '';
                replyUrl = url.href;
            }
            if (replyUrl === endpoint || replyUrl?.startsWith(endpoint + '?')) {
                if (typeof options?.body === 'string') {
                    const found = orders(options.body);
                    if (found.length) pending = found;
                } else if (request && options?.body == null) {
                    // Bind the original document and start time before the page sends the request.
                    const body = request.clone().text();
                    const id = documentId + '-' + (++serial);
                    report({phase:'reading', id, slug});
                    pending = body.then(text => orders(text, id)).catch(() => [])
                        .finally(() => report({phase:'read', id}));
                }
            }
        } catch {
            // An unrecognized payload cannot confirm an order. Leave the page's fetch untouched.
        }
        const result = original.apply(this, arguments);
        if (pending) observe(result, pending, replyUrl);
        return result;
    };
})();
