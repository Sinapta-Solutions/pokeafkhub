const expected = __PK_OFFICIAL_CHANNEL__;
const rect = __PK_OFFICIAL_RECTS__;
const fit = (videoOnly = false) => (__PK_FIT__);
const deadline = performance.now() + 25000;
const notice = () => [...document.querySelectorAll('[aria-modal="true"], [role="alertdialog"], dialog[open]')]
    .some(node => node.getClientRects().length && getComputedStyle(node).visibility === 'visible');
const route = () => location.href === expected;

function video() {
    const nodes = document.querySelectorAll('main.twilight-main .persistent-player video');
    return nodes.length === 1 ? nodes[0] : null;
}
function chat() {
    const nodes = document.querySelectorAll('.right-column .chat-shell');
    if (nodes.length !== 1) return null;
    const shell = nodes[0];
    const room = shell.querySelector('.chat-room');
    const input = room?.querySelector('[data-a-target="chat-input"], textarea, [contenteditable="true"]');
    return input && room.getClientRects().length ? { shell, room, input } : null;
}
function sample(media) {
    return [media.currentTime, media.getVideoPlaybackQuality().totalVideoFrames];
}
const advancing = (before, after) => after[0] > before[0] && after[1] > before[1];
const tick = () => new Promise(resolve => setTimeout(resolve, 300));
const reachable = (container, xFraction = .5, yFraction = .5) => {
    const box = container.getBoundingClientRect();
    return box.width > 0 && box.height > 0 && container.contains(document.elementFromPoint(
        box.left + box.width * xFraction, box.top + box.height * yFraction));
};
const targets = node => !!node && [.15, .5, .85].every(y => [.15, .5, .85].every(x => reachable(node, x, y)));
const chatReady = chat => {
    if (!chat || !reachable(chat.input) || !targets(chat.shell)) return false;
    const [width, height, , , , , x, y, w, h] = rect;
    const bounds = chat.shell.getBoundingClientRect();
    const expected = [x * innerWidth / width, y * innerHeight / height,
        w * innerWidth / width, h * innerHeight / height];
    const input = chat.input.getBoundingClientRect();
    return [bounds.x, bounds.y, bounds.width, bounds.height]
        .every((value, i) => Math.abs(value - expected[i]) <= 3)
        && input.left >= bounds.left - 2 && input.top >= bounds.top - 2
        && input.right <= bounds.right + 2 && input.bottom <= bounds.bottom + 2
        && getComputedStyle(chat.room).visibility === 'visible';
};
const problem = () => !route() ? 'wrong-document' : notice() ? 'provider-notice' : null;
const playerFits = media => {
    const player = media.closest('.persistent-player');
    if (!targets(player)) return false;
    const [width, height, x, y, w, h] = rect;
    const box = player.getBoundingClientRect();
    return [box.x, box.y, box.width, box.height].every((value, i) =>
        Math.abs(value - [x * innerWidth / width, y * innerHeight / height,
            w * innerWidth / width, h * innerHeight / height][i]) <= 3);
};
const report = stage => window.webkit.messageHandlers.pokehubChannelFit.postMessage(stage);

// This isolated world belongs to this exact document. Never restart a healthy player.
globalThis.pokehubResumeChannel = async () => {
    const media = video();
    if (problem() || !media || media.ended) return false;
    const before = sample(media);
    let blocked = false;
    if (media.paused) media.play().catch(() => { blocked = true; });
    for (let i = 0; i < 12; ++i) {
        await tick();
        if (blocked || problem() || media !== video() || media.ended) return false;
        if (!media.paused && advancing(before, sample(media))) return true;
    }
    return false;
};

async function videoWithSeparateChat(media) {
    const invalid = problem();
    if (invalid) return invalid;
    if (media !== video()) return 'video-replaced-before-fit';
    if (media.paused) return 'video-paused-before-fit';
    const videoFit = fit(true);
    if (videoFit !== 'applied') return videoFit;
    let before = sample(media);
    let stable = 0;
    for (let attempt = 0; attempt < 8; attempt++) {
        await tick();
        const invalid = problem();
        if (invalid) return invalid;
        if (video() !== media) return 'video-replaced-after-fit';
        const now = sample(media);
        stable = !media.paused && advancing(before, now) && playerFits(media) ? stable + 1 : 0;
        before = now;
        if (stable === 3) {
            const watch = setInterval(() => {
                if (!problem() && video() === media && playerFits(media)) return;
                clearInterval(watch);
                report('revoked');
            }, 300);
            return 'applied-separate-chat';
        }
    }
    return 'video-blocked-after-fit';
}


let previous;
let stage = 'no-video';
let waitingForChat;
while (performance.now() < deadline) {
    const invalid = problem();
    if (invalid) return invalid;
    const media = video();
    if (media) stage = 'video-not-advancing';
    if (media && previous?.media === media && media.readyState >= 2 && !media.paused
        && advancing(previous.sample, sample(media))) {
        waitingForChat = media;
        stage = 'chat-not-ready';
        const nativeChat = chat();
        if (nativeChat) {
            const before = sample(media);
            if (fit() !== 'applied') return videoWithSeparateChat(media);
            let hadProgress = false;
            let hitVideo = false;
            let sameVideo = false;
            stage = 'video-blocked-after-fit';
            const fitDeadline = performance.now() + 12000;
            let stable = 0;
            for (; performance.now() < fitDeadline;) {
                await tick();
                const invalid = problem();
                if (invalid) { stage = invalid; break; }
                if (video() !== media) { stable = 0; continue; }
                sameVideo = true;
                const progress = advancing(before, sample(media));
                const player = media.closest('.persistent-player');
                const hit = targets(player);
                if (progress && !hit && !hadProgress) {
                    const box = player.getBoundingClientRect();
                    const tally = [.15, .5, .85].flatMap(y => [.15, .5, .85].map(x => {
                        const target = document.elementFromPoint(box.x + box.width * x, box.y + box.height * y);
                        if (target === null) return 'outside';
                        if (player.contains(target)) return 'player';
                        if (target.closest('[aria-modal="true"], [role="alertdialog"], dialog[open]')) return 'notice';
                        if (target.closest('.chat-shell')) return 'chat';
                        if (target.closest('nav')) return 'navigation';
                        if (target.contains(player)) return 'ancestor';
                        return 'other';
                    }));
                    window.webkit.messageHandlers.pokehubChannelFit.postMessage(JSON.stringify({
                        viewport: [innerWidth, innerHeight],
                        video: [box.x, box.y, box.width, box.height].map(Math.round),
                        tally
                    }));
                }
                hadProgress ||= progress;
                hitVideo ||= hit;
                if (!progress || !hit) {
                    stable = 0;
                    continue;
                }
                stage = 'chat-blocked-after-fit';
                const next = chat();
                if (next?.shell === nativeChat.shell && chatReady(next)) {
                    if (++stable < 3) continue;
                    let last = sample(media);
                    let lastCheck = performance.now();
                    const watch = setInterval(async () => {
                        const current = chat();
                        if (problem() || video() !== media) {
                            clearInterval(watch);
                            report('revoked');
                            return;
                        }
                        if (current?.shell === next.shell
                            && (chatReady(current) || (fit() === 'applied' && chatReady(chat())))) {
                            if (performance.now() - lastCheck >= 2500) {
                                const now = sample(media);
                                const visible = el => el.getClientRects().length && getComputedStyle(el).visibility === 'visible'
                                    && el.closest('header,nav,[role="banner"]');
                                const account = [...document.querySelectorAll('button[data-a-target="user-menu-toggle"]')].filter(visible);
                                const signin = [...document.querySelectorAll('[data-a-target="login-button"]')].some(visible);
                                report(media.paused ? '#channel_paused' : !advancing(last, now) ? '#channel_waiting'
                                    : !signin && account.length === 1 ? '#channel_playing' : '#channel_unknown');
                                last = now;
                                lastCheck = performance.now();
                            }
                            return;
                        }
                        clearInterval(watch);
                        const outcome = await videoWithSeparateChat(media);
                        report(outcome === 'applied-separate-chat' ? outcome : 'revoked');
                    }, 300);
                    return 'applied';
                }
                stable = 0;
                if (next?.shell === nativeChat.shell) fit();
            }
            if (stage === 'chat-blocked-after-fit') return videoWithSeparateChat(media);
            if (stage !== 'video-blocked-after-fit') return stage;
            if (!sameVideo) return 'video-replaced-after-fit';
            if (!hadProgress && !hitVideo) return 'no-progress-or-target-after-fit';
            if (!hadProgress) return 'no-progress-after-fit';
            if (!hitVideo) return 'no-target-after-fit';
            return 'progress-and-target-alternated';
        }
    }
    previous = media && { media, sample: sample(media) };
    await tick();
}
return waitingForChat && waitingForChat === video()
    ? videoWithSeparateChat(waitingForChat) : stage;
