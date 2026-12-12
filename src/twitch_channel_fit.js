((expected, rect, stylesheet, videoOnly) => {
    const id = 'pk-twitch-channel-fit';
    const allowsRoute = () => window.top === window &&
        location.origin === expected.origin && location.pathname.toLowerCase() === expected.path;
    if (!allowsRoute() || !window.navigation?.currentEntry) return 'wrong-document';

    const [width, height, videoX, videoY, videoWidth, videoHeight, chatX, chatY, chatWidth, chatHeight] = rect;
    if (rect.length !== 10 || !rect.every(Number.isSafeInteger) ||
        width <= 0 || height <= 0 || videoX !== 0 || videoY < 0 ||
        videoWidth <= 0 || videoHeight <= 0 || chatX < videoWidth || chatY !== 0 ||
        chatWidth <= 0 || chatHeight <= 0 || chatX + chatWidth !== width ||
        Math.max(videoY + videoHeight, chatHeight) > height) return 'unsupported-geometry';

    const players = document.querySelectorAll('main.twilight-main .persistent-player:has(video)');
    const chats = document.querySelectorAll('.right-column .chat-shell');
    if (players.length !== 1 || (!videoOnly && chats.length !== 1)) return 'unsupported-tree';
    const main = players[0].closest('main');
    const shell = chats.length === 1 ? chats[0] : null;
    const column = shell?.closest('.right-column');
    const layout = main.parentElement;
    if (!videoOnly && layout !== column.parentElement && layout !== column.parentElement?.parentElement) {
        return 'unsupported-tree';
    }

    const chatBox = column;
    const ownedChat = 'data-pk-twitch-chat-box';
    let style = document.getElementById(id);
    if (!style) {
        style = document.createElement('style');
        style.id = id;
        const clear = () => {
            style.remove();
            chatBox?.removeAttribute(ownedChat);
            navigation.removeEventListener('currententrychange', routeChanged);
            window.removeEventListener('pagehide', clear);
            window.webkit?.messageHandlers?.pokehubChannelFit?.postMessage('revoked');
        };
        const routeChanged = () => { if (!allowsRoute()) clear(); };
        navigation.addEventListener('currententrychange', routeChanged);
        window.addEventListener('pagehide', clear, { once: true });
        document.head.append(style);
    }
    style.textContent = stylesheet
        .replace('__CHATX__', (100 * chatX / width).toString())
        .replaceAll('__CHATW__', (100 * chatWidth / width).toString())
        .replace('__VIDW__', (100 * videoWidth / width).toString())
        .replace('__VIDY__', (100 * videoY / height).toString())
        .replace('__VIDH__', (100 * videoHeight / height).toString())
        .replace('__CHATH__', (100 * chatHeight / height).toString());
    if (videoOnly) return 'applied';
    // The stylesheet above resets our adjustment before measuring the current layout.
    const destination = [innerWidth * chatX / width, innerHeight * chatY / height];
    const measured = chats[0].getBoundingClientRect();
    const dx = destination[0] - measured.left;
    const dy = destination[1] - measured.top;
    if (Math.abs(dx) > 2 || Math.abs(dy) > 2) {
        chatBox.setAttribute(ownedChat, '');
        style.textContent += `\n[${ownedChat}]{translate:${dx}px ${dy}px!important;}`;
    } else {
        chatBox.removeAttribute(ownedChat);
    }
    return 'applied';
})(__PK_TWITCH_ROUTE__, __PK_TWITCH_RECTS__, __PK_TWITCH_CSS__, typeof videoOnly !== 'undefined' && videoOnly)
