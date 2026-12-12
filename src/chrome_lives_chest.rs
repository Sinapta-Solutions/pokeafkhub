use std::collections::BTreeSet;

const FREE_BONUS_CONTROL: &str = r#"(expectedChannel, expectedHref, expectedDocument) => {
    const normalize = value => (value ?? '').trim().toLowerCase().replaceAll('ô', 'o').replace(/\s+/g, ' ');
    // A named WebKit script world can be collected between reads of the same document.
    const start = performance.timeOrigin;
    if (!Number.isFinite(start) || start <= 0) return '#scope';
    const documentToken = 'page-' + String(start).replace('.', '_');
    const url = new URL(location.href);
    const channelPage = url.pathname === '/' + expectedChannel && !url.search && !url.hash;
    if (window.top !== window || location.href !== expectedHref || url.protocol !== 'https:'
        || url.hostname !== 'www.twitch.tv' || !['', '443'].includes(url.port)
        || (!channelPage && url.pathname !== `/popout/${expectedChannel}/chat`)) return '#scope';
    if (expectedDocument && documentToken !== expectedDocument) return '#scope';
    if (document.readyState === 'loading' || !document.documentElement) return '#loading';
    const visible = node => !!node && node.getClientRects().length > 0
        && getComputedStyle(node).visibility === 'visible' && getComputedStyle(node).display !== 'none'
        && (!node.checkVisibility || node.checkVisibility({opacityProperty:true,visibilityProperty:true}));
    if ([...document.querySelectorAll('[data-a-target="login-button"]')]
        .some(node => visible(node) && node.closest('header,nav,[role="banner"]'))) return '#scope';
    const rooms = channelPage ? [...document.querySelectorAll('.right-column .chat-shell .chat-room')].filter(visible) : [document];
    if (rooms.length !== 1) return rooms.length ? '#ambiguous' : '#summary-missing';
    const summaries = [...new Set(rooms[0].querySelectorAll(
        '.community-points-summary, [data-test-selector="community-points-summary"]'))].filter(visible);
    if (summaries.length !== 1) return summaries.length ? '#ambiguous' : '#summary-missing';
    const summary = summaries[0];
    const buttons = [...summary.querySelectorAll('button')].filter(visible);
    if (buttons.length > 32) return '#ambiguous';
    const cost = button => {
        const attrs = [...button.attributes].filter(attr => /^data-.*(?:cost|price)$/i.test(attr.name));
        if (!attrs.length) return 'unknown-free';
        let sawZero = false;
        for (const attr of attrs) {
            const value = attr.value.trim();
            if (!/^\d+$/.test(value)) return 'ambiguous';
            if (Number(value) > 0) return 'paid';
            sawZero = true;
        }
        return sawZero ? 'free' : 'unknown-free';
    };
    const icons = [...summary.querySelectorAll('.claimable-bonus__icon')].filter(visible);
    const labels = ['claim bonus', 'resgatar bonus', 'coletar bonus'];
    const named = buttons.filter(button => labels.includes(normalize(button.getAttribute('aria-label'))));
    if (icons.length > 1 || named.length > 1) return '#ambiguous';
    // The fallback is restricted to the exact free-bonus label inside the points panel.
    const button = icons[0]?.closest('button') ?? named[0];
    if (!button && !icons.length) {
        if (buttons.some(button => cost(button) === 'paid')) return '#paid';
        return '#absent';
    }
    if (!button || !summary.contains(button) || !visible(button) || button.matches(':disabled')
        || button.form || button.closest('[inert],[aria-disabled="true"],a[href]')
        || (named.length && named[0] !== button)) return '#ambiguous';
    const label = normalize(button.getAttribute('aria-label'));
    if (!labels.includes(label)) return '#unsupported';
    if (/\d/.test(button.innerText) || button.closest('[data-reward-id],[data-test-selector="reward-card"]')) return '#ambiguous';
    const priced = [...button.querySelectorAll('*')];
    for (let node = button; node && summary.contains(node); node = node.parentElement) priced.push(node);
    for (const node of priced) {
        const price = cost(node);
        if (price === 'paid') return '#paid';
        if (price === 'ambiguous') return '#ambiguous';
    }
    const marker = icons.length ? 'claimable-bonus__icon' : 'bonus-label';
    return { button, summary, label, marker, cost: cost(button) === 'free' ? '0' : null, documentToken };
}"#;

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct Offer {
    pub(crate) account: u8,
    pub(crate) channel: String,
    pub(crate) href: String,
    pub(crate) revision: u64,
    pub(crate) document: String,
    pub(crate) label: String,
}

impl Offer {
    pub(crate) fn matches_current(&self, account: u8, channel: &str, href: &str, revision: u64) -> bool {
        self.account == account && self.channel == channel && self.href == href && self.revision == revision
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) enum Observation {
    Found(Offer),
    Duplicate,
    Absent,
    Paid,
    Ambiguous,
    Unsupported,
    OutOfScope,
    Invalid,
}

#[derive(Default)]
pub(crate) struct Observer {
    seen: BTreeSet<(u8, String, u64, String, String)>,
}

impl Observer {
    pub(crate) fn observe(&mut self, account: u8, channel: &str, href: &str, revision: u64, raw: &str) -> Observation {
        if !(1..=4).contains(&account) || !valid_channel(channel) || !is_twitch_chat_uri(href, channel) {
            return Observation::OutOfScope;
        }
        match raw.trim() {
            "#absent" => {
                self.seen.retain(|(owner, seen_channel, _, _, _)| *owner != account || seen_channel.as_str() != channel);
                return Observation::Absent;
            }
            "#paid" => return Observation::Paid,
            "#ambiguous" | "#summary-missing" => return Observation::Ambiguous,
            "#unsupported" => return Observation::Unsupported,
            "#scope" => return Observation::OutOfScope,
            "#loading" => return Observation::Invalid,
            _ => {}
        }
        let Some(sample) = serde_json::from_str::<serde_json::Value>(raw).ok() else { return Observation::Invalid };
        let channel_value = sample.get("channel").and_then(serde_json::Value::as_str);
        let href_value = sample.get("href").and_then(serde_json::Value::as_str);
        let document = sample.get("document").and_then(serde_json::Value::as_str);
        let label = sample.get("label").and_then(serde_json::Value::as_str);
        let marker = sample.get("marker").and_then(serde_json::Value::as_str);
        let kind = sample.get("kind").and_then(serde_json::Value::as_str);
        let cost = sample.get("cost");
        if channel_value != Some(channel) || href_value != Some(href) {
            return Observation::OutOfScope;
        }
        let Some(document) = document.filter(|value| valid_token(value)) else { return Observation::Invalid };
        let Some(label) = label.filter(|value| matches!(*value, "claim bonus" | "resgatar bonus" | "coletar bonus")) else { return Observation::Unsupported };
        if kind != Some("free") || !matches!(marker, Some("claimable-bonus__icon" | "bonus-label")) {
            return Observation::Unsupported;
        }
        match cost {
            Some(value) if value.is_null() => {}
            Some(value) if value.as_str() == Some("0") => {}
            Some(value) if value.as_u64().is_some_and(|amount| amount > 0) => return Observation::Paid,
            _ => return Observation::Ambiguous,
        }
        let key = (account, channel.to_owned(), revision, document.to_owned(), label.to_owned());
        if self.seen.contains(&key) { return Observation::Duplicate }
        if self.seen.len() >= 512 { self.seen.clear(); }
        self.seen.insert(key);
        Observation::Found(Offer {
            account,
            channel: channel.to_owned(),
            href: href.to_owned(),
            revision,
            document: document.to_owned(),
            label: label.to_owned(),
        })
    }
}

pub(crate) fn observe_script(channel: &str, href: &str) -> Option<String> {
    if !valid_channel(channel) || !is_twitch_chat_uri(href, channel) { return None }
    let channel = serde_json::to_string(channel).ok()?;
    let href = serde_json::to_string(href).ok()?;
    Some(format!(r#"(()=>{{
        const expectedChannel={channel}, expectedHref={href};
        const find=({FREE_BONUS_CONTROL});
        const found=find(expectedChannel,expectedHref,null);
        if(typeof found==='string') return found;
        return JSON.stringify({{kind:'free',channel:expectedChannel,href:expectedHref,
            document:found.documentToken,marker:found.marker,label:found.label,cost:found.cost}});
    }})()"#))
}

#[cfg(feature = "dev-logs")]
pub(crate) fn claim_script(offer: &Offer, balance: &str) -> Option<String> {
    if !valid_channel(&offer.channel) || !is_twitch_chat_uri(&offer.href, &offer.channel)
        || !valid_token(&offer.document) || !(1..=4).contains(&offer.account) { return None }
    let args = serde_json::to_string(&[&offer.channel, &offer.href, &offer.document, &offer.label]).ok()?;
    let claim = include_str!("lives_twitch_bonus.js");
    Some(format!("return await ({claim})(({FREE_BONUS_CONTROL}), () => ({balance}), ...{args});"))
}

#[cfg(test)]
pub(crate) fn focus_script(offer: &Offer, account: u8, channel: &str, href: &str, revision: u64) -> Option<String> {
    if !offer.matches_current(account, channel, href, revision)
        || !(1..=4).contains(&offer.account) || !valid_channel(&offer.channel)
        || !is_twitch_chat_uri(&offer.href, &offer.channel) || !valid_token(&offer.document)
        || !matches!(offer.label.as_str(), "claim bonus" | "resgatar bonus" | "coletar bonus") { return None }
    let channel = serde_json::to_string(&offer.channel).ok()?;
    let href = serde_json::to_string(&offer.href).ok()?;
    let document = serde_json::to_string(&offer.document).ok()?;
    Some(format!(r#"(()=>{{
        const find=({FREE_BONUS_CONTROL});
        const found=find({channel},{href},{document});
        if(typeof found==='string') return false;
        found.button.scrollIntoView({{block:'center',inline:'nearest',behavior:'smooth'}});
        found.button.focus({{preventScroll:true}});
        return document.activeElement===found.button;
    }})()"#))
}

#[cfg(test)]
#[derive(Clone, Debug, Eq, PartialEq)]
pub(crate) struct BalanceSample {
    pub(crate) account: u8,
    pub(crate) channel: String,
    pub(crate) points: u64,
}

#[cfg(test)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum BalanceEvidence {
    Unavailable,
    DifferentContext,
    Unchanged,
    Changed,
}

#[cfg(test)]
pub(crate) fn compare_balance(before: Option<&BalanceSample>, after: Option<&BalanceSample>) -> BalanceEvidence {
    let (Some(before), Some(after)) = (before, after) else { return BalanceEvidence::Unavailable };
    if before.account != after.account || before.channel != after.channel {
        return BalanceEvidence::DifferentContext;
    }
    if before.points == after.points { BalanceEvidence::Unchanged } else { BalanceEvidence::Changed }
}

fn valid_channel(channel: &str) -> bool {
    (1..=25).contains(&channel.len())
        && channel.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_')
}

fn valid_token(value: &str) -> bool {
    (8..=96).contains(&value.len())
        && value.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
}

fn is_twitch_chat_uri(uri: &str, channel: &str) -> bool {
    if uri.chars().any(|character| character.is_control() || character.is_whitespace()) { return false }
    let Some(rest) = uri.strip_prefix("https://") else { return false };
    let authority_end = rest.find(|character| matches!(character, '/' | '?' | '#')).unwrap_or(rest.len());
    if !matches!(&rest[..authority_end], "www.twitch.tv" | "www.twitch.tv:443") { return false }
    let suffix = &rest[authority_end..];
    let path_end = suffix.find(|character| matches!(character, '?' | '#')).unwrap_or(suffix.len());
    let expected = format!("/popout/{channel}/chat");
    suffix == format!("/{channel}") || suffix.get(..path_end) == Some(expected.as_str())
}

#[cfg(test)]
mod tests {
    use super::*;

    const ALPHA: &str = "https://www.twitch.tv/popout/alpha/chat?popout=";
    const FREE: &str = r#"{"kind":"free","channel":"alpha","href":"https://www.twitch.tv/popout/alpha/chat?popout=","document":"doc-token-1","marker":"claimable-bonus__icon","label":"claim bonus","cost":null}"#;

    #[test]
    fn observer_rejects_ambiguous_paid_and_unsupported_controls() {
        let mut observer = Observer::default();
        assert_eq!(observer.observe(1, "alpha", ALPHA, 1, "#ambiguous"), Observation::Ambiguous);
        assert_eq!(observer.observe(1, "alpha", ALPHA, 1, "#paid"), Observation::Paid);
        assert_eq!(observer.observe(1, "alpha", ALPHA, 1, "#unsupported"), Observation::Unsupported);
        let paid = FREE.replace("\"cost\":null", "\"cost\":50");
        assert_eq!(observer.observe(1, "alpha", ALPHA, 1, &paid), Observation::Paid);
        assert_eq!(observer.observe(1, "alpha", ALPHA, 1, "{malformed"), Observation::Invalid);
    }

    #[test]
    fn observer_binds_results_to_account_channel_and_current_document() {
        let mut observer = Observer::default();
        assert!(matches!(observer.observe(1, "alpha", ALPHA, 7, FREE), Observation::Found(_)));
        let offer = match observer.observe(2, "alpha", ALPHA, 7, FREE) {
            Observation::Found(offer) => offer,
            other => panic!("expected another account's offer, got {other:?}"),
        };
        assert!(offer.matches_current(2, "alpha", ALPHA, 7));
        assert!(!offer.matches_current(2, "alpha", ALPHA, 8));
        let beta = FREE.replace("alpha", "beta");
        let beta_uri = "https://www.twitch.tv/popout/beta/chat?popout=";
        assert!(matches!(observer.observe(1, "beta", beta_uri, 7, &beta), Observation::Found(_)));
        assert_eq!(observer.observe(1, "beta", beta_uri, 7, FREE), Observation::OutOfScope);
        assert_eq!(observer.observe(1, "alpha", "https://evil.example/popout/alpha/chat", 7, FREE), Observation::OutOfScope);
    }

    #[test]
    fn observer_deduplicates_ticks_and_allows_retry_after_absence() {
        let mut observer = Observer::default();
        assert!(matches!(observer.observe(1, "alpha", ALPHA, 1, FREE), Observation::Found(_)));
        assert_eq!(observer.observe(1, "alpha", ALPHA, 1, FREE), Observation::Duplicate);
        assert!(matches!(observer.observe(1, "alpha", ALPHA, 2, FREE), Observation::Found(_)));
        assert_eq!(observer.observe(1, "alpha", ALPHA, 1, "#absent"), Observation::Absent);
        assert!(matches!(observer.observe(1, "alpha", ALPHA, 1, FREE), Observation::Found(_)));
    }

    #[test]
    fn focusing_never_dispatches_the_provider_control() {
        let offer = match Observer::default().observe(1, "alpha", ALPHA, 7, FREE) {
            Observation::Found(offer) => offer,
            other => panic!("expected free control, got {other:?}"),
        };
        let script = focus_script(&offer, 1, "alpha", ALPHA, 7).expect("valid focus script");
        assert!(script.contains("scrollIntoView"));
        assert!(script.contains(".focus("));
        assert!(!script.contains(".click("));
        assert!(focus_script(&offer, 1, "alpha", ALPHA, 8).is_none(), "stale document revision cannot focus a control");
    }

    #[test]
    fn observer_script_only_reads_public_chat_markup() {
        let script = observe_script("alpha", ALPHA).expect("valid chat route");
        assert!(script.contains("claimable-bonus__icon"));
        assert!(script.contains("community-points-summary"));
        assert!(!script.contains(".click("));
        assert!(!script.contains("fetch("));
        assert!(!script.contains("availableClaim"));
        let official = "https://www.twitch.tv/alpha";
        let sample = FREE.replace(ALPHA, official);
        assert!(observe_script("alpha", official).is_some());
        assert!(matches!(Observer::default().observe(1, "alpha", official, 12, &sample), Observation::Found(_)));
        for other in ["https://www.twitch.tv/beta", "https://www.twitch.tv/alpha/about",
            "https://www.twitch.tv/alpha?channel=beta", "https://www.twitch.tv/alpha#beta",
            "https://www.twitch.tv.evil.example/alpha", "http://www.twitch.tv/alpha"] {
            assert!(observe_script("alpha", other).is_none());
        }
    }

    #[test]
    fn balance_change_is_never_a_chest_receipt() {
        let before = BalanceSample { account: 1, channel: "alpha".into(), points: 100 };
        let after = BalanceSample { account: 1, channel: "alpha".into(), points: 150 };
        assert_eq!(compare_balance(Some(&before), Some(&after)), BalanceEvidence::Changed);
        let other_account = BalanceSample { account: 2, channel: "alpha".into(), points: 150 };
        assert_eq!(compare_balance(Some(&before), Some(&other_account)), BalanceEvidence::DifferentContext);
        assert_eq!(compare_balance(Some(&before), None), BalanceEvidence::Unavailable);
    }
}
