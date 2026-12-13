(() => {
    if (window !== top || location.href !== __PK_URL__) return null;
    const visible = node => node.getClientRects().length && getComputedStyle(node).visibility === 'visible';
    const blocked = [...document.querySelectorAll('[aria-modal="true"], [role="alertdialog"], dialog[open], [data-a-target="player-overlay-content-gate"], [data-a-target="video-ad-label"]')].some(visible);
    if (blocked) return JSON.stringify(['notice', 0, 0]);
    const videos = document.querySelectorAll('video');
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
