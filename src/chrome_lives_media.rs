use std::{cell::RefCell, io::Read, path::Path, rc::Rc};
use webkit6::{NetworkSession, WebView, prelude::*};

pub(crate) struct Media {
    pub(crate) player: WebView,
    pub(crate) chat: WebView,
}

pub(crate) const EMBED_ORIGIN: &str = "http://localhost/";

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
    #[cfg(test)]
    test_script: Option<String>,
}
impl TwitchMonitor {
    pub(crate) fn new() -> Option<Rc<RefCell<Self>>> {
        let mut seed = [0; 32];
        std::fs::File::open("/dev/urandom").ok()?.read_exact(&mut seed).ok()?;
        Some(Rc::new(RefCell::new(Self { generation: 0, navigation_generation: 0, seed, attempted_doc: None, checking: false, #[cfg(feature = "dev-logs")] reported: Default::default(), #[cfg(test)] test_script: None })))
    }
    pub(crate) fn navigation_generation(&self) -> u64 { self.navigation_generation }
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
    pub(crate) fn diagnostic(&mut self, message: &str) -> Option<&'static str> {
        let mut fields = message.split(':');
        let (Some(generation), Some("diag"), Some(code), None) = (fields.next(), fields.next(), fields.next(), fields.next()) else { return None };
        if generation != self.generation.to_string() { return None }
        self.report(code)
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
      pending=true; challenge=random(); sequence++;
      const current=epoch, token=challenge, seq=sequence;
      f.contentWindow.postMessage({kind:'pokehub-challenge', challenge:token, seq},'https://player.twitch.tv');
      timer=setTimeout(()=>{if(epoch===current && challenge===token && sequence===seq && pending){pending=false;reset();}issue();},2500);
    };
    const rotate=()=>{epoch++;pending=false;reset();doc='';element='';attempted=false;frame=single();
      if(frame) report('frame_single'); else { const n=document.querySelectorAll('iframe').length; report(n===0?'frame_none':n>1?'frame_multiple':'frame_other'); }
      clearTimeout(timer);if(frame)timer=setTimeout(issue,100);};
    const onLoad=e=>{if(e.target instanceof HTMLIFrameElement) rotate();};
    const onVisibility=()=>{if(document.hidden){epoch++;pending=false;reset();}else rotate();};
    const onMessage=async e=>{
      const f=single(), p=e.data, saved=epoch, c=challenge, seq=sequence;
      if(dead || !pending || !f || f!==frame || e.source!==f.contentWindow || e.origin!=='https://player.twitch.tv' || !p || p.kind!=='pokehub-sample' || p.challenge!==c || p.seq!==seq || typeof p.doc!=='string' || !/^[0-9a-f]{32}$/.test(p.doc) || typeof p.element!=='string' || !/^[0-9a-f]{32}$/.test(p.element) || !Array.isArray(p.metrics) || p.metrics.length!==4 || p.metrics.some(x=>typeof x!=='number'||!Number.isFinite(x)||x<0) || typeof p.mac!=='string' || !/^[0-9a-f]{64}$/.test(p.mac)) return;
      let valid=false; try { valid=await crypto.subtle.verify('HMAC',await key,unhex(p.mac),bytes(JSON.stringify([p.challenge,p.seq,p.doc,p.element,p.metrics]))); } catch {};
      if(!valid || dead || saved!==epoch || !pending || challenge!==c || sequence!==seq || single()!==f || e.source!==f.contentWindow || document.hidden) return;
      pending=false; clearTimeout(timer);
      report('sample_authenticated');
      if(doc && doc!==p.doc) {reset(); attempted=false;}
      if(element && element!==p.element) reset();
      doc=p.doc; element=p.element;
      const [time,frames,buffer,active]=p.metrics, now=performance.now();
      if(active!==1 || !Number.isInteger(frames)) reset();
      else {
        report('sample_active');
        if(previous && (now-previous.now>2500 || now<=previous.now || time<previous.time || frames<previous.frames || buffer<previous.buffer)) reset();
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
    window.__pokehubStop=()=>{dead=true;epoch++;clearTimeout(timer);observer.disconnect();removeEventListener('message',onMessage);document.removeEventListener('load',onLoad,true);document.removeEventListener('visibilitychange',onVisibility);};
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

pub(super) fn twitch_embed(channel: &str) -> String {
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
            channel, parent: ["localhost"], width: "100%", height: "100%", autoplay: true,
        }});
    }} catch {{
        const frame = document.createElement("iframe");
        frame.title = "Ao vivo na Twitch";
        frame.src = "https://player.twitch.tv/?channel=" + encodeURIComponent(channel)
            + "&parent=localhost&autoplay=true";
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
        WebView::builder()
            .user_content_manager(&manager)
            .network_session(session)
            .is_muted(true)
            .hexpand(true)
            .vexpand(true)
            .build()
    }

    pub(crate) fn load_video(&self, twitch: bool, channel: &str) {
        if twitch {
            self.player
                .load_html(&twitch_embed(channel), Some(EMBED_ORIGIN));
        } else {
            self.player
                .load_uri(&format!("https://player.kick.com/{channel}?autoplay=true"));
        }
    }

    pub(crate) fn load_chat(&self, twitch: bool, channel: &str) {
        if twitch {
            self.chat.load_uri(&format!(
                "https://www.twitch.tv/popout/{channel}/chat?darkpopout"
            ));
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

    #[cfg(feature = "dev-logs")]
    #[test]
    fn monitor_diagnostics_are_fixed_current_and_deduplicated() {
        let state = super::TwitchMonitor::new().unwrap();
        let mut state = state.borrow_mut();
        assert_eq!(state.diagnostic("0:diag:top_ready"), Some("top_ready"));
        assert_eq!(state.diagnostic("0:diag:top_ready"), None);
        for message in ["1:diag:top_ready", "0:diag:https://example.test", "0:diag:top_ready:extra", "0:stall:top_ready", "0:diag:account-name"] {
            assert_eq!(state.diagnostic(message), None);
        }
        assert_eq!(state.report("play_event"), Some("play_event"));
        assert_eq!(state.report("play_event"), None);
        assert_eq!(state.report("untrusted raw value"), None);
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
            assert!(html.contains("https://player.twitch.tv/js/embed/v1.js"));
            assert!(html.contains("width:100%; height:100%; border:0"));
        }
    }
}
