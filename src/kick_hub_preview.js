const expected = __PK_OFFICIAL_CHANNEL__;
const [width, height, vx, vy, vw, vh, cx, cy, cw, ch] = __PK_OFFICIAL_RECTS__;
const route = () => location.href === expected;
const wait = () => new Promise(resolve => setTimeout(resolve, 300));
const visible = node => {
    const box = node.getBoundingClientRect();
    return box.width > 0 && box.height > 0 && getComputedStyle(node).visibility === 'visible';
};
const notice = () => [...document.querySelectorAll(
    '[data-testid="mature"],[aria-modal="true"],[role="alertdialog"],dialog[open],#onetrust-banner-sdk'
)].some(visible);
const single = selector => {
    const nodes = document.querySelectorAll(selector);
    return nodes.length === 1 ? nodes[0] : null;
};
const hit = (node, x = .5, y = .5) => {
    if (!node || !visible(node)) return false;
    const r = node.getBoundingClientRect();
    return node.contains(document.elementFromPoint(r.x + r.width * x, r.y + r.height * y));
};
const fits = (node, expected) => {
    const r = node.getBoundingClientRect();
    return [r.x, r.y, r.width, r.height].every((n, i) => Math.abs(n - expected[i]) <= 2)
        && [.1, .5, .9].every(y => [.1, .5, .9].every(x => hit(node, x, y)));
};

const report = stage => window.webkit.messageHandlers.pokehubChannelFit.postMessage(stage);
let stage = 'no-video';
const deadline = performance.now() + 35000;
while (performance.now() < deadline) {
    if (!route()) {
        report('revoked');
        return 'wrong-document';
    }
    const layout = single('[data-theatre]');
    const player = single('#injected-channel-player');
    const chat = single('#channel-chatroom');
    const video = player?.querySelector('video');
    if (notice()) stage = 'provider-notice';
    else if (video && video.readyState >= 2 && !video.paused && video.currentTime > 0) {
        if (layout?.dataset.theatre === 'true') {
            report('theater-active');
            if (layout.dataset.chat === 'false') {
                stage = 'chat-not-ready';
                await wait();
                continue;
            }
            const main = player.closest('main');
            const host = main?.parentElement;
            if (!chat || !host?.classList.contains('under-header') || !layout.contains(host)
                || !host.contains(chat) || main.contains(chat)) return 'unsupported-tree';
            const sx = innerWidth / width, sy = innerHeight / height;
            const style = document.createElement('style');
            const panel = '[data-theatre=true] .under-header:has(> main #injected-channel-player):has(#channel-chatroom)';
            style.textContent =
                `${panel} > main{flex:none!important;width:${vw*sx}px!important;height:${vh*sy}px!important;margin-top:${vy*sy}px;margin-right:${(cx-vx-vw)*sx}px}` +
                `${panel} #injected-embedded-channel-player-video{height:${vh*sy}px!important}` +
                `${panel} #channel-chatroom{width:${cw*sx}px!important;height:${ch*sy}px!important}`;
            const frame = player.querySelector('#injected-embedded-channel-player-video');
            const time = video.currentTime;
            const frames = video.getVideoPlaybackQuality().totalVideoFrames;
            const current = () => route() && layout.dataset.theatre === 'true'
                && layout.dataset.chat !== 'false' && host.isConnected && host.contains(player) && host.contains(chat)
                && frame?.contains(video);
            const bounds = [vx*sx,vy*sy,vw*sx,vh*sy];
            const chatBounds = [cx*sx,cy*sy,cw*sx,ch*sy];
            const input = () => chat.querySelector('textarea,[contenteditable=true],[role=textbox]');
            const frameTargets = () => [.1, .5, .9].flatMap(y => [.1, .5, .9].map(x => {
                const target = document.elementFromPoint(bounds[0] + bounds[2]*x, bounds[1] + bounds[3]*y);
                if (!target) return 'outside';
                if (frame?.contains(target)) return 'frame';
                if (player.contains(target)) return 'player';
                if (chat.contains(target)) return 'chat';
                if (target.contains(player)) return 'ancestor';
                return 'other';
            }));
            const panelIssue = () => !fits(player, bounds) || frameTargets().some(target => target !== 'frame')
                ? 'fit-frame' : !fits(chat, chatBounds) ? 'fit-chat' : !hit(input()) ? 'fit-input' : null;
            document.head.append(style);
            let issue = 'fit-frame';
            for (let i = 0; i < 8; i++) {
                await wait();
                if (!current() || notice()) break;
                issue = panelIssue()
                    ?? (video.currentTime <= time || video.getVideoPlaybackQuality().totalVideoFrames <= frames ? 'fit-progress' : null);
                if (!issue) {
                    let pending = 0;
                    const revalidate = () => {
                        if (!current() || notice()) { revoke(); return; }
                        if (!pending) pending = requestAnimationFrame(() => {
                            pending = 0;
                            if (panelIssue()) revoke();
                        });
                    };
                    const observer = new MutationObserver(revalidate);
                    const resize = new ResizeObserver(revalidate);
                    function revoke() {
                        observer.disconnect();
                        resize.disconnect();
                        if (pending) cancelAnimationFrame(pending);
                        style.remove();
                        removeEventListener('scroll', revalidate, true);
                        removeEventListener('resize', revalidate);
                        removeEventListener('pagehide', revoke);
                        window.navigation?.removeEventListener('currententrychange', revoke);
                        report('revoked');
                    }
                    observer.observe(document, {subtree:true,childList:true,attributes:true,
                        attributeFilter:['data-theatre','data-chat','open','aria-modal','class','style','hidden']});
                    for (const node of [host, player, frame, chat]) resize.observe(node);
                    addEventListener('resize', revalidate);
                    addEventListener('scroll', revalidate, true);
                    window.navigation?.addEventListener('currententrychange', revoke);
                    addEventListener('pagehide', revoke, {once:true});
                    return 'applied';
                }
            }
            if (issue === 'fit-frame') {
                const box = rect => [rect.x, rect.y, rect.width, rect.height].map(Math.round);
                report(JSON.stringify({
                    boxes: [bounds.map(Math.round), box(player.getBoundingClientRect()),
                        frame ? box(frame.getBoundingClientRect()) : [0, 0, 0, 0]],
                    targets: frameTargets()
                }));
            }
            style.remove();
            if (!route()) report('revoked');
            if (issue) report(issue);
            return 'unusable-panels';
        }
        stage = 'theater-not-selected';
    } else if (video) stage = 'video-not-advancing';
    await wait();
}
return stage;
