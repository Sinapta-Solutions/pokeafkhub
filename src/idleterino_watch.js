(() => {
    if (window !== top || location.href !== __PK_URL__) return null;
    const visible = node => node.getClientRects().length && getComputedStyle(node).visibility === 'visible';
    const shown = selector => [...document.querySelectorAll(selector)].some(visible);
    if (shown('[data-a-target="video-ad-label"]')) return JSON.stringify(['notice', 0, 0]);
    if (shown('[aria-modal="true"], [role="alertdialog"], dialog[open], [data-a-target="player-overlay-content-gate"], [data-a-target="content-classification-gate-overlay-start-watching-button"], [data-a-target="player-overlay-mature-accept"]'))
        return JSON.stringify(['action', 0, 0]);
    const videos = document.querySelectorAll('video');
    if (videos.length === 0 || (videos.length === 1 && (videos[0].ended || videos[0].paused))) {
        const ended = [...document.querySelectorAll('h1,h2,h3,[role="heading"],[data-a-target="player-overlay-offline"],[data-a-target="offline-channel-main-content"]')]
            .some(node => visible(node) && /^(offline|canal offline|este canal está offline|this channel is offline|transmissão encerrada|stream has ended)[.!]?$/i.test(node.innerText.trim()));
        if (ended) return JSON.stringify(['offline', 0, 0]);
    }
    if (videos.length !== 1) return JSON.stringify(['missing', 0, 0]);
    const video = videos[0];
    const frames = video.getVideoPlaybackQuality?.().totalVideoFrames ?? 0;
    const sample = state => JSON.stringify([state, video.currentTime, frames]);
    if (video.error) return sample('error');
    if (!video.paused) {
        window.__pokehubLowQuality?.(video);
        return sample('playing');
    }
    if (!__PK_START__ || video.played.length || video.ended) return sample('paused');
    if (video.readyState < 1) return sample('waiting');
    video.muted = true;
    video.play().catch(() => {});
    return sample('starting');
})()
