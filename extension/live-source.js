// Observe the catalog the game already receives. Keep account and link data in the game's response.
(() => {
    "use strict";
    if (location.origin !== "https://pokeafk.io") return;
    const key = "data-pokehub-live-catalog";
    const partnerKey = "data-pokehub-twitch-partners";
    const fetchGame = window.fetch;
    const trainer = () => document.querySelector('.hud-player button.hud-trainer-name[data-act="trainer"]')
        ?.textContent.trim() || null;
    let newest = 0;
    window.fetch = function (resource, options) {
        const response = Reflect.apply(fetchGame, this, arguments);
        if (resource !== "/api/auth/live/links" || options?.method !== "POST") return response;
        const revision = ++newest;
        const owner = trainer();
        const href = location.href;
        void response.then(async reply => {
            if (!reply.ok || new URL(reply.url).origin !== location.origin) return;
            const data = await reply.clone().json();
            if (revision !== newest || typeof data.open !== "boolean" || !Array.isArray(data.partners)
                || data.partners.length > 1024) return;
            const at = Date.now();
            const channels = [];
            const partners = new Set();
            for (const partner of data.partners) {
                if (data.open && partners.size < 64 && partner?.platform === "twitch"
                    && typeof partner.login === "string" && /^[A-Za-z0-9_]{1,25}$/u.test(partner.login)) {
                    partners.add(partner.login.toLowerCase());
                }
                if (partner?.live !== true) continue;
                const pattern = partner.platform === "twitch" ? /^[a-z0-9_]{1,25}$/iu
                    : partner.platform === "kick" ? /^[a-z0-9_-]{1,25}$/iu : null;
                if (!pattern || typeof partner.login !== "string" || !pattern.test(partner.login)) continue;
                const count = Number.isInteger(partner.viewers) && partner.viewers >= 0
                    && partner.viewers <= 0xffffffff ? partner.viewers : null;
                channels.push([partner.platform, partner.login.toLowerCase(), count]);
            }
            window.setTimeout(() => {
                const current = trainer();
                if (revision !== newest) return;
                if (current && (!owner || owner === current)) {
                    document.documentElement.setAttribute(key, JSON.stringify({
                        owner: current, at: Date.now(), channels: data.open ? channels : [],
                    }));
                }
                if (owner && owner === current && href === location.href && partners.size) {
                    document.documentElement.setAttribute(partnerKey, JSON.stringify({
                        owner, at, channels: [...partners],
                    }));
                } else document.documentElement.removeAttribute(partnerKey);
            }, 0);
        }).catch(() => {});
        return response;
    };
})();
