// Idleterino renderer/app.js:392–397. Only two flags can leave the chat.
((viewer, href, enabled) => {
    if (window !== top || location.href !== href || !/^[a-z0-9_]{1,25}$/.test(viewer)) return 0;
    // The JS world can be re-created between WebKit calls. Keep no persistent JS observer.
    const key = "pk-twitch-activity";
    const style = document.getElementById(key);
    if (!enabled) {
        if (style) {
            style.remove();
            for (const line of document.querySelectorAll("[data-pk-chat-note]"))
                line.removeAttribute("data-pk-chat-note");
        }
        return 0;
    }
    if (!style) {
        const sheet = document.createElement("style");
        sheet.id = key;
        sheet.textContent = '[data-pk-chat-note="mention"]{box-shadow:inset 3px 0 #c9ff47!important;background-color:rgba(120,155,55,.22)!important}[data-pk-chat-note="gift"]{box-shadow:inset 3px 0 #bc8cff!important}';
        document.head?.appendChild(sheet);
    }
    const me = new RegExp("(^|[^a-z0-9_])@?" + viewer + "([^a-z0-9_]|$)", "i");
    const giveaway = /\b(sorteio|sorteando|giveaway|!sorteio|!giveaway|!sortear)\b/i;
    const lines = document.querySelectorAll('[data-a-target="chat-line-message"], .chat-line__message');
    let flags = 0;
    for (let i = lines.length - 1; i >= Math.max(0, lines.length - 40); --i) {
        const line = lines[i];
        if (line.hasAttribute("data-pk-chat-note")) continue;
        if (!style) { line.setAttribute("data-pk-chat-note","seen"); continue; }
        const user = line.querySelector('[data-a-target="chat-message-username"], .chat-author__display-name');
        const sender = (user?.getAttribute("data-a-user") || user?.textContent || "").trim().toLowerCase();
        const text = [...line.querySelectorAll('[data-a-target="chat-message-text"], .text-fragment')]
            .slice(0, 32).map(node => node.textContent).join(" ").slice(0, 1024);
        if (!text || !sender) continue;
        const match = sender !== viewer && me.test(text);
        const gift = giveaway.test(text);
        line.setAttribute("data-pk-chat-note", match ? "mention" : gift ? "gift" : "seen");
        flags |= (match ? 1 : 0) | (gift ? 2 : 0);
    }
    return flags;
})
