// Idleterino's lowest video rendition, using the player's own controls in WebKit.
(() => {
    const target = __PK_URL__;
    if (window !== top || location.href !== target) return;
    const minimum = /*pk-minimum*/true;
    try {
        const low = JSON.stringify({default: "160p30"});
        if (!minimum) {
            if (localStorage.getItem("pk-quality") === low && localStorage.getItem("video-quality") === low)
                localStorage.removeItem("video-quality");
            localStorage.removeItem("pk-quality");
            return;
        }
        localStorage.setItem("video-quality", low);
        localStorage.setItem("pk-quality", low);
        // WebKit seeks when the live player speeds up to catch up. Respect a manual choice.
        if (localStorage.getItem("lowLatencyModeEnabled") === null) {
            localStorage.setItem("lowLatencyModeEnabled", "false");
        }
    } catch {
        console.warn("PokéHUB: preferência de qualidade indisponível");
    }

    if (!minimum) return;
    // A channel without 160p falls back to Auto. Resolve its actual minimum once.
    const find = selector => document.querySelector(selector);
    const menu = '[data-a-target="player-settings-menu"]';
    let attempts = 0;
    let busy = false;
    let user = false;
    for (const type of ["pointerdown", "keydown"]) {
        document.addEventListener(type, event => { if (event.isTrusted) user = true; }, true);
    }
    window.__pokehubLowQuality = async video => {
        if (user || busy || attempts >= 2 || video.videoHeight <= 160 ||
            video.currentTime < 3 || video.readyState < 2 || find(menu)) return;
        const settings = find('button[data-a-target="player-settings-button"]');
        if (!settings || settings.disabled) return;
        const current = () => !user && location.href === target && settings.isConnected &&
            video.isConnected && !video.paused && !video.ended && !video.error &&
            !find('[data-a-target="video-ad-label"], [data-a-target="player-overlay-content-gate"], [aria-modal="true"], [role="alertdialog"], dialog[open]');
        if (!current()) return;
        busy = true;
        attempts++;
        try {
            settings.click();
            let opened = false;
            for (let i = 0; i < 8; i++) {
                await new Promise(done => setTimeout(done, 50));
                if (!current()) return;
                const panel = find(menu);
                if (!panel) continue;
                if (!opened) {
                    const quality = panel.querySelector('button[data-a-target="player-settings-menu-item-quality"]');
                    if (!quality || quality.disabled) continue;
                    quality.click();
                    opened = true;
                    continue;
                }
                let lowest = Infinity, choice;
                for (const item of panel.querySelectorAll('[data-a-target="player-settings-submenu-quality-option"]')) {
                    const h = Number(item.textContent.trim().match(/^(\d{2,4})p/i)?.[1]);
                    const radio = item.querySelector('input[type="radio"]');
                    if (h > 0 && h < lowest && radio && !radio.disabled) {
                        lowest = h;
                        choice = radio;
                    }
                }
                if (!choice) continue;
                if (!choice.checked && lowest <= video.videoHeight) choice.click();
                window.__pokehubLowQuality = undefined;
                return;
            }
        } finally {
            busy = false;
            if (!user && location.href === target && settings.isConnected && find(menu)) settings.click();
        }
    };
})();
