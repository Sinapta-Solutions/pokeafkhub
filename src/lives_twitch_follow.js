// Idleterino 0.3.10 platforms/twitch.js:517,553,1156 reads self.follower.
// Atauan 3415b76e live-follow-service.js:4–34,76–94 clicks UI controls; do not use its substring aria fallback.
((channel, click) => {
    try {
        if (typeof channel !== "string" || !/^[a-z0-9_]{1,25}$/.test(channel)
            || (click !== false && click !== true) || window !== top) return "#blocked";

        const url = new URL(location.href);
        const params = url.searchParams;
        if (url.origin !== "https://player.twitch.tv" || url.pathname !== "/" || url.hash
            || url.username || url.password || Array.from(params.keys()).length !== 3
            || params.getAll("channel").length !== 1 || params.get("channel") !== channel
            || params.getAll("muted").length !== 1 || params.get("muted") !== "true"
            || params.getAll("parent").length !== 1 || params.get("parent") !== "www.twitch.tv")
            return "#blocked";

        const visible = node => {
            if (!node || node.isConnected === false || typeof node.getClientRects !== "function"
                || !node.getClientRects().length) return false;
            for (let parent = node; parent; parent = parent.parentElement) {
                const style = getComputedStyle(parent);
                if (parent.hidden || parent.inert || parent.getAttribute("aria-hidden") === "true"
                    || parent.getAttribute("aria-disabled") === "true" || style.display === "none"
                    || style.visibility !== "visible" || Number(style.opacity) === 0) return false;
            }
            return true;
        };

        if (Array.from(document.querySelectorAll(
            '[data-a-target="login-button"],[data-test-selector="login-button"],[data-a-target="signup-button"],dialog[open],[role="dialog"],[role="alertdialog"],[role="menu"],[role="listbox"]'
        )).some(visible)) return "#blocked";

        const followLabels = new Set(["follow", "seguir"]);
        const followingLabels = new Set(["following", "seguindo", "unfollow", "deixar de seguir"]);
        const label = value => typeof value === "string"
            ? value.replace(/\s+/g, " ").trim().toLowerCase() : "";
        const follows = [];
        const following = [];
        let ambiguous = false;

        for (const button of Array.from(document.querySelectorAll("button")).filter(visible)) {
            if (String(button.tagName).toLowerCase() !== "button") {
                ambiguous = true;
                continue;
            }
            const labels = [label(button.getAttribute("aria-label")), label(button.textContent)].filter(Boolean);
            const targets = [button.getAttribute("data-a-target"), button.getAttribute("data-test-selector")];
            const followTarget = targets.includes("follow-button");
            const followingTarget = targets.includes("unfollow-button") || targets.includes("followed-button");
            const saysFollow = labels.some(text => followLabels.has(text));
            const saysFollowing = labels.some(text => followingLabels.has(text));
            const followLike = labels.some(text => /\b(?:unfollow|following|follow|seguir|seguindo)\b|deixar\s+de\s+seguir/i.test(text));

            if ((followTarget && followingTarget) || (saysFollow && saysFollowing)
                || (followTarget && saysFollowing) || (followingTarget && saysFollow)) {
                ambiguous = true;
            } else if (followingTarget || saysFollowing) {
                following.push(button);
            } else if (followTarget || saysFollow) {
                if (labels.some(text => !followLabels.has(text))) ambiguous = true;
                else follows.push(button);
            } else if (followLike || targets.some(target => target === "follow-button" || target === "unfollow-button")) {
                ambiguous = true;
            }
        }

        if (ambiguous || (follows.length && following.length) || following.length > 1 || follows.length > 1)
            return "#blocked";
        if (following.length === 1) return "#following";
        if (!follows.length) return "#absent";

        const button = follows[0];
        if (button.disabled || button.getAttribute("aria-disabled") === "true"
            || button.getAttribute("aria-pressed") === "true") return "#blocked";
        if (click === false) return "#ready";
        button.click();
        return "#clicked";
    } catch {
        return "#blocked";
    }
})
