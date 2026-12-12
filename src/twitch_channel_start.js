const expected = __PK_CHANNEL__;
const current = () => window.top === window && location.href === expected;
const notice = () => [...document.querySelectorAll('[aria-modal="true"], [role="alertdialog"], dialog[open]')]
    .some(node => node.getClientRects().length && getComputedStyle(node).visibility === 'visible');
const selector = 'main.twilight-main .persistent-player video';
const wait = () => new Promise(resolve => setTimeout(resolve, 300));
const deadline = performance.now() + 20000;
let first;
let blocked = false;
while (current() && performance.now() < deadline) {
    if (notice()) return 'notice';
    const videos = document.querySelectorAll(selector);
    if (videos.length > 1 || (first && first.video !== videos[0])) return 'changed';
    const video = videos[0];
    if (video && !video.ended && video.readyState >= 1) {
        const frames = video.getVideoPlaybackQuality().totalVideoFrames;
        if (!first) {
            first = { video, time: video.currentTime, frames };
            if (video.paused && !video.played.length && !video.error) {
                video.muted = true;
                video.play().catch(() => { blocked = true; });
            }
        } else if (!video.paused && video.currentTime > first.time && frames > first.frames) {
            return 'moving';
        } else if (blocked && video.paused) return 'blocked';
    }
    await wait();
}
if (!current()) return 'changed';
return !first ? 'no-player' : first.video.paused ? 'paused' : 'waiting';
