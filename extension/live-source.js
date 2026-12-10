// Observe the catalog the game already receives. Keep account and link data in the game's response.
(() => {
    "use strict";
    if (location.origin !== "https://pokeafk.io") return;
    const key = "data-pokehub-live-catalog";
    const fetchGame = window.fetch;
    const trainer = () => document.querySelector('.hud-player button.hud-trainer-name[data-act="trainer"]')
        ?.textContent.trim() || null;
    let newest = 0;
    window.fetch = function (resource, options) {
        const response = Reflect.apply(fetchGame, this, arguments);
        if (resource !== "/api/auth/live/links" || options?.method !== "POST") return response;
        const revision = ++newest;
        const owner = trainer();
        void response.then(async reply => {
            if (!reply.ok || new URL(reply.url).origin !== location.origin) return;
            const data = await reply.clone().json();
            if (revision !== newest || typeof data.open !== "boolean" || !Array.isArray(data.partners)
                || data.partners.length > 1024) return;
            const channels = [];
            for (const partner of data.partners) {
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
                if (revision === newest && current && (!owner || owner === current)) {
                    document.documentElement.setAttribute(key, JSON.stringify({
                        owner: current, at: Date.now(), channels: data.open ? channels : [],
                    }));
                }
            }, 0);
        }).catch(() => {});
        return response;
    };
})();
