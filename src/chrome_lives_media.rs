use std::{cell::RefCell, io::Read, path::Path, rc::Rc};
use webkit6::{NetworkSession, WebView, prelude::*};

pub(crate) struct Media {
    pub(crate) player: WebView,
    pub(crate) chat: WebView,
}

pub(crate) const EMBED_ORIGIN: &str = "http://localhost/";

#[cfg(any(test, feature = "dev-logs"))]
pub(crate) fn twitch_channel_fit(channel: &str, rect: [i32; 10]) -> Option<String> {
    if !(1..=25).contains(&channel.len())
        || !channel.bytes().all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == b'_')
    {
        return None;
    }
    let route = serde_json::json!({
        "origin": "https://www.twitch.tv",
        "path": format!("/{channel}"),
    });
    Some(include_str!("twitch_channel_fit.js")
        .replace("__PK_TWITCH_ROUTE__", &route.to_string())
        .replace("__PK_TWITCH_RECTS__", &serde_json::to_string(&rect).ok()?)
        .replace("__PK_TWITCH_CSS__", &serde_json::to_string(include_str!("twitch_channel_fit.css")).ok()?))
}

#[cfg(feature = "dev-logs")]
pub(crate) const TWITCH_PROFILE_STRUCTURE: &str = r#"(()=>{
    if (window.top !== window || location.protocol !== 'https:' || location.hostname !== 'www.twitch.tv'
        || !['','443'].includes(location.port) || location.pathname !== '/settings/profile')
        return JSON.stringify({scope:'rejected'});
    const visible = e => !!e && e.getClientRects().length > 0 && getComputedStyle(e).visibility === 'visible';
    const count = n => Math.min(n, 2);
    const text = e => (e.textContent || '').trim().replace(/\s+/g, ' ');
    const headings = [...document.querySelectorAll('h1,h2,h3,h4,[role="heading"]')].filter(e => visible(e) && /^profile settings$/i.test(text(e)));
    const labels = [...document.querySelectorAll('label')].filter(e => visible(e) && /^username$/i.test(text(e)));
    const inputs = [...document.querySelectorAll('input')].filter(visible);
    const signin = [...document.querySelectorAll('a,button')].filter(e => visible(e) && /^(log in|entrar)$/i.test(text(e)));
    const ids = [...document.querySelectorAll('[id]')];
    const explicit = new Set(), nested = new Set(), labelled = new Set(), aria = new Set(), ambiguous = new Set();
    for (const label of labels) {
        const target = label.getAttribute('for');
        if (target && ids.filter(e => e.id === target).length !== 1) ambiguous.add(label);
        if (label.control && inputs.includes(label.control))
            (label.contains(label.control) ? nested : explicit).add(label.control);
    }
    for (const input of inputs) {
        if (/^username$/i.test((input.getAttribute('aria-label') || '').trim())) aria.add(input);
        const refs = (input.getAttribute('aria-labelledby') || '').trim().split(/\s+/).filter(Boolean);
        if (refs.length === 1) {
            const matches = ids.filter(e => e.id === refs[0]);
            if (matches.length !== 1) ambiguous.add(input);
            if (matches.length === 1 && visible(matches[0]) && /^username$/i.test(text(matches[0]))) labelled.add(input);
        }
    }
    const candidates = new Set([...explicit, ...nested, ...labelled, ...aria]);
    const one = candidates.size === 1 ? [...candidates][0] : null;
    return JSON.stringify({scope:'profile',headings:count(headings.length),labels:count(labels.length),
        inputs:count(inputs.length),signin:count(signin.length),explicit:count(explicit.size),nested:count(nested.size),
        labelled:count(labelled.size),aria:count(aria.size),id_ambiguous:count(ambiguous.size),candidates:count(candidates.size),
        disabled:one ? (one.disabled ? 2 : 1) : 0});
})()"#;

pub(crate) const TWITCH_PROFILE_IDENTITY: &str = r#"(()=>{
    if (window.top !== window || location.protocol !== 'https:' || location.hostname !== 'www.twitch.tv'
        || !['','443'].includes(location.port) || location.pathname !== '/settings/profile') return '#profile_field';
    const visible = e => !!e && e.getClientRects().length > 0 && getComputedStyle(e).visibility === 'visible';
    const text = e => (e.textContent || '').trim().replace(/\s+/g, ' ');
    const named = e => /^username$/i.test(text(e));
    const ids = [...document.querySelectorAll('[id]')];
    const unique = id => !!id && ids.filter(e => e.id === id).length === 1;
    const headings = [...document.querySelectorAll('h1,h2,h3,h4,[role="heading"]')].filter(e => visible(e) && /^profile settings$/i.test(text(e)));
    const labels = [...document.querySelectorAll('label')].filter(e => visible(e) && named(e));
    const signin = [...document.querySelectorAll('a,button,[role="button"]')].filter(e => visible(e) && (/^(log in|entrar)$/i.test(text(e)) || /^(log in|entrar)$/i.test((e.getAttribute('aria-label') || '').trim())));
    if (headings.length !== 1 || labels.length !== 1 || signin.length) return '#profile_field';
    const label = labels[0], field = label.control;
    if (!unique(label.id) || !field || !visible(field) || field.tagName !== 'INPUT' || !field.disabled
        || !unique(field.id) || label.getAttribute('for') !== field.id
        || (field.getAttribute('aria-labelledby') || '').trim() !== label.id) return '#profile_field';
    const candidates = [...document.querySelectorAll('input')].filter(e => visible(e) && (
        [...labels].some(l => l.control === e) || /^username$/i.test((e.getAttribute('aria-label') || '').trim())
        || (e.getAttribute('aria-labelledby') || '').trim().split(/\s+/).filter(Boolean)
            .some(id => ids.some(node => node.id === id && visible(node) && named(node)))));
    if (candidates.length !== 1 || candidates[0] !== field) return '#profile_field';
    return /^[A-Za-z0-9_]{1,25}$/.test(field.value) ? field.value : '#profile_field';
})()"#;

pub(crate) fn login_identity_script(twitch: bool) -> String {
    const SCRIPT: &str = r#"(()=>{
        const visible = e => !!e && e.getClientRects().length > 0 && getComputedStyle(e).visibility === 'visible';
        const twitch = __TWITCH__;
        const selector = twitch ? 'button[data-a-target="user-menu-toggle"]' : '[data-testid="dropdown-trigger"]';
        const toggles = [...document.querySelectorAll(selector)].filter(visible);
        if (toggles.length !== 1) return '#profile_toggle';
        if (!toggles[0].closest('header, nav, [role="banner"]')) return '#profile_region';
        const menuId = toggles[0].getAttribute('aria-controls');
        if (toggles[0].getAttribute('aria-expanded') !== 'true') return '#profile_collapsed';
        if (!menuId || /\s/.test(menuId)) return '#menu_reference';
        const menus = [...document.querySelectorAll('[role="menu"]')].filter(visible);
        if (menus.length !== 1) return '#menu_count';
        const menu = menus[0];
        if (menu.id !== menuId || document.getElementById(menuId) !== menu) return '#menu_reference';
        const exits = [...menu.querySelectorAll('a, button, [role="menuitem"]')].filter(e => visible(e) && /^(log out|sair|desconectar)$/i.test(e.textContent.trim()));
        if (exits.length !== 1) return '#menu_exit';
        const links = [...menu.querySelectorAll(twitch ? 'a[data-a-target="user-menu-profile"][href]' : 'a[href]')]
            .filter(e => visible(e) && (twitch || /^(view your channel|ver seu canal)$/i.test(e.textContent.trim())));
        if (links.length !== 1) return '#profile_link';
        let url; try { url = new URL(links[0].getAttribute('href'), location.origin); } catch { return '#profile_path'; }
        if (url.origin !== location.origin || url.username || url.password || url.search || url.hash) return '#profile_path';
        const match = url.pathname.match(twitch ? /^\/([A-Za-z0-9_]{1,25})\/?$/ : /^\/([A-Za-z0-9_-]{1,25})\/?$/);
        if (!match || /^(login|logout|settings|dashboard|search|directory|following)$/i.test(match[1])) return '#profile_path';
        return match[1];
    })()"#;
    SCRIPT.replace("__TWITCH__", if twitch { "true" } else { "false" })
}

pub(crate) struct TwitchMonitor {
    generation: u64,
    navigation_generation: u64,
    seed: [u8; 32],
    attempted_doc: Option<String>,
    checking: bool,
    #[cfg(feature = "dev-logs")]
    reported: std::collections::BTreeSet<&'static str>,
    #[cfg(feature = "dev-logs")]
    summary: SummaryState,
    #[cfg(feature = "dev-logs")]
    install_reason: InstallReason,
    #[cfg(test)]
    test_script: Option<String>,
}

#[cfg(feature = "dev-logs")]
#[derive(Clone, Copy)]
pub(crate) enum InstallReason { Initial, Navigation, Visibility, Reset }

#[cfg(feature = "dev-logs")]
impl InstallReason {
    fn name(self) -> &'static str { match self { Self::Initial => "initial", Self::Navigation => "navigation", Self::Visibility => "visibility", Self::Reset => "reset" } }
}

#[cfg(feature = "dev-logs")]
#[derive(Default)]
struct SummaryState {
    run: Option<u64>, view: u64, generation: u64, last_window: u64,
    complete_at: Option<std::time::Instant>, interrupted_at: Option<std::time::Instant>,
}

#[cfg(feature = "dev-logs")]
pub(crate) enum MonitorDiagnostic {
    Code(&'static str),
    Window { run: u64, view: u64, generation: u64, window: u64, complete: bool, reason: InstallReason, counts: [u8; 10] },
}

#[cfg(feature = "dev-logs")]
impl std::fmt::Display for MonitorDiagnostic {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Code(code) => f.write_str(code),
            Self::Window {run, view, generation, window, complete, reason, counts} => {
                let bucket=|value| match value {0=>"0",1=>"1",_=>"2+"};
                write!(f, "window run={run} view={view} generation={generation} window={window} status={} reason={} issued={} expired={} inactive={} active={} stationary={} progress={} correlated={} verify_rejected={} pending={} seconds={}",
                    if *complete { "complete" } else { "interrupted" }, reason.name(), bucket(counts[0]), bucket(counts[1]), bucket(counts[2]), bucket(counts[3]), bucket(counts[4]), bucket(counts[5]), bucket(counts[6]), bucket(counts[7]), counts[8], counts[9])
            },
        }
    }
}

#[cfg(feature = "dev-logs")]
impl SummaryState {
    fn new() -> Self {
        use std::sync::{OnceLock, atomic::{AtomicU64, Ordering}};
        static NEXT: AtomicU64 = AtomicU64::new(1);
        static RUN: OnceLock<Option<u64>> = OnceLock::new();
        let run = *RUN.get_or_init(|| {
            let mut bytes = [0; 8];
            std::fs::File::open("/dev/urandom").ok()?.read_exact(&mut bytes).ok()?;
            Some(u64::from_ne_bytes(bytes))
        });
        Self { run, view: NEXT.fetch_add(1, Ordering::Relaxed), ..Default::default() }
    }
}
impl TwitchMonitor {
    pub(crate) fn new() -> Option<Rc<RefCell<Self>>> {
        let mut seed = [0; 32];
        std::fs::File::open("/dev/urandom").ok()?.read_exact(&mut seed).ok()?;
        Some(Rc::new(RefCell::new(Self { generation: 0, navigation_generation: 0, seed, attempted_doc: None, checking: false, #[cfg(feature = "dev-logs")] reported: Default::default(), #[cfg(feature = "dev-logs")] summary: SummaryState::new(), #[cfg(feature = "dev-logs")] install_reason: InstallReason::Initial, #[cfg(test)] test_script: None })))
    }
    pub(crate) fn navigation_generation(&self) -> u64 { self.navigation_generation }
    #[cfg(feature = "dev-logs")]
    pub(crate) fn set_install_reason(&mut self, reason: InstallReason) { self.install_reason = reason; }
    pub(crate) fn install(&mut self, view: &WebView, rotate: bool) -> bool {
        if rotate { self.navigation_generation = self.navigation_generation.wrapping_add(1); }
        if rotate && std::fs::File::open("/dev/urandom").and_then(|mut f| f.read_exact(&mut self.seed)).is_err() {
            self.generation = self.generation.wrapping_add(1);
            return false;
        }
        self.generation = self.generation.wrapping_add(1);
        self.checking = false;
        let Some(manager) = view.user_content_manager() else { return false };
        let secret = self.seed.iter().map(|b| format!("{b:02x}")).collect::<String>();
        #[cfg(test)]
        let source = self.test_script.as_deref().unwrap_or(TWITCH_MONITOR);
        #[cfg(not(test))]
        let source = TWITCH_MONITOR;
        #[cfg(feature = "dev-logs")]
        let diagnostic_source = diagnostic_script(source);
        #[cfg(feature = "dev-logs")]
        let source = diagnostic_source.as_str();
        let script = source.replace("__SEED__", &secret).replace("__GEN__", &self.generation.to_string())
            .replace("__DIAG__", if cfg!(feature = "dev-logs") { "true" } else { "false" });
        manager.remove_all_scripts();
        #[cfg(test)]
        let allow = ["http://localhost/*", "https://player.twitch.tv/*", "http://127.0.0.1/*"];
        #[cfg(not(test))]
        let allow = ["http://localhost/*", "https://player.twitch.tv/*"];
        manager.add_script(&webkit6::UserScript::for_world(&script,
            webkit6::UserContentInjectedFrames::AllFrames, webkit6::UserScriptInjectionTime::Start,
            "pokehub-lives-v1", &allow, &[]));
        if view.uri().as_deref() == Some(EMBED_ORIGIN) {
            view.evaluate_javascript(&script, Some("pokehub-lives-v1"), None, gtk4::gio::Cancellable::NONE, |_| {});
        }
        true
    }
    #[cfg(test)]
    pub(crate) fn set_test_script(&mut self, script: String) { self.test_script = Some(script); }
    #[cfg(feature = "dev-logs")]
    pub(crate) fn diagnostic(&mut self, message: &str) -> Option<MonitorDiagnostic> {
        let mut fields = message.split(':');
        if fields.next()? != self.generation.to_string() { return None }
        match fields.next()? {
            "diag" => { let code=fields.next()?; if fields.next().is_some() { return None } self.report(code).map(MonitorDiagnostic::Code) },
            "summary" => {
                let window: u64 = fields.next()?.parse().ok()?;
                if window == 0 || window > 9_007_199_254_740_991 { return None }
                let complete = match fields.next()? { "complete" => true, "interrupted" => false, _ => return None };
                let mut counts = [0u8; 10];
                for count in &mut counts { *count=fields.next()?.parse().ok()?; }
                if counts[..8].iter().any(|&count| count>2) || counts[7]>counts[6] || counts[8]>1 || counts[9]>60 || (complete && counts[9]<29) || (!complete && counts[..9].iter().any(|&count| count!=0)) || fields.next().is_some() { return None }
                let run=self.summary.run?;
                if self.summary.generation != self.generation {
                    self.summary.generation=self.generation; self.summary.last_window=0;
                    self.summary.complete_at=None; self.summary.interrupted_at=None;
                }
                if window<=self.summary.last_window { return None }
                self.summary.last_window=window;
                let last=if complete {&mut self.summary.complete_at} else {&mut self.summary.interrupted_at};
                let now=std::time::Instant::now();
                if last.is_some_and(|at| now.duration_since(at)<std::time::Duration::from_secs(20)) { return None }
                *last=Some(now);
                Some(MonitorDiagnostic::Window {run, view:self.summary.view, generation:self.generation, window, complete, reason:self.install_reason, counts})
            },
            _ => None,
        }
    }
    #[cfg(feature = "dev-logs")]
    pub(crate) fn report(&mut self, code: &str) -> Option<&'static str> {
        let code = match code {
            "installed" => "installed", "install_failed" => "install_failed", "top_ready" => "top_ready", "child_ready" => "child_ready",
            "crypto_unavailable" => "crypto_unavailable", "frame_none" => "frame_none",
            "frame_multiple" => "frame_multiple", "frame_single" => "frame_single", "frame_other" => "frame_other",
            "video_none" => "video_none", "video_multiple" => "video_multiple", "hidden" => "hidden",
            "paused" => "paused", "ended" => "ended", "seeking" => "seeking", "not_ready" => "not_ready",
            "frames_unavailable" => "frames_unavailable", "buffer_unavailable" => "buffer_unavailable",
            "clock_unavailable" => "clock_unavailable", "media_unavailable" => "media_unavailable",
            "sample_authenticated" => "sample_authenticated", "sample_active" => "sample_active",
            "progress_seen" => "progress_seen", "stall_window" => "stall_window", "buffer_growing" => "buffer_growing",
            "stall_confirmed" => "stall_confirmed", "scope_inactive" => "scope_inactive",
            "eligible" => "eligible", "ineligible" => "ineligible", "pause_sent" => "pause_sent",
            "program_phase_unknown" => "program_phase_unknown",
            "pause_confirmed" => "pause_confirmed", "pause_unavailable" => "pause_unavailable",
            "pause_rejected" => "pause_rejected", "play_sent" => "play_sent",
            "play_event" => "play_event", "play_rejected" => "play_rejected",
            _ => return None,
        };
        self.reported.insert(code).then_some(code)
    }
    fn stall_doc(&self, message: &str) -> Option<String> {
        let mut pieces = message.split(':');
        let (Some(generation), Some(doc), Some("stall"), None) = (pieces.next(), pieces.next(), pieces.next(), pieces.next()) else { return None };
        if generation != self.generation.to_string() || doc.len() != 32 || !doc.bytes().all(|b| b.is_ascii_hexdigit() && !b.is_ascii_uppercase()) || self.attempted_doc.as_deref() == Some(doc) { return None }
        Some(doc.to_owned())
    }
    pub(crate) fn begin_stall(&mut self, message: &str) -> bool {
        if self.checking || self.stall_doc(message).is_none() { return false }
        self.checking = true;
        true
    }
    pub(crate) fn is_current_attempt(&self, message: &str) -> bool {
        let mut parts = message.split(':');
        matches!((parts.next(), parts.next(), parts.next(), parts.next()),
            (Some(generation), Some(doc), Some("stall"), None)
                if generation == self.generation.to_string() && self.attempted_doc.as_deref() == Some(doc))
    }
    #[cfg(test)]
    pub(crate) fn test_claim(&mut self) -> String {
        let doc = "f".repeat(32);
        self.attempted_doc = Some(doc.clone());
        format!("{}:{}:stall", self.generation, doc)
    }
    pub(crate) fn release_attempt(&mut self, message: &str) {
        let mut parts = message.split(':');
        if let (Some(generation), Some(doc), Some("stall"), None) = (parts.next(), parts.next(), parts.next(), parts.next()) {
            if generation == self.generation.to_string() && self.attempted_doc.as_deref() == Some(doc) {
                self.attempted_doc = None;
            }
        }
    }
    pub(crate) fn mark_attempt(&mut self, message: &str) {
        if let Some(doc) = self.stall_doc(message) { self.attempted_doc = Some(doc); }
    }
    pub(crate) fn finish_stall(&mut self, message: &str, commit: bool) -> bool {
        let Some(doc) = self.stall_doc(message) else { return false };
        if !self.checking { return false }
        self.checking = false;
        if commit { self.attempted_doc = Some(doc); }
        true
    }

}

#[cfg(feature = "dev-logs")]
fn diagnostic_script(source: &str) -> String {
    source
        .replace(r#"started:performance.now(), counts:[0,0,0,0,0,0]"#, r#"started:performance.now(), counts:[0,0,0,0,0,0,0,0]"#)
        .replace(r#"complete?o.counts:[0,0,0,0,0,0]"#, r#"complete?o.counts:[0,0,0,0,0,0,0,0]"#)
        .replace(r#"      let valid=false; try { valid=await crypto.subtle.verify('HMAC',await key,unhex(p.mac),bytes(JSON.stringify([p.challenge,p.seq,p.doc,p.element,p.metrics]))); } catch {};"#, r#"      const observed=observation;
      const countCurrent = index => { try { if(observed && observation===observed && !dead && saved===epoch && pending && challenge===c && sequence===seq && single()===f && e.source===f.contentWindow && !document.hidden) { count(index); return true; } } catch {} return false; };
      let valid=false, verified=false, counted=false, resolvedKey; try { valid=await crypto.subtle.verify('HMAC',(resolvedKey=await key,counted=countCurrent(6),resolvedKey),unhex(p.mac),bytes(JSON.stringify([p.challenge,p.seq,p.doc,p.element,p.metrics]))); verified=true; } catch {};
      if(verified && !valid && counted) countCurrent(7);"#)
}

pub(super) const TWITCH_MONITOR: &str = r##"(() => {
  const secret = Uint8Array.from('__SEED__'.match(/../g), b => parseInt(b, 16));
  const generation = '__GEN__';
  const diagnostics = __DIAG__, emitted = new Set();
  const report = code => {
    if (!diagnostics || emitted.has(code)) return;
    emitted.add(code);
    try { window.webkit.messageHandlers.pokehubStall.postMessage(generation+':diag:'+code); } catch {}
  };
  if (!globalThis.crypto?.subtle) { report('crypto_unavailable'); return; }
  const key = crypto.subtle.importKey('raw', secret, {name:'HMAC',hash:'SHA-256'}, false, ['sign','verify']);
  const bytes = s => new TextEncoder().encode(s);
  const hex = x => Array.from(new Uint8Array(x), b=>b.toString(16).padStart(2,'0')).join('');
  const unhex = s => Uint8Array.from(s.match(/../g), b=>parseInt(b,16));
  const random = () => hex(crypto.getRandomValues(new Uint8Array(16)));
  if (window === top) {
    report('top_ready');
    if (typeof window.__pokehubStop === 'function') window.__pokehubStop();
    let dead=false, frame=null, epoch=0, challenge='', sequence=0, pending=false, timer, previous=null, start=null, primed=false, doc='', element='', attempted=false;
    let observation=null, summaryTimer=null, windowNumber=0;
    const count = index => { if(observation) observation.counts[index]=Math.min(2,observation.counts[index]+1); };
    const beginWindow = () => {
      if(!diagnostics || document.hidden || observation) return;
      observation={number:++windowNumber, started:performance.now(), counts:[0,0,0,0,0,0]};
      summaryTimer=setTimeout(()=>finishWindow(true),30000);
    };
    const finishWindow = complete => {
      if(!observation) return;
      const o=observation; observation=null; clearTimeout(summaryTimer);
      const values=complete?o.counts:[0,0,0,0,0,0];
      const seconds=Math.min(60,Math.floor((performance.now()-o.started)/1000));
      try {window.webkit.messageHandlers.pokehubStall.postMessage(generation+':summary:'+o.number+':'+(complete?'complete':'interrupted')+':'+values.join(':')+':'+(complete && pending?1:0)+':'+seconds);} catch {}
      if(complete) beginWindow();
    };
    const reset = () => { previous=null; start=null; primed=false; };
    const single = () => {
      const p=document.querySelector('#player');
      const f=p?.tagName==='IFRAME'?p:p?.querySelector('iframe');
      return f && f.isConnected && document.querySelectorAll('iframe').length===1 && top.length===1 && top[0]===f.contentWindow ? f : null;
    };
    const issue = () => {
      if(dead) return;
      const f=single();
      if (!f) { const n=document.querySelectorAll('iframe').length; report(n===0?'frame_none':n>1?'frame_multiple':'frame_other'); }
      else report('frame_single');
      if(document.hidden || !f || f!==frame || pending) { reset(); timer=setTimeout(issue,1000); return; }
      pending=true; challenge=random(); sequence++; count(0);
      const current=epoch, token=challenge, seq=sequence;
      f.contentWindow.postMessage({kind:'pokehub-challenge', challenge:token, seq},'https://player.twitch.tv');
      timer=setTimeout(()=>{if(epoch===current && challenge===token && sequence===seq && pending){count(1);pending=false;reset();}issue();},2500);
    };
    const rotate=()=>{finishWindow(false);epoch++;pending=false;reset();doc='';element='';attempted=false;frame=single();beginWindow();
      if(frame) report('frame_single'); else { const n=document.querySelectorAll('iframe').length; report(n===0?'frame_none':n>1?'frame_multiple':'frame_other'); }
      clearTimeout(timer);if(frame)timer=setTimeout(issue,100);};
    const onLoad=e=>{if(e.target instanceof HTMLIFrameElement) rotate();};
    const onVisibility=()=>{if(document.hidden){finishWindow(false);epoch++;pending=false;reset();}else rotate();};
    const onMessage=async e=>{
      const f=single(), p=e.data, saved=epoch, c=challenge, seq=sequence;
      if(dead || !pending || !f || f!==frame || e.source!==f.contentWindow || e.origin!=='https://player.twitch.tv' || !p || p.kind!=='pokehub-sample' || p.challenge!==c || p.seq!==seq || typeof p.doc!=='string' || !/^[0-9a-f]{32}$/.test(p.doc) || typeof p.element!=='string' || !/^[0-9a-f]{32}$/.test(p.element) || !Array.isArray(p.metrics) || p.metrics.length!==4 || p.metrics.some(x=>typeof x!=='number'||!Number.isFinite(x)||x<0) || typeof p.mac!=='string' || !/^[0-9a-f]{64}$/.test(p.mac)) return;
      let valid=false; try { valid=await crypto.subtle.verify('HMAC',await key,unhex(p.mac),bytes(JSON.stringify([p.challenge,p.seq,p.doc,p.element,p.metrics]))); } catch {};
      if(!valid || dead || saved!==epoch || !pending || challenge!==c || sequence!==seq || single()!==f || e.source!==f.contentWindow || document.hidden) return;
      pending=false; clearTimeout(timer);
      report('sample_authenticated');
      if((doc && doc!==p.doc) || (element && element!==p.element)) {finishWindow(false);beginWindow();}
      if(doc && doc!==p.doc) {reset(); attempted=false;}
      if(element && element!==p.element) reset();
      doc=p.doc; element=p.element;
      const [time,frames,buffer,active]=p.metrics, now=performance.now();
      if(active!==1 || !Number.isInteger(frames)) {if(active===0)count(2);reset();}
      else {
        count(3);
        report('sample_active');
        if(previous && (now-previous.now>2500 || now<=previous.now || time<previous.time || frames<previous.frames || buffer<previous.buffer)) reset();
        if(previous && time===previous.time && frames===previous.frames) count(4);
        if(previous && (time>previous.time || frames>previous.frames)) count(5);
        if(previous && (time>previous.time || frames>previous.frames)) {report('progress_seen');primed=true;start=null;}
        else if(previous && primed && !start) {report('stall_window');start=previous;}
        if(start && buffer>start.buffer) report('buffer_growing');
        previous={time,frames,buffer,now};
        if(!attempted && start && now-start.now>=12000 && buffer-start.buffer>=6) {
          report('stall_confirmed'); attempted=true; window.webkit.messageHandlers.pokehubStall.postMessage(generation+':'+doc+':stall');
        }
      }
      timer=setTimeout(issue,1000);
    };
    addEventListener('message',onMessage);document.addEventListener('load',onLoad,true);document.addEventListener('visibilitychange',onVisibility);
    const observer=new MutationObserver(()=>{if(single()!==frame)rotate();});
    const begin=()=>observer.observe(document.documentElement,{subtree:true,childList:true});
    if(document.documentElement) begin(); else document.addEventListener('DOMContentLoaded',begin,{once:true});
    if (diagnostics && document.readyState === 'loading') document.addEventListener('DOMContentLoaded',()=>{
      const n=document.querySelectorAll('iframe').length;
      if(n===0) report('frame_none'); else if(n>1) report('frame_multiple');
    },{once:true});
    if (document.readyState === 'complete') rotate();
    window.__pokehubStop=()=>{finishWindow(false);dead=true;epoch++;clearTimeout(timer);observer.disconnect();removeEventListener('message',onMessage);document.removeEventListener('load',onLoad,true);document.removeEventListener('visibilitychange',onVisibility);};
    beginWindow();
  } else {
    if (location.origin !== 'https://player.twitch.tv') return;
    report('child_ready');
    const doc=random(); let lastChallenge='', video=null, element=random();
    const eligible=()=>parent===top && top.length===1 && top[0]===window;
    addEventListener('message',async e=>{
      const p=e.data;
      if(!eligible() || e.source!==parent || !p || p.kind!=='pokehub-challenge' || typeof p.challenge!=='string' || !/^[0-9a-f]{32}$/.test(p.challenge) || !Number.isSafeInteger(p.seq) || p.seq<1 || p.challenge===lastChallenge) return;
      lastChallenge=p.challenge;
      let metrics=[0,0,0,0];
      try {
        const list=document.querySelectorAll('video'), v=list.length===1?list[0]:null;
        if(video!==v) {video=v; element=random();}
        if (!v) report(list.length===0?'video_none':'video_multiple');
        else if (document.hidden) report('hidden');
        else if (v.paused) report('paused');
        else if (v.ended) report('ended');
        else if (v.seeking) report('seeking');
        else if (!(v.readyState>=3)) report('not_ready');
        else {
          const frames=v.getVideoPlaybackQuality?.().totalVideoFrames;
          const end=v.buffered.length?v.buffered.end(v.buffered.length-1):NaN;
          if (!Number.isSafeInteger(frames)) report('frames_unavailable');
          else if (!Number.isFinite(end)) report('buffer_unavailable');
          else if (!Number.isFinite(v.currentTime)) report('clock_unavailable');
          else metrics=[v.currentTime,frames,end,1];
        }
      } catch { report('media_unavailable'); }
      const sample={kind:'pokehub-sample',challenge:p.challenge,seq:p.seq,doc,element,metrics};
      try { sample.mac=hex(await crypto.subtle.sign('HMAC',await key,bytes(JSON.stringify([sample.challenge,sample.seq,sample.doc,sample.element,sample.metrics])))); } catch {return;}
      if(eligible()) parent.postMessage(sample,'*');
    });
  }
})();
"##;

pub(crate) fn twitch_embed(channel: &str) -> String {
    format!(
        r#"<!doctype html>
<meta name="viewport" content="width=device-width,initial-scale=1">
<style>
html,body {{ margin:0; width:100%; height:100%; overflow:hidden; background:#111316 }}
#player,iframe {{ display:block; width:100%; height:100%; border:0 }}
</style>
<div id="player"></div>
<script src="https://player.twitch.tv/js/embed/v1.js"></script>
<script>
(() => {{
    const channel = "{channel}";
    let player;
    try {{
        player = new Twitch.Player("player", {{
            channel, parent: ["localhost"], width: "100%", height: "100%", autoplay: true, muted: true,
        }});
    }} catch {{
        const frame = document.createElement("iframe");
        frame.title = "Ao vivo na Twitch";
        frame.src = "https://player.twitch.tv/?channel=" + encodeURIComponent(channel)
            + "&parent=localhost&autoplay=true&muted=true";
        frame.allow = "autoplay; fullscreen";
        frame.allowFullscreen = true;
        document.getElementById("player").replaceChildren(frame);
        return;
    }}
    let ready = false, online = null;
    const readyDeadline = performance.now() + 15_000;
    let pending;
    const clear = () => {{
        clearTimeout(pending?.timeout);
        pending = undefined;
    }};
    player.addEventListener(Twitch.Player.READY, () => {{ ready = true; }});
    player.addEventListener(Twitch.Player.ONLINE, () => {{ online = true; }});
    player.addEventListener(Twitch.Player.OFFLINE, () => {{ online = false; if (pending?.automatic) pending.finish("interrupted"); }});
    player.addEventListener(Twitch.Player.PAUSE, () => {{
        if (pending?.automatic && (pending.phase === "paused" || pending.phase === "confirming")) {{ pending.finish("interrupted"); return; }}
        if (pending?.phase !== "pause") return;
        const request = pending;
        request.phase = "confirming";
        // The event can arrive before isPaused() reflects it.
        const confirm = () => {{
            if (pending !== request) return;
            if (!player.isPaused()) {{
                setTimeout(confirm, 100);
                return;
            }}
            request.phase = "paused";
            if (request.automatic) {{
                clearTimeout(request.timeout);
                request.timeout = setTimeout(() => request.finish("interrupted"), 30_000);
            }}
            request.resolve(request.id);
        }};
        setTimeout(confirm, 250);
    }});
    player.addEventListener(Twitch.Player.PLAYING, () => {{
        try {{ if (online === null && ready && player.getChannel() === channel) online = true; }} catch {{}}
        if (pending?.phase === "play") pending.finish("requested");
        else if (pending?.phase === "paused" && pending.automatic) pending.finish("interrupted");
    }});
    player.addEventListener(Twitch.Player.PLAYBACK_BLOCKED, () => {{
        if (pending?.phase === "play") pending.finish("blocked");
    }});
    document.addEventListener("visibilitychange", () => {{
        if (document.hidden && !pending?.automatic) pending?.finish("interrupted");
    }});
    window.twitchRecoveryEligible = () => {{
        try {{ return ready && online === true && !document.hidden && player.getChannel() === channel
            && !player.isPaused() && (typeof player.getEnded !== "function" || player.getEnded() === false); }}
        catch {{ return false; }}
    }};
    window.pauseTwitchForRecovery = (automatic = false) => {{
        if (pending) {{
            if (!automatic && pending.phase === "paused") {{ pending.automatic = false; return pending.id; }}
            if (!automatic && (pending.phase === "pause" || pending.phase === "confirming")) {{ pending.automatic = false; return pending.promise; }}
            return "busy";
        }}
        if (document.hidden) return "waiting";
        if (!ready) return performance.now() >= readyDeadline ? "unavailable" : "waiting";
        if (player.getChannel() !== channel || (automatic && (online !== true || player.isPaused()))) return "waiting";
        let request;
        const operation = new Promise(resolve => {{
            const id = crypto.randomUUID();
            const finish = status => {{ clear(); resolve(status); }};
            pending = request = {{
                id, phase: "pause", resolve, finish, automatic,
                timeout: setTimeout(() => finish("blocked"), 4000),
            }};
            if (player.isPaused()) {{
                pending.phase = "paused";
                resolve(id);
                return;
            }}
            try {{
                player.pause();
            }} catch {{
                finish("blocked");
            }}
        }});
        if (pending) pending.promise = operation;
        return automatic ? operation.then(status => request.automatic ? status : "interrupted") : operation;
    }};
    window.pendingTwitchAutomaticPause = async () => {{
        const request = pending;
        if (!request?.automatic) return null;
        const id = await request.promise;
        if (document.hidden) await new Promise(resolve => {{
            const visible = () => {{ if (!document.hidden) {{ document.removeEventListener("visibilitychange", visible); resolve(); }} }};
            document.addEventListener("visibilitychange", visible);
            setTimeout(() => {{ document.removeEventListener("visibilitychange", visible); resolve(); }}, 4000);
        }});
        try {{ return pending === request && request.automatic && request.phase === "paused"
            && !document.hidden && online === true && player.getChannel() === channel && player.isPaused() ? id : null; }}
        catch {{ return null; }}
    }};
    window.playTwitchAfterRecoveryPause = (id, automatic = false) => {{
        if (!pending || id !== pending.id || pending.phase !== "paused"
            || (automatic && (online !== true || !pending.automatic))
            || document.hidden || player.getChannel() !== channel || !player.isPaused()) {{
            return "interrupted";
        }}
        clearTimeout(pending.timeout);
        return new Promise(resolve => {{
            const finish = status => {{ clear(); resolve(status); }};
            pending.phase = "play";
            pending.finish = finish;
            pending.timeout = setTimeout(() => finish("blocked"), 4000);
            try {{
                player.play();
            }} catch {{
                finish("blocked");
            }}
        }});
    }};
}})();
</script>"#
    )
}

impl Media {
    #[cfg(test)]
    pub(crate) fn new(dir: &Path, account: u8) -> Option<Self> {
        Some(Self::with_session(&Self::new_session(dir, account)?))
    }

    pub(crate) fn new_session(dir: &Path, account: u8) -> Option<NetworkSession> {
        let profile = dir
            .with_file_name("lives-media")
            .join(format!("conta-{account}"));
        let data = profile.join("data");
        let cache = profile.join("cache");
        for folder in [&data, &cache] {
            crate::private_dir(folder).ok()?;
        }
        let session = NetworkSession::new(data.to_str(), cache.to_str());
        session.cookie_manager()?.set_persistent_storage(
            data.join("cookies.sqlite").to_str()?, webkit6::CookiePersistentStorage::Sqlite,
        );
        Some(session)
    }

    pub(crate) fn with_session(session: &NetworkSession) -> Self {
        Self {
            player: Self::new_view(session),
            chat: Self::new_view(session),
        }
    }

    pub(crate) fn new_view(session: &NetworkSession) -> WebView {
        let manager = webkit6::UserContentManager::new();
        // Keep the embedded Twitch player and chat scrollable, including on hover.
        manager.add_style_sheet(&webkit6::UserStyleSheet::new(
            "* { scrollbar-width: none !important; } *::-webkit-scrollbar { display: none !important; }",
            webkit6::UserContentInjectedFrames::TopFrame,
            webkit6::UserStyleLevel::User,
            &[
                "https://www.twitch.tv/popout/*/chat*",
                "https://player.twitch.tv/*",
                #[cfg(test)]
                "http://127.0.0.1/popout/*/chat*",
                #[cfg(test)]
                "http://127.0.0.1/player.html*",
            ],
            &[],
        ));
        WebView::builder()
            .user_content_manager(&manager)
            .network_session(session)
            .is_muted(true)
            .hexpand(true)
            .vexpand(true)
            .build()
    }

    // Both views share this start path. A user pause after first playback is not a cold start.
    pub(crate) fn start_twitch_channel(view: &WebView, expected: &str) {
        let expected = expected.to_owned();
        view.connect_load_changed(move |view, event| {
            if event != webkit6::LoadEvent::Finished || view.parent().is_none()
                || view.uri().as_deref() != Some(expected.as_str()) || !view.is_muted() { return; }
            let script = include_str!("twitch_channel_start.js")
                .replace("__PK_CHANNEL__", &serde_json::to_string(&expected).expect("channel URL"));
            view.call_async_javascript_function(&script, None, Some("pokehub-channel-start"), None,
                gtk4::gio::Cancellable::NONE, |result| {
                    #[cfg(feature = "dev-logs")]
                    match result.as_ref().ok().map(|v| v.to_str()).as_deref() {
                        Some(stage @ ("moving" | "paused" | "waiting" | "notice" | "blocked" | "no-player")) =>
                            eprintln!("LIVES_TWITCH_START {stage}"),
                        _ => eprintln!("LIVES_TWITCH_START discarded"),
                    }
                    #[cfg(not(feature = "dev-logs"))]
                    let _ = result;
                });
        });
    }

    pub(crate) fn load_video(&self, twitch: bool, channel: &str) {
        #[cfg(test)]
        if std::env::var_os("FIXTURE_LOCAL_LOADS").is_some() {
            self.player.load_uri(&format!("http://127.0.0.1:18765/player.html?channel={channel}"));
            return;
        }
        if twitch {
            self.player
                .load_html(&twitch_embed(channel), Some(EMBED_ORIGIN));
        } else {
            self.player
                .load_uri(&format!("https://player.kick.com/{channel}?autoplay=true&muted=true"));
        }
    }

    pub(crate) fn twitch_chat_url(channel: &str) -> String {
        format!("https://www.twitch.tv/popout/{channel}/chat?darkpopout")
    }

    pub(crate) fn load_chat(&self, twitch: bool, channel: &str) {
        #[cfg(test)]
        if std::env::var_os("FIXTURE_LOCAL_LOADS").is_some() {
            self.chat.load_uri(&format!("http://127.0.0.1:18766/chat.html?channel={channel}"));
            return;
        }
        if twitch {
            self.chat.load_uri(&Self::twitch_chat_url(channel));
        } else {
            self.chat
                .load_uri(&format!("https://kick.com/popout/{channel}/chat"));
        }
    }

    pub(crate) fn clear(&self) {
        self.clear_main();
    }

    pub(crate) fn clear_main(&self) {
        self.player.stop_loading();
        self.chat.stop_loading();
        self.player.load_uri("about:blank");
        self.chat.load_uri("about:blank");
    }


}

#[cfg(test)]
mod tests {
    use super::{EMBED_ORIGIN, twitch_embed};

    #[test]
    #[ignore = "requires isolated GTK and WebKit"]
    fn native_twitch_panels_keep_provider_controls() {
        use gtk4::prelude::*;
        use webkit6::prelude::*;
        use std::{cell::RefCell, rc::Rc, time::{Duration, Instant}};

        gtk4::init().unwrap();
        let session = webkit6::NetworkSession::new_ephemeral();
        let view = super::Media::new_view(&session);
        let window = gtk4::Window::builder()
            .default_width(669).default_height(248).child(&view).build();
        window.present();
        let until = |ready: &dyn Fn() -> bool| {
            let context = gtk4::glib::MainContext::default();
            let deadline = Instant::now() + Duration::from_secs(8);
            while !ready() && Instant::now() < deadline {
                while context.pending() { context.iteration(false); }
                std::thread::sleep(Duration::from_millis(5));
            }
            assert!(ready(), "fixture timed out");
        };
        const ORIGIN: &str = "http://127.0.0.1:18771";
        view.load_uri(&format!("{ORIGIN}/beta"));
        until(&|| view.uri().as_deref() == Some("http://127.0.0.1:18771/beta") && !view.is_loading());
        let js = |source: &str| {
            let result = Rc::new(RefCell::new(None));
            view.evaluate_javascript(source, None, None, gtk4::gio::Cancellable::NONE, {
                let result = result.clone();
                move |value| {
                    result.replace(Some(value.map(|v| v.to_str().to_string())));
                }
            });
            until(&|| result.borrow().is_some());
            let answer = result.borrow_mut().take().unwrap().unwrap();
            answer
        };
        assert!(super::twitch_channel_fit("a/b", [0; 10]).is_none());
        let rect = [669, 248, 0, 5, 432, 243, 448, 0, 221, 215];
        let script = super::twitch_channel_fit("beta", rect).unwrap();
        let document = js("String(performance.timeOrigin)");
        assert_eq!(js(&script), "wrong-document");
        let script = script.replace("https://www.twitch.tv", ORIGIN);
        assert_eq!(js(&script), "applied");
        assert_eq!(js("window.fitState()"), "432x243@0,5 221x215@448,0");
        window.set_default_size(963, 355);
        until(&|| view.width() == 963 && view.height() == 355);
        let wide = super::twitch_channel_fit("beta", [963, 355, 0, 1, 630, 354, 652, 0, 311, 317])
            .unwrap().replace("https://www.twitch.tv", ORIGIN);
        assert_eq!(js(&wide), "applied");
        assert_eq!(js("window.fitState()"), "630x354@0,1 311x317@652,0");
        assert_eq!(js("String(performance.timeOrigin)"), document);
        assert_eq!(js("window.notice('late')"), "true");
        assert_eq!(js("window.notice('modal')"), "true");
        assert_eq!(js("window.notice('replacement')"), "true");
        assert_eq!(js("String(document.querySelectorAll('#pk-twitch-channel-fit').length)"), "1");
        assert_eq!(js("history.pushState({}, '', '/other'); 'ok'"), "ok");
        assert_eq!(js("String(!document.getElementById('pk-twitch-channel-fit'))"), "true");
        assert_eq!(js("String(performance.timeOrigin)"), document);
        window.close();
    }

    #[cfg(feature = "dev-logs")]
    #[test]
    fn diagnostic_rejects_unbounded_or_inconsistent_verification_counts() {
        let monitor=super::TwitchMonitor::new().unwrap();
        let mut state=monitor.borrow_mut();
        for invalid in ["0:summary:1:complete:2:0:0:0:0:0:0:1:0:30", "0:summary:1:complete:2:0:0:0:0:0:3:0:0:30", "0:summary:1:interrupted:0:0:0:0:0:0:1:0:0:1"] {
            assert!(state.diagnostic(invalid).is_none());
        }
        state.set_install_reason(super::InstallReason::Reset);
        let result=state.diagnostic("0:summary:1:complete:2:1:0:0:0:0:2:1:0:30").unwrap().to_string();
        assert!(result.contains("reason=reset") && result.contains("correlated=2+") && result.contains("verify_rejected=1"));
        assert!(!result.contains("http"));
    }

    #[cfg(feature = "dev-logs")]
    #[test]
    fn diagnostic_summaries_distinguish_two_views() {
        let first = super::TwitchMonitor::new().unwrap();
        let second = super::TwitchMonitor::new().unwrap();
        let a = first.borrow_mut().diagnostic("0:summary:1:complete:1:0:1:0:0:0:0:0:0:30").unwrap().to_string();
        let b = second.borrow_mut().diagnostic("0:summary:1:complete:1:0:1:0:0:0:0:0:0:30").unwrap().to_string();
        assert_ne!(a, b, "two views need different local references");
    }

    #[cfg(feature = "dev-logs")]
    #[test]
    fn diagnostic_first_summary_of_new_generation_is_not_suppressed() {
        let monitor = super::TwitchMonitor::new().unwrap();
        let mut monitor = monitor.borrow_mut();
        assert!(monitor.diagnostic("0:summary:1:complete:1:0:1:0:0:0:0:0:0:30").is_some());
        assert!(monitor.diagnostic("0:summary:1:complete:1:0:1:0:0:0:0:0:0:30").is_none(), "duplicate must be suppressed");
        monitor.generation += 1;
        assert!(monitor.diagnostic("1:summary:1:complete:1:0:1:0:0:0:0:0:0:30").is_some(), "first new-generation summary must not be lost");
        assert!(monitor.diagnostic("0:summary:2:complete:1:0:1:0:0:0:0:0:0:30").is_none(), "late old generation must be rejected");
        monitor.generation += 1;
        assert!(monitor.diagnostic("2:summary:1:interrupted:0:0:0:0:0:0:0:0:0:1").is_some());
        assert!(monitor.diagnostic("2:summary:2:complete:1:0:1:0:0:0:0:0:0:30").is_some(), "interruption must not suppress first complete window");
    }

    #[cfg(feature = "dev-logs")]
    #[test]
    #[ignore = "requires isolated GTK"]
    fn diagnostic_correlates_two_views_and_new_generation_in_local_log() {
        use gtk4::prelude::*;
        use webkit6::prelude::*;
        use std::{cell::RefCell, rc::Rc, time::{Duration, Instant}};
        gtk4::init().unwrap();
        let dir=std::env::temp_dir().join(format!("pokehub-summary-fixture-{}",std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let session=webkit6::NetworkSession::new_ephemeral();
        let media=super::Media::with_session(&session);
        let views=[media.player.clone(),media.chat.clone()];
        let monitors=[super::TwitchMonitor::new().unwrap(),super::TwitchMonitor::new().unwrap()];
        let box_=gtk4::Box::new(gtk4::Orientation::Vertical,0);
        for view in &views {box_.append(view);}
        let window=gtk4::Window::builder().default_width(640).default_height(600).child(&box_).build();
        window.present();
        let records=Rc::new(RefCell::new(Vec::<(u64,u64,u64,u64)>::new()));
        let script=super::TWITCH_MONITOR.replace("finishWindow(true),30000)","finishWindow(true),2000)")
            .replace("Math.min(60,Math.floor((performance.now()-o.started)/1000))", "30");
        for i in 0..2 {
            let manager=views[i].user_content_manager().unwrap();
            assert!(manager.register_script_message_handler("pokehubStall",Some("pokehub-lives-v1")));
            manager.connect_script_message_received(Some("pokehubStall"), {
                let monitor=monitors[i].clone(); let records=records.clone(); let dir=dir.clone();
                move |_,value| if let Some(d)=monitor.borrow_mut().diagnostic(&value.to_str()) {
                    if let super::MonitorDiagnostic::Window {run,view,generation,window,complete:true,..}=&d {
                        records.borrow_mut().push((*run,*view,*generation,*window));
                        crate::chrome_activity::emit(&dir,None,"info","lives.video.monitor",&d.to_string());
                    }
                }
            });
            monitors[i].borrow_mut().set_test_script(script.clone());
            monitors[i].borrow_mut().install(&views[i],false);
            views[i].load_html("<div id='player'></div>",Some(EMBED_ORIGIN));
        }
        let until=|ready:&dyn Fn()->bool| {
            let end=Instant::now()+Duration::from_secs(38);
            while !ready() && Instant::now()<end {while gtk4::glib::MainContext::default().pending(){gtk4::glib::MainContext::default().iteration(false);} std::thread::sleep(Duration::from_millis(10));}
            assert!(ready(),"summary missing");
        };
        until(&||records.borrow().len()>=2);
        let view0=monitors[0].borrow().summary.view;
        let view1=monitors[1].borrow().summary.view;
        let first=*records.borrow().iter().find(|entry|entry.1==view0).unwrap();
        let second=*records.borrow().iter().find(|entry|entry.1==view1).unwrap();
        assert_eq!(first.0,second.0); assert_ne!(first.1,second.1);
        assert_eq!((first.2,first.3),(second.2,second.3));
        monitors[0].borrow_mut().install(&views[0],false);
        until(&||records.borrow().iter().any(|entry|entry.1==first.1 && entry.2==2));
        let mut m=monitors[0].borrow_mut();
        assert!(m.diagnostic("1:summary:2:complete:0:0:0:0:0:0:0:0:0:30").is_none(),"old generation");
        assert!(m.diagnostic("2:summary:1:complete:0:0:0:0:0:0:0:0:0:30").is_none(),"duplicate window");
        drop(m);
        monitors[0].borrow_mut().set_test_script(super::TWITCH_MONITOR.to_owned());
        let started=Instant::now();
        monitors[0].borrow_mut().install(&views[0],false);
        until(&||records.borrow().iter().any(|entry|entry.1==first.1 && entry.2==3));
        assert!(started.elapsed()>=Duration::from_secs(29),"actual complete window must span 30 seconds");
        let log=std::fs::read_to_string(dir.join("atividade/eventos.jsonl")).unwrap();
        assert!(!log.contains("http") && !log.contains("alpha") && !log.contains("mac"));
        for event in log.lines() {let value:serde_json::Value=serde_json::from_str(event).unwrap();assert!(value["account"].is_null());}
        eprintln!("PASS two local views, generation switch, stale and duplicate summaries");
        window.close(); std::fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    #[ignore = "requires isolated GTK and local loopback"]
    fn transport_summaries_distinguish_expired_inactive_and_stationary() {
        use gtk4::prelude::*;
        use webkit6::prelude::*;
        use std::{cell::{Cell, RefCell}, io::{Read, Write}, rc::Rc, sync::{Arc, atomic::{AtomicBool, Ordering}}, time::{Duration, Instant}};
        gtk4::init().unwrap();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let origin = format!("http://{}", listener.local_addr().unwrap());
        let stop = Arc::new(AtomicBool::new(false)); let done = stop.clone();
        let server = std::thread::spawn(move || {
            while !done.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        stream.set_read_timeout(Some(Duration::from_millis(300))).unwrap();
                        let mut request = [0u8; 2048]; let _ = stream.read(&mut request);
                        let body = "<!doctype html><title>synthetic child</title>";
                        let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body);
                    },
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(10)),
                    Err(_) => break,
                }
            }
        });
        let session = webkit6::NetworkSession::new_ephemeral();
        let media = super::Media::with_session(&session);
        let player = media.player.clone();
        let window = gtk4::Window::builder().default_width(640).default_height(360).child(&player).build();
        window.present();
        let manager = player.user_content_manager().unwrap();
        assert!(manager.register_script_message_handler("pokehubStall", Some("pokehub-lives-v1")));
        let monitor = super::TwitchMonitor::new().unwrap();
        let codes = Rc::new(RefCell::new(Vec::<String>::new()));
        let stalls = Rc::new(Cell::new(0));
        manager.connect_script_message_received(Some("pokehubStall"), {
            let codes = codes.clone(); let stalls = stalls.clone();
            #[cfg(feature = "dev-logs")]
            let monitor = monitor.clone();
            move |_, value| {
                let message = value.to_str();
                if message.ends_with(":stall") { stalls.set(stalls.get()+1); }
                #[cfg(feature = "dev-logs")]
                if let Some(code) = monitor.borrow_mut().diagnostic(&message) {
                    if matches!(code, super::MonitorDiagnostic::Window {..}) { codes.borrow_mut().push(code.to_string()); }
                }
                #[cfg(not(feature = "dev-logs"))]
                if message.contains(":summary:") { codes.borrow_mut().push("unexpected summary".to_owned()); }
            }
        });
        let navs = Rc::new(Cell::new(0));
        player.connect_load_changed({ let navs=navs.clone(); move |_, event| if event==webkit6::LoadEvent::Started { navs.set(navs.get()+1); } });
        let source = super::TWITCH_MONITOR;
        let start = source.find("      try {\n        const list=document.querySelectorAll('video')").unwrap();
        let end = source[start..].find("      const sample=").unwrap() + start;
        let sample = "      if(location.pathname==='/stationary'||location.pathname==='/single') metrics=[1,1,10,1]; else if(location.pathname==='/moving'){const n=window.__fixtureN=(window.__fixtureN||0)+1;metrics=[n,n,10+n,1];}\n";
        let script = format!("{}{}{}", &source[..start], sample, &source[end..])
            .replace("https://player.twitch.tv", &origin)
            .replace("finishWindow(true),30000)", "finishWindow(true),3000)")
            .replace("Math.min(60,Math.floor((performance.now()-o.started)/1000))", "30")
            .replace("      const p=e.data;\n      if(!eligible()", "      const p=e.data;\n      if(location.pathname==='/single' && window.__answered)return;\n      if(location.pathname==='/single')window.__answered=true;\n      if(location.pathname==='/timeout'){parent.postMessage({kind:'pokehub-sample',challenge:p.challenge,seq:p.seq,doc:'0'.repeat(32),element:'1'.repeat(32),metrics:[1,1,10,1],mac:'0'.repeat(64)},'*');return;}\n      if(!eligible()");
        let cases: &[(&str, &str, bool)] = if cfg!(feature = "dev-logs") {
            &[("timeout", "expired=1", false), ("inactive", "inactive=2", false), ("single", "active=1", false), ("stationary", "stationary=", false), ("inactive", "", true)]
        } else { &[("inactive", "", true)] };
        for &(path, expected, public) in cases {
            codes.borrow_mut().clear();
            let fixture = if public && cfg!(feature = "dev-logs") { script.replace("__DIAG__", "false") } else { script.clone() };
            monitor.borrow_mut().set_test_script(fixture);
            monitor.borrow_mut().install(&player, false);
            player.load_html(&format!("<div id='player'><iframe src='{origin}/{path}'></iframe></div>"), Some(EMBED_ORIGIN));
            let deadline = Instant::now()+Duration::from_secs(10);
            let public_until = Instant::now()+Duration::from_millis(4000);
            while Instant::now()<deadline {
                while gtk4::glib::MainContext::default().pending() { gtk4::glib::MainContext::default().iteration(false); }
                if public && Instant::now()>=public_until { break; }
                if !public && codes.borrow().iter().any(|code| code.contains("status=complete") && code.contains(expected) && (path!="stationary" || !code.contains("stationary=0"))) { break; }
                std::thread::sleep(Duration::from_millis(10));
            }
            if public { assert!(codes.borrow().is_empty(), "public emits no summaries"); }
            else { assert!(codes.borrow().iter().any(|code| code.contains("status=complete") && code.contains(expected) && (path!="stationary" || !code.contains("stationary=0"))), "{path}: {:?}", codes.borrow()); }
            if path=="timeout" { assert!(!codes.borrow().iter().any(|code| code.contains("inactive=1") || code.contains("inactive=2") || code.contains("stationary=1") || code.contains("stationary=2")), "invalid authentication must not produce a valid sample"); }
            if path=="single" { assert!(codes.borrow().iter().any(|code| code.contains("status=complete") && code.contains("active=1") && code.contains("stationary=0") && code.contains("progress=0")), "one active sample has no comparable pair"); }
            assert_eq!(stalls.get(), 0, "diagnostics must not trigger recovery");
            eprintln!("PASS synthetic transport {path} public={public}: {:?}", codes.borrow());
        }
        #[cfg(feature = "dev-logs")]
        {
            let mut summaries = Vec::new();
            for path in ["no-frame", "moving"] {
                codes.borrow_mut().clear();
                monitor.borrow_mut().set_test_script(script.clone());
                monitor.borrow_mut().install(&player, false);
                let frame = if path == "no-frame" { String::new() } else { format!("<iframe src='{origin}/{path}'></iframe>") };
                player.load_html(&format!("<div id='player'>{frame}</div>"), Some(EMBED_ORIGIN));
                let deadline=Instant::now()+Duration::from_secs(10);
                while !codes.borrow().iter().any(|code|code.contains("status=complete")) && Instant::now()<deadline {
                    while gtk4::glib::MainContext::default().pending() { gtk4::glib::MainContext::default().iteration(false); }
                    std::thread::sleep(Duration::from_millis(10));
                }
                summaries.push(codes.borrow().iter().find(|code| code.contains("status=complete")).cloned().expect("window summary missing"));
            }
            assert!(summaries[0].contains("issued=0") && summaries[0].contains("active=0"), "no observation: {:?}", summaries[0]);
            assert!(summaries[1].contains("active=2") && !summaries[1].contains("progress=0"), "active progress: {:?}", summaries[1]);
            codes.borrow_mut().clear();
            monitor.borrow_mut().set_test_script(script.clone());
            monitor.borrow_mut().install(&player, false);
            player.load_html("<div id='player'></div>",Some(EMBED_ORIGIN));
            let settle=Instant::now()+Duration::from_millis(600);
            while Instant::now()<settle {while gtk4::glib::MainContext::default().pending(){gtk4::glib::MainContext::default().iteration(false);} std::thread::sleep(Duration::from_millis(10));}
            codes.borrow_mut().clear();
            monitor.borrow_mut().summary.interrupted_at = None;
            player.evaluate_javascript(&format!("document.querySelector('#player').innerHTML=\"<iframe src='{origin}/moving'></iframe>\""),None,None,gtk4::gio::Cancellable::NONE, |_| {});
            let rotation_deadline=Instant::now()+Duration::from_secs(2);
            while !codes.borrow().iter().any(|s|s.contains("status=interrupted")) && Instant::now()<rotation_deadline {while gtk4::glib::MainContext::default().pending(){gtk4::glib::MainContext::default().iteration(false);} std::thread::sleep(Duration::from_millis(10));}
            assert!(codes.borrow().iter().any(|s|s.contains("status=interrupted")), "rotation must interrupt the prior window");
            codes.borrow_mut().clear();
            window.set_visible(false);
            let end=Instant::now()+Duration::from_secs(4);
            while Instant::now()<end {while gtk4::glib::MainContext::default().pending(){gtk4::glib::MainContext::default().iteration(false);} std::thread::sleep(Duration::from_millis(10));}
            assert!(!codes.borrow().iter().any(|s|s.contains("status=complete")), "hidden window cannot complete");
            eprintln!("PASS rotation interrupts; hidden interval has no complete window");
        }
        assert_eq!(navs.get(), cases.len() + if cfg!(feature="dev-logs") {3} else {0}, "only fixture loads may navigate");
        window.close(); stop.store(true, Ordering::Relaxed); server.join().unwrap();
    }

    #[cfg(feature = "dev-logs")]
    #[test]
    fn monitor_diagnostics_are_fixed_current_and_deduplicated() {
        let state = super::TwitchMonitor::new().unwrap();
        let mut state = state.borrow_mut();
        assert_eq!(state.diagnostic("0:diag:top_ready").map(|x|x.to_string()).as_deref(), Some("top_ready"));
        assert!(state.diagnostic("0:diag:top_ready").is_none());
        for message in ["1:diag:top_ready", "0:diag:https://example.test", "0:diag:top_ready:extra", "0:stall:top_ready", "0:diag:account-name"] {
            assert!(state.diagnostic(message).is_none());
        }
        assert_eq!(state.report("play_event"), Some("play_event"));
        assert_eq!(state.report("play_event"), None);
        assert_eq!(state.report("untrusted raw value"), None);
        assert!(state.diagnostic("0:summary:1:complete:1:1:0:0:0:0:0:0:0:30").is_some());
        assert!(state.diagnostic("0:summary:1:complete:1:1:0:0:0:0:0:0:0:30").is_none());
        assert!(state.diagnostic("0:summary:2:complete:1:1:0:0:0:0:0:0:0:30").is_none(), "rate limit");
        assert!(state.diagnostic("0:summary:3:complete:9:0:0:0:0:0:0:0:0:30").is_none(), "counts must be bounded");
        let other=super::TwitchMonitor::new().unwrap(); let mut other=other.borrow_mut();
        assert!(other.diagnostic("0:summary:9007199254740992:complete:0:0:0:0:0:0:0:0:0:30").is_none());
        assert!(other.diagnostic("0:summary:9007199254740991:complete:0:0:0:0:0:0:0:0:0:30").is_some());
    }

    #[test]
    #[ignore = "requires isolated GTK and loopback"]
    fn local_media_session_is_persistent_and_account_scoped() {
        use super::Media;
        use gtk4::prelude::*;
        use webkit6::prelude::*;
        use std::io::{Read, Write};
        use std::sync::{Arc, atomic::{AtomicBool, Ordering}};
        use std::time::{Duration, Instant};
        gtk4::init().unwrap();
        let phase = std::env::var("POKEHUB_LOGIN_PHASE").unwrap();
        let root = std::path::PathBuf::from(std::env::var("POKEHUB_LOGIN_DIR").unwrap());
        std::fs::create_dir_all(&root).unwrap();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let address = listener.local_addr().unwrap();
        let done = Arc::new(AtomicBool::new(false)); let server_done=done.clone();
        let server = std::thread::spawn(move || {
            while !server_done.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let mut bytes=[0u8; 8192]; let n=stream.read(&mut bytes).unwrap_or(0);
                        let request=String::from_utf8_lossy(&bytes[..n]);
                        if request.starts_with("GET /redirect ") {
                            let _=write!(stream,"HTTP/1.1 302 Found\r\nLocation: https://outside.invalid/\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
                            continue;
                        }
                        let login=request.starts_with("GET /login ");
                        let signed=login || request.lines().any(|line| line.to_ascii_lowercase().starts_with("cookie:") && line.contains("local-session=valid"));
                        let title=if signed { "signed" } else { "absent" };
                        let body=format!("<!doctype html><title>{title}</title>");
                        let cookie=if login { "Set-Cookie: local-session=valid; Path=/; Max-Age=3600; HttpOnly\r\n" } else { "" };
                        let _=write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\n{}Connection: close\r\n\r\n{}",body.len(),cookie,body);
                    },
                    Err(e) if e.kind()==std::io::ErrorKind::WouldBlock => std::thread::sleep(Duration::from_millis(10)),
                    Err(_) => break,
                }
            }
        });
        let a=Media::new(&root.join("automacao"),1).unwrap();
        let b=Media::new(&root.join("automacao"),2).unwrap();
        let login=Media::new_view(&a.player.network_session().unwrap());
        assert_eq!(login.network_session(), a.chat.network_session());
        assert_ne!(a.player.network_session(), b.player.network_session());
        let layout = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
        layout.append(&login); layout.append(&a.player);
        let window=gtk4::Window::builder().default_width(600).default_height(400).child(&layout).build();
        window.present();
        fn load(view: &webkit6::WebView, url: &str, expected: &str) {
            use webkit6::prelude::*;
            view.load_uri(url); let deadline=std::time::Instant::now()+std::time::Duration::from_secs(12);
            while view.title().as_deref()!=Some(expected) && std::time::Instant::now()<deadline {
                while gtk4::glib::MainContext::default().pending() { gtk4::glib::MainContext::default().iteration(false); }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            assert_eq!(view.title().as_deref(),Some(expected));
        }
        if phase=="first" {
            load(&a.player,&format!("http://{address}/check"),"absent");
            load(&a.chat,&format!("http://{address}/check"),"absent");
            load(&login,&format!("http://{address}/login"),"signed");
            assert_eq!(a.player.title().as_deref(), Some("absent"));
            assert_eq!(a.chat.title().as_deref(), Some("absent"));
            println!("PASS loaded player and chat remain anonymous until refreshed");
        }
        load(&a.player,&format!("http://{address}/check"),"signed");
        load(&a.chat,&format!("http://{address}/check"),"signed");
        load(&b.player,&format!("http://{address}/check"),"absent");
        if phase == "restart" { load(&login,&format!("http://{address}/check"),"signed"); }
        let deadline=Instant::now()+Duration::from_millis(800);
        while Instant::now()<deadline { while gtk4::glib::MainContext::default().pending() {gtk4::glib::MainContext::default().iteration(false);} std::thread::sleep(Duration::from_millis(10)); }
        window.close(); done.store(true,Ordering::Relaxed);server.join().unwrap();
        println!("PASS {phase}: account A shared session, B isolated");
    }

    #[test]
    fn twitch_uses_official_embed_with_its_local_parent() {
        assert_eq!(EMBED_ORIGIN, "http://localhost/");
        for channel in ["orochdg", "roguezera7"] {
            let html = twitch_embed(channel);
            assert!(html.contains(&format!(
                "const channel = \"{channel}\";"
            )));
            assert!(html.contains("new Twitch.Player"));
            assert!(html.contains("autoplay: true, muted: true"));
            assert!(html.contains("&parent=localhost&autoplay=true&muted=true"));
            assert!(html.contains("https://player.twitch.tv/js/embed/v1.js"));
            assert!(html.contains("width:100%; height:100%; border:0"));
        }
    }
}
