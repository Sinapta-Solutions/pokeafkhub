#[cfg(feature = "lives-media")]
#[path = "chrome_lives_partners.rs"]
mod partners;
#[cfg(feature = "lives-media")]
#[path = "chrome_lives_idleterino.rs"]
pub(crate) mod idleterino;
#[cfg(all(feature = "lives-media", feature = "dev-logs"))]
#[path = "chrome_lives_default_chat.rs"]
mod default_chat;
#[cfg(all(feature = "lives-media", feature = "dev-logs"))]
#[path = "chrome_lives_chat_redemption.rs"]
mod chat_redemption;
#[cfg(feature = "lives-media")]
#[path = "chrome_lives_watch.rs"]
mod watch;
#[cfg(all(feature="lives-media",feature="dev-logs"))]
pub(crate) use watch::TwitchPower;
#[cfg(all(feature = "lives-media", feature = "dev-logs"))]
#[path = "chrome_lives_bonus.rs"]
mod bonus;
#[cfg(all(feature = "lives-media", feature = "dev-logs"))]
#[path = "chrome_lives_points.rs"]
mod points;
#[cfg(all(feature = "lives-media", feature = "dev-logs"))]
#[path = "chrome_lives_program.rs"]
mod program;
#[cfg(all(feature = "lives-media", feature = "dev-logs"))]
#[path = "chrome_lives_options.rs"]
mod options;
#[cfg(all(feature = "lives-media", feature = "dev-logs"))]
#[path = "chrome_lives_store.rs"]
mod store;
#[cfg(all(feature = "lives-media", feature = "dev-logs"))]
#[path = "chrome_lives_rewards.rs"]
mod rewards;
#[cfg(all(feature = "lives-media", feature = "dev-logs"))]
#[path = "chrome_lives_rewards_ui.rs"]
mod rewards_ui;
#[cfg(all(feature = "lives-media", feature = "dev-logs"))]
#[path = "chrome_lives_report.rs"]
mod report;
#[cfg(all(feature = "lives-media", feature = "dev-logs"))]
#[path = "chrome_lives_dashboard.rs"]
mod dashboard;
#[cfg(all(feature = "lives-media", feature = "dev-logs"))]
#[path = "chrome_lives_control.rs"]
mod control;

use crate::chrome_pages::{ErrorToast, heading, note, skeleton::{self, Cover, Shape}};
use gtk::prelude::*;
use gtk4 as gtk;
use std::{
    cell::{Cell, RefCell},
    collections::BTreeMap,
    path::{Path, PathBuf},
    rc::Rc,
};
#[cfg(feature = "lives-media")]
use crate::chrome_lives_media::{Media, TwitchMonitor};
#[cfg(feature = "lives-media")]
use webkit6::prelude::WebViewExt;
#[cfg(all(feature = "lives-media", feature = "dev-logs"))]
use webkit6::prelude::PolicyDecisionExt;

#[cfg(all(feature = "lives-media", feature = "dev-logs"))]
mod channel_surface {
    use super::gtk;
    use gtk::glib;
    use gtk::subclass::prelude::*;

    #[derive(Default)]
    pub struct Surface;

    #[glib::object_subclass]
    impl ObjectSubclass for Surface {
        const NAME: &'static str = "PokehubChannelSurface";
        type Type = ChannelSurface;
        type ParentType = gtk::Fixed;
    }

    impl ObjectImpl for Surface {}
    impl FixedImpl for Surface {}
    impl WidgetImpl for Surface {
        fn contains(&self, _x: f64, _y: f64) -> bool {
            // Only the WebView should claim pointer events.
            false
        }
    }

    glib::wrapper! {
        pub struct ChannelSurface(ObjectSubclass<Surface>)
            @extends gtk::Fixed, gtk::Widget,
            @implements gtk::Accessible, gtk::Buildable, gtk::ConstraintTarget;
    }
}

pub(crate) const STYLE: &str = concat!(
    include_str!("chrome_skeleton.css"), "\n",
    include_str!("chrome_lives.css"), "\n",
    include_str!("chrome_lives_channels.css"), "\n",
    include_str!("chrome_lives_dashboard.css"),
);

#[cfg(all(test, feature = "lives-media"))]
thread_local! {
    pub(crate) static FIXTURE_REFUSE_MANUAL_MOUNT: Cell<bool> = const { Cell::new(false) };
}


#[derive(Clone, Copy, Debug, Eq, PartialEq)]
enum Platform {
    Twitch,
    Kick,
}

impl Platform {
    const ALL: [Self; 2] = [Self::Twitch, Self::Kick];

    fn class(self) -> &'static str {
        match self {
            Self::Twitch => "twitch",
            Self::Kick => "kick",
        }
    }

    fn icon(self) -> gtk::Image {
        let data = match self {
            Self::Twitch => include_bytes!("../runtime/lives/twitch.svg").as_slice(),
            Self::Kick => include_bytes!("../runtime/lives/kick.svg").as_slice(),
        };
        let icon = gtk::Image::new();
        if let Ok(texture) = gtk::gdk::Texture::from_bytes(&gtk::glib::Bytes::from_static(data)) {
            icon.set_paintable(Some(&texture));
        }
        icon.set_pixel_size(13);
        icon
    }

    fn title(self) -> &'static str {
        match self {
            Self::Twitch => "Twitch",
            Self::Kick => "Kick",
        }
    }

    fn login_url(self) -> &'static str {
        match self {
            Self::Twitch => "https://www.twitch.tv/login",
            Self::Kick => "https://kick.com/login",
        }
    }

    fn index(self) -> usize {
        usize::from(self == Self::Kick)
    }
}

#[derive(Clone, Debug, Eq, PartialEq)]
struct Channel {
    platform: Platform,
    name: String,
}

impl Channel {
    fn named(platform: Platform, name: &str) -> Option<Self> {
        let name = name.strip_prefix('@').unwrap_or(name);
        if name.is_empty()
            || name.len() > 25
            || !name.bytes().all(|b| {
                b.is_ascii_alphanumeric() || b == b'_' || (platform == Platform::Kick && b == b'-')
            })
        {
            return None;
        }
        Some(Self {
            platform,
            name: name.to_ascii_lowercase(),
        })
    }

    fn link(value: &str) -> Option<Self> {
        let value = value
            .strip_prefix("https://")
            .or_else(|| value.strip_prefix("http://"))
            .unwrap_or(value);
        let (host, name) = value.split_once('/')?;
        let platform = match host.to_ascii_lowercase().as_str() {
            "www.twitch.tv" | "twitch.tv" => Platform::Twitch,
            "www.kick.com" | "kick.com" => Platform::Kick,
            _ => return None,
        };
        if name.starts_with('@') {
            return None;
        }
        Self::named(platform, name.strip_suffix('/').unwrap_or(name))
    }

    fn url(&self) -> String {
        let prefix = match self.platform {
            Platform::Twitch => "https://www.twitch.tv/",
            Platform::Kick => "https://kick.com/",
        };
        format!("{prefix}{}", self.name)
    }
}


// Experimental fit is evaluated before the normal panels can be replaced.
#[cfg(all(feature = "lives-media", feature = "dev-logs"))]
fn kick_visible_script(channel: &Channel, r: [i32; 10]) -> Option<String> {
    if channel.platform != Platform::Kick || Channel::named(Platform::Kick, &channel.name).as_ref() != Some(channel)
        || r[0] <= 0 || r[1] <= 0 || r[2] != 0 || r[3] < 0 || r[4] <= 0 || r[5] <= 0
        || r[6] < r[4] || r[7] != 0 || r[8] <= 0 || r[9] <= 0
        || r[6].checked_add(r[8]).is_none_or(|x| x > r[0])
        || r[3].checked_add(r[5]).is_none_or(|y| y > r[1]) || r[9] > r[1] {
        return None;
    }
    let expected = serde_json::json!({"origin":"https://kick.com","path":format!("/{}",channel.name)});
    Some(include_str!("kick_visible_fit.js")
        .replace("__KICK_EXPECTED__", &expected.to_string())
        .replace("__KICK_RECTS__", &serde_json::to_string(&r).ok()?))
}

#[cfg(all(feature = "lives-media", feature = "dev-logs"))]
fn channel_page_override(platform: Platform) -> Option<bool> {
    let key = match platform {
        Platform::Kick => "POKEHUB_DEV_KICK_PAGE",
        Platform::Twitch => "POKEHUB_DEV_TWITCH_PAGE",
    };
    std::env::var_os(key).map(|value| value == "1")
}

#[cfg(all(feature = "lives-media", feature = "dev-logs"))]
fn channel_pilot_enabled(platform: Platform) -> bool {
    if idleterino::enabled() { return false; }
    channel_page_override(platform).unwrap_or_else(|| uses_official_first(platform))
}

#[cfg(all(feature = "lives-media", feature = "dev-logs"))]
fn uses_official_first(platform: Platform) -> bool {
    if idleterino::enabled() { return false; }
    #[cfg(test)]
    {
        if channel_page_override(platform).is_some() { return false; }
        if std::env::var_os(match platform {
            Platform::Kick => "FIXTURE_KICK_PILOT",
            Platform::Twitch => "FIXTURE_TWITCH_PILOT",
        }).is_some() { return true; }
        if platform == Platform::Kick { return false; }
    }
    channel_page_override(platform).unwrap_or(true)
}

fn manual_batch(
    text: &str,
    filter: Option<Platform>,
    catalog: &[Channel],
    stored: &[Channel],
) -> Result<Vec<Channel>, &'static str> {
    if text.len() > 220 {
        return Err("A lista é longa demais.");
    }
    let mut batch = Vec::new();
    let mut counts = [0; 2];
    for entry in text.split(',').map(str::trim) {
        let channel = Channel::link(entry)
            .or_else(|| filter.and_then(|p| Channel::named(p, entry)))
            .ok_or("Cole links oficiais ou digite nomes na aba da plataforma.")?;
        let count = &mut counts[channel.platform.index()];
        *count += 1;
        if *count > 2 {
            return Err("Adicione até dois canais por plataforma de cada vez.");
        }
        if catalog.contains(&channel) || stored.contains(&channel) || batch.contains(&channel) {
            return Err("Um dos canais já está na lista ou foi repetido.");
        }
        batch.push(channel);
    }
    if stored.len() + batch.len() > 64 {
        return Err("A lista manual está cheia.");
    }
    Ok(batch)
}

fn label(text: &str, class: &str) -> gtk::Label {
    let label = gtk::Label::new(Some(text));
    label.add_css_class(class);
    label.set_xalign(0.0);
    label
}

fn show_login_identity(button: &gtk::Button, platform: Platform, username: Option<&str>) {
    let content = button.child().unwrap().downcast::<gtk::Box>().unwrap();
    let name = content.first_child().unwrap().next_sibling().unwrap().downcast::<gtk::Label>().unwrap();
    let check = name.next_sibling().unwrap();
    let description = if let Some(username) = username {
        name.set_text(username);
        check.set_visible(true);
        button.add_css_class("connected");
        format!("{} conectada como {}", platform.title(), username)
    } else {
        let text = format!("Logar na {}", platform.title());
        name.set_text(&text);
        check.set_visible(false);
        button.remove_css_class("connected");
        format!("Entrar na {} e abrir o menu da conta.", platform.title())
    };
    button.set_tooltip_text(Some(&description));
    button.update_property(&[gtk::accessible::Property::Label(&description)]);
}

fn draw_heading_rule(area: &gtk::DrawingArea, cr: &gtk::cairo::Context, width: i32, height: i32, with_line: bool) {
    let ink = area.color();
    let (r, g, b) = (f64::from(ink.red()), f64::from(ink.green()), f64::from(ink.blue()));
    let y = f64::from(height) / 2.0;
    // Short headers give up crosses before they give up the line.
    let count = if with_line { (width / 16).clamp(1, 11) } else { 11 };
    let mut end = f64::from(width) - 3.0;
    cr.set_line_width(1.0);
    for i in 0..count {
        if end < 3.0 { break; }
        let n = if i % 3 == 0 { 2.0 } else { 1.4 };
        cr.set_source_rgba(r, g, b, 0.20 + f64::from(i % 3) * 0.16);
        cr.move_to(end - n, y - n);
        cr.line_to(end + n, y + n);
        cr.move_to(end + n, y - n);
        cr.line_to(end - n, y + n);
        let _ = cr.stroke();
        end -= 10.0;
    }
    if with_line && end > 0.0 {
        cr.set_source_rgba(r, g, b, 0.32);
        cr.rectangle(0.0, y - 0.5, end, 1.0);
        let _ = cr.fill();
    }
}

fn panel(title: &str, cut_left: bool, cut_right: bool) -> (gtk::Box, gtk::Overlay, gtk::Label) {
    let panel = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let header = gtk::Overlay::new();
    let plate = gtk::DrawingArea::new();
    plate.set_content_height(44);
    plate.set_draw_func(move |_, cr, width, height| {
        let (w, h) = (f64::from(width), f64::from(height));
        let l = if cut_left { 12.0 } else { 0.0 };
        let r = if cut_right { 12.0 } else { 0.0 };
        cr.set_source_rgb(216.0 / 255.0, 215.0 / 255.0, 206.0 / 255.0);
        cr.move_to(l, 0.0);
        for (x, y) in [(w - r, 0.0), (w, r), (w, h), (0.0, h), (0.0, l)] {
            cr.line_to(x, y);
        }
        cr.close_path();
        let _ = cr.fill();
    });
    header.set_child(Some(&plate));
    let title = label(title, "lives-panel-title");
    title.set_valign(gtk::Align::Center);
    header.add_overlay(&title);

    let rule = gtk::DrawingArea::builder()
        .accessible_role(gtk::AccessibleRole::Presentation)
        .can_target(false)
        .build();
    rule.add_css_class("lives-panel-rule");
    let owner = panel.downgrade();
    // Only the paired Twitch layout marks the last (video) panel as lives-watching.
    let twitch = move || owner.upgrade().is_some_and(|panel| {
        panel.has_css_class("tw-week") || panel.parent()
            .and_then(|panels| panels.last_child())
            .is_some_and(|side| side.has_css_class("lives-watching"))
    });
    let with_line = twitch.clone();
    rule.set_draw_func(move |area, cr, width, height| {
        draw_heading_rule(area, cr, width, height, with_line());
    });
    header.add_overlay(&rule);
    let caption = title.clone();
    header.connect_get_child_position(move |header, child| {
        if child != rule.upcast_ref::<gtk::Widget>() { return None; }
        if !twitch() {
            // Keep the original X centers (95/126 through width - 49) outside Twitch.
            let x = if cut_left { 92 } else { 123 };
            return Some(gtk::gdk::Rectangle::new(x, 0, (header.width() - 46 - x).max(0), header.height()));
        }
        let natural = |w: &gtk::Widget| w.measure(gtk::Orientation::Horizontal, -1).1;
        let start = natural(caption.upcast_ref()) - caption.margin_end() + 10;
        // End-aligned overlays include their own margins, even for the two directory buttons.
        let actions = std::iter::successors(child.next_sibling(), |w| w.next_sibling())
            .filter(|w| w.get_visible() && w.halign() == gtk::Align::End)
            .map(|w| natural(&w))
            .max().unwrap_or(0);
        let end = header.width() - (actions + 10).max(15);
        Some(gtk::gdk::Rectangle::new(start, 0, (end - start).max(0), header.height()))
    });
    panel.append(&header);
    (panel, header, title)
}

fn grouped_digits(value: u64) -> String {
    let digits = value.to_string();
    let mut grouped = String::new();
    for (index, digit) in digits.chars().enumerate() {
        if index > 0 && (digits.len() - index) % 3 == 0 {
            grouped.push('.');
        }
        grouped.push(digit);
    }
    grouped
}

#[cfg(feature = "lives-media")]
pub(crate) fn parse_chat_balance(value: &str) -> Option<u64> {
    let value = value.trim();
    if value.is_empty() || value.len() > 26 { return None; }
    if value.bytes().all(|b| b.is_ascii_digit()) { return value.parse().ok(); }
    let separator = if value.contains('.') && !value.contains(',') { '.' }
        else if value.contains(',') && !value.contains('.') { ',' } else { return None };
    let groups: Vec<_> = value.split(separator).collect();
    if groups.len() < 2 || groups[0].is_empty() || groups[0].len() > 3
        || groups.iter().any(|g| !g.bytes().all(|b| b.is_ascii_digit()))
        || groups[1..].iter().any(|g| g.len() != 3) { return None; }
    groups.concat().parse().ok()
}

#[cfg(feature = "lives-media")]
const TWITCH_CHAT_BALANCE: &str = include_str!("lives_twitch_points.js");

// Only this read-only check needs access to the Twitch page's rendered component.
// Keep login, Kick and bonus actions in their original isolated WebKit worlds.
#[cfg(feature = "lives-media")]
pub(crate) fn twitch_balance_world() -> Option<&'static str> {
    (!idleterino::enabled()).then_some("pokehub-chat-balance")
}

#[cfg(feature = "lives-media")]
fn kick_login_allows_blank(platform: Platform, uri: &str, current_uri: Option<&str>, current_login: impl FnOnce() -> bool) -> bool {
    platform == Platform::Kick && uri == "about:blank"
        && current_uri.and_then(|uri| gtk::glib::Uri::parse(uri, gtk::glib::UriFlags::NONE).ok())
            .is_some_and(|uri| {
                uri.scheme() == "https" && uri.userinfo().is_none()
                    && uri.host().is_some_and(|host| {
                        let host = host.to_ascii_lowercase();
                        host == "kick.com" || host.ends_with(".kick.com")
                    })
            })
        && current_login()
}

#[cfg(feature = "lives-media")]
const KICK_CHAT_BALANCE: &str = r#"(()=>{
    const visible = e => !!e && e.getClientRects().length > 0 && getComputedStyle(e).visibility === 'visible';
    const chat = location.pathname.startsWith('/popout/') ? document : document.querySelector('#channel-chatroom');
    const buttons = [...(chat?.querySelectorAll('button[data-testid="channel-points-button"]') ?? [])].filter(visible);
    if (buttons.length === 0) return '#button_missing';
    if (buttons.length !== 1) return '#ambiguous';
    const values = [...buttons[0].querySelectorAll('[data-testid="channel-points-value"]')].filter(visible);
    if (values.length === 0) return '#value_missing';
    if (values.length !== 1) return '#ambiguous';
    const value = values[0];
    const titles = [value, ...value.querySelectorAll('[title]')].filter(e => e.hasAttribute('title') && visible(e));
    if (titles.length > 1) return '#ambiguous';
    const walker = document.createTreeWalker(value, NodeFilter.SHOW_TEXT);
    const range = document.createRange();
    let text = '';
    for (let node = walker.nextNode(); node; node = walker.nextNode()) {
        const part = node.data.trim();
        if (!part || !visible(node.parentElement)) continue;
        range.selectNodeContents(node);
        if (![...range.getClientRects()].some(rect => rect.width > 0 && rect.height > 0)) continue;
        if (text) return '#ambiguous';
        text = part;
    }
    if (titles.length === 1 && titles[0].getAttribute('title').trim() !== text) return '#format';
    return text.slice(0, 27);
})()"#;

#[cfg(feature = "lives-media")]
fn is_selected_chat_uri(uri: &str, channel: &Channel) -> bool {
    #[cfg(all(test, feature = "lives-media"))]
    if idleterino::enabled() { return uri == channel.direct_routes().chat; }
    let host = match channel.platform { Platform::Twitch => "www.twitch.tv", Platform::Kick => "kick.com" };
    gtk::glib::Uri::parse(uri, gtk::glib::UriFlags::NONE).ok().is_some_and(|uri|
        uri.scheme() == "https" && uri.host().as_deref() == Some(host) && uri.userinfo().is_none()
            && matches!(uri.port(), -1 | 443) && uri.path() == format!("/popout/{}/chat", channel.name))
}

#[cfg(all(feature = "lives-media", feature = "dev-logs"))]
fn record_site_check(
    dir: Option<&std::path::Path>,
    seen: &RefCell<std::collections::BTreeSet<&'static str>>,
    event: &'static str,
    raw: &str,
) {
    // Accept fixed diagnostics only. The caller must scope the result to the current document.
    let message = match raw {
        "#profile_toggle" => "Controle da conta ausente ou múltiplo.",
        "#profile_region" => "Controle fora do cabeçalho esperado.",
        "#profile_collapsed" => "Controle sem indicação de menu aberto.",
        "#menu_count" => "Menu visível ausente ou múltiplo.",
        "#menu_reference" => "Menu sem vínculo com o controle.",
        "#kick_identity_mismatch" => "A sessão Kick pertence a outro titular.",
        "#menu_exit" => "Ação de sair ausente ou múltipla no menu.",
        "#profile_link" => "Link da própria conta ausente ou múltiplo.",
        "#profile_path" => "Link da própria conta fora do formato esperado.",
        "#summary" => "Resumo de pontos ausente ou múltiplo.",
        "#button_missing" => "Botão de pontos ausente.",
        "#value_missing" => "Indicador de saldo ausente.",
        "#twitch_hidden" => "O chat da Twitch ocultou o valor do saldo.",
        "#twitch_compact" => "A Twitch abreviou o saldo neste canal.",
        "#ambiguous" => "Controles ou indicadores de saldo múltiplos.",
        "#format" => "O indicador e o título não concordam.",
        "#scope" => "Página do chat fora da origem ou rota esperada.",
        "#read_failed" => "A leitura do documento não retornou texto.",
        "#invalid_number" => "O indicador não retornou saldo numérico exato.",
        "#detected" => "Indicador de saldo válido no documento atual.",
        "#twitch_signin" => "A Twitch exibe a opção de entrar.",
        "#channel_playing" => "Perfil confirmado na sessão do vídeo e do chat. Quadros avançando e controle da conta presente.",
        "#channel_unknown" => "Quadros avançando. Controle da conta indisponível no canal.",
        "#channel_paused" => "O vídeo do canal está pausado.",
        "#channel_waiting" => "Aguardando avanço dos quadros no canal.",
        _ => return,
    };
    if let Some(dir) = dir && seen.borrow_mut().insert(message) {
        crate::chrome_activity::emit(dir, None, "info", event, message);
    }
}

#[cfg(all(feature = "lives-media", feature = "dev-logs"))]
fn twitch_menu_structure(sample: &serde_json::Value) -> Option<(&'static str, String)> {
    if sample.get("scope")?.as_str()? != "official-origin" {
        return None;
    }
    let counts = sample.get("counts")?;
    let bucket = |key| match counts.get(key)? {
        n if n.as_u64() == Some(0) => Some("0"),
        n if n.as_u64() == Some(1) => Some("1"),
        n if n.as_str() == Some("2+") => Some("2+"),
        _ => None,
    };
    let summary = format!("controle={} perfil={} canal={} painel={} sair={} menus={}",
        bucket("toggle")?, bucket("profile")?, bucket("channel")?,
        bucket("dashboard")?, bucket("exit")?, bucket("menus")?);
    let Some(relation) = sample.get("relation") else {
        return Some(("counts", summary));
    };
    let flag = |key: &str| relation.get(key)?.as_bool().map(u8::from);
    let kind = |key: &str| {
        let value = relation.get(key)?.as_str()?;
        ["none", "body", "html", "header", "nav", "main", "section", "other"]
            .contains(&value).then_some(value)
    };
    let distance = |key: &str| match relation.get(key)? {
        n if n.is_null() => Some("-".into()),
        n if n.as_str() == Some("9+") => Some("9+".into()),
        n => n.as_u64().filter(|n| *n <= 8).map(|n| n.to_string()),
    };
    let expanded = flag("expanded")?;
    let stage = if expanded == 1 { "expanded" } else { "collapsed" };
    Some((stage, format!(
        "{summary} expandido={expanded} aria={} alvo={} contém={} rotulado={} próprio={} role_menu={} ancestral={} painel_dom={} distância_controle={} distância_painel={}",
        flag("controls_present")?, flag("controls_resolved")?, flag("controls_contains_panel")?,
        flag("labelledby_toggle")?, flag("profile_is_channel")?, flag("panel_is_menu")?,
        kind("common_kind")?, kind("panel_kind")?, distance("toggle_to_common")?, distance("panel_to_common")?,
    )))
}

#[cfg(feature = "lives-media")]
fn is_twitch_profile_document(uri: &str) -> bool {
    gtk::glib::Uri::parse(uri, gtk::glib::UriFlags::NONE).ok().is_some_and(|u|
        u.scheme() == "https" && u.host().as_deref() == Some("www.twitch.tv")
            && u.userinfo().is_none() && matches!(u.port(), -1 | 443) && u.path() == "/settings/profile")
}

#[cfg(feature = "lives-media")]
fn profile_recheck_request(uri: &str) -> Option<webkit6::URIRequest> {
    let request = webkit6::URIRequest::new(uri);
    request.http_headers()?.replace("Cache-Control", "no-cache");
    Some(request)
}

#[cfg(all(feature = "lives-media", feature = "dev-logs"))]
#[derive(Default)]
struct TwitchProfileProbeProgress { generation: Option<u64>, attempts: u8, recorded: bool }

#[cfg(all(feature = "lives-media", feature = "dev-logs"))]
impl TwitchProfileProbeProgress {
    fn next(&mut self, generation: u64) -> Option<u8> {
        if self.generation != Some(generation) { *self = Self { generation: Some(generation), ..Self::default() }; }
        if self.recorded || self.attempts >= 10 { return None }
        self.attempts += 1;
        Some(self.attempts)
    }
    fn record(&mut self, generation: u64) {
        if self.generation == Some(generation) { self.recorded = true; }
    }
}

#[cfg(all(feature = "lives-media", feature = "dev-logs"))]
fn twitch_profile_structure(sample: &serde_json::Value) -> Option<String> {
    if sample.get("scope")?.as_str()? != "profile" { return None }
    let count = |name| sample.get(name)?.as_u64().filter(|v| *v <= 2);
    Some(format!("título={} rótulos={} campos={} entrar={} explícito={} aninhado={} aria_ref={} aria_nome={} ids_ambíguos={} candidatos={} estado={}",
        count("headings")?, count("labels")?, count("inputs")?, count("signin")?, count("explicit")?, count("nested")?,
        count("labelled")?, count("aria")?, count("id_ambiguous")?, count("candidates")?, count("disabled")?))
}

#[cfg(all(feature = "lives-media", feature = "dev-logs"))]
fn record_login_diagnostic(
    dir: Option<&Path>,
    seen: &RefCell<std::collections::BTreeSet<&'static str>>,
    event: &'static str,
    message: &'static str,
) {
    if let Some(dir) = dir && seen.borrow_mut().insert(event) {
        crate::chrome_activity::emit(dir, None, "erro", event, message);
    }
}

fn balance_coin() -> gtk::DrawingArea {
    let coin = gtk::DrawingArea::new();
    coin.set_content_width(10);
    coin.set_content_height(10);
    coin.set_valign(gtk::Align::Center);
    coin.add_css_class("lives-balance-value");
    coin.set_draw_func(|widget, cr, _, _| {
        let color = widget.color();
        cr.set_source_rgb(color.red().into(), color.green().into(), color.blue().into());
        for (x, y, w, h) in [(2., 0., 6., 2.), (0., 2., 10., 1.), (0., 3., 4., 4.),
            (6., 3., 4., 4.), (0., 7., 10., 1.), (2., 8., 6., 2.)] {
            cr.rectangle(x, y, w, h);
        }
        let _ = cr.fill();
    });
    coin
}

#[cfg(test)]
fn balance_strip(points: Option<u64>) -> gtk::Overlay {
    balance_strip_state(points).root
}

#[derive(Clone)]
struct BalanceStrip {
    root: gtk::Overlay,
    coin: gtk::DrawingArea,
    value: gtk::Label,
}

impl BalanceStrip {
    fn show(&self, points: Option<u64>) {
        self.coin.set_visible(points.is_some());
        self.value.set_tooltip_text(points.is_none().then_some("Saldo indisponível"));
        if let Some(points) = points {
            self.value.set_css_classes(&["lives-balance-value"]);
            self.value.set_label(&format!("{} pts", grouped_digits(points)));
        } else {
            self.value.set_css_classes(&["lives-balance-caption"]);
            self.value.set_label("—");
        }
    }
}

fn balance_strip_state(points: Option<u64>) -> BalanceStrip {
    let strip = gtk::Overlay::new();
    let plate = gtk::DrawingArea::new();
    plate.set_content_height(17);
    plate.set_draw_func(|_, cr, w, h| {
        let (w, h) = (f64::from(w), f64::from(h));
        cr.set_source_rgb(0.212, 0.247, 0.239);
        cr.move_to(0.0, 3.0);
        for (x, y) in [
            (6.0, 0.0), (w - 6.0, 0.0), (w, 3.0), (w, h - 3.0),
            (w - 6.0, h), (6.0, h), (0.0, h - 3.0),
        ] {
            cr.line_to(x, y);
        }
        cr.close_path();
        let _ = cr.fill();
    });
    strip.set_child(Some(&plate));
    let caption = gtk::Box::new(gtk::Orientation::Horizontal, 10);
    caption.set_halign(gtk::Align::Center);
    caption.set_valign(gtk::Align::Center);
    let title = label("Saldo", "lives-balance-caption");
    caption.append(&title);
    let reading = gtk::Box::new(gtk::Orientation::Horizontal, 3);
    let coin = balance_coin();
    let value = label("", "lives-balance-caption");
    reading.append(&coin);
    reading.append(&value);
    caption.append(&reading);
    strip.add_overlay(&caption);
    let row = BalanceStrip { root: strip, coin, value };
    row.show(points);
    row
}

fn video_action_glyph(chest: bool, button: &gtk::Button) -> gtk::DrawingArea {
    let icon = gtk::DrawingArea::new();
    icon.set_content_width(17);
    icon.set_content_height(17);
    icon.set_halign(gtk::Align::Center);
    icon.set_valign(gtk::Align::Center);
    let button = button.downgrade();
    icon.set_draw_func(move |widget, cr, _, _| {
        let color = widget.color();
        cr.set_source_rgb(color.red().into(), color.green().into(), color.blue().into());
        cr.scale(17.0 / 20.0, 17.0 / 20.0);
        cr.set_line_width(1.6);
        cr.set_line_join(gtk::cairo::LineJoin::Round);
        cr.set_line_cap(gtk::cairo::LineCap::Round);
        if chest {
            cr.move_to(3.0, 8.0);
            for (x, y) in [(3., 5.), (6., 3.), (14., 3.), (17., 5.), (17., 8.)] {
                cr.line_to(x, y);
            }
            cr.rectangle(3.0, 8.0, 14.0, 8.0);
            cr.move_to(3.0, 11.0);
            cr.line_to(17.0, 11.0);
            cr.rectangle(9.0, 10.0, 2.0, 3.0);
        } else if button.upgrade().is_some_and(|b| b.has_css_class("video-hidden")) {
            cr.move_to(7.0, 4.0);
            cr.line_to(16.0, 10.0);
            cr.line_to(7.0, 16.0);
            cr.close_path();
        } else {
            cr.move_to(8.5, 5.5);
            for (x, y) in [(12.5, 5.5), (12.5, 8.5), (17., 6.), (17., 14.), (13.5, 12.)] {
                cr.line_to(x, y);
            }
            cr.move_to(12.5, 13.5);
            for (x, y) in [(3.5, 13.5), (3.5, 5.5), (4.5, 5.5)] {
                cr.line_to(x, y);
            }
            cr.move_to(2.0, 2.5);
            cr.line_to(18.0, 17.5);
        }
        let _ = cr.stroke();
    });
    icon
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum EmptyPanel {
    Channels,
    Video,
    Chat,
}

struct EmptySlot {
    root: gtk::Overlay,
    title: gtk::Label,
    hint: gtk::Label,
}

impl EmptySlot {
    fn new(panel: EmptyPanel, title: &str, hint: &str) -> Self {
        let root = gtk::Overlay::new();
        root.add_css_class("lives-empty");
        root.set_vexpand(true);
        let corners = gtk::DrawingArea::new();
        corners.set_can_target(false);
        corners.set_draw_func(move |_, cr, width, height| {
            let (w, h) = (f64::from(width), f64::from(height));
            let (x, y) = if panel == EmptyPanel::Video {
                (w * 0.14, h * 0.14)
            } else {
                (8.0, 8.0)
            };
            if w < 2.0 * x + 24.0 || h < 2.0 * y + 24.0 {
                return;
            }
            cr.set_source_rgb(0.349, 0.388, 0.420);
            cr.set_line_width(1.0);
            for (cx, cy, dx, dy) in [
                (x, y, 1.0, 1.0),
                (w - x, y, -1.0, 1.0),
                (x, h - y, 1.0, -1.0),
                (w - x, h - y, -1.0, -1.0),
            ] {
                let (cx, cy) = (cx.floor() + 0.5, cy.floor() + 0.5);
                cr.move_to(cx + dx * 11.0, cy);
                cr.line_to(cx, cy);
                cr.line_to(cx, cy + dy * 11.0);
            }
            let _ = cr.stroke();
        });
        root.set_child(Some(&corners));
        let block = gtk::Box::new(gtk::Orientation::Vertical, 5);
        block.set_valign(gtk::Align::Center);
        block.set_halign(gtk::Align::Fill);
        block.set_margin_start(14);
        block.set_margin_end(14);
        let mask = match panel {
            EmptyPanel::Channels => [
                "#.....#", ".#...#.", "#.#.#.#", ".##.##.", "...#...", "...#...", "..###..",
            ],
            EmptyPanel::Video => [
                "#######", "#.#...#", "#.##..#", "#.###.#", "#.##..#", "#.#...#", "#######",
            ],
            EmptyPanel::Chat => [
                "#######", "#.....#", "#.#.#.#", "#.....#", "######.", ".#.#...", ".##....",
            ],
        };
        let icon = gtk::DrawingArea::new();
        if panel == EmptyPanel::Video {
            icon.add_css_class("lives-empty-video-icon");
        } else {
            icon.set_content_width(21);
            icon.set_content_height(21);
        }
        icon.set_halign(gtk::Align::Center);
        icon.set_draw_func(move |_, cr, width, height| {
            let pixel = width.min(height) / 7;
            if panel == EmptyPanel::Chat {
                cr.set_source_rgb(0.788, 0.706, 0.878);
            } else {
                cr.set_source_rgb(0.827, 0.898, 0.671);
            }
            for (y, line) in mask.iter().enumerate() {
                for (x, ch) in line.bytes().enumerate() {
                    if ch == b'#' {
                        cr.rectangle(
                            f64::from(pixel) * x as f64,
                            f64::from(pixel) * y as f64,
                            f64::from(pixel),
                            f64::from(pixel),
                        );
                    }
                }
            }
            let _ = cr.fill();
        });
        block.append(&icon);
        let title = label(title, "lives-empty-title");
        let hint = label(hint, "lives-empty-hint");
        if panel == EmptyPanel::Video {
            title.add_css_class("video");
        }
        for text in [&title, &hint] {
            text.set_wrap(true);
            text.set_justify(gtk::Justification::Center);
            text.set_xalign(0.5);
            block.append(text);
        }
        root.add_overlay(&block);
        Self { root, title, hint }
    }

    fn set(&self, title: &str, hint: &str) {
        self.title.set_text(title);
        self.hint.set_text(hint);
    }
}

fn checklist() -> gtk::Box {
    let row = gtk::Box::new(gtk::Orientation::Horizontal, 5);
    row.set_homogeneous(true);
    row.add_css_class("lives-checklist");
    for (index, (title, text, number)) in [
        ("Checklist de bônus", "Da live ao bônus.", ""),
        ("Conecte", "Entre na Twitch ou na Kick.", "01"),
        ("Assista", "Abra a live no canal oficial.", "02"),
        ("Resgate", "Use os pontos no canal.", "03"),
    ]
    .into_iter()
    .enumerate()
    {
        let card = gtk::Overlay::new();
        card.add_css_class("lives-check-card");
        let stamp_data = [
            include_bytes!("../runtime/lives/check-0.svg").as_slice(),
            include_bytes!("../runtime/lives/check-1.svg").as_slice(),
            include_bytes!("../runtime/lives/check-2.svg").as_slice(),
            include_bytes!("../runtime/lives/check-3.svg").as_slice(),
        ][index];
        let stamp = gtk::gdk_pixbuf::Pixbuf::from_read(std::io::Cursor::new(stamp_data)).ok();
        let plate = gtk::DrawingArea::new();
        plate.set_content_height(74);
        plate.add_css_class("lives-check-plate");
        plate.set_draw_func(move |widget, cr, width, height| {
            use gtk::gdk::prelude::GdkCairoContextExt;
            let Some(card) = widget.parent() else { return };
            let twitch = card.has_css_class("twitch");
            let (w, h) = (f64::from(width), f64::from(height));
            cr.move_to(0.0, 0.0);
            if twitch {
                cr.line_to(w - 14.0, 0.0);
                cr.line_to(w, 14.0);
            } else {
                cr.line_to(w, 0.0);
            }
            cr.line_to(w, h - 14.0);
            cr.line_to(w - 14.0, h);
            cr.line_to(14.0, h);
            cr.line_to(0.0, h - 14.0);
            cr.close_path();
            cr.set_source_color(&widget.color());
            let _ = cr.fill_preserve();
            let Some(stamp) = &stamp else { return };
            if !twitch {
                cr.new_path();
                cr.rectangle(0.0, 0.0, w, h);
            }
            cr.clip();
            let (size, x, y) = if !twitch {
                let size = (w * 0.40).clamp(74.0, 110.0);
                (size, w - size * 0.74, -size * 0.30)
            } else if index == 0 {
                let size = if width < 220 { 36.0 } else { 64.0 };
                (size, w - size - 8.0, h - size - 5.0)
            } else if width >= 276 {
                // Reserve 172 px for the caption and 72 px for the step.
                let size = (w - 244.0).min(64.0);
                (size, w - size - 72.0, (h - size) / 2.0)
            } else {
                (24.0, w - 48.0, 1.0)
            };
            cr.translate(x, y);
            cr.scale(
                size / f64::from(stamp.width()),
                size / f64::from(stamp.height()),
            );
            cr.set_source_pixbuf(stamp, 0.0, 0.0);
            let mask = cr.source();
            mask.set_filter(gtk::cairo::Filter::Nearest);
            let highlight = gtk::StateFlags::PRELIGHT | gtk::StateFlags::FOCUS_VISIBLE;
            if twitch && card.state_flags().intersects(highlight) {
                cr.set_source_color(&card.color());
                let _ = cr.mask(&mask);
            } else {
                let _ = cr.paint_with_alpha(0.17);
            }
        });
        card.set_child(Some(&plate));
        let heading = label(title, "lives-check-title");
        heading.set_halign(gtk::Align::Start);
        heading.set_valign(gtk::Align::Start);
        heading.set_ellipsize(gtk::pango::EllipsizeMode::End);
        heading.set_margin_start(13);
        heading.set_margin_end(13);
        heading.set_margin_top(8);
        card.add_overlay(&heading);
        let description = label(text, "lives-caption");
        description.set_wrap(true);
        description.set_lines(2);
        description.set_ellipsize(gtk::pango::EllipsizeMode::End);
        description.set_margin_start(13);
        if index == 0 {
            description.set_margin_end(12);
        }
        description.set_valign(gtk::Align::Start);
        description.set_margin_top(38);
        card.add_overlay(&description);
        if !number.is_empty() {
            let number = label(number, "lives-step");
            number.set_halign(gtk::Align::End);
            number.set_valign(gtk::Align::End);
            number.set_margin_end(12);
            number.set_margin_bottom(5);
            card.add_overlay(&number);
        }
        row.append(&card);
    }
    // The preceding Twitch dashboard is hidden when the filter switches to Kick.
    row.connect_parent_notify(|row| {
        let Some(dashboard) = row
            .prev_sibling()
            .filter(|w| w.has_css_class("tw-dashboard"))
        else {
            return;
        };
        let weak = row.downgrade();
        let sync = move |dashboard: &gtk::Widget| {
            let Some(row) = weak.upgrade() else { return };
            let twitch = dashboard.get_visible();
            let mut child = row.first_child();
            while let Some(card) = child {
                card.set_focusable(twitch);
                if twitch {
                    card.add_css_class("twitch");
                } else {
                    card.remove_css_class("twitch");
                }
                if let Some(plate) = card.first_child() {
                    plate.queue_draw();
                }
                child = card.next_sibling();
            }
        };
        sync(&dashboard);
        dashboard.connect_visible_notify(sync);
    });
    row
}

type OpenOfficial = dyn Fn(u8, String, &ErrorToast);

#[cfg(feature = "lives-media")]
#[derive(Clone)]
struct PendingAutomaticPause {
    account: u8,
    channel: Channel,
    view: webkit6::WebView,
    monitor: Rc<RefCell<TwitchMonitor>>,
    navigation: u64,
    id: u64,
    deadline: std::time::Instant,
    checking: bool,
}

#[cfg(all(feature = "lives-media", feature = "dev-logs"))]
struct ChannelPilot {
    account: u8,
    channel: Channel,
    session: webkit6::NetworkSession,
    view: webkit6::WebView,
    ticket: u64,
    rects: [i32; 10],
    origin: (i32, i32),
    uri: String,
    navigation: Rc<Cell<u64>>,
    accepted: Option<u64>,
    separate_chat: bool,
}

#[cfg(feature = "lives-media")]
#[derive(Clone, Debug, PartialEq, Eq)]
struct AutoTwitchScope { account: u8, character: String, session: String, href: String, token: String }

#[cfg(feature = "lives-media")]
struct AutoTwitchProof { scope: AutoTwitchScope, session: webkit6::NetworkSession, until: std::time::Instant }

#[cfg(feature = "lives-media")]
struct VerifiedTwitch {
    owner: crate::chrome_lives_auto::TwitchOwner,
    session: webkit6::NetworkSession,
    renewal_started: bool,
    auto_until: Option<std::time::Instant>,
    until: std::time::Instant,
}

#[cfg(feature = "lives-media")]
#[derive(Clone, PartialEq, Eq)]
struct TwitchCheck { account: u8, game: Option<AutoTwitchScope> }

#[cfg(feature = "lives-media")]
struct AutoBalanceHistory {
    scope: crate::chrome_lives_auto::TwitchOwner,
    channel: Channel,
    points: u64,
    at: std::time::Instant,
}

#[cfg(feature = "lives-media")]
struct AutoTwitchWork { scope: TwitchCheck, generation: u64, session: webkit6::NetworkSession, view: webkit6::WebView }

#[cfg(feature = "lives-media")]
fn auto_twitch_scope(account: u8, status: &crate::chrome_restock::Status) -> Option<AutoTwitchScope> {
    if !(1..=4).contains(&account) || !status.connected { return None }
    let character = status.character.clone().filter(|s| !s.is_empty() && s.chars().count() <= 80 && !s.chars().any(char::is_control))?;
    let session = status.session.clone().filter(|s| !s.is_empty() && s.len() <= 128)?;
    let href = status.document_href.clone().filter(|s| s.len() <= 2048 && s.starts_with("https://pokeafk.io/") && !s.contains(['@', '\n']))?;
    let token = status.document_token.clone().filter(|s| !s.is_empty() && s.len() <= 128 && s.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-'))?;
    Some(AutoTwitchScope { account, character, session, href, token })
}

#[cfg(feature = "lives-media")]
fn profile_recheck_script() -> String {
    let source = format!(r#"(()=>{{
            if (window.top !== window || location.protocol !== 'https:' || location.hostname !== 'www.twitch.tv'
                || !['','443'].includes(location.port) || location.pathname !== '/settings/profile') return;
            let sent=false;
            const visible = node => node.getClientRects().length > 0 && getComputedStyle(node).visibility === 'visible';
            const text = node => (node.textContent ?? '').trim().replace(/\s+/g, ' ');
            const anonymous = () => {{
                const controls = [...document.querySelectorAll('[data-a-target="login-button"]')].filter(visible);
                return controls.length === 1 && controls[0].closest('header,nav,[role="banner"]')
                    && /^(log in|sign in|entrar)$/i.test((controls[0].getAttribute('aria-label') || text(controls[0])).trim())
                    && ![...document.querySelectorAll('h1,h2,h3,h4,[role="heading"],label')]
                        .some(node => visible(node) && /^(profile settings|username)$/i.test(text(node)));
            }};
            const check=()=>{{if(sent||document.readyState!=='complete')return;
                const value={};
                if(typeof value==='string'&&/^[A-Za-z0-9_]{{1,25}}$/.test(value)){{
                    sent=true; observer.disconnect(); window.webkit.messageHandlers.pokehubProfileRecheck.postMessage(value);
                }} else if (anonymous()) {{
                    sent=true; observer.disconnect(); window.webkit.messageHandlers.pokehubProfileRecheck.postMessage('#anonymous');
                }}
            }};
            const observer=new MutationObserver(check);
            observer.observe(document,{{subtree:true,childList:true,attributes:true,characterData:true}});
            addEventListener('input',check,true); addEventListener('change',check,true); check();
        }})()"#, crate::chrome_lives_media::TWITCH_PROFILE_IDENTITY);
    #[cfg(test)]
    let source = format!("globalThis.__pk_recheck_script = true;\n{source}");
    source
}

pub(crate) struct LivesPage {
    pub(crate) root: gtk::Overlay,
    pub(crate) error: ErrorToast,
    list: gtk::Box,
    tabs: [gtk::Button; 3],
    counts: [gtk::Label; 3],
    empty: EmptySlot,
    list_scroll: gtk::ScrolledWindow,
    catalog_covers: [Cover; 3],
    layout: Rc<dyn Fn(i32)>,
    #[cfg(feature = "lives-media")]
    chat_cover: Cover,
    #[cfg(feature = "lives-media")]
    single_video_cover: Cover,
    player: EmptySlot,
    #[cfg(feature = "lives-media")]
    previews: [idleterino::Preview; 2],
    #[cfg(feature = "lives-media")]
    twitch_pair: Rc<Cell<bool>>,
    #[cfg(feature = "lives-media")]
    live_videos: RefCell<std::collections::BTreeSet<(u8, String)>>,
    #[cfg(feature = "lives-media")]
    watches: RefCell<Vec<watch::Watch>>,
    chat: EmptySlot,
    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    default_chat: default_chat::DefaultChat,
    video_toggle: gtk::Button,
    #[cfg(feature = "lives-media")]
    video_resume: gtk::Button,
    login_controls: [gtk::Button; 2],
    balance_rows: RefCell<Vec<(gtk::Label, BalanceStrip)>>,
    #[cfg(feature = "lives-media")]
    chat_balance: RefCell<Option<(u8, Channel, u64)>>,
    #[cfg(feature = "lives-media")]
    balance_history: RefCell<Vec<(Channel, u64, std::time::Instant)>>,
    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    points: points::Refresh,
    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    store_task: RefCell<Option<gtk::glib::JoinHandle<()>>>,
    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    program: RefCell<[program::Account; 4]>,
    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    twitch_menu: gtk::MenuButton,
    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    channel_tools: Rc<options::ChannelTools>,
    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    dashboard: dashboard::Dashboard,
    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    pub(crate) twitch_overview: crate::chrome_summary::TwitchOverview,
    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    twitch_feed: gtk::ListBox,
    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    twitch_alert_store: Cell<Option<store::Target>>,
    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    twitch_details: RefCell<BTreeMap<String, gtk::Label>>,
    #[cfg(feature = "lives-media")]
    auto_balance_history: RefCell<Vec<AutoBalanceHistory>>,
    #[cfg(feature = "lives-media")]
    balance_login_suspended: Cell<[bool; 2]>,
    #[cfg(feature = "lives-media")]
    balance_resume_revision: Cell<[Option<(u8, u64)>; 2]>,
    #[cfg(feature = "lives-media")]
    chat_balance_revision: Cell<u64>,
    #[cfg(all(test, feature = "lives-media"))]
    chat_balance_test_error: Cell<bool>,
    #[cfg(all(test, feature = "lives-media"))]
    chat_balance_test_hold: Cell<bool>,
    #[cfg(all(test, feature = "lives-media"))]
    chat_balance_test_value: Cell<Option<u64>>,
    #[cfg(all(test, feature = "lives-media"))]
    chat_balance_test_delivery: RefCell<Option<Box<dyn FnOnce()>>>,
    balance_inline: Cell<bool>,
    channel_actions_width: gtk::SizeGroup,
    video_cover: gtk::Box,
    chest: gtk::Button,
    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    bonus: bonus::Queue,
    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    rewards: rewards::Queue,
    auto: gtk::ToggleButton,
    auto_state: gtk::Label,
    auto_dir: Option<PathBuf>,
    auto_scope: RefCell<Option<(String, String)>>,
    updating_auto: Cell<bool>,
    #[cfg(feature = "lives-media")]
    media: RefCell<Option<(u8, Media)>>,
    #[cfg(feature = "lives-media")]
    direct_players: RefCell<BTreeMap<(u8, String), idleterino::Owner>>,
    #[cfg(feature = "lives-media")]
    // This owns storage only; game scope and platform login validity are checked separately.
    media_sessions: RefCell<[Option<webkit6::NetworkSession>; 4]>,
    #[cfg(feature = "lives-media")]
    confirmed_twitch_sessions: RefCell<[Option<webkit6::NetworkSession>; 4]>,
    #[cfg(feature = "lives-media")]
    twitch_logged_out: Cell<[bool; 4]>,
    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    twitch_disconnecting: Cell<Option<u8>>,
    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    confirmed_kick_sessions: RefCell<[Option<(webkit6::NetworkSession, String)>; 4]>,
    #[cfg(feature = "lives-media")]
    profile_recheck: RefCell<Option<(u8, u64, webkit6::NetworkSession, webkit6::WebView)>>,
    #[cfg(feature = "lives-media")]
    profile_recheck_generation: Cell<u64>,
    #[cfg(feature = "lives-media")]
    auto_twitch_work: RefCell<Option<AutoTwitchWork>>,
    #[cfg(feature = "lives-media")]
    auto_twitch_generation: Cell<u64>,
    #[cfg(feature = "lives-media")]
    twitch_directory: [partners::Directory; 4],
    #[cfg(feature = "lives-media")]
    twitch_profiles: RefCell<[Option<VerifiedTwitch>; 4]>,
    #[cfg(feature = "lives-media")]
    twitch_profile_generation: Cell<[u64; 4]>,
    #[cfg(feature = "lives-media")]
    auto_twitch_proofs: RefCell<[Option<AutoTwitchProof>; 4]>,
    #[cfg(feature = "lives-media")]
    auto_twitch_scopes: RefCell<[Option<AutoTwitchScope>; 4]>,
    #[cfg(feature = "lives-media")]
    auto_twitch_next: RefCell<[Option<std::time::Instant>; 4]>,
    #[cfg(feature = "lives-media")]
    auto_twitch_cursor: Cell<usize>,
    #[cfg(feature = "lives-media")]
    auto_twitch_foreground_waiting: Cell<bool>,
    #[cfg(all(feature = "lives-media", test))]
    auto_twitch_starts: Cell<u32>,
    #[cfg(all(feature = "lives-media", test))]
    auto_twitch_hold: Cell<bool>,
    #[cfg(all(feature = "lives-media", test))]
    auto_twitch_delivery: RefCell<Option<Box<dyn FnOnce()>>>,
    #[cfg(all(feature = "lives-media", test))]
    profile_recheck_fixture: RefCell<[Option<String>; 4]>,
    #[cfg(all(feature = "lives-media", test))]
    profile_recheck_hold: Cell<bool>,
    #[cfg(all(feature = "lives-media", test))]
    profile_recheck_delivery: RefCell<Option<Box<dyn FnOnce()>>>,
    #[cfg(all(feature = "lives-media", test))]
    profile_test_hook: RefCell<Option<Box<dyn FnOnce()>>>,
    #[cfg(feature = "lives-media")]
    login_window: RefCell<Option<gtk::Window>>,
    #[cfg(feature = "lives-media")]
    login_surface: RefCell<Option<gtk::Window>>,
    #[cfg(feature = "lives-media")]
    login_owner: Cell<Option<(u8, Platform)>>,
    #[cfg(feature = "lives-media")]
    login_generation: Cell<u64>,
    #[cfg(feature = "lives-media")]
    loaded_channel: RefCell<Option<Channel>>,
    #[cfg(feature = "lives-media")]
    video_parking: RefCell<Option<gtk::Box>>,
    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    channel_pilot_surface: gtk::Fixed,
    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    channel_pilot_parking: RefCell<Option<gtk::Fixed>>,
    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    channel_pilot: RefCell<Option<ChannelPilot>>,
    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    channel_fallback_deferred: Cell<bool>,
    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    channel_pilot_ticket: Cell<u64>,
    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    channel_pilot_stable: Cell<Option<([i32; 10], i32, i32)>>,
    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    channel_pilot_stable_count: Cell<u8>,
    #[cfg(all(test, feature = "lives-media", feature = "dev-logs"))]
    channel_pilot_hold: Cell<bool>,
    #[cfg(all(test, feature = "lives-media", feature = "dev-logs"))]
    channel_pilot_delivery: RefCell<Option<Box<dyn FnOnce()>>>,
    #[cfg(all(test, feature = "lives-media", feature = "dev-logs"))]
    fixture_channel_pilot_load_starts: Cell<u32>,
    #[cfg(feature = "lives-media")]
    auto_video_parking: RefCell<Option<gtk::Overlay>>,
    #[cfg(feature = "lives-media")]
    auto_manual_admission: RefCell<Option<Box<dyn Fn(u8, bool, &str) -> Result<(), String>>>>,
    #[cfg(all(test, feature = "lives-media"))]
    fixture_media_loads: Cell<(u32, u32)>,
    #[cfg(feature = "lives-media")]
    video_crash_retried: Cell<bool>,
    #[cfg(feature = "lives-media")]
    video_recovery_revision: Cell<u64>,
    #[cfg(feature = "lives-media")]
    selection_resume_timer: RefCell<Option<gtk::glib::SourceId>>,
    #[cfg(feature = "lives-media")]
    manual_video_revision: Cell<Option<u64>>,
    #[cfg(feature = "lives-media")]
    pending_automatic_pause: RefCell<Option<PendingAutomaticPause>>,
    #[cfg(feature = "lives-media")]
    automatic_pause_serial: Cell<u64>,
    #[cfg(feature = "lives-media")]
    twitch_monitor: RefCell<Option<(webkit6::WebView, Rc<RefCell<TwitchMonitor>>)>>,
    #[cfg(feature = "lives-media")]
    media_dir: RefCell<Option<std::path::PathBuf>>,
    #[cfg(feature = "lives-media")]
    composer: gtk::Box,
    input: gtk::Entry,
    account: Rc<Cell<u8>>,
    open_official: Rc<OpenOfficial>,
    shown_account: Cell<u8>,
    catalog: RefCell<Vec<Channel>>,
    display_catalog: RefCell<Vec<Channel>>,
    stale_catalog: RefCell<[Option<Vec<Channel>>; 2]>,
    viewers: RefCell<BTreeMap<String, u32>>,
    manual: RefCell<[Vec<Channel>; 4]>,
    selected: RefCell<Option<Channel>>,
    saved_selection: RefCell<[Option<Channel>; 4]>,
    filter: Cell<Option<Platform>>,
    expanded: [Cell<bool>; 2],
    complete: Cell<bool>,
    selection_buttons: RefCell<Vec<(Channel, gtk::Button)>>,
    #[cfg(test)]
    fixture_list_builds: Cell<u32>,
    audience_rows: RefCell<Vec<(Channel, gtk::Box, gtk::Label, Option<gtk::Button>)>>,
}

impl LivesPage {
    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    fn cancel_channel_pilot(&self) {
        self.remove_channel_pilot(true);
    }

    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    fn remove_channel_pilot(&self, restore_fallback: bool) {
        self.channel_pilot_ticket.set(self.channel_pilot_ticket.get().wrapping_add(1));
        let owner = self.channel_pilot.borrow_mut().take();
        if let Some(owner) = owner {
            self.channel_pilot_stable_count.set(2);
            if self.video_cover.parent().as_ref() == Some(self.channel_pilot_surface.upcast_ref()) {
                self.restore_video_cover();
            }
            self.channel_pilot_surface.set_can_target(false);
            owner.view.stop_loading();
            if let Some(parent) = owner.view.parent().and_downcast::<gtk::Fixed>() {
                parent.remove(&owner.view);
            }
            // stop_loading alone leaves the old document and its pending play callbacks alive.
            if owner.channel.platform == Platform::Twitch {
                owner.view.load_uri("about:blank");
            }
            if owner.separate_chat
                && let Some((_, media)) = self.media.borrow().as_ref().filter(|(account, _)| *account == owner.account)
                && media.chat.parent().as_ref() == Some(self.channel_pilot_surface.upcast_ref())
            {
                self.channel_pilot_surface.remove(&media.chat);
                media.chat.set_size_request(-1, -1);
                self.chat.root.add_overlay(&media.chat);
            }
            let had_published = owner.accepted.is_some() || (!cfg!(test) && owner.channel.platform == Platform::Kick);
            if restore_fallback && (had_published || self.channel_fallback_deferred.get()) {
                self.invalidate_chat_balance();
                let current = owner.account == self.account.get() && owner.account == self.shown_account.get()
                    && self.selected.borrow().as_ref() == Some(&owner.channel)
                    && self.loaded_channel.borrow().as_ref() == Some(&owner.channel);
                if let Some((_, media)) = self.media.borrow().as_ref().filter(|(account, _)| current && *account == owner.account) {
                    media.player.set_visible(true);
                    media.chat.set_visible(true);
                    if self.channel_fallback_deferred.replace(false) {
                        self.load_selected_video(media, &owner.channel);
                    } else {
                        #[cfg(not(test))]
                        self.load_selected_video(media, &owner.channel);
                    }
                }
            }
        }
    }

    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    fn show_separate_channel_chat(&self, ticket: u64, view: &webkit6::WebView, rects: [i32; 10]) -> bool {
        let parked = !self.root.is_mapped()
            && self.channel_pilot_parking.borrow().as_ref().is_some_and(|stage| {
                stage.is_mapped() && view.parent().as_ref() == Some(stage.upcast_ref())
            })
            && self.published_channel();
        if !parked && !self.channel_pilot_current(ticket, view, rects) { return false }
        let (account, x, y) = {
            let owner = self.channel_pilot.borrow();
            let Some(owner) = owner.as_ref().filter(|owner| owner.ticket == ticket
                && owner.view == *view && owner.rects == rects && owner.channel.platform == Platform::Twitch
                && owner.accepted == Some(owner.navigation.get()) && view.uri().as_deref() == Some(owner.uri.as_str())) else { return false };
            if owner.separate_chat { return true }
            (owner.account, owner.origin.0, owner.origin.1)
        };
        let chat = self.media.borrow().as_ref().filter(|(owner, media)| *owner == account
            && media.chat.parent().as_ref() == Some(self.chat.root.upcast_ref())
            && media.chat.network_session() == view.network_session()).map(|(_, media)| media.chat.clone());
        let Some(chat) = chat else { return false };
        self.channel_pilot.borrow_mut().as_mut().unwrap().separate_chat = true;
        self.invalidate_chat_balance();
        let [_, _, _, _, _, _, chat_x, chat_y, chat_w, chat_h] = rects;
        self.chat.root.remove_overlay(&chat);
        chat.set_size_request(chat_w, chat_h);
        self.channel_pilot_surface.put(&chat, (x + chat_x).into(), (y + chat_y).into());
        chat.set_visible(true);
        chat.queue_resize();
        self.channel_pilot_surface.queue_resize();
        self.resume_balance_after_chat_load(account, &chat);
        true
    }

    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    fn start_deferred_channel_fallback(&self) {
        if !self.channel_fallback_deferred.get() { return }
        let selected = self.selected.borrow();
        let Some(channel) = selected.as_ref().filter(|channel| {
            self.loaded_channel.borrow().as_ref() == Some(*channel)
        }) else { return };
        let media = self.media.borrow();
        let Some((_, media)) = media.as_ref().filter(|(owner, _)| {
            *owner == self.account.get() && *owner == self.shown_account.get()
        }) else { return };
        self.channel_fallback_deferred.set(false);
        media.player.set_visible(true);
        self.load_selected_video(media, channel);
    }

    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    fn channel_pilot_rects(&self) -> Option<([i32; 10], i32, i32)> {
        let v = self.player.root.compute_bounds(&self.channel_pilot_surface)?;
        let c = self.chat.root.compute_bounds(&self.channel_pilot_surface)?;
        let (vx, vy, vw, vh) = (v.x().round() as i32, v.y().round() as i32, v.width().round() as i32, v.height().round() as i32);
        let (cx, cy, cw, ch) = (c.x().round() as i32, c.y().round() as i32, c.width().round() as i32, c.height().round() as i32);
        if vw <= 0 || vh <= 0 || cw <= 0 || ch <= 0 { return None }
        let (x, y) = (vx.min(cx), vy.min(cy));
        let (w, h) = ((vx + vw).max(cx + cw) - x, (vy + vh).max(cy + ch) - y);
        Some(([w, h, vx-x, vy-y, vw, vh, cx-x, cy-y, cw, ch], x, y))
    }

    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    fn channel_pilot_current(&self, ticket: u64, view: &webkit6::WebView, rects: [i32; 10]) -> bool {
        let pilot = self.channel_pilot.borrow();
        pilot.as_ref().is_some_and(|p| p.ticket == ticket && p.view == *view
            && p.rects == rects && self.channel_pilot_rects().is_some_and(|(r, x, y)| r == rects && (x,y) == p.origin)
            && self.root.is_mapped()
            && (!self.video_cover.is_visible() || p.accepted == Some(p.navigation.get()))
            && self.account.get() == p.account && self.shown_account.get() == p.account
            && self.selected.borrow().as_ref() == Some(&p.channel)
            && self.loaded_channel.borrow().as_ref() == Some(&p.channel)
            && self.media_sessions.borrow().get(usize::from(p.account.saturating_sub(1))).and_then(Option::as_ref) == Some(&p.session)
            && view.network_session().as_ref() == Some(&p.session))
    }

    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    fn published_channel(&self) -> bool {
        self.channel_pilot.borrow().as_ref().is_some_and(|owner| {
            owner.accepted == Some(owner.navigation.get())
                && owner.account == self.account.get() && owner.account == self.shown_account.get()
                && self.selected.borrow().as_ref() == Some(&owner.channel)
                && self.loaded_channel.borrow().as_ref() == Some(&owner.channel)
                && owner.view.uri().as_deref() == Some(owner.uri.as_str())
                && self.media_sessions.borrow().get(usize::from(owner.account.saturating_sub(1)))
                    .and_then(Option::as_ref) == Some(&owner.session)
                && owner.view.network_session().as_ref() == Some(&owner.session)
        })
    }

    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    fn channel_pilot_can_load(&self, account: u8, channel: &Channel) -> bool {
        let platform = channel.platform;
        if self.login_owner.get() == Some((account, platform)) { return false }
        let index = platform.index();
        !self.balance_login_suspended.get()[index]
            || self.balance_resume_revision.get()[index].is_some_and(|(owner, _)| owner == account)
    }

    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    fn tick_channel_pilot(self: &Rc<Self>) {
        if !Platform::ALL.into_iter().any(channel_pilot_enabled) { return }
        if !self.root.is_mapped() && self.published_channel() { return }
        let selected = self.selected.borrow().clone();
        if self.video_cover.is_visible() && self.video_cover.parent().as_ref() == Some(self.channel_pilot_surface.upcast_ref())
            && self.published_channel()
            && (!self.root.is_mapped() || self.channel_pilot.borrow().as_ref().is_some_and(|pilot| {
                self.channel_pilot_rects() == Some((pilot.rects, pilot.origin.0, pilot.origin.1))
            }))
        {
            return;
        }
        if !self.root.is_mapped() || self.video_cover.is_visible() || self.account.get()!=self.shown_account.get()
            || !selected.as_ref().is_some_and(|c| channel_pilot_enabled(c.platform)
                && self.channel_pilot_can_load(self.account.get(), c)
                && self.loaded_channel.borrow().as_ref()==Some(c)) {
            self.channel_pilot_stable.set(None);
            self.channel_pilot_stable_count.set(0);
            if self.channel_pilot.borrow().is_some() && (self.root.is_mapped() || !self.published_channel()) {
                self.cancel_channel_pilot();
            }
            return;
        }
        if self.channel_pilot_stable_count.get() == u8::MAX { return }
        let geometry=self.channel_pilot_rects();
        if self.published_channel() && self.channel_pilot.borrow().as_ref().is_some_and(|pilot| {
            geometry == Some((pilot.rects, pilot.origin.0, pilot.origin.1))
        }) { return }
        if geometry.is_none() {
            self.channel_pilot_stable.set(None);
            self.channel_pilot_stable_count.set(0);
            if self.channel_pilot.borrow().is_some() { self.cancel_channel_pilot(); }
            return;
        }
        if geometry != self.channel_pilot_stable.get() {
            self.channel_pilot_stable.set(geometry);
            self.channel_pilot_stable_count.set(1);
            if self.channel_pilot.borrow().is_some() { self.cancel_channel_pilot(); }
            return;
        }
        let count=self.channel_pilot_stable_count.get().saturating_add(1).min(4);
        self.channel_pilot_stable_count.set(count);
        if count == 3 { self.reconcile_channel_pilot(selected.as_ref()); }
    }

    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    fn reconcile_channel_pilot(self: &Rc<Self>, selected: Option<&Channel>) {
        let account = self.account.get();
        let channel = selected.filter(|c| channel_pilot_enabled(c.platform) && self.channel_pilot_can_load(account, c)
            && (!uses_official_first(c.platform) || self.channel_fallback_deferred.get())
            && self.root.is_mapped() && !self.video_cover.is_visible()
            && account == self.shown_account.get()
            && self.loaded_channel.borrow().as_ref() == Some(*c));
        let Some(channel) = channel else { self.cancel_channel_pilot(); return };
        let Some((rects, x, y)) = self.channel_pilot_rects() else {
            self.cancel_channel_pilot();
            self.start_deferred_channel_fallback();
            return;
        };
        let script = match channel.platform {
            Platform::Kick => kick_visible_script(channel, rects),
            Platform::Twitch => crate::chrome_lives_media::twitch_channel_fit(&channel.name, rects),
        };
        let Some(script) = script else {
            self.cancel_channel_pilot();
            self.channel_pilot_stable_count.set(u8::MAX);
            self.start_deferred_channel_fallback();
            return;
        };
        #[cfg(test)]
        let direct_fit = std::env::var_os("FIXTURE_TWITCH_READY").is_none();
        #[cfg(not(test))]
        let direct_fit = false;
        let channel_platform = channel.platform;
        let kick_preview = !cfg!(test) && channel_platform == Platform::Kick;
        // Keep the provider's controls reachable while waiting for real frames and chat.
        let interactive_preview = kick_preview || (channel_platform == Platform::Twitch
            && !direct_fit && self.channel_fallback_deferred.get());
        let log_tag = if kick_preview { "LIVES_KICK_NATIVE" } else { "LIVES_TWITCH_NATIVE" };
        if self.channel_pilot.borrow().as_ref().is_some_and(|p| p.account == account && p.channel == *channel && p.rects == rects) { return }
        self.cancel_channel_pilot();
        let session = self.media_sessions.borrow().get(usize::from(account.saturating_sub(1))).and_then(Option::as_ref).cloned();
        let Some(session) = session else {
            self.start_deferred_channel_fallback();
            return;
        };
        let view = Media::new_view(&session);
        const WORLD: &str = "pokehub-channel-fit";
        const HANDLER: &str = "pokehubChannelFit";
        let Some(manager) = view.user_content_manager().filter(|manager| manager.register_script_message_handler(HANDLER, Some(WORLD))) else {
            self.start_deferred_channel_fallback();
            return;
        };
        if kick_preview {
            let key_probe = webkit6::UserScript::for_world(
                r#"addEventListener('keydown', event => {
                    if (!event.isTrusted || event.key.toLowerCase() !== 't') return;
                    const stage = !document.hasFocus() ? 'unfocused-theater-key' :
                        event.target?.closest?.('input,textarea,[contenteditable=true]') ? 'editing-theater-key' :
                        'trusted-theater-key';
                    window.webkit.messageHandlers.pokehubChannelFit.postMessage(stage);
                }, true)"#,
                webkit6::UserContentInjectedFrames::TopFrame,
                webkit6::UserScriptInjectionTime::Start,
                WORLD,
                &[],
                &[],
            );
            manager.add_script(&key_probe);
        }
        view.set_opacity(0.0);
        view.set_can_target(false);
        view.set_can_focus(false);
        view.set_size_request(rects[0], rects[1]);
        if !cfg!(test) {
            view.set_zoom_level(if rects[0] <= 720 { 0.64 } else { 0.90 });
        }
        self.channel_pilot_surface.put(&view, x.into(), y.into());
        if interactive_preview {
            self.invalidate_chat_balance();
            if let Some((_, media)) = self.media.borrow().as_ref() {
                media.player.set_visible(false);
                if !self.channel_fallback_deferred.get() { media.player.load_uri("about:blank"); }
                media.chat.set_visible(false);
            }
            self.channel_pilot_surface.set_can_target(true);
            view.set_opacity(1.0);
            view.set_can_target(true);
            view.set_can_focus(true);
        }
        let ticket = self.channel_pilot_ticket.get();
        let nav = Rc::new(Cell::new(0u64));
        view.connect_uri_notify({
            let nav = nav.clone();
            move |_| nav.set(nav.get().wrapping_add(1))
        });
        manager.connect_script_message_received(Some(HANDLER), {
            let weak_page = Rc::downgrade(self);
            let weak_view = view.downgrade();
            let nav = nav.clone();
            let statuses = RefCell::new(std::collections::BTreeSet::new());
            move |_, value| {
                if !value.is_string() { return }
                let signal = value.to_str();
                if channel_platform == Platform::Twitch && signal.starts_with("#channel_") {
                    if let (Some(page), Some(view)) = (weak_page.upgrade(), weak_view.upgrade())
                        && page.channel_pilot.borrow().as_ref().is_some_and(|p| p.ticket == ticket && p.view == view
                            && !p.separate_chat && p.accepted == Some(nav.get()))
                        && page.published_channel() && page.confirmed_twitch_chat_session(account, &view)
                        && !page.balance_login_suspended.get()[Platform::Twitch.index()]
                        && page.chat_balance.borrow().as_ref().is_some_and(|(owner, _, _)| *owner == account)
                    {
                        record_site_check(page.media_dir.borrow().as_deref(), &statuses, "lives.twitch.canal", &signal);
                    }
                    return;
                }
                if signal.as_str() == "applied-separate-chat" && channel_platform == Platform::Twitch {
                    if let (Some(page), Some(view)) = (weak_page.upgrade(), weak_view.upgrade()) {
                        if !page.show_separate_channel_chat(ticket, &view, rects)
                            && page.channel_pilot.borrow().as_ref().is_some_and(|pilot| pilot.ticket == ticket
                                && pilot.view == view && pilot.accepted.is_some())
                        {
                            page.cancel_channel_pilot();
                            page.channel_pilot_stable_count.set(u8::MAX);
                        }
                    }
                    return;
                }
                if signal.as_str() != "revoked" {
                    if kick_preview {
                        if matches!(signal.as_str(), "trusted-theater-key" | "theater-active" | "unfocused-theater-key" | "editing-theater-key"
                            | "fit-frame" | "fit-chat" | "fit-input" | "fit-progress") {
                            eprintln!("LIVES_KICK_NATIVE {signal}");
                        } else if let Ok(data) = serde_json::from_str::<serde_json::Value>(&signal)
                            && let Some(boxes) = data.get("boxes").and_then(|v| v.as_array())
                            && boxes.len() == 3
                        {
                            let box_value = |b: &serde_json::Value| {
                                let b = b.as_array().filter(|b| b.len() == 4)?;
                                let [x,y,w,h] = b.as_slice() else { return None };
                                let numbers = [x.as_i64()?,y.as_i64()?,w.as_i64()?,h.as_i64()?];
                                numbers.iter().all(|n| (-9999..=9999).contains(n)).then_some(numbers)
                            };
                            if let Some((expected, outer, inner)) = box_value(&boxes[0])
                                .zip(box_value(&boxes[1])).zip(box_value(&boxes[2]))
                                .map(|((a,b),c)| (a,b,c)) {
                                let targets = data.get("targets").and_then(|v| v.as_array()).filter(|targets|
                                    targets.len() == 9 && targets.iter().all(|target| matches!(target.as_str(),
                                        Some("outside" | "frame" | "player" | "chat" | "ancestor" | "other"))));
                                eprintln!("LIVES_KICK_NATIVE expected={expected:?} outer={outer:?} inner={inner:?} targets={targets:?}");
                            }
                        }
                        return;
                    }
                    {
                        let sample = serde_json::from_str::<serde_json::Value>(&signal).ok();
                        let number_array = |name: &str, length| sample.as_ref()?.get(name)?.as_array()
                            .filter(|values| values.len() == length && values.iter().all(|v| v.as_i64().is_some_and(|n| (-9999..=9999).contains(&n))));
                        let Some((viewport, video, tally)) = number_array("viewport", 2)
                            .zip(number_array("video", 4))
                            .zip(sample.as_ref().and_then(|sample| sample.get("tally")).
                                and_then(|tally| tally.as_array()).filter(|tally| tally.len() == 9 &&
                                    tally.iter().all(|n| matches!(n.as_str(), Some("outside" | "player" | "notice" | "chat" | "navigation" | "ancestor" | "other")))))
                            .map(|((viewport, video), tally)| (viewport, video, tally)) else { return };
                        eprintln!("LIVES_TWITCH_NATIVE viewport={viewport:?} video={video:?} target={tally:?}");
                    }
                    return
                }
                nav.set(nav.get().wrapping_add(1));
                let (Some(page), Some(view)) = (weak_page.upgrade(), weak_view.upgrade()) else { return };
                let published = page.channel_pilot.borrow().as_ref().is_some_and(|pilot| {
                    pilot.ticket == ticket && pilot.view == view && (interactive_preview || pilot.accepted.is_some())
                });
                if published {
                    page.cancel_channel_pilot();
                    page.channel_pilot_stable_count.set(u8::MAX);
                }
            }
        });
        view.connect_web_process_terminated({
            let weak = Rc::downgrade(self);
            move |view, _| {
                let Some(page) = weak.upgrade() else { return };
                let owner = page.channel_pilot.borrow().as_ref()
                    .filter(|pilot| pilot.ticket == ticket && pilot.view == *view)
                    .map(|pilot| (pilot.channel.platform, pilot.accepted.is_some()));
                if let Some((platform, published)) = owner {
                    if published { page.clear_platform_balance_history(platform); }
                    page.cancel_channel_pilot();
                    page.channel_pilot_stable_count.set(u8::MAX);
                }
            }
        });
        let official = channel.url();
        #[cfg(not(test))]
        let uri = official.clone();
        #[cfg(test)]
        let local = std::env::var_os("FIXTURE_KICK_PILOT").is_some() || std::env::var_os("FIXTURE_TWITCH_PILOT").is_some()
            || (channel_platform == Platform::Twitch && std::env::var_os("FIXTURE_LOCAL_LOADS").is_some());
        #[cfg(test)]
        let uri = if local { format!("http://127.0.0.1:18771/{}", channel.name) } else { official.clone() };
        #[cfg(test)]
        let script = if local {
            let (origin, _) = official.rsplit_once('/').expect("canonical channel URL");
            script.replace(origin, "http://127.0.0.1:18771")
        } else { script };
        *self.channel_pilot.borrow_mut() = Some(ChannelPilot {account, channel: channel.clone(), session, view:view.clone(), ticket, rects, origin:(x,y), uri:uri.clone(), navigation:nav.clone(), accepted:None, separate_chat:false});
        if self.channel_fallback_deferred.get() {
            let weak = Rc::downgrade(self);
            view.connect_load_failed(move |_, _, _, error| {
                if !error.matches(webkit6::NetworkError::Cancelled) {
                    let weak = weak.clone();
                    gtk::glib::idle_add_local_once(move || {
                        let Some(page) = weak.upgrade() else { return };
                        let current = page.channel_pilot.borrow().as_ref().is_some_and(|owner| owner.ticket == ticket);
                        if current {
                            page.cancel_channel_pilot();
                            page.channel_pilot_stable_count.set(u8::MAX);
                        }
                    });
                }
                true
            });
            let weak = Rc::downgrade(self);
            gtk::glib::timeout_add_local_once(std::time::Duration::from_secs(45), move || {
                let Some(page) = weak.upgrade() else { return };
                let pending = page.channel_pilot.borrow().as_ref().is_some_and(|owner| {
                    owner.ticket == ticket && owner.accepted.is_none()
                });
                if pending {
                    page.cancel_channel_pilot();
                    page.channel_pilot_stable_count.set(u8::MAX);
                }
            });
        }
        if interactive_preview {
            let weak = Rc::downgrade(self);
            let expected = uri.clone();
            let reached = Cell::new(false);
            view.connect_uri_notify(move |view| {
                if view.uri().as_deref() == Some(expected.as_str()) {
                    reached.set(true);
                    return;
                }
                if !reached.get() { return; }
                let weak = weak.clone();
                gtk::glib::idle_add_local_once(move || {
                    let Some(page) = weak.upgrade() else { return };
                    let current = page.channel_pilot.borrow().as_ref().is_some_and(|pilot| pilot.ticket == ticket);
                    if current {
                        page.cancel_channel_pilot();
                        page.channel_pilot_stable_count.set(u8::MAX);
                    }
                });
            });
        }
        view.connect_decide_policy({ let expected=uri.clone(); move |view, decision, kind| {
            if kind == webkit6::PolicyDecisionType::NewWindowAction { decision.ignore(); return true }
            if kind == webkit6::PolicyDecisionType::Response && !cfg!(test) {
                let Some(response) = decision.downcast_ref::<webkit6::ResponsePolicyDecision>() else {
                    decision.ignore(); return true;
                };
                if !response.is_main_frame_main_resource() { return false }
                if response.response().and_then(|response| response.uri()).as_deref() == Some(expected.as_str()) {
                    return false;
                }
                decision.ignore();
                return true;
            }
            if kind != webkit6::PolicyDecisionType::NavigationAction { return false }
            let dest=decision.downcast_ref::<webkit6::NavigationPolicyDecision>().and_then(|d|d.navigation_action()).and_then(|a|a.request()).and_then(|r|r.uri());
            let allowed = if view.parent().is_none() {
                channel_platform == Platform::Twitch && dest.as_deref() == Some("about:blank")
            } else {
                dest.as_deref() == Some(expected.as_str())
            };
            if allowed { false } else { decision.ignore(); true }
        }});
        let fit = if direct_fit { script } else if kick_preview {
            include_str!("kick_hub_preview.js")
                .replace("__PK_OFFICIAL_CHANNEL__", &serde_json::to_string(&official).expect("selected channel URL"))
                .replace("__PK_OFFICIAL_RECTS__", &serde_json::to_string(&rects).expect("selected channel geometry"))
        } else {
            let official = serde_json::to_string(&uri).expect("selected channel URL");
            include_str!("twitch_channel_ready.js")
                .replace("__PK_OFFICIAL_CHANNEL__", &official)
                .replace("__PK_OFFICIAL_RECTS__", &serde_json::to_string(&rects).expect("selected channel geometry"))
                .replace("__PK_FIT__", &script)
        };
        view.connect_load_changed({
            let weak=Rc::downgrade(self); let nav=nav.clone(); let expected=uri.clone();
            move |view, event| {
                if event == webkit6::LoadEvent::Started {
                    #[cfg(test)]
                    if let Some(page) = weak.upgrade().filter(|page| page.channel_pilot.borrow().as_ref()
                        .is_some_and(|pilot| pilot.ticket == ticket && pilot.view == *view)) {
                        page.fixture_channel_pilot_load_starts.set(page.fixture_channel_pilot_load_starts.get() + 1);
                    }
                    if !cfg!(test) { eprintln!("{log_tag} navigation-started"); }
                    nav.set(nav.get().wrapping_add(1)); return
                }
                if event != webkit6::LoadEvent::Finished { return }
                let Some(page)=weak.upgrade() else { return };
                if page.channel_pilot.borrow().as_ref().is_some_and(|pilot| pilot.ticket == ticket && pilot.accepted.is_some()) {
                    page.cancel_channel_pilot();
                    page.channel_pilot_stable_count.set(u8::MAX);
                    return;
                }
                if !page.channel_pilot_current(ticket, view, rects) || view.uri().as_deref() != Some(expected.as_str()) {
                    if !cfg!(test) { eprintln!("{log_tag} document-rejected"); }
                    return
                }
                if !cfg!(test) { eprintln!("{log_tag} waiting-for-media"); }
                let revision=nav.get(); let weak=weak.clone(); let captured=view.clone(); let nav=nav.clone(); let expected_delivery=expected.clone();
                let receive = move |result: Result<webkit6::javascriptcore::Value, gtk::glib::Error>| {
                    let Some(page)=weak.upgrade() else { return };
                    let outcome = result.ok().map(|value| value.to_str());
                    let separate_chat = channel_platform == Platform::Twitch && outcome.as_deref() == Some("applied-separate-chat");
                    let accepted = separate_chat || outcome.as_deref() == Some("applied");
                    let deliver = {
                        let weak = Rc::downgrade(&page);
                        move || {
                            let Some(page) = weak.upgrade() else { return };
                            let uri_matches = captured.uri().as_deref()==Some(expected_delivery.as_str());
                            #[cfg(test)]
                            let uri_matches = uri_matches || std::env::var_os("FIXTURE_KICK_URI_RED").is_some();
                            let valid = nav.get()==revision && uri_matches && page.channel_pilot_current(ticket,&captured,rects);
                            if !valid { return }
                            if !cfg!(test) || !accepted || separate_chat {
                                let stage = match outcome.as_deref() {
                                    Some(reason @ ("applied" | "applied-separate-chat" | "no-video" | "video-not-advancing" | "chat-not-ready"
                                        | "provider-notice" | "wrong-document" | "video-blocked-after-fit"
                                        | "chat-blocked-after-fit" | "unsupported-tree" | "unsupported-geometry"
                                        | "video-replaced-before-fit" | "video-paused-before-fit" | "video-replaced-after-fit"
                                        | "no-progress-or-target-after-fit" | "no-progress-after-fit"
                                        | "no-target-after-fit" | "progress-and-target-alternated"
                                        | "theater-not-selected" | "unusable-panels")) => reason,
                                    _ => "read-failed",
                                };
                                if stage == "unsupported-geometry" {
                                    eprintln!("{log_tag} {stage} rects={rects:?}");
                                } else {
                                    eprintln!("{log_tag} {stage}");
                                }
                            }
                            if !accepted {
                                page.cancel_channel_pilot();
                                page.channel_pilot_stable_count.set(u8::MAX);
                                return;
                            }
                            if let Some(pilot) = page.channel_pilot.borrow_mut().as_mut() { pilot.accepted = Some(revision); }
                            #[cfg(test)]
                            let publish = local;
                            #[cfg(not(test))]
                            let publish = true;
                            if publish {
                                page.invalidate_chat_balance();
                                if let Some((_, media)) = page.media.borrow().as_ref() {
                                    media.player.set_visible(false);
                                    #[cfg(not(test))]
                                    media.player.load_uri("about:blank");
                                    if !separate_chat { media.chat.set_visible(false); }
                                }
                                page.channel_pilot_surface.set_can_target(true);
                                captured.set_opacity(1.0);
                                captured.set_can_target(true);
                                captured.set_can_focus(true);
                                if separate_chat {
                                    if !page.show_separate_channel_chat(ticket, &captured, rects) {
                                        page.cancel_channel_pilot();
                                        page.channel_pilot_stable_count.set(u8::MAX);
                                    }
                                } else {
                                    page.resume_balance_after_chat_load(account, &captured);
                                    page.observe_chat_balance(&captured, account);
                                }
                            }
                        }
                    };
                    #[cfg(test)]
                    if page.channel_pilot_hold.get() {
                        page.channel_pilot_delivery.replace(Some(Box::new(deliver)));
                        return;
                    }
                    deliver();
                };
                if direct_fit {
                    view.evaluate_javascript(&fit, Some(WORLD), None, gtk::gio::Cancellable::NONE, receive);
                } else {
                    view.call_async_javascript_function(&fit, None, Some(WORLD), None, gtk::gio::Cancellable::NONE, receive);
                }
            }
        });
        if channel_platform == Platform::Twitch && interactive_preview {
            Media::start_twitch_channel(&view, &uri);
        }
        if self.channel_pilot_current(ticket, &view, rects) { view.load_uri(&uri); }
    }

    #[cfg(all(test, feature = "lives-media"))]
    pub(crate) fn fixture_auto_html(&self, slot: u8, html: &str) { self.profile_recheck_fixture.borrow_mut()[usize::from(slot - 1)] = Some(html.to_owned()); }
    #[cfg(all(test, feature = "lives-media"))]
    pub(crate) fn fixture_auto_hold(&self) { self.auto_twitch_hold.set(true); }
    #[cfg(all(test, feature = "lives-media"))]
    pub(crate) fn fixture_auto_held(&self) -> bool { self.auto_twitch_delivery.borrow().is_some() }
    #[cfg(all(test, feature = "lives-media"))]
    pub(crate) fn fixture_auto_deliver(&self) { let item = self.auto_twitch_delivery.borrow_mut().take(); if let Some(item) = item { item(); } }
    #[cfg(all(test, feature = "lives-media"))]
    pub(crate) fn fixture_auto_starts(&self) -> u32 { self.auto_twitch_starts.get() }
    #[cfg(all(test, feature = "lives-media"))]
    pub(crate) fn fixture_auto_work(&self) -> Option<u8> { self.auto_twitch_work.borrow().as_ref().map(|w| w.scope.account) }
    #[cfg(all(test, feature = "lives-media"))]
    pub(crate) fn fixture_auto_due(&self, slot: u8) { self.auto_twitch_next.borrow_mut()[usize::from(slot - 1)] = None; }
    #[cfg(all(test, feature = "lives-media"))]
    pub(crate) fn fixture_auto_cursor(&self, slot: u8) { self.auto_twitch_cursor.set(usize::from(slot - 1)); }
    #[cfg(all(test, feature = "lives-media"))]
    pub(crate) fn fixture_auto_session_present(&self, slot: u8) -> bool { self.media_sessions.borrow()[usize::from(slot - 1)].is_some() }
    #[cfg(all(test, feature = "lives-media"))]
    pub(crate) fn fixture_auto_mark_confirmed(&self, slot: u8) { self.confirmed_twitch_sessions.borrow_mut()[usize::from(slot - 1)] = self.media_session(slot); }
    #[cfg(all(test, feature = "lives-media"))]
    pub(crate) fn fixture_foreground_recheck_running(&self) -> bool { self.profile_recheck.borrow().is_some() }
    #[cfg(all(test, feature = "lives-media"))]
    pub(crate) fn fixture_twitch_button(&self) -> gtk::Button { self.login_controls[Platform::Twitch.index()].clone() }
    #[cfg(all(test, feature = "lives-media"))]
    pub(crate) fn fixture_auto_work_session_matches(&self) -> bool { self.auto_twitch_work.borrow().as_ref().is_some_and(|w| self.media_sessions.borrow()[usize::from(w.scope.account - 1)].as_ref() == Some(&w.session) && w.view.network_session().as_ref() == Some(&w.session)) }
    #[cfg(all(test, feature = "lives-media"))]
    pub(crate) fn fixture_auto_expire(&self, slot: u8) { if let Some(proof) = self.twitch_profiles.borrow_mut()[usize::from(slot - 1)].as_mut() { proof.until = std::time::Instant::now() - std::time::Duration::from_secs(1); } }
    #[cfg(all(test, feature = "lives-media"))]
    pub(crate) fn fixture_media_load_count(&self) -> (u32, u32) { self.fixture_media_loads.get() }
    #[cfg(all(test, feature = "lives-media"))]
    pub(crate) fn fixture_account_session(&self, slot:u8, session:webkit6::NetworkSession) {
        self.media_sessions.borrow_mut()[usize::from(slot-1)]=Some(session);
    }
    #[cfg(all(test, feature = "lives-media"))]
    pub(crate) fn fixture_session(&self, slot:u8)->Option<webkit6::NetworkSession> { self.media_session(slot) }
    #[cfg(all(test, feature = "lives-media"))]
    pub(crate) fn fixture_video_toggle(&self)->gtk::Button { self.video_toggle.clone() }
    #[cfg(all(test, feature = "lives-media"))]
    pub(crate) fn fixture_preview_mode(&self) -> ([gtk::ToggleButton; 2], [gtk::Button; 2], [gtk::Button; 2]) {
        (
            self.previews.each_ref().map(|slot| slot.mode.clone()),
            self.previews.each_ref().map(|slot| slot.photo.clone()),
            self.previews.each_ref().map(|slot| slot.official.clone()),
        )
    }
    #[cfg(all(test, feature = "lives-media"))]
    pub(crate) fn fixture_hold_chat_balance(&self) { self.chat_balance_test_hold.set(true); }
    #[cfg(all(test, feature = "lives-media"))]
    pub(crate) fn fixture_held_chat_balance(&self)->Option<u64> { if self.chat_balance_test_delivery.borrow().is_some() { self.chat_balance_test_value.get() } else { None } }
    #[cfg(all(test, feature = "lives-media"))]
    pub(crate) fn fixture_deliver_chat_balance(&self) { let pending=self.chat_balance_test_delivery.borrow_mut().take(); if let Some(pending)=pending {pending();} }
    #[cfg(all(test, feature = "lives-media"))]
    pub(crate) fn fixture_auto_twitch_balance(&self, slot: u8, slug: &str) -> Option<u64> {
        let scope = self.twitch_owner(slot)?;
        self.auto_balance_history.borrow().iter().find(|entry| entry.scope == scope
            && entry.channel.platform == Platform::Twitch && entry.channel.name == slug).map(|entry| entry.points)
    }
    #[cfg(all(test, feature = "lives-media"))]
    pub(crate) fn fixture_balance(&self)->Option<u64> {self.chat_balance.borrow().as_ref().map(|(_,_,value)|*value)}
    #[cfg(all(test, feature = "lives-media"))]
    pub(crate) fn fixture_select_kick(self:&Rc<Self>) {
        self.set_catalog(&[],&["https://kick.com/beta".to_owned()],true);
        self.tabs[2].emit_clicked();let button=self.selection_buttons.borrow()[0].1.clone();button.emit_clicked();
    }
    #[cfg(all(test, feature = "lives-media"))]
    pub(crate) fn fixture_select_alpha(self:&Rc<Self>) {
        self.set_catalog(&["https://www.twitch.tv/alpha".to_owned()],&[],true);
        let button=self.selection_buttons.borrow()[0].1.clone();button.emit_clicked();
    }
    #[cfg(all(test, feature = "lives-media"))]
    pub(crate) fn fixture_select_stream(self: &Rc<Self>, provider: &str, name: &str) {
        let twitch = ["alpha", "beta", "gamma"].map(|slug| format!("https://www.twitch.tv/{slug}"));
        let kick = ["alpha", "beta", "gamma"].map(|slug| format!("https://kick.com/{slug}"));
        self.set_catalog(&twitch, &kick, true);
        let platform = match provider {
            "twitch" => Platform::Twitch,
            "kick" => Platform::Kick,
            _ => panic!("unknown fixture provider"),
        };
        self.tabs[platform.index() + 1].emit_clicked();
        self.fixture_existing_stream_button(provider, name).emit_clicked();
    }

    #[cfg(all(test, feature = "lives-media"))]
    pub(crate) fn fixture_existing_stream_button(&self, provider: &str, name: &str) -> gtk::Button {
        self.selection_buttons.borrow().iter()
            .find(|(channel, _)| channel.platform.class() == provider && channel.name == name)
            .expect("fixture channel must be selectable").1.clone()
    }
    #[cfg(all(test, feature = "lives-media"))]
    pub(crate) fn fixture_clear_manual(self: &Rc<Self>) -> Option<(webkit6::WebView, webkit6::WebView)> {
        self.selected.borrow_mut().take();
        self.loaded_channel.borrow_mut().take();
        let media = self.media.borrow_mut().take().map(|(_, media)| media);
        let views = media.as_ref().map(|media| (media.player.clone(), media.chat.clone()));
        if let Some(media) = media { self.discard_media(media); }
        self.set_video_hidden(false);
        self.refresh();
        views
    }
    #[cfg(all(test, feature = "lives-media"))]
    pub(crate) fn fixture_current_channel(&self)->Option<String> {self.selected.borrow().as_ref().map(|c|c.name.clone())}
    #[cfg(all(test, feature = "lives-media"))]
    pub(crate) fn fixture_default_views(&self)->Option<(webkit6::WebView,webkit6::WebView)> {
        self.media.borrow().as_ref().map(|(_,m)|(m.player.clone(),m.chat.clone()))
    }
    #[cfg(all(test, feature = "lives-media", feature = "dev-logs"))]
    pub(crate) fn fixture_published_channel_view(&self) -> Option<webkit6::WebView> {
        self.published_channel().then(|| self.channel_pilot.borrow().as_ref().unwrap().view.clone())
    }
    pub(crate) fn prepare_width(&self, width: i32) {
        (self.layout)(width);
        #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
        if width > 0 && idleterino::enabled() {
            let padding = lives_inset(width, self.twitch_pair.get());
            self.dashboard.layout(width - 2 * padding);
        }
    }

    pub(crate) fn catalog_pending(&self, pending: bool) {
        let pending = pending && !self.complete.get() && self.display_catalog.borrow().is_empty()
            && self.manual.borrow()[self.account_index()].is_empty() && self.selection_buttons.borrow().is_empty();
        if pending { self.catalog_covers[0].below_headers(&self.list); }
        for cover in &self.catalog_covers { cover.set(pending); }
    }

    pub(crate) fn catalog_waiting(&self) {
        self.empty.root.set_visible(false);
        self.list_scroll.set_visible(true);
    }

    #[cfg(feature = "lives-media")]
    pub(crate) fn set_video_parking(&self, stage: gtk::Box) {
        self.video_parking.replace(Some(stage));
    }

    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    pub(crate) fn set_channel_pilot_parking(&self, stage: gtk::Fixed) {
        self.channel_pilot_parking.replace(Some(stage));
    }

    #[cfg(feature = "lives-media")]
    pub(crate) fn set_auto_video_parking(&self, stage: gtk::Overlay) {
        self.auto_video_parking.replace(Some(stage));
    }

    #[cfg(feature = "lives-media")]
    pub(crate) fn set_auto_manual_admission(&self, admission: impl Fn(u8, bool, &str) -> Result<(), String> + 'static) {
        self.auto_manual_admission.replace(Some(Box::new(admission)));
    }

    #[cfg(feature = "lives-media")]
    fn prepare_manual_admission(&self, channel: &Channel) -> bool {
        let admission = self.auto_manual_admission.borrow();
        let Some(admission) = admission.as_ref() else { return true };
        if admission(self.shown_account.get(), channel.platform == Platform::Twitch, &channel.url()).is_ok() {
            return true;
        }
        self.error.show("Não foi possível abrir o vídeo agora.", "Tente novamente quando o player automático estiver liberado.");
        false
    }

    #[cfg(feature = "lives-media")]
    pub(crate) fn auto_manual_url(&self, account: u8) -> Option<String> {
        if self.shown_account.get() != account || self.account.get() != account { return None; }
        let selected = self.selected.borrow();
        let loaded = self.loaded_channel.borrow();
        let channel = selected.as_ref().filter(|channel| loaded.as_ref() == Some(channel))?;
        self.media.borrow().as_ref().filter(|(owner, media)| *owner == account && media.player.parent().is_some())?;
        Some(channel.url())
    }

    #[cfg(feature = "lives-media")]
    pub(crate) fn park_selected_video(&self) {
        #[cfg(feature = "dev-logs")]
        {
            if self.published_channel() {
                if let Some(stage) = self.channel_pilot_parking.borrow().as_ref().filter(|stage| stage.is_mapped()) {
                    let view = self.channel_pilot.borrow().as_ref().unwrap().view.clone();
                    if view.parent().as_ref() == Some(self.channel_pilot_surface.upcast_ref()) {
                        view.set_can_focus(false);
                        view.set_can_target(false);
                        self.channel_pilot_surface.remove(&view);
                        stage.put(&view, 0.0, 0.0);
                    }
                }
                return;
            }
            self.cancel_channel_pilot();
            self.start_deferred_channel_fallback();
        }
        let parking = self.video_parking.borrow();
        let Some(stage) = parking.as_ref() else { return };
        let media = self.media.borrow();
        let Some((_, media)) = media.as_ref().filter(|(owner, _)| *owner == self.account.get() && *owner == self.shown_account.get()) else { return };
        if media.player.parent().as_ref() != Some(self.player.root.upcast_ref()) { return }
        media.player.set_can_focus(false);
        media.player.set_can_target(false);
        self.player.root.remove_overlay(&media.player);
        if idleterino::enabled() && self.loaded_channel.borrow().as_ref().is_some_and(|c| c.platform == Platform::Twitch) {
            self.park_selected_chat(self.account.get(), media);
            media.player.set_size_request(320, 180);
        } else {
            media.player.set_size_request(480, 270);
        }
        stage.append(&media.player);
    }

    #[cfg(feature = "lives-media")]
    pub(crate) fn restore_selected_video(&self) {
        #[cfg(feature = "dev-logs")]
        if let Some(stage) = self.channel_pilot_parking.borrow().as_ref()
            && let Some((view, (x, y))) = self.channel_pilot.borrow().as_ref()
                .filter(|pilot| pilot.view.parent().as_ref() == Some(stage.upcast_ref()))
                .map(|pilot| (pilot.view.clone(), pilot.origin))
        {
            let overlay = self.channel_pilot_surface.first_child();
            stage.remove(&view);
            self.channel_pilot_surface.put(&view, x.into(), y.into());
            if let Some(overlay) = overlay {
                view.insert_before(&self.channel_pilot_surface, Some(&overlay));
            }
            view.set_can_target(true);
            view.set_can_focus(true);
        }
        let media = self.media.borrow();
        let Some((_, media)) = media.as_ref().filter(|(owner, _)| *owner == self.account.get() && *owner == self.shown_account.get()) else { return };
        self.restore_video(&media.player);
        if idleterino::enabled() && self.unpark_selected_chat(&media.chat) {
            self.chat.root.add_overlay(&media.chat);
            media.chat.set_can_target(true);
            media.chat.set_can_focus(true);
        }
    }

    #[cfg(feature = "lives-media")]
    fn restore_video(&self, player: &webkit6::WebView) {
        let parking = self.video_parking.borrow();
        let Some(stage) = parking.as_ref() else { return };
        if player.parent().as_ref() != Some(stage.upcast_ref()) { return }
        stage.remove(player);
        player.set_size_request(-1, -1);
        self.player.root.add_overlay(player);
        if self.video_cover.parent().as_ref() == Some(self.player.root.upcast_ref()) {
            self.player.root.remove_overlay(&self.video_cover);
            self.player.root.add_overlay(&self.video_cover);
        }
        let interactive = !self.video_cover.is_visible() && player.opacity() > 0.0;
        player.set_can_focus(interactive);
        player.set_can_target(interactive);
    }

    #[cfg(feature = "lives-media")]
    fn detach_video(&self, player: &webkit6::WebView) {
        if !player.is_muted() { player.set_is_muted(true); }
        if player.parent().as_ref() == Some(self.player.root.upcast_ref()) {
            self.player.root.remove_overlay(player);
        } else if let Some(stage) = self.video_parking.borrow().as_ref()
            && player.parent().as_ref() == Some(stage.upcast_ref()) {
            stage.remove(player);
        }
    }

    #[cfg(feature = "lives-media")]
    fn discard_media(&self, media: Media) {
        self.invalidate_video_recovery();
        self.invalidate_chat_balance();
        self.twitch_monitor.borrow_mut().take();
        self.detach_video(&media.player);
        if media.chat.parent().as_ref() == Some(self.chat.root.upcast_ref()) {
            self.chat.root.remove_overlay(&media.chat);
        } else if idleterino::enabled() {
            self.unpark_selected_chat(&media.chat);
        }
        if idleterino::enabled() && self.park_direct_auto(&media) {
            if self.direct_players.borrow().values().any(|owner| owner.chat.as_ref() == Some(&media.chat)) {
                return;
            }
            media.chat.stop_loading();
            media.chat.load_uri("about:blank");
        } else {
            media.clear();
        }
    }

    pub(crate) fn select_account(self: &Rc<Self>, account: u8) -> bool {
        self.account.set(account);
        if self.shown_account.get() == account {
            return false;
        }
        let old = self.account_index();
        if let Some(channel) = self.selected.borrow().clone() {
            #[cfg(feature = "lives-media")]
            let verified = channel.platform == Platform::Twitch && self.twitch_owner(old as u8 + 1).is_some();
            #[cfg(not(feature = "lives-media"))]
            let verified = false;
            self.saved_selection.borrow_mut()[old] = (verified || self.auto_scope.borrow().is_some()).then_some(channel);
        }
        self.clear_view(account);
        #[cfg(feature = "lives-media")]
        if self.root.is_mapped() { self.recheck_twitch_profile(); }
        true
    }

    pub(crate) fn forget_saved_selection(&self, account: u8) {
        if let Some(index) = account.checked_sub(1).map(usize::from).filter(|index| *index < 4) {
            self.saved_selection.borrow_mut()[index] = None;
        }
    }

    pub(crate) fn reset(self: &Rc<Self>, account: u8) {
        self.forget_saved_selection(account);
        self.clear_view(account);
    }

    fn clear_view(self: &Rc<Self>, account: u8) {
        #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
        self.clear_default_chat();
        #[cfg(feature = "lives-media")]
        self.silence_twitch();
        #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
        {
            self.twitch_menu.popdown();
            self.rewards.selection.set(self.rewards.selection.get().wrapping_add(1));
            self.remove_channel_pilot(false);
            self.channel_fallback_deferred.set(false);
            self.channel_pilot_stable_count.set(0);
        }
        #[cfg(feature = "lives-media")]
        {
            self.cancel_selection_resume();
            self.cancel_profile_recheck();
            self.close_login();
            self.clear_balance_history();
            self.balance_login_suspended.set([false; 2]);
            self.balance_resume_revision.set([None; 2]);
            self.invalidate_chat_balance();
            self.invalidate_video_recovery();
            self.video_crash_retried.set(false);
            self.loaded_channel.borrow_mut().take();
            let previous = self.media.borrow_mut().take();
            if let Some((_, media)) = previous {
                self.discard_media(media);
            }
        }
        self.error.hide();
        for (platform, button) in Platform::ALL.into_iter().zip(&self.login_controls) {
            show_login_identity(button, platform, None);
        }
        self.auto_scope.borrow_mut().take();
        #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
        { self.twitch_menu.popdown(); self.refresh_twitch_feed(); }
        self.show_auto_preference(false);
        self.auto.set_sensitive(false);
        if self.shown_account.replace(account) != account {
            #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
            self.points.viewer.take();
            self.input.set_text("");
        }
        self.catalog.borrow_mut().clear();
        self.display_catalog.borrow_mut().clear();
        self.stale_catalog.replace([None, None]);
        self.viewers.borrow_mut().clear();
        self.selected.borrow_mut().take();
        self.set_video_hidden(false);
        self.catalog_pending(false);
        self.complete.set(false);
        self.refresh();
        self.catalog_pending(self.root.is_mapped());
    }

    #[cfg(test)]
    fn set_catalog(self: &Rc<Self>, twitch: &[String], kick: &[String], complete: bool) {
        self.update_catalog(twitch, kick, &BTreeMap::new(), complete);
    }

    #[cfg(test)]
    fn update_catalog(
        self: &Rc<Self>,
        twitch: &[String],
        kick: &[String],
        viewers: &BTreeMap<String, u32>,
        complete: bool,
    ) {
        self.update_catalog_inner(twitch, kick, viewers, complete);
    }

    fn update_catalog_inner(
        self: &Rc<Self>, twitch: &[String], kick: &[String], viewers: &BTreeMap<String, u32>,
        complete: bool,
    ) {
        let catalog: Vec<_> = twitch
            .iter()
            .chain(kick)
            .filter_map(|url| Channel::link(url))
            .collect();
        #[cfg(feature = "lives-media")]
        let verified = self.twitch_owner(self.account.get()).is_some()
            && self.saved_selection.borrow()[self.account_index()].as_ref().is_some_and(|channel|
                channel.platform == Platform::Twitch && self.twitch_candidates(self.account.get()).contains(&channel.url()));
        #[cfg(not(feature = "lives-media"))]
        let verified = false;
        let restored = if (verified || self.auto_scope.borrow().is_some())
            && self.shown_account.get() == self.account.get() && self.selected.borrow().is_none()
        {
            let mut selections = self.saved_selection.borrow_mut();
            let saved = &mut selections[self.account_index()];
            if saved.as_ref().is_some_and(|channel| catalog.contains(channel)) {
                #[cfg(feature = "lives-media")]
                let admitted = self.prepare_manual_admission(saved.as_ref().unwrap());
                #[cfg(not(feature = "lives-media"))]
                let admitted = true;
                if admitted {
                    self.selected.replace(saved.take());
                }
                admitted
            } else {
                if complete {
                    saved.take();
                }
                false
            }
        } else { false };
        let stale = self.stale_catalog.borrow();
        let display: Vec<_> = Platform::ALL.into_iter().flat_map(|platform| {
            let list = stale[platform.index()].as_deref().unwrap_or(&catalog);
            list.iter().filter(move |channel| channel.platform == platform).cloned()
        }).collect();
        drop(stale);
        let same_catalog = *self.display_catalog.borrow() == display;
        let filter = self.filter.get();
        let same_visible = self.display_catalog.borrow().iter().filter(|channel| filter.is_none_or(|p| channel.platform == p))
            .eq(display.iter().filter(|channel| filter.is_none_or(|p| channel.platform == p)));
        #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
        let live_changed = same_visible && *self.catalog.borrow() != catalog;
        self.catalog.replace(catalog);
        self.display_catalog.replace(display);
        #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
        if live_changed && !restored { self.refresh_previews(); }
        if same_catalog && !restored && *self.viewers.borrow() == *viewers && self.complete.get() == complete {
            let (catalog,manual) = self.listed_channels();
            self.refresh_empty(&catalog,&manual);
            return;
        }
        self.complete.set(complete);
        self.viewers.replace(viewers.clone());
        if same_visible {
            let (catalog,manual) = self.listed_channels();
            self.update_tabs(&catalog);
            self.refresh_empty(&catalog,&manual);
            for (channel, metric, value, open) in self.audience_rows.borrow().iter() {
                let count = viewers.get(&channel.url());
                if let Some(count) = count { value.set_label(&grouped_digits(u64::from(*count))); }
                metric.set_visible(count.is_some());
                if let Some(open) = open { open.set_hexpand(count.is_none()); }
            }
            if restored { self.show_selection(false); }
            #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
            if self.twitch_pair.get() && self.auto.is_active() && self.selected.borrow().is_none() {
                self.show_empty_selection();
            }
            return;
        }
        let current = self.root.root().and_then(|root| root.downcast::<gtk::Window>().ok())
            .and_then(|window| gtk::prelude::GtkWindowExt::focus(&window));
        let focused = self.selection_buttons.borrow().iter().find(|(_, button)|
            current.as_ref().is_some_and(|widget| widget == button.upcast_ref::<gtk::Widget>()))
            .map(|(channel, _)| channel.clone());
        let official = |button: &gtk::Button| button.parent()?.last_child()?.last_child()
            .filter(|widget| widget.has_css_class("lives-official"));
        let focused_official = self.selection_buttons.borrow().iter().find(|(_, button)|
            current.as_ref().is_some_and(|widget| official(button).as_ref() == Some(widget)))
            .map(|(channel, _)| channel.clone());
        let header = |platform: Platform| {
            #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
            if platform == Platform::Twitch && idleterino::enabled() {
                return Some(self.channel_tools.disclosure.clone().upcast::<gtk::Widget>());
            }
            let mut child = self.list.first_child();
            while let Some(widget) = child {
                child = widget.next_sibling();
                if widget.has_css_class("lives-platform") && widget.has_css_class(platform.class()) { return Some(widget); }
            }
            None
        };
        let focused_header = Platform::ALL.into_iter().find(|platform| current.as_ref().is_some_and(|focus| header(*platform).as_ref() == Some(focus)));
        let adjustment = self.list_scroll.vadjustment();
        let scroll = adjustment.value();
        self.refresh();
        let fallback = |platform: Platform| header(platform)
            .filter(|widget| self.list_scroll.is_visible() && widget.is_visible())
            .unwrap_or_else(|| self.tabs[self.filter.get().map_or(0, |p| p.index() + 1)].clone().upcast());
        let target = if let Some(channel) = focused {
            Some(self.selection_buttons.borrow().iter().find(|(item, _)| *item == channel)
                .map(|(_, button)| button.clone().upcast()).unwrap_or_else(|| fallback(channel.platform)))
        } else if let Some(channel) = focused_official {
            Some(self.selection_buttons.borrow().iter().find(|(item, _)| *item == channel)
                .and_then(|(_, button)| official(button)).unwrap_or_else(|| fallback(channel.platform)))
        } else {
            focused_header.map(fallback)
        };
        if let Some(widget) = target { widget.grab_focus(); }
        adjustment.set_value(scroll);
    }

    pub(crate) fn update_catalog_with_history(
        self: &Rc<Self>, twitch: &[String], kick: &[String], viewers: &BTreeMap<String, u32>,
        complete: bool, stale_twitch: Option<&[String]>, stale_kick: Option<&[String]>,
    ) {
        let parse = |urls: Option<&[String]>| urls.map(|list| list.iter().filter_map(|url| Channel::link(url)).collect::<Vec<_>>());
        let stale = [parse(stale_twitch), parse(stale_kick)];
        self.stale_catalog.replace(stale);
        self.update_catalog_inner(twitch, kick, viewers, complete);
    }

    fn account_index(&self) -> usize {
        usize::from(self.shown_account.get() - 1)
    }

    pub(crate) fn set_auto_scope(&self, account: u8, scope: Option<(&str, &str)>) {
        if self.shown_account.get() != account || self.account.get() != account {
            return;
        }
        let scope = scope.filter(|(character, session)| !character.is_empty() && !session.is_empty());
        if self.auto_scope.borrow().as_ref().map(|(c, s)| (c.as_str(), s.as_str())) != scope {
            #[cfg(feature = "lives-media")]
            if self.twitch_owner(account).is_none() {
                self.clear_balance_history();
                if self.auto_scope.borrow().is_some() { self.invalidate_chat_balance(); }
            }
            self.auto_scope.replace(scope.map(|(c, s)| (c.to_owned(), s.to_owned())));
            #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
            { self.points.list_changed.set(true); self.twitch_menu.popdown(); self.bind_current_twitch_program(); self.refresh_twitch_feed(); }
        }
        #[cfg(feature = "lives-media")]
        let (enabled, available) = (self.twitch_auto_enabled(account), self.auto_dir.is_some());
        #[cfg(not(feature = "lives-media"))]
        let (enabled, available) = (scope.zip(self.auto_dir.as_deref()).is_some_and(|((character, _), dir)| {
            crate::chrome_restock::live_playback_preference(dir, account, character)
        }), self.auto_dir.is_some() && scope.is_some());
        if self.auto.is_active() != enabled || self.auto.is_sensitive() != available {
            self.show_auto_preference(enabled);
            self.auto.set_sensitive(available);
        }
    }

    #[cfg(feature = "lives-media")]
    pub(crate) fn viewing_twitch_slot(&self, account: u8) -> bool {
        self.account.get() == account && self.shown_account.get() == account && self.root.is_mapped()
    }

    #[cfg(feature = "lives-media")]
    pub(crate) fn sync_twitch_catalog(self: &Rc<Self>, online: &[String]) {
        let mut ordered: Vec<_> = self.catalog.borrow().iter().filter(|c| c.platform == Platform::Twitch).map(Channel::url).collect();
        if ordered.len() == online.len() && ordered.iter().all(|url| online.contains(url))
            && self.stale_catalog.borrow()[Platform::Twitch.index()].is_none() { return; }
        ordered.retain(|url| online.contains(url));
        for url in online { if !ordered.contains(url) { ordered.push(url.clone()); } }
        let kick: Vec<_> = self.catalog.borrow().iter().filter(|c| c.platform == Platform::Kick).map(Channel::url).collect();
        let viewers = self.viewers.borrow().clone();
        self.stale_catalog.borrow_mut()[Platform::Twitch.index()] = None;
        self.update_catalog_inner(&ordered, &kick, &viewers, self.complete.get());
    }

    pub(crate) fn forget_game_selection(&self, account: u8) {
        #[cfg(feature = "lives-media")]
        if self.twitch_owner(account).is_some()
            && self.saved_selection.borrow()[usize::from(account - 1)].as_ref().is_some_and(|c| c.platform == Platform::Twitch)
        { return }
        self.forget_saved_selection(account);
    }

    pub(crate) fn reset_game_catalog(self: &Rc<Self>, account: u8) {
        #[cfg(feature = "lives-media")]
        if self.shown_account.get() == account && self.account.get() == account
            && (self.twitch_owner(account).is_some() || self.login_owner.get() == Some((account, Platform::Twitch)))
            && !self.selected.borrow().as_ref().is_some_and(|channel| channel.platform == Platform::Kick)
        {
            let twitch = self.twitch_candidates(account);
            self.update_catalog_with_history(&twitch, &[], &BTreeMap::new(), false, None, None);
            return;
        }
        self.reset(account);
    }

    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    pub(crate) fn show_game_wait(&self, connected: bool) {
        self.catalog_pending(false);
        if !self.twitch_pair.get() || self.selected.borrow().is_some()
            || self.auto_scope.borrow().is_some() || self.twitch_owner(self.account.get()).is_some() || !self.catalog.borrow().is_empty()
        {
            return;
        }
        let (title, hint) = if connected {
            ("Confirmando conta…", "Aguardando o Jogo para carregar as lives.")
        } else {
            ("Jogo desconectado", "Aguardando a reconexão da conta.")
        };
        self.player.set(title, hint);
        self.chat.set("Chat em espera", hint);
        self.auto_state.set_text("Em espera");
    }

    fn show_auto_preference(&self, enabled: bool) {
        self.updating_auto.set(true);
        self.auto.set_active(enabled);
        self.updating_auto.set(false);
        self.auto_state.set_text(if enabled { "Ligado" } else { "Desligado" });
        let label = if enabled {
            if cfg!(feature = "lives-media") {
                "Auto ligado. Twitch depende de uma sessão válida. Kick disponível na seleção manual."
            } else {
                "Auto configurado. Reprodução automática indisponível."
            }
        } else {
            "Configurar reprodução automática"
        };
        self.auto.set_tooltip_text(Some(label));
        self.auto.update_property(&[gtk::accessible::Property::Label(label)]);
        #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
        if self.twitch_pair.get() && self.selected.borrow().is_none() {
            self.show_empty_selection();
        }
        #[cfg(feature = "lives-media")]
        self.sync_selected_hint();
    }

    #[cfg(feature = "lives-media")]
    fn sync_selected_hint(&self) {
        if let Some(channel) = self.selected.borrow().as_ref()
            && let Some((_, button)) = self.selection_buttons.borrow().iter().find(|(c, _)| c == channel)
        {
            button.set_tooltip_text(Some(self.channel_selection_hint(channel)));
        }
    }

    #[cfg(feature = "lives-media")]
    fn can_release_to_auto(&self, channel: &Channel) -> bool {
        channel.platform == Platform::Twitch && self.auto.is_active()
            && self.loaded_channel.borrow().as_ref() == Some(channel)
            && self.shown_account.get() == self.account.get() && self.twitch_owner(self.account.get()).is_some()
    }

    #[cfg(feature = "lives-media")]
    fn channel_selection_hint(&self, channel: &Channel) -> &'static str {
        if self.can_release_to_auto(channel) {
            "Liberar este canal para o rodízio"
        } else if channel.platform == Platform::Twitch {
            "Tentar retomar vídeo do canal"
        } else {
            "Recarregar vídeo do canal"
        }
    }

    fn show_selection(self: &Rc<Self>, _recover: bool) {
        let selection = self.selected.borrow();
        #[cfg(feature = "lives-media")]
        {
            let pair = idleterino::enabled()
                && selection.as_ref().map(|channel| channel.platform).or(self.filter.get()) != Some(Platform::Kick);
            if self.twitch_pair.replace(pair) != pair {
                self.prepare_width(self.root.width());
            }
        }
        self.video_toggle.set_visible(selection.is_some());
        #[cfg(feature = "lives-media")]
        self.video_resume.set_visible(selection.as_ref().is_some_and(|c| c.platform == Platform::Twitch));
        self.chest.set_visible(selection.as_ref().is_some_and(|c| c.platform == Platform::Twitch));
        if selection.is_none() {
            self.set_video_hidden(false);
        }
        for (channel, button) in self.selection_buttons.borrow().iter() {
            let selected = selection.as_ref() == Some(channel);
            #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
            if channel.platform == Platform::Twitch && idleterino::enabled()
                && let Some(item) = button.parent().and_then(|row| row.parent())
            {
                if selected { item.add_css_class("selected"); } else { item.remove_css_class("selected"); }
            }
            if selected {
                button.add_css_class("selected");
            } else {
                button.remove_css_class("selected");
            }
            #[cfg(feature = "lives-media")]
            if !selected { button.set_tooltip_text(None); }
            button.update_state(&[gtk::accessible::State::Pressed(if selected {
                gtk::AccessibleTristate::True
            } else {
                gtk::AccessibleTristate::False
            })]);
        }
        #[cfg(feature = "lives-media")]
        {
            #[cfg(feature = "dev-logs")]
            if self.channel_pilot.borrow().as_ref().is_some_and(|p| Some(&p.channel) != selection.as_ref()) {
                self.remove_channel_pilot(false);
                self.channel_fallback_deferred.set(false);
            }
            let ready = self.update_media(selection.as_ref(), _recover);
            self.sync_selected_hint();
            self.refresh_previews();
            self.sync_video_resume();
            if ready { return; }
        }
        if let Some(channel) = selection.as_ref() {
            self.player.set(
                &format!("{} · {}", channel.name, channel.platform.title()),
                "O vídeo não pôde ser carregado.",
            );
            self.chat.set(
                "Chat indisponível",
                "O chat não pôde ser carregado.",
            );
        } else {
            self.show_empty_selection();
        }
    }

    fn show_empty_selection(&self) {
        #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
        if self.twitch_pair.get() && self.auto.is_active() {
            if self.catalog.borrow().iter().any(|c| c.platform == Platform::Twitch) {
                self.player.set("Auto em espera", "Aguardando um canal disponível.");
            } else if self.complete.get() {
                self.player.set("Sem canais ao vivo", "O Auto aguarda a próxima live.");
            } else {
                self.player.set("Carregando canais…", "Aguardando a lista do Jogo.");
            }
            self.chat.set("Chat em espera", "O chat abre junto com o canal.");
            return;
        }
        self.player.set(
            "Nenhuma live selecionada",
            "O vídeo aparece ao selecionar um canal.",
        );
        self.chat
            .set("Chat em espera", "O chat aparece ao selecionar um canal.");
    }

    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    fn restore_video_cover(&self) {
        self.channel_pilot_surface.remove(&self.video_cover);
        self.video_cover.set_size_request(-1, -1);
        self.player.root.add_overlay(&self.video_cover);
    }

    fn set_video_hidden(self: &Rc<Self>, hidden: bool) {
        #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
        {
            let cover_on_channel = self.video_cover.parent().as_ref() == Some(self.channel_pilot_surface.upcast_ref());
            if hidden && !cover_on_channel {
                if let Some((rects, x, y)) = self.channel_pilot_rects().filter(|_| self.published_channel())
                    .filter(|bounds| self.channel_pilot.borrow().as_ref().is_some_and(|pilot| {
                        *bounds == (pilot.rects, pilot.origin.0, pilot.origin.1)
                    }))
                {
                    let [_, _, vx, vy, vw, vh, ..] = rects;
                    self.player.root.remove_overlay(&self.video_cover);
                    self.video_cover.set_size_request(vw, vh);
                    self.channel_pilot_surface.put(&self.video_cover, (x + vx).into(), (y + vy).into());
                } else {
                    self.cancel_channel_pilot();
                    self.start_deferred_channel_fallback();
                }
            } else if !hidden && cover_on_channel {
                self.restore_video_cover();
            }
        }
        #[cfg(feature = "lives-media")]
        let changed = self.video_cover.is_visible() != hidden;
        #[cfg(feature = "lives-media")]
        if hidden && changed {
            self.cancel_selection_resume();
            self.invalidate_video_visibility();
            self.error.clear_action();
        }
        #[cfg(feature = "lives-media")]
        if hidden {
            self.previews[0].cover.set(false);
            self.single_video_cover.set(false);
        }
        self.video_cover.set_visible(hidden);
        #[cfg(feature = "lives-media")]
        self.sync_video_resume();
        #[cfg(feature = "lives-media")]
        if changed { self.reset_twitch_observation(); if !hidden { self.resume_automatic_pause(); } }
        if hidden {
            self.video_toggle.add_css_class("video-hidden");
        } else {
            self.video_toggle.remove_css_class("video-hidden");
        }
        if let Some(icon) = self.video_toggle.child() {
            icon.queue_draw();
        }
        #[cfg(feature = "lives-media")]
        if let Some((_, media)) = self.media.borrow().as_ref() {
            let parked = self.video_parking.borrow().as_ref().is_some_and(|stage|
                media.player.parent().as_ref() == Some(stage.upcast_ref()));
            let interactive = !hidden && !parked && media.player.opacity() > 0.0;
            media.player.set_can_focus(interactive);
            media.player.set_can_target(interactive);
        }
        let title = if hidden { "Mostrar vídeo" } else { "Ocultar vídeo" };
        self.video_toggle.set_tooltip_text(Some(title));
        self.video_toggle.update_property(&[gtk::accessible::Property::Label(title)]);
    }

    #[cfg(feature = "lives-media")]
    fn sync_video_resume(&self) {
        let account = self.account.get();
        let current = self.selected.borrow();
        self.video_resume.set_sensitive(!self.video_cover.is_visible()
            && self.root.is_mapped() && account == self.shown_account.get()
            && current.as_ref().is_some_and(|channel| channel.platform == Platform::Twitch
                && self.loaded_channel.borrow().as_ref() == Some(channel))
            && self.media.borrow().as_ref().is_some_and(|(owner, media)| *owner == account && media.player.parent().is_some()));
    }

    #[cfg(feature = "lives-media")]
    pub(crate) fn enable_media(&self, dir: &std::path::Path) {
        self.media_dir.replace(Some(dir.to_path_buf()));
    }

    #[cfg(feature = "lives-media")]
    fn media_session(&self, account: u8) -> Option<webkit6::NetworkSession> {
        let index = usize::from(account.checked_sub(1)?);
        let mut sessions = self.media_sessions.borrow_mut();
        let owner = sessions.get_mut(index)?;
        if let Some(session) = owner {
            return Some(session.clone());
        }
        let dir = self.media_dir.borrow();
        let session = Media::new_session(dir.as_deref()?, account)?;
        *owner = Some(session.clone());
        Some(session)
    }

    #[cfg(all(test, feature = "lives-media"))]
    pub(crate) fn fixture_view_uses_slot_session(&self, account: u8, view: &webkit6::WebView) -> bool {
        self.media_sessions.borrow().get(usize::from(account - 1)).and_then(Option::as_ref) == view.network_session().as_ref()
    }

    #[cfg(feature = "lives-media")]
    pub(crate) fn mount_auto_video(&self, account: u8, url: &str) -> Option<(webkit6::WebView, gtk::Overlay)> {
        if self.shown_account.get() == account && self.selected.borrow().as_ref().is_some_and(|selected| {
            Channel::link(url).as_ref() == Some(selected) && self.loaded_channel.borrow().as_ref() == Some(selected)
        }) { return None; }
        let stage = self.auto_video_parking.borrow().clone()?;
        let view = Media::new_view(&self.media_session(account)?);
        view.set_can_focus(false);
        view.set_can_target(false);
        stage.add_overlay(&view);
        stage.set_measure_overlay(&view, false);
        Some((view, stage))
    }

    #[cfg(feature = "lives-media")]
    pub(crate) fn set_login_surface(&self, window: &gtk::Window) {
        self.login_surface.replace(Some(window.clone()));
    }

    #[cfg(feature = "lives-media")]
    fn close_login(&self) {
        let window = self.login_window.borrow_mut().take();
        #[cfg(feature = "dev-logs")]
        if self.login_owner.get().is_some_and(|(_, p)| p == Platform::Twitch) {
            self.points.list_changed.set(true);
        }
        self.login_owner.set(None);
        if let Some(window) = window {
            self.login_generation.set(self.login_generation.get().wrapping_add(1));
            if self.login_surface.borrow().as_ref() == Some(&window) {
                window.set_visible(false);
                window.set_child(gtk::Widget::NONE);
            } else {
                window.close();
            }
        }
    }

    #[cfg(feature = "lives-media")]
    fn open_login(self: &Rc<Self>, platform: Platform) {
        use webkit6::prelude::*;
        let account = self.account.get();
        if platform == Platform::Twitch {
            #[cfg(feature = "dev-logs")]
            if self.twitch_disconnecting.get() == Some(account) { return; }
            #[cfg(feature = "dev-logs")]
            if (1..=4).contains(&account) { self.program.borrow_mut()[usize::from(account - 1)] = program::Account::default(); }
            self.cancel_profile_recheck();
            self.auto_twitch_foreground_waiting.set(false);
            self.cancel_auto_twitch_work();
            if let Some(index) = account.checked_sub(1).map(usize::from).filter(|i| *i < 4) {
                self.revoke_twitch_profile(account);
                self.auto_twitch_next.borrow_mut()[index] = None;
            }
        }
        let session = self.media.borrow().as_ref().filter(|(owner, _)| *owner == account)
            .and_then(|(_, media)| media.player.network_session())
            .or_else(|| self.media_session(account));
        let Some(session) = session else {
            self.error.show("Não foi possível abrir o login.", "Tente novamente.");
            return;
        };
        self.close_login();
        #[cfg(feature = "dev-logs")]
        if platform == Platform::Twitch { self.clear_default_chat(); }
        self.suspend_balance_for_login(platform);
        #[cfg(feature = "dev-logs")]
        if platform == Platform::Kick {
            if let Some(previous) = self.confirmed_kick_sessions.borrow_mut().get_mut(usize::from(account.saturating_sub(1))) {
                previous.take();
            }
        }
        #[cfg(feature = "dev-logs")]
        if self.channel_pilot.borrow().as_ref().is_some_and(|pilot| pilot.channel.platform == platform) {
            self.cancel_channel_pilot();
        }
        show_login_identity(&self.login_controls[platform.index()], platform, None);
        let view = Media::new_view(&session);
        let title = format!("Entrar na {}", platform.title());
        let surface = self.login_surface.borrow().clone();
        let toast = if surface.is_some() { ErrorToast::new() } else { self.error.clone() };
        #[cfg(feature = "dev-logs")]
        let diagnostic_seen = Rc::new(RefCell::new(std::collections::BTreeSet::new()));
        let window = if let Some(window) = surface.as_ref() {
            let panel = gtk::Box::new(gtk::Orientation::Vertical, 0);
            let header = gtk::HeaderBar::new();
            header.set_show_title_buttons(false);
            header.set_title_widget(Some(&gtk::Label::new(Some(&title))));
            let close = gtk::Button::from_icon_name("window-close-symbolic");
            close.update_property(&[gtk::accessible::Property::Label("Fechar login")]);
            let page = Rc::downgrade(self);
            close.connect_clicked(move |_| {
                if let Some(page) = page.upgrade() {
                    page.close_login();
                }
            });
            header.pack_end(&close);
            panel.append(&header);
            panel.append(&view);
            let content = gtk::Overlay::new();
            content.set_child(Some(&panel));
            content.add_overlay(&toast.root);
            window.set_title(Some(&title));
            window.set_child(Some(&content));
            window.clone()
        } else {
            let window = gtk::Window::builder().title(title)
                .default_width(540).default_height(760).child(&view).build();
            if let Some(parent) = self.root.root().and_then(|root| root.downcast::<gtk::Window>().ok()) {
                window.set_transient_for(Some(&parent));
            }
            window
        };
        view.connect_create({
            let page = Rc::downgrade(self);
            let owned = window.downgrade();
            let toast = toast.clone();
            #[cfg(feature = "dev-logs")]
            let seen = diagnostic_seen.clone();
            move |view, _| {
                if let (Some(page), Some(window)) = (page.upgrade(), owned.upgrade()) {
                    if page.account.get() == account && page.is_current_login_view(&window, view)
                        && (platform != Platform::Kick || page.login_owner.get() == Some((account, platform))) {
                        if platform == Platform::Kick {
                            toast.show("Janela bloqueada.", "Sem nova tentativa.");
                            #[cfg(feature = "dev-logs")]
                            record_login_diagnostic(page.media_dir.borrow().as_deref(), &seen,
                                "lives.login.popup_bloqueado", "WebKit bloqueou uma janela adicional do login.");
                        } else {
                            toast.show("Não foi possível abrir o login.", "Esta janela de autenticação não é compatível.");
                        }
                    }
                }
                None
            }
        });
        view.connect_load_failed({
            let page = Rc::downgrade(self);
            let owned = window.downgrade();
            let toast = toast.clone();
            #[cfg(feature = "dev-logs")]
            let seen = diagnostic_seen.clone();
            move |view, _, _, cause| {
                if !cause.matches(webkit6::NetworkError::Cancelled) {
                    if let (Some(page), Some(window)) = (page.upgrade(), owned.upgrade()) {
                        if page.account.get() == account && page.is_current_login_view(&window, view)
                            && (platform != Platform::Kick || page.login_owner.get() == Some((account, platform))) {
                            if let Some(dir) = page.media_dir.borrow().as_deref() {
                                crate::chrome_telemetry::report_failure(
                                    dir.parent().unwrap_or(dir),
                                    crate::chrome_telemetry::Diagnostic::LiveAccountLaunchFailed,
                                );
                            }
                            if platform == Platform::Kick {
                                toast.show("Página de login", "não carregou.");
                                #[cfg(feature = "dev-logs")]
                                record_login_diagnostic(page.media_dir.borrow().as_deref(), &seen,
                                    "lives.login.carga_nativa_falhou", "WebKit falhou ao carregar o documento principal do login.");
                            } else {
                                toast.show("Não foi possível carregar o login.", "Feche a janela e tente novamente.");
                            }
                        }
                    }
                }
                true
            }
        });
        view.connect_decide_policy({
            let page = Rc::downgrade(self);
            let owned = window.downgrade();
            let toast = toast.clone();
            #[cfg(feature = "dev-logs")]
            let seen = diagnostic_seen.clone();
            let expected_session = session.clone();
            move |view, decision, kind| {
                if kind != webkit6::PolicyDecisionType::NavigationAction { return false; }
                if let (Some(page), Some(window)) = (page.upgrade(), owned.upgrade()) {
                    if page.is_current_login_view(&window, view) {
                        page.login_generation.set(page.login_generation.get().wrapping_add(1));
                    }
                }
                let action = decision.downcast_ref::<webkit6::NavigationPolicyDecision>()
                    .and_then(|d| d.navigation_action());
                let uri = action.and_then(|a| a.request()).and_then(|r| r.uri());
                let neutral = uri.as_deref().is_some_and(|uri| {
                    kick_login_allows_blank(platform, uri, view.uri().as_deref(), || {
                        page.upgrade().zip(owned.upgrade()).is_some_and(|(page, window)| {
                            page.account.get() == account && page.shown_account.get() == account
                                && page.login_owner.get() == Some((account, Platform::Kick))
                                && page.is_current_login_view(&window, view) && page.root.is_mapped()
                                && window.is_visible() && view.is_mapped()
                                && page.is_current_profile_session(account, view, &expected_session)
                        })
                    })
                });
                let allowed = neutral || uri.as_deref().and_then(|uri| gtk::glib::Uri::parse(uri, gtk::glib::UriFlags::NONE).ok())
                    .is_some_and(|uri| {
                        let host = uri.host().map(|h| h.to_ascii_lowercase());
                        let domain = match platform { Platform::Twitch => "twitch.tv", Platform::Kick => "kick.com" };
                        uri.scheme() == "https" && host.as_deref().is_some_and(|h| h == domain || h.ends_with(&format!(".{domain}")))
                    });
                if !allowed {
                    if let (Some(page), Some(window)) = (page.upgrade(), owned.upgrade()) {
                        if page.account.get() == account && page.is_current_login_view(&window, view)
                            && (platform != Platform::Kick || page.login_owner.get() == Some((account, platform))) {
                            if platform == Platform::Kick {
                                #[cfg(feature = "dev-logs")]
                                record_login_diagnostic(page.media_dir.borrow().as_deref(), &seen,
                                    "lives.login.politica_bloqueada", "O Hub bloqueou uma navegação na janela de login.");
                            } else {
                                toast.show("Não foi possível continuar o login.", "A autenticação solicitou uma página não suportada.");
                            }
                        }
                    }
                    decision.ignore();
                    return true;
                }
                false
            }
        });
        if surface.is_none() { window.connect_close_request({
            let page = Rc::downgrade(self);
            move |window| {
                if let Some(page) = page.upgrade() {
                    if page.login_window.borrow().as_ref() == Some(window) {
                        page.login_window.borrow_mut().take();
                        page.login_owner.set(None);
                        #[cfg(feature = "dev-logs")]
                        if platform == Platform::Twitch { page.refresh_previews(); }
                    }
                }
                gtk::glib::Propagation::Proceed
            }
        }); }
        self.login_window.replace(Some(window.clone()));
        {
            self.login_owner.set(Some((account, platform)));
            self.login_generation.set(self.login_generation.get().wrapping_add(1));
            let page = Rc::downgrade(self);
            let owner = window.downgrade();
            view.connect_load_changed(move |view, event| {
                if event == webkit6::LoadEvent::Started {
                    if let (Some(page), Some(window)) = (page.upgrade(), owner.upgrade()) {
                        if page.is_current_login_view(&window, view) {
                            page.login_generation.set(page.login_generation.get().wrapping_add(1));
                        }
                    }
                }
            });
        }
        #[cfg(test)]
        view.load_html("<title>fixture login</title>", Some(platform.login_url()));
        #[cfg(not(test))]
        view.load_uri(platform.login_url());
        window.present();
        let page = Rc::downgrade(self);
        let owned = window.downgrade();
        let login_view = view.downgrade();
        let pending = Rc::new(Cell::new(false));
        #[cfg(feature = "dev-logs")]
        let seen = Rc::new(RefCell::new(std::collections::BTreeSet::new()));
        let script = crate::chrome_lives_media::login_identity_script(platform == Platform::Twitch);
        let identity_profile = if platform == Platform::Twitch {
            let profile = crate::chrome_lives_media::TWITCH_PROFILE_IDENTITY;
            // Only the validated settings field can establish ownership. A menu still identifies the visible login.
            format!("(() => {{ const identity = {profile}; return identity === '#profile_field' ? {script} : '#profile:' + identity; }})()")
        } else {
            String::new()
        };
        #[cfg(feature = "dev-logs")]
        let profile_script = format!("JSON.stringify([{identity_profile}, JSON.parse({}), JSON.parse({})])",
            include_str!("chrome_twitch_menu_probe.js").trim(), crate::chrome_lives_media::TWITCH_PROFILE_STRUCTURE);
        #[cfg(feature = "dev-logs")]
        let identity_profile = format!("JSON.stringify([{identity_profile}, JSON.parse({})])", include_str!("chrome_twitch_menu_probe.js").trim());
        #[cfg(feature = "dev-logs")]
        let script = if platform == Platform::Twitch {
            let structure = include_str!("chrome_twitch_menu_probe.js").trim();
            format!("JSON.stringify([{script}, JSON.parse({structure})])")
        } else {
            script
        };
        #[cfg(feature = "dev-logs")]
        let structure_seen = Rc::new(RefCell::new((None, std::collections::BTreeSet::new())));
        #[cfg(feature = "dev-logs")]
        let profile_state = Rc::new(RefCell::new(TwitchProfileProbeProgress::default()));
        let profile_session = session.clone();
        gtk::glib::timeout_add_local(std::time::Duration::from_secs(1), move || {
            let (Some(page), Some(window), Some(view)) = (page.upgrade(), owned.upgrade(), login_view.upgrade()) else {
                return gtk::glib::ControlFlow::Break;
            };
            if !page.is_current_login_view(&window, &view) || page.login_owner.get() != Some((account, platform)) {
                return gtk::glib::ControlFlow::Break;
            }
            if pending.get() || page.account.get() != account || page.shown_account.get() != account
                || !page.root.is_mapped() || !window.is_visible() || !view.is_mapped() || view.is_loading() {
                return gtk::glib::ControlFlow::Continue;
            }
            let Some(uri) = view.uri() else { return gtk::glib::ControlFlow::Continue };
            let expected = match platform { Platform::Twitch => "www.twitch.tv", Platform::Kick => "kick.com" };
            if !gtk::glib::Uri::parse(&uri, gtk::glib::UriFlags::NONE).ok().is_some_and(|u|
                u.scheme() == "https" && u.host().as_deref() == Some(expected) && u.userinfo().is_none() && matches!(u.port(), -1 | 443)) {
                return gtk::glib::ControlFlow::Continue;
            }
            let profile_eligible = platform == Platform::Twitch && is_twitch_profile_document(&uri);
            if profile_eligible && !page.is_current_profile_session(account, &view, &profile_session) {
                return gtk::glib::ControlFlow::Continue;
            }
            pending.set(true);
            let generation = page.login_generation.get();
            #[cfg(feature = "dev-logs")]
            let profile_attempt = if profile_eligible {
                profile_state.borrow_mut().next(generation)
            } else { None };
            #[cfg(feature = "dev-logs")]
            let selected_script = if profile_attempt.is_some() { &profile_script } else if profile_eligible { &identity_profile } else { &script };
            #[cfg(not(feature = "dev-logs"))]
            let selected_script = if profile_eligible { &identity_profile } else { &script };
            let profile_session = profile_session.clone();
            #[cfg(feature = "dev-logs")]
            let profile_state = profile_state.clone();
            let pending_done = pending.clone();
            let weak_page = Rc::downgrade(&page);
            let weak_window = window.downgrade();
            let weak_view = view.downgrade();
            #[cfg(feature = "dev-logs")]
            let seen = seen.clone();
            #[cfg(feature = "dev-logs")]
            let structure_seen = structure_seen.clone();
            view.evaluate_javascript(selected_script, Some("pokehub-login-identity"), None, gtk::gio::Cancellable::NONE, move |result| {
                pending_done.set(false);
                let (Some(page), Some(window), Some(view), Ok(value)) = (weak_page.upgrade(), weak_window.upgrade(), weak_view.upgrade(), result) else { return };
                #[cfg(test)]
                if profile_eligible {
                    let hook = page.profile_test_hook.borrow_mut().take();
                    if let Some(hook) = hook { hook(); }
                }
                if !value.is_string() || view.uri().as_deref() != Some(uri.as_str())
                    || (profile_eligible && !page.is_current_profile_session(account, &view, &profile_session)) { return }
                let raw = value.to_str();
                #[cfg(feature = "dev-logs")]
                let combined = if platform == Platform::Twitch {
                    let Ok(combined) = serde_json::from_str::<serde_json::Value>(&raw) else { return };
                    Some(combined)
                } else {
                    None
                };
                #[cfg(feature = "dev-logs")]
                let raw = match combined.as_ref() {
                    Some(combined) => {
                        let Some(identity) = combined.get(0).and_then(serde_json::Value::as_str) else { return };
                        identity
                    }
                    None => raw.as_str(),
                };
                #[cfg(feature = "dev-logs")]
                if page.is_current_login_view(&window, &view)
                    && page.login_owner.get() == Some((account, platform))
                    && page.account.get() == account && page.shown_account.get() == account
                    && page.login_generation.get() == generation && !view.is_loading() {
                    let dir = page.media_dir.borrow();
                    record_site_check(dir.as_deref(), &seen, "lives.login.sinal", raw.strip_prefix("#profile:").unwrap_or(raw));
                    if let Some(dir) = dir.as_deref()
                        && let Some((stage, summary)) = combined.as_ref().and_then(|value| twitch_menu_structure(value.get(1)?)) {
                        let mut seen = structure_seen.borrow_mut();
                        if seen.0 != Some(generation) {
                            seen.0 = Some(generation);
                            seen.1.clear();
                        }
                        if seen.1.insert(stage) {
                            crate::chrome_activity::emit(dir, None, "info", "lives.login.twitch_menu", &summary);
                        }
                    }
                    if let Some(attempt) = profile_attempt
                        && is_twitch_profile_document(&uri)
                        && page.root.is_mapped() && view.is_mapped() && window.is_visible()
                        && view.network_session().as_ref() == Some(&profile_session)
                        && page.media_sessions.borrow().get(usize::from(account.saturating_sub(1)))
                            .and_then(Option::as_ref) == Some(&profile_session)
                        && let Some(dir) = dir.as_deref()
                        && let Some(sample) = combined.as_ref().and_then(|value| value.get(2))
                        && let Some(summary) = twitch_profile_structure(sample)
                        && (sample.get("candidates").and_then(serde_json::Value::as_u64).unwrap_or(0) > 0
                            || (attempt == 10 && ["signin", "headings", "labels"].iter().any(|key|
                                sample.get(key).and_then(serde_json::Value::as_u64).unwrap_or(0) > 0))) {
                        let mut state = profile_state.borrow_mut();
                        if state.generation == Some(generation) && !state.recorded {
                            crate::chrome_activity::emit(dir, None, "info", "lives.login.twitch_profile", &summary);
                            state.record(generation);
                        }
                    }
                }
                page.confirm_login_identity(account, platform, &window, &view, generation, &raw);
            });
            gtk::glib::ControlFlow::Continue
        });
    }

    #[cfg(feature = "lives-media")]
    pub(crate) fn twitch_owner(&self, account: u8) -> Option<crate::chrome_lives_auto::TwitchOwner> {
        let i = usize::from(account.checked_sub(1)?);
        let profiles = self.twitch_profiles.borrow();
        let profile = profiles.get(i)?.as_ref()?;
        if self.twitch_logged_out.get()[i] || self.login_owner.get() == Some((account, Platform::Twitch))
            || profile.owner.account != account || profile.owner.generation != self.twitch_profile_generation.get()[i]
            || profile.until <= std::time::Instant::now()
            || self.confirmed_twitch_sessions.borrow()[i].as_ref() != Some(&profile.session)
            || self.media_sessions.borrow()[i].as_ref() != Some(&profile.session) {
            return None;
        }
        Some(profile.owner.clone())
    }

    #[cfg(feature = "lives-media")]
    fn publish_twitch_profile(&self, account: u8, session: &webkit6::NetworkSession, name: &str) {
        let i = usize::from(account - 1);
        let viewer = name.to_ascii_lowercase();
        let previous = self.twitch_owner(account);
        let changed = previous.as_ref().is_none_or(|owner| owner.viewer != viewer);
        let mut generations = self.twitch_profile_generation.get();
        if changed {
            generations[i] = generations[i].wrapping_add(1).max(1);
            self.twitch_profile_generation.set(generations);
        }
        let owner = crate::chrome_lives_auto::TwitchOwner { account, viewer, generation: generations[i] };
        // A visual recheck may refresh identity, but cannot grant or renew Auto.
        let auto_until = self.twitch_profiles.borrow()[i].as_ref()
            .filter(|profile| profile.owner == owner).and_then(|profile| profile.auto_until);
        self.confirmed_twitch_sessions.borrow_mut()[i] = Some(session.clone());
        self.twitch_profiles.borrow_mut()[i] = Some(VerifiedTwitch {
            owner, session: session.clone(), renewal_started: false, auto_until, until: std::time::Instant::now() + std::time::Duration::from_secs(30),
        });
        if changed {
            self.auto_twitch_proofs.borrow_mut()[i] = None;
            self.clear_twitch_owner_balances(account);
            #[cfg(feature = "dev-logs")]
            {
                self.points.reset_owner(account);
                self.sync_twitch_owner(account);
            }
            if self.shown_account.get() == account { self.sync_selected_hint(); }
        }
    }

    #[cfg(feature = "lives-media")]
    pub(super) fn revoke_twitch_profile(&self, account: u8) {
        let i = usize::from(account - 1);
        self.auto_twitch_proofs.borrow_mut()[i] = None;
        if self.twitch_profiles.borrow_mut()[i].take().is_some() {
            self.confirmed_twitch_sessions.borrow_mut()[i] = None;
            self.clear_twitch_owner_balances(account);
            #[cfg(feature = "dev-logs")]
            {
                self.points.reset_owner(account);
                self.sync_twitch_owner(account);
            }
            if self.shown_account.get() == account { self.sync_selected_hint(); }
        }
    }

    #[cfg(feature = "lives-media")]
    pub(crate) fn auto_twitch_confirmation(&self, _dir: &Path, account: u8) -> Option<std::time::Instant> {
        self.twitch_owner(account)?;
        if !self.twitch_auto_enabled(account) { return None }
        self.twitch_profiles.borrow()[usize::from(account - 1)].as_ref()?.auto_until
            .filter(|until| *until > std::time::Instant::now())
    }

    #[cfg(feature = "lives-media")]
    pub(crate) fn auto_balance_script(&self, account: u8, expected: &str) -> Option<String> {
        let channel = Channel::link(expected).filter(|channel| channel.platform == Platform::Twitch && channel.url() == expected)?;
        self.twitch_owner(account)?;
        let chat;
        let expected = if idleterino::enabled() {
            chat = channel.direct_routes().chat;
            chat.as_str()
        } else { expected };
        Some(format!(
            "(()=>{{if(location.href!=={})return '#scope';return ({TWITCH_CHAT_BALANCE});}})()",
            serde_json::to_string(expected).ok()?
        ))
    }

    #[cfg(feature = "lives-media")]
    fn current_auto_balance_scope(&self, account: u8) -> Option<AutoTwitchScope> {
        let index = usize::from(account.checked_sub(1)?);
        if self.twitch_logged_out.get().get(index) == Some(&true) { return None }
        let proofs = self.auto_twitch_proofs.borrow();
        let proof = proofs.get(index)?.as_ref()?;
        if proof.until <= std::time::Instant::now()
            || self.auto_twitch_scopes.borrow().get(index).and_then(Option::as_ref) != Some(&proof.scope)
            || self.media_sessions.borrow().get(index).and_then(Option::as_ref) != Some(&proof.session) {
            return None;
        }
        Some(proof.scope.clone())
    }

    #[cfg(feature = "lives-media")]
    pub(crate) fn paint_auto_balance(&self, account: u8, url: &str, points: Option<u64>) {
        if !(1..=4).contains(&account) { return }
        let Some(channel) = Channel::link(url)
            .filter(|channel| channel.platform == Platform::Twitch && channel.url() == url) else { return };
        let now = std::time::Instant::now();
        let scope = if points.is_some() {
            match self.twitch_owner(account) { Some(scope) => Some(scope), None => return }
        } else { None };
        let mut history = self.auto_balance_history.borrow_mut();
        history.retain(|entry| entry.scope.account != account || entry.channel != channel);
        if let (Some(points), Some(scope)) = (points, scope) {
            history.push(AutoBalanceHistory { scope, channel: channel.clone(), points, at: now });
        }
        drop(history);
        let shown = self.shown_account.get() == account && self.account.get() == account;
        if let Some(value) = points {
            if shown && self.direct_points_session().is_some() {
                self.remember_points(&channel, value);
            } else {
                self.watch_balance(account, &channel, value);
            }
        }
        if shown && self.selected.borrow().as_ref() != Some(&channel) { self.paint_saved_balance(&channel); }
    }

    #[cfg(feature = "lives-media")]
    fn clear_twitch_owner_balances(&self, account: u8) {
        if self.account.get() != account || self.shown_account.get() != account {
            self.clear_auto_balance_history(account, Platform::Twitch);
            return;
        }
        self.clear_platform_balance_history(Platform::Twitch);
        if self.selected.borrow().as_ref().is_some_and(|channel| channel.platform == Platform::Twitch) {
            self.invalidate_chat_balance();
        }
    }

    #[cfg(feature = "lives-media")]
    fn clear_auto_balance_history(&self, account: u8, platform: Platform) {
        if platform == Platform::Twitch { self.reset_watch_balances(account); }
        let mut removed = Vec::new();
        self.auto_balance_history.borrow_mut().retain(|entry| {
            if entry.scope.account == account && entry.channel.platform == platform {
                removed.push(entry.channel.clone());
                false
            } else { true }
        });
        if self.shown_account.get() != account { return }
        for channel in removed {
            if self.chat_balance.borrow().as_ref().is_some_and(|(owner, current, _)| *owner == account && current == &channel) { continue }
            if let Some(points) = self.historical_balance(&channel) {
                self.paint_chat_balance(&channel, Some(points), true);
            } else {
                self.paint_chat_balance(&channel, None, false);
            }
        }
    }

    #[cfg(feature = "lives-media")]
    fn cancel_auto_twitch_work(&self) {
        self.auto_twitch_generation.set(self.auto_twitch_generation.get().wrapping_add(1));
        let old = self.auto_twitch_work.borrow_mut().take();
        if let Some(work) = old { work.view.stop_loading(); }
    }

    #[cfg(feature = "lives-media")]
    fn abort_auto_twitch_deferred(self: &Rc<Self>, scope: &TwitchCheck, generation: u64,
        session: &webkit6::NetworkSession, view: &webkit6::WebView) {
        let current = self.auto_twitch_work.borrow().as_ref().is_some_and(|work|
            work.scope == *scope && work.generation == generation && work.session == *session && work.view == *view);
        if !current || self.auto_twitch_generation.get() != generation { return }
        self.revoke_twitch_profile(scope.account);
        self.auto_twitch_generation.set(generation.wrapping_add(1));
        let work = self.auto_twitch_work.borrow_mut().take();
        let weak = Rc::downgrade(self);
        gtk::glib::idle_add_local_once(move || {
            if let Some(work) = work { work.view.stop_loading(); }
            if let Some(page) = weak.upgrade() { page.resume_deferred_profile(); }
        });
    }

    #[cfg(feature = "lives-media")]
    fn resume_deferred_profile(self: &Rc<Self>) {
        if self.auto_twitch_foreground_waiting.replace(false) && self.root.is_mapped() { self.recheck_twitch_profile(); }
    }

    #[cfg(feature = "lives-media")]
    fn finish_auto_twitch(self: &Rc<Self>, dir: &Path, scope: &TwitchCheck, generation: u64,
        session: &webkit6::NetworkSession, view: &webkit6::WebView, value: Option<&str>) {
        let current = self.auto_twitch_work.borrow().as_ref().is_some_and(|work|
            work.scope == *scope && work.generation == generation && work.session == *session && work.view == *view);
        if !current || self.auto_twitch_generation.get() != generation { return }
        let index = usize::from(scope.account - 1);
        let status = crate::chrome_restock::load_lives_status(dir, scope.account);
        let same_session = self.media_sessions.borrow()[index].as_ref() == Some(session) && view.network_session().as_ref() == Some(session);
        let name = value.filter(|value| !value.is_empty() && value.len() <= 25 && value.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_'));
        if let Some(name) = name.filter(|_| same_session && !view.is_loading()
            && view.uri().as_deref().is_some_and(is_twitch_profile_document)
            && self.twitch_auto_enabled(scope.account) && !self.twitch_logged_out.get()[index]
            && self.login_owner.get() != Some((scope.account, Platform::Twitch))) {
            let now = std::time::Instant::now();
            self.publish_twitch_profile(scope.account, session, name);
            if let Some(profile) = self.twitch_profiles.borrow_mut()[index].as_mut() {
                profile.auto_until = Some(profile.until);
            }
            // A profile probe can confirm a game-bound operation only for its original document.
            self.auto_twitch_proofs.borrow_mut()[index] = scope.game.as_ref()
                .filter(|game| auto_twitch_scope(scope.account, &status).as_ref() == Some(*game))
                .map(|game| AutoTwitchProof { scope: game.clone(), session: session.clone(), until: now + std::time::Duration::from_secs(30) });
            self.auto_twitch_next.borrow_mut()[index] = Some(now + std::time::Duration::from_secs(20));
            if self.root.is_mapped() && self.account.get() == scope.account && self.shown_account.get() == scope.account
                && self.login_owner.get().is_none() && self.confirmed_twitch_sessions.borrow()[index].as_ref() == Some(session) {
                #[cfg(feature = "dev-logs")]
                self.points_viewer(name);
                show_login_identity(&self.login_controls[Platform::Twitch.index()], Platform::Twitch, Some(name));
            }
        } else {
            self.revoke_twitch_profile(scope.account);
        }
        self.cancel_auto_twitch_work();
        self.resume_deferred_profile();
    }

    #[cfg(feature = "lives-media")]
    pub(crate) fn tick_auto_twitch(self: &Rc<Self>, dir: &Path, statuses: &[crate::chrome_restock::Status; 4], surface_available: bool) {
        let logged_out = self.twitch_logged_out.get();
        let scopes: [Option<AutoTwitchScope>; 4] = std::array::from_fn(|index| {
            if logged_out[index] { None } else { auto_twitch_scope(index as u8 + 1, &statuses[index]) }
        });
        let now = std::time::Instant::now();
        let enabled: [bool; 4] = std::array::from_fn(|i| !logged_out[i] && self.twitch_auto_enabled(i as u8 + 1));
        for index in 0..4 {
            let slot = index as u8 + 1;
            self.auto_twitch_scopes.borrow_mut()[index] = scopes[index].clone();
            let invalid = self.auto_twitch_proofs.borrow()[index].as_ref().is_some_and(|proof|
                Some(&proof.scope) != scopes[index].as_ref() || proof.until <= now
                    || self.media_sessions.borrow()[index].as_ref() != Some(&proof.session));
            if invalid || !enabled[index] {
                self.auto_twitch_proofs.borrow_mut()[index] = None;
            }
            if self.twitch_profiles.borrow()[index].is_some() && self.twitch_owner(slot).is_none() {
                self.revoke_twitch_profile(slot);
                self.auto_twitch_next.borrow_mut()[index] = None;
            }
            if !enabled[index] {
                self.auto_twitch_next.borrow_mut()[index] = None;
                if let Some(profile) = self.twitch_profiles.borrow_mut()[index].as_mut() { profile.auto_until = None; }
            }
        }
        let invalid_work = self.auto_twitch_work.borrow().as_ref().is_some_and(|work| {
            let index = usize::from(work.scope.account - 1);
            !enabled[index] || self.media_sessions.borrow()[index].as_ref() != Some(&work.session)
        });
        if invalid_work { self.cancel_auto_twitch_work(); self.resume_deferred_profile(); }
        if self.auto_twitch_work.borrow().is_some() || self.profile_recheck.borrow().is_some() || self.login_owner.get().is_some() { return }
        let cursor = self.auto_twitch_cursor.get();
        for offset in 0..4 {
            let index = (cursor + offset) % 4;
            if !enabled[index] {
                let slot = index as u8 + 1;
                if !self.viewing_twitch_slot(slot) || self.balance_login_suspended.get()[Platform::Twitch.index()] { continue }
                let Some(owner) = self.twitch_owner(slot) else { continue };
                // One attempt per valid proof, leaving the probe timeout plus one tick.
                if let Some(profile) = self.twitch_profiles.borrow_mut()[index].as_mut()
                    && !profile.renewal_started && profile.until <= now + std::time::Duration::from_secs(12) {
                    profile.renewal_started = true;
                } else { continue }
                self.auto_twitch_cursor.set((index + 1) % 4);
                self.begin_profile_recheck(Some(owner.generation));
                break;
            }
            if !surface_available { continue }
            let scope = TwitchCheck { account: index as u8 + 1, game: scopes[index].clone() };
            if self.auto_twitch_next.borrow()[index].is_some_and(|at| at > now) { continue }
            self.auto_twitch_cursor.set((index + 1) % 4);
            self.auto_twitch_next.borrow_mut()[index] = Some(now + std::time::Duration::from_secs(20));
            self.start_auto_twitch(dir, scope);
            break;
        }
    }

    #[cfg(feature = "lives-media")]
    fn start_auto_twitch(self: &Rc<Self>, dir: &Path, scope: TwitchCheck) {
        use webkit6::prelude::*;
        let Some(session) = self.media_session(scope.account) else { return };
        let view = Media::new_view(&session);
        let Some(manager) = view.user_content_manager() else { return };
        const WORLD: &str = "pokehub-profile-recheck";
        const HANDLER: &str = "pokehubProfileRecheck";
        if !manager.register_script_message_handler(HANDLER, Some(WORLD)) { return }
        let generation = self.auto_twitch_generation.get();
        let weak_page = Rc::downgrade(self); let weak_view = view.downgrade();
        let expected_session = session.clone(); let expected_scope = scope.clone(); let root = dir.to_path_buf();
        manager.connect_script_message_received(Some(HANDLER), move |_, value| {
            let (Some(page), Some(view)) = (weak_page.upgrade(), weak_view.upgrade()) else { return };
            if !value.is_string() { return }
            let name = value.to_str().to_string();
            #[cfg(test)]
            if page.auto_twitch_hold.replace(false) {
                let weak = Rc::downgrade(&page); let view = view.clone(); let session = expected_session.clone(); let scope = expected_scope.clone(); let dir = root.clone();
                page.auto_twitch_delivery.replace(Some(Box::new(move || {
                    if let Some(page) = weak.upgrade() { page.finish_auto_twitch(&dir, &scope, generation, &session, &view, Some(&name)); }
                })));
                return;
            }
            page.finish_auto_twitch(&root, &expected_scope, generation, &expected_session, &view, Some(&name));
        });
        view.connect_create(|_, _| None);
        let reject = {
            let weak = Rc::downgrade(self); let scope = scope.clone(); let session = session.clone();
            Rc::new(move |view: &webkit6::WebView| if let Some(page) = weak.upgrade() {
                page.abort_auto_twitch_deferred(&scope, generation, &session, view);
            })
        };
        view.connect_script_dialog({ let reject = reject.clone(); move |view, _dialog| { reject(view); true } });
        view.connect_authenticate({ let reject = reject.clone(); move |view, request| { reject(view); request.cancel(); true } });
        view.connect_permission_request(move |view, request| { reject(view); request.deny(); true });
        view.connect_decide_policy({
            let weak = Rc::downgrade(self); let root = dir.to_path_buf(); let scope = scope.clone(); let session = session.clone();
            move |view, decision, kind| {
                if kind != webkit6::PolicyDecisionType::NavigationAction { return false }
                let uri = decision.downcast_ref::<webkit6::NavigationPolicyDecision>().and_then(|d| d.navigation_action()).and_then(|a| a.request()).and_then(|r| r.uri());
                if !uri.as_deref().is_some_and(is_twitch_profile_document) {
                    decision.ignore();
                    if let Some(page) = weak.upgrade() { page.finish_auto_twitch(&root, &scope, generation, &session, view, None); }
                    return true;
                }
                false
            }
        });
        view.connect_load_failed({
            let weak = Rc::downgrade(self); let root = dir.to_path_buf(); let scope = scope.clone(); let session = session.clone();
            move |view, _, _, _| { if let Some(page) = weak.upgrade() { page.finish_auto_twitch(&root, &scope, generation, &session, view, None); } true }
        });
        view.connect_uri_notify({
            let weak = Rc::downgrade(self); let root = dir.to_path_buf(); let scope = scope.clone(); let session = session.clone();
            move |view| if view.uri().as_deref().is_some_and(|uri| !is_twitch_profile_document(uri)) {
                if let Some(page) = weak.upgrade() { page.finish_auto_twitch(&root, &scope, generation, &session, view, None); }
            }
        });
        view.connect_web_process_terminated({
            let weak = Rc::downgrade(self); let root = dir.to_path_buf(); let scope = scope.clone(); let session = session.clone();
            move |view, _| if let Some(page) = weak.upgrade() { page.finish_auto_twitch(&root, &scope, generation, &session, view, None); }
        });
        view.connect_load_changed({
            let weak = Rc::downgrade(self); let root = dir.to_path_buf(); let scope = scope.clone(); let session = session.clone(); let source = profile_recheck_script();
            move |view, event| {
                if event != webkit6::LoadEvent::Finished { return }
                let Some(page) = weak.upgrade() else { return };
                let current = page.auto_twitch_work.borrow().as_ref().is_some_and(|work| work.scope == scope && work.generation == generation && work.session == session && work.view == *view);
                if !current { return }
                if !page.twitch_auto_enabled(scope.account) || page.twitch_logged_out.get()[usize::from(scope.account - 1)]
                    || page.media_sessions.borrow()[usize::from(scope.account - 1)].as_ref() != Some(&session)
                    || !view.uri().as_deref().is_some_and(is_twitch_profile_document) {
                    page.finish_auto_twitch(&root, &scope, generation, &session, view, None);
                    return;
                }
                view.evaluate_javascript(&source, Some(WORLD), None, gtk::gio::Cancellable::NONE, |_| {});
            }
        });
        self.auto_twitch_work.replace(Some(AutoTwitchWork { scope: scope.clone(), generation, session: session.clone(), view: view.clone() }));
        #[cfg(test)] self.auto_twitch_starts.set(self.auto_twitch_starts.get() + 1);
        let weak = Rc::downgrade(self); let root = dir.to_path_buf(); let expected = view.downgrade(); let timeout_scope = scope.clone(); let timeout_session = session.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_secs(10), move || {
            if let (Some(page), Some(view)) = (weak.upgrade(), expected.upgrade()) {
                page.finish_auto_twitch(&root, &timeout_scope, generation, &timeout_session, &view, None);
            }
        });
        #[cfg(test)]
        {
            let html = self.profile_recheck_fixture.borrow()[usize::from(scope.account - 1)].clone();
            if let Some(html) = html { view.load_html(&html, Some("https://www.twitch.tv/settings/profile")); return }
        }
        let Some(request) = profile_recheck_request("https://www.twitch.tv/settings/profile") else {
            self.finish_auto_twitch(dir, &scope, generation, &session, &view, None); return;
        };
        view.load_request(&request);
    }

    #[cfg(feature = "lives-media")]
    fn cancel_profile_recheck(&self) {
        self.profile_recheck_generation.set(self.profile_recheck_generation.get().wrapping_add(1));
        let old = self.profile_recheck.borrow_mut().take();
        if let Some((_, _, _, view)) = old { view.stop_loading(); }
    }

    #[cfg(feature = "lives-media")]
    fn apply_profile_recheck(&self, account: u8, generation: u64, session: &webkit6::NetworkSession,
        view: &webkit6::WebView, name: &str, renewal: Option<u64>) {
        let current = self.profile_recheck.borrow().as_ref().is_some_and(|(owner, rev, stored, v)|
            *owner == account && *rev == generation && stored == session && v == view);
        if !current || self.profile_recheck_generation.get() != generation { return }
        if self.account.get() != account || self.shown_account.get() != account || !self.root.is_mapped()
            || self.login_owner.get().is_some_and(|(_, platform)| platform == Platform::Twitch)
            || renewal.is_some_and(|expected| self.balance_login_suspended.get()[Platform::Twitch.index()]
                || self.twitch_owner(account).is_none_or(|owner| owner.generation != expected))
            || !self.is_current_profile_session(account, view, session) {
            self.cancel_profile_recheck();
            return;
        }
        if view.is_loading() || !view.uri().as_deref().is_some_and(is_twitch_profile_document) { return }
        if name == "#anonymous" {
            self.forget_twitch_confirmation(account);
            let mut logged_out = self.twitch_logged_out.get();
            logged_out[usize::from(account - 1)] = true;
            self.twitch_logged_out.set(logged_out);
            return;
        }
        if name.is_empty() || name.len() > 25 || !name.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'_') { return }
        self.publish_twitch_profile(account, session, name);
        #[cfg(feature = "dev-logs")]
        self.points_viewer(name);
        let index = Platform::Twitch.index();
        if self.balance_login_suspended.get()[index] {
            let mut resume = self.balance_resume_revision.get();
            resume[index] = Some((account, self.chat_balance_revision.get()));
            self.balance_resume_revision.set(resume);
            if idleterino::enabled() && let Some(channel) = self.selected.borrow().as_ref()
                && channel.platform == Platform::Twitch && self.loaded_channel.borrow().as_ref() == Some(channel)
                && let Some((_, media)) = self.media.borrow().as_ref().filter(|(slot, _)| *slot == account) {
                media.chat.load_uri(&channel.direct_routes().chat);
            }
        }
        show_login_identity(&self.login_controls[Platform::Twitch.index()], Platform::Twitch, Some(name));
        self.cancel_profile_recheck();
    }

    #[cfg(feature = "lives-media")]
    pub(crate) fn forget_twitch_confirmation(&self, account: u8) {
        let index = usize::from(account - 1);
        if self.auto_twitch_work.borrow().as_ref().is_some_and(|work| work.scope.account == account) {
            self.cancel_auto_twitch_work();
        }
        if self.profile_recheck.borrow().as_ref().is_some_and(|(slot, ..)| *slot == account) {
            self.cancel_profile_recheck();
        }
        self.confirmed_twitch_sessions.borrow_mut()[index] = None;
        self.revoke_twitch_profile(account);
        self.auto_twitch_next.borrow_mut()[index] = None;
        #[cfg(feature = "dev-logs")]
        { self.program.borrow_mut()[index] = program::Account::default(); }
        if self.account.get() != account || self.shown_account.get() != account {
            self.clear_auto_balance_history(account, Platform::Twitch);
            return;
        }
        #[cfg(feature = "dev-logs")]
        self.clear_default_chat();
        #[cfg(feature = "dev-logs")]
        self.points.viewer.take();
        #[cfg(feature = "dev-logs")]
        { self.points.list_changed.set(true); self.twitch_menu.popdown(); self.refresh_twitch_feed(); self.update_twitch_details(); }
        self.clear_platform_balance_history(Platform::Twitch);
        if self.selected.borrow().as_ref().is_some_and(|channel| channel.platform == Platform::Twitch) {
            self.invalidate_chat_balance();
        }
        show_login_identity(&self.login_controls[Platform::Twitch.index()], Platform::Twitch, None);
    }

    #[cfg(feature = "lives-media")]
    fn recheck_twitch_profile(self: &Rc<Self>) {
        self.begin_profile_recheck(None);
    }

    #[cfg(feature = "lives-media")]
    fn begin_profile_recheck(self: &Rc<Self>, renewal: Option<u64>) {
        use webkit6::prelude::*;
        self.cancel_profile_recheck();
        let account = self.shown_account.get();
        let Some(index) = account.checked_sub(1).map(usize::from).filter(|index| *index < 4) else { return };
        if self.account.get() != account || !self.root.is_mapped()
            || self.login_owner.get().is_some_and(|(_, platform)| platform == Platform::Twitch) { return }
        if self.twitch_logged_out.get()[index] { return }
        let confirmed = self.confirmed_twitch_sessions.borrow()[index].clone();
        let session = if let Some(session) = confirmed {
            if self.media_sessions.borrow()[index].as_ref() != Some(&session) { return }
            session
        } else {
            let Some(session) = self.media_session(account) else { return };
            session
        };
        if renewal.is_none() {
            show_login_identity(&self.login_controls[Platform::Twitch.index()], Platform::Twitch, None);
        }
        self.auto_twitch_foreground_waiting.set(false);
        let auto_scope = self.auto_twitch_work.borrow().as_ref().map(|work|
            work.scope.account == account && work.session == session);
        if let Some(shared) = auto_scope {
            let confirmed = self.confirmed_twitch_sessions.borrow()[index].as_ref() == Some(&session);
            self.auto_twitch_foreground_waiting.set(!shared || !confirmed);
            return;
        }
        let view = Media::new_view(&session);
        let Some(manager) = view.user_content_manager() else { return };
        const WORLD: &str = "pokehub-profile-recheck";
        const HANDLER: &str = "pokehubProfileRecheck";
        if !manager.register_script_message_handler(HANDLER, Some(WORLD)) { return }
        let source = profile_recheck_script();
        let generation = self.profile_recheck_generation.get();
        let weak_page = Rc::downgrade(self);
        let weak_view = view.downgrade();
        let expected_session = session.clone();
        manager.connect_script_message_received(Some(HANDLER), move |_, value| {
            let (Some(page), Some(view)) = (weak_page.upgrade(), weak_view.upgrade()) else { return };
            if !value.is_string() { return }
            let name = value.to_str().to_string();
            #[cfg(test)]
            if name != "#anonymous" {
                if page.profile_recheck_delivery.borrow().is_some() { return }
                if page.profile_recheck_hold.replace(false) {
                    let weak = Rc::downgrade(&page); let session = expected_session.clone();
                    page.profile_recheck_delivery.replace(Some(Box::new(move || {
                        if let Some(page) = weak.upgrade() { page.apply_profile_recheck(account, generation, &session, &view, &name, renewal); }
                    })));
                    return;
                }
            }
            page.apply_profile_recheck(account, generation, &expected_session, &view, &name, renewal);
        });
        view.connect_create(|_, _| None);
        view.connect_decide_policy({
            let weak = Rc::downgrade(self);
            move |view, decision, kind| {
                if kind != webkit6::PolicyDecisionType::NavigationAction { return false }
                let uri = decision.downcast_ref::<webkit6::NavigationPolicyDecision>()
                    .and_then(|d| d.navigation_action()).and_then(|a| a.request()).and_then(|r| r.uri());
                if !uri.as_deref().is_some_and(is_twitch_profile_document) {
                    decision.ignore();
                    if let Some(page) = weak.upgrade().filter(|p| p.profile_recheck.borrow().as_ref().is_some_and(|(_, rev, _, current)| *rev == generation && current == view)) {
                        page.cancel_profile_recheck();
                    }
                    return true;
                }
                false
            }
        });
        view.connect_load_failed({
            let weak = Rc::downgrade(self);
            move |view, _, _, _| {
                if let Some(page) = weak.upgrade().filter(|p| p.profile_recheck.borrow().as_ref().is_some_and(|(_, rev, _, current)| *rev == generation && current == view)) {
                    page.cancel_profile_recheck();
                }
                true
            }
        });
        view.connect_uri_notify({
            let weak = Rc::downgrade(self);
            move |view| {
                if view.uri().as_deref().is_some_and(|uri| !is_twitch_profile_document(uri)) {
                    if let Some(page) = weak.upgrade().filter(|p| p.profile_recheck.borrow().as_ref().is_some_and(|(_, rev, _, current)| *rev == generation && current == view)) {
                        page.cancel_profile_recheck();
                    }
                }
            }
        });
        view.connect_web_process_terminated({
            let weak = Rc::downgrade(self);
            move |view, _| {
                if let Some(page) = weak.upgrade().filter(|p| p.profile_recheck.borrow().as_ref().is_some_and(|(_, rev, _, current)| *rev == generation && current == view)) {
                    page.cancel_profile_recheck();
                }
            }
        });
        view.connect_load_changed({
            let weak = Rc::downgrade(self); let session = session.clone();
            move |view, event| {
                if event != webkit6::LoadEvent::Finished { return }
                let Some(page) = weak.upgrade() else { return };
                if page.profile_recheck_generation.get() != generation || page.account.get() != account
                    || page.shown_account.get() != account || !page.root.is_mapped()
                    || !view.uri().as_deref().is_some_and(is_twitch_profile_document)
                    || !page.is_current_profile_session(account, view, &session)
                    || !page.profile_recheck.borrow().as_ref().is_some_and(|(_, rev, _, current)| *rev == generation && current == view) { return }
                view.evaluate_javascript(&source, Some(WORLD), None, gtk::gio::Cancellable::NONE, |_| {});
            }
        });
        self.profile_recheck.replace(Some((account, generation, session, view.clone())));
        let weak = Rc::downgrade(self);
        gtk::glib::timeout_add_local_once(std::time::Duration::from_secs(10), move || {
            if let Some(page) = weak.upgrade()
                && page.profile_recheck_generation.get() == generation
            {
                page.cancel_profile_recheck();
            }
        });
        #[cfg(test)]
        {
            let html = self.profile_recheck_fixture.borrow()[index].clone();
            if let Some(html) = html {
                view.load_html(&html, Some("https://www.twitch.tv/settings/profile"));
                return;
            }
        }
        let Some(request) = profile_recheck_request("https://www.twitch.tv/settings/profile") else {
            self.cancel_profile_recheck();
            return;
        };
        view.load_request(&request);
    }

    #[cfg(feature = "lives-media")]
    fn is_current_profile_session(&self, account: u8, view: &webkit6::WebView, session: &webkit6::NetworkSession) -> bool {
        view.network_session().as_ref() == Some(session)
            && self.media_sessions.borrow().get(usize::from(account.saturating_sub(1))).and_then(Option::as_ref) == Some(session)
            && self.media.borrow().as_ref().is_none_or(|(owner, media)|
                *owner == account && media.player.network_session().as_ref() == Some(session))
    }

    #[cfg(feature = "lives-media")]
    fn is_current_login_view(&self, window: &gtk::Window, view: &webkit6::WebView) -> bool {
        self.login_window.borrow().as_ref() == Some(window)
            && view.root().as_ref() == Some(window.upcast_ref())
    }

    #[cfg(feature = "lives-media")]
    fn confirm_login_identity(&self, account: u8, platform: Platform, window: &gtk::Window, view: &webkit6::WebView, generation: u64, name: &str) -> bool {
        let expected = match platform { Platform::Twitch => "www.twitch.tv", Platform::Kick => "kick.com" };
        let valid_uri = view.uri().as_deref().and_then(|u| gtk::glib::Uri::parse(u, gtk::glib::UriFlags::NONE).ok())
            .is_some_and(|uri| uri.scheme() == "https" && uri.host().as_deref() == Some(expected) && uri.userinfo().is_none() && matches!(uri.port(), -1 | 443));
        let twitch_profile = platform == Platform::Twitch && view.uri().as_deref().is_some_and(is_twitch_profile_document);
        let verified = name.strip_prefix("#profile:").filter(|_| twitch_profile);
        let name = verified.unwrap_or(name);
        let valid_name = !name.is_empty() && name.len() <= 25 && name.bytes().all(|b|
            b.is_ascii_alphanumeric() || b == b'_' || (platform == Platform::Kick && b == b'-'));
        if !valid_uri || !valid_name || view.is_loading() || !self.root.is_mapped() || !view.is_mapped() || !window.is_visible()
            || self.account.get() != account || self.shown_account.get() != account
            || self.login_owner.get() != Some((account, platform)) || self.login_generation.get() != generation
            || !self.is_current_login_view(window, view) {
            return false;
        }
        let Some(session) = view.network_session().filter(|session| self.is_current_profile_session(account, view, session)) else { return false };
        self.close_login();
        if platform == Platform::Twitch {
            let index = usize::from(account.saturating_sub(1));
            if let Some(current) = self.confirmed_twitch_sessions.borrow_mut().get_mut(index) {
                *current = Some(session.clone());
                let mut logged_out = self.twitch_logged_out.get();
                logged_out[index] = false;
                self.twitch_logged_out.set(logged_out);
            }
            if let Some(viewer) = verified {
                self.publish_twitch_profile(account, &session, viewer);
            }
            #[cfg(feature = "dev-logs")]
            self.points_viewer(name);
        }
        #[cfg(feature = "dev-logs")]
        if platform == Platform::Kick {
            if let Some(current) = self.confirmed_kick_sessions.borrow_mut().get_mut(usize::from(account.saturating_sub(1))) {
                *current = Some((session, name.to_owned()));
            }
        }
        let index = platform.index();
        if self.balance_login_suspended.get()[index] {
            let mut resume = self.balance_resume_revision.get();
            resume[index] = Some((account, self.chat_balance_revision.get()));
            self.balance_resume_revision.set(resume);
        }
        show_login_identity(&self.login_controls[platform.index()], platform, Some(name));
        let selected = self.selected.borrow().clone();
        if let Some(channel) = selected.filter(|channel| channel.platform == platform && self.loaded_channel.borrow().as_ref() == Some(channel)) {
            if let Some((_, media)) = self.media.borrow().as_ref().filter(|(owner, _)| *owner == account) {
                #[cfg(feature = "dev-logs")]
                if (platform == Platform::Kick || twitch_profile) && uses_official_first(platform) && !self.video_cover.is_visible() {
                    self.channel_fallback_deferred.set(true);
                    self.channel_pilot_stable_count.set(0);
                    media.player.stop_loading();
                    media.player.load_uri("about:blank");
                    media.player.set_visible(false);
                }
                if idleterino::enabled() {
                    media.chat.load_uri(&channel.direct_routes().chat);
                } else if !twitch_profile {
                    if media.player.is_visible() { media.load_video(platform == Platform::Twitch, &channel.name); }
                    if media.chat.is_visible() { media.load_chat(platform == Platform::Twitch, &channel.name); }
                }
            }
        }
        true
    }

    #[cfg(feature = "lives-media")]
    fn paint_chat_balance(&self, channel: &Channel, points: Option<u64>, historical: bool) {
        let buttons = self.selection_buttons.borrow();
        let Some(index) = buttons.iter().position(|(row, _)| row == channel) else { return };
        let rows = self.balance_rows.borrow();
        let Some((inline, compact)) = rows.get(index) else { return };
        let text = points.map(grouped_digits).unwrap_or_else(|| "—".into());
        let description = points.map(|p| if historical { format!("Último saldo observado: {} pontos; pode ter mudado", grouped_digits(p)) } else { format!("Saldo: {} pontos", grouped_digits(p)) })
            .unwrap_or_else(|| "Saldo indisponível".to_owned());
        inline.set_text(&text);
        if inline.has_css_class("tw-points") {
            if let Some(reading) = inline.parent() { reading.set_tooltip_text(Some(&description)); }
        }
        if let Some(coin) = inline.prev_sibling() { coin.set_visible(points.is_some()); }
        inline.set_tooltip_text(Some(&description));
        inline.update_property(&[gtk::accessible::Property::Label(&description)]);
        buttons[index].1.update_property(&[gtk::accessible::Property::Description(&description)]);
        compact.show(points);
        #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
        if channel.platform==Platform::Twitch { self.update_twitch_detail(&channel.name); }
    }

    #[cfg(feature = "lives-media")]
    fn clear_chat_balance(&self) {
        let previous = self.chat_balance.borrow_mut().take();
        if let Some((_, channel, _)) = previous { self.paint_saved_balance(&channel); }
    }

    #[cfg(feature = "lives-media")]
    fn remember_points(&self, channel: &Channel, value: u64) {
        self.watch_balance(self.shown_account.get(), channel, value);
        let mut history = self.balance_history.borrow_mut();
        history.retain(|(row, _, _)| row != channel);
        history.push((channel.clone(), value, std::time::Instant::now()));
    }

    #[cfg(feature = "lives-media")]
    fn paint_saved_balance(&self, channel: &Channel) {
        let points = self.historical_balance(channel);
        self.paint_chat_balance(channel, points, points.is_some());
    }

    #[cfg(feature = "lives-media")]
    fn direct_points_session(&self) -> Option<webkit6::NetworkSession> {
        let account = self.account.get();
        let i = usize::from(account.checked_sub(1)?);
        if !idleterino::enabled() || self.shown_account.get() != account
            || (self.auto_scope.borrow().is_none() && self.twitch_owner(account).is_none())
            || self.balance_login_suspended.get()[Platform::Twitch.index()]
            || self.twitch_logged_out.get().get(i) != Some(&false) { return None }
        let session = self.confirmed_twitch_sessions.borrow()[i].clone()?;
        (self.media_sessions.borrow()[i].as_ref() == Some(&session)).then_some(session)
    }

    #[cfg(feature = "lives-media")]
    fn historical_balance(&self, channel: &Channel) -> Option<u64> {
        let account = self.account.get();
        let direct = idleterino::enabled() && channel.platform == Platform::Twitch;
        if self.shown_account.get() != account || (self.auto_scope.borrow().is_none() && self.twitch_owner(account).is_none())
            || (self.selected.borrow().as_ref() == Some(channel) && !direct) { return None }
        let auto_scope = self.twitch_owner(account);
        // The restored profile value is for display only. It never renews balance_at.
        #[cfg(feature = "dev-logs")]
        if direct && self.direct_points_session().is_some()
            && let Some(owner) = auto_scope.as_ref()
            && let Ok(accounts) = self.program.try_borrow()
            && let Some(a) = accounts.get(usize::from(account - 1)).filter(|a| a.matches_owner(owner))
            && let Some(points) = a.channels.get(&channel.name).and_then(|live| live.balance)
        {
            return Some(points);
        }
        let auto = self.auto_balance_history.borrow().iter()
            .filter(|entry| entry.scope.account == account && entry.channel == *channel
                && entry.at.elapsed() < std::time::Duration::from_secs(60)
                && auto_scope.as_ref() == Some(&entry.scope))
            .map(|entry| (entry.points, entry.at)).max_by_key(|(_, at)| *at);
        let confirmed = direct && self.direct_points_session().is_some();
        let manual = self.balance_history.borrow().iter()
            .filter(|(row, _, at)| row == channel && (confirmed || !direct && at.elapsed() < std::time::Duration::from_secs(60)))
            .map(|(_, value, at)| (*value, *at)).max_by_key(|(_, at)| *at);
        auto.into_iter().chain(manual).max_by_key(|(_, at)| *at).map(|(points, _)| points)
    }

    #[cfg(feature = "lives-media")]
    fn clear_balance_history(&self) {
        #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
        self.points.cancel();
        let previous: Vec<Channel> = std::mem::take(&mut *self.balance_history.borrow_mut())
            .into_iter().map(|(channel, _, _)| channel).collect();
        for channel in previous {
            self.paint_saved_balance(&channel);
        }
    }

    #[cfg(feature = "lives-media")]
    fn clear_platform_balance_history(&self, platform: Platform) {
        if platform == Platform::Twitch { self.reset_watch_balances(self.account.get()); }
        #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
        if platform == Platform::Twitch { self.points.cancel(); }
        let mut removed = Vec::new();
        self.balance_history.borrow_mut().retain(|(row, _, _)| {
            if row.platform == platform { removed.push(row.clone()); false } else { true }
        });
        let account = self.account.get();
        self.auto_balance_history.borrow_mut().retain(|entry| {
            if entry.scope.account == account && entry.channel.platform == platform {
                removed.push(entry.channel.clone());
                false
            } else { true }
        });
        for row in removed {
            self.paint_chat_balance(&row, None, false);
        }
    }

    #[cfg(feature = "lives-media")]
    fn expire_balance_history(&self) {
        let mut expired = Vec::new();
        let confirmed = self.direct_points_session().is_some();
        self.balance_history.borrow_mut().retain(|(channel, _, at)| {
            let keep = if channel.platform == Platform::Twitch && idleterino::enabled() {
                confirmed
            } else { at.elapsed() < std::time::Duration::from_secs(60) };
            if !keep { expired.push(channel.clone()); }
            keep
        });
        self.auto_balance_history.borrow_mut().retain(|entry| {
            if entry.at.elapsed() < std::time::Duration::from_secs(60) { true }
            else { expired.push(entry.channel.clone()); false }
        });
        for channel in expired {
            if self.selected.borrow().as_ref() != Some(&channel) {
                self.paint_saved_balance(&channel);
            }
        }
    }

    #[cfg(feature = "lives-media")]
    fn invalidate_chat_balance(&self) {
        self.chat_balance_revision.set(self.chat_balance_revision.get().wrapping_add(1));
        self.clear_chat_balance();
    }

    #[cfg(feature = "lives-media")]
    fn suspend_balance_for_login(&self, platform: Platform) {
        let index = platform.index();
        let mut suspended = self.balance_login_suspended.get();
        suspended[index] = true;
        self.balance_login_suspended.set(suspended);
        let mut resume = self.balance_resume_revision.get();
        resume[index] = None;
        self.balance_resume_revision.set(resume);
        self.clear_platform_balance_history(platform);
        if self.selected.borrow().as_ref().is_some_and(|channel| channel.platform == platform) {
            self.invalidate_chat_balance();
        }
    }

    #[cfg(feature = "lives-media")]
    fn resume_balance_after_chat_load(&self, account: u8, view: &webkit6::WebView) {
        use webkit6::prelude::*;
        let Some(channel) = self.selected.borrow().clone() else { return };
        let index = channel.platform.index();
        if !self.balance_login_suspended.get()[index]
            || self.login_owner.get().is_some_and(|(_, platform)| platform == channel.platform)
            || self.account.get() != account || self.shown_account.get() != account
            || self.loaded_channel.borrow().as_ref() != Some(&channel)
            || !view.is_mapped() || view.is_loading()
            || !self.owns_visible_chat(account, view)
            || !view.uri().as_deref().is_some_and(|uri| self.accepts_visible_chat_uri(account, &channel, view, uri)) { return }
        let resume = self.balance_resume_revision.get();
        let Some((confirmed_account, before)) = resume[index] else { return };
        if confirmed_account != account || self.chat_balance_revision.get() == before { return }
        if channel.platform == Platform::Twitch && !self.confirmed_twitch_chat_session(account, view) { return }
        let mut suspended = self.balance_login_suspended.get();
        suspended[index] = false;
        self.balance_login_suspended.set(suspended);
        let mut resume = self.balance_resume_revision.get();
        resume[index] = None;
        self.balance_resume_revision.set(resume);
        #[cfg(feature = "dev-logs")]
        if channel.platform == Platform::Twitch {
            self.bind_current_twitch_program();
            // The list may already have refreshed while login suspended its controls.
            self.points.list_changed.set(true);
        }
    }

    #[cfg(feature = "lives-media")]
    fn owns_visible_chat(&self, account: u8, view: &webkit6::WebView) -> bool {
        #[cfg(feature = "dev-logs")]
        if let Some(pilot) = self.channel_pilot.borrow().as_ref().filter(|pilot| pilot.accepted.is_some() && !pilot.separate_chat) {
            return pilot.account == account && pilot.view == *view;
        }
        self.media.try_borrow().is_ok_and(|media| media.as_ref().is_some_and(|(owner, media)| {
            *owner == account && media.chat == *view
        }))
    }

    #[cfg(feature = "lives-media")]
    fn confirmed_twitch_chat_session(&self, account: u8, view: &webkit6::WebView) -> bool {
        self.confirmed_twitch_sessions.borrow()
            .get(usize::from(account.saturating_sub(1))).and_then(Option::as_ref)
            .is_some_and(|session| self.is_current_profile_session(account, view, session))
    }

    #[cfg(feature = "lives-media")]
    fn accepts_visible_chat_uri(&self, account: u8, channel: &Channel, view: &webkit6::WebView, uri: &str) -> bool {
        if channel.platform == Platform::Twitch
            && self.twitch_logged_out.get().get(usize::from(account.saturating_sub(1))) == Some(&true)
        {
            return false;
        }
        #[cfg(feature = "dev-logs")]
        {
            let pilot = self.channel_pilot.borrow().as_ref().and_then(|pilot| {
                let accepted = pilot.accepted?;
                (pilot.view == *view).then_some((pilot.ticket, pilot.rects,
                    pilot.channel == *channel && uri == pilot.uri && accepted == pilot.navigation.get()))
            });
            if let Some((ticket, rects, current_document)) = pilot {
                return current_document && self.channel_pilot_current(ticket, view, rects)
                    && match channel.platform {
                        Platform::Twitch => self.confirmed_twitch_chat_session(account, view),
                        Platform::Kick => self.confirmed_kick_sessions.borrow()
                            .get(usize::from(account.saturating_sub(1))).and_then(Option::as_ref)
                            .is_some_and(|(session, _)| self.is_current_profile_session(account, view, session)),
                    };
            }
        }
        if idleterino::enabled() {
            return uri == channel.direct_routes().chat && match channel.platform {
                Platform::Twitch => self.confirmed_twitch_chat_session(account, view),
                #[cfg(feature = "dev-logs")]
                Platform::Kick => self.confirmed_kick_sessions.borrow()
                    .get(usize::from(account.saturating_sub(1))).and_then(Option::as_ref)
                    .is_some_and(|(session, _)| self.is_current_profile_session(account, view, session)),
                #[cfg(not(feature = "dev-logs"))]
                Platform::Kick => false,
            };
        }
        is_selected_chat_uri(uri, channel)
    }

    #[cfg(feature = "lives-media")]
    fn apply_chat_balance(&self, account: u8, channel: &Channel, view: &webkit6::WebView, revision: u64, uri: &str, points: Option<u64>) {
        if self.chat_balance_revision.get() != revision
            || self.account.get() != account || self.shown_account.get() != account
            || self.balance_login_suspended.get()[channel.platform.index()]
            || self.selected.borrow().as_ref() != Some(channel) || self.loaded_channel.borrow().as_ref() != Some(channel)
            || !self.root.is_mapped() || !view.is_mapped() || view.is_loading() || view.uri().as_deref() != Some(uri)
            || !self.owns_visible_chat(account, view) || !self.accepts_visible_chat_uri(account, channel, view, uri) { return }
        let points = points.filter(|&value| value != 0 || channel.platform != Platform::Twitch
            || self.confirmed_twitch_chat_session(account, view));
        if points.is_none() {
            // A transiently missing points component is not a sign-out.
            if channel.platform != Platform::Twitch || self.direct_points_session().is_none() {
                self.clear_platform_balance_history(channel.platform);
            }
        } else if channel.platform == Platform::Twitch && (self.auto_scope.borrow().is_some() || self.twitch_owner(account).is_some())
            && let Some(value) = points {
            self.remember_points(channel, value);
        }
        let next = points.map(|points| (account, channel.clone(), points));
        if *self.chat_balance.borrow() == next { return }
        if let Some((_, _, value)) = next.as_ref() {
            self.paint_chat_balance(channel, Some(*value), false);
            self.chat_balance.replace(next);
        } else {
            self.clear_chat_balance();
        }
    }

    #[cfg(feature = "lives-media")]
    fn observe_chat_balance(self: &Rc<Self>, chat: &webkit6::WebView, account: u8) {
        use webkit6::prelude::*;
        let check_owner = move |page: &LivesPage, view: &webkit6::WebView| {
            page.account.get() == account && page.shown_account.get() == account
                && view.parent().is_some() && page.owns_visible_chat(account, view)
        };
        chat.connect_load_changed({
            let page = Rc::downgrade(self);
            move |view, event| {
                if let Some(page) = page.upgrade().filter(|page| check_owner(page, view)) {
                    if event == webkit6::LoadEvent::Started {
                        page.invalidate_chat_balance();
                    } else if event == webkit6::LoadEvent::Finished
                        && page.selected.borrow().as_ref().is_some_and(|channel| view.uri().as_deref().is_some_and(|uri| is_selected_chat_uri(uri, channel))) {
                        page.resume_balance_after_chat_load(account, view);
                    }
                }
            }
        });
        chat.connect_decide_policy({
            let page = Rc::downgrade(self);
            move |view, _, kind| {
                if kind == webkit6::PolicyDecisionType::NavigationAction {
                    if let Some(page) = page.upgrade().filter(|page| check_owner(page, view)) {
                        page.invalidate_chat_balance();
                    }
                }
                false
            }
        });
        let page = Rc::downgrade(self);
        let view = chat.downgrade();
        let pending = Rc::new(Cell::new(false));
        #[cfg(feature = "dev-logs")]
        self.watch_bonus(chat, account);
        #[cfg(feature = "dev-logs")]
        let seen = Rc::new(RefCell::new(std::collections::BTreeSet::new()));
        #[cfg(feature = "dev-logs")]
        let sign_in_visible = Rc::new(Cell::new(false));
        gtk::glib::timeout_add_local(std::time::Duration::from_secs(1), move || {
            let (Some(page), Some(view)) = (page.upgrade(), view.upgrade()) else { return gtk::glib::ControlFlow::Break };
            if view.parent().is_none() { return gtk::glib::ControlFlow::Break }
            page.expire_balance_history();
            let Some(channel) = page.selected.borrow().clone() else { return gtk::glib::ControlFlow::Continue };
            let parked = page.parked_manual_scope(account, &channel, &view);
            let current = check_owner(&page, &view)
                && page.loaded_channel.borrow().as_ref() == Some(&channel)
                && (page.root.is_mapped() || parked.is_some()) && view.is_mapped() && !view.is_loading();
            if !current || pending.get() || page.balance_login_suspended.get()[channel.platform.index()] { return gtk::glib::ControlFlow::Continue }
            let Some(uri) = view.uri() else { page.clear_chat_balance(); return gtk::glib::ControlFlow::Continue };
            if !page.accepts_visible_chat_uri(account, &channel, &view, &uri) {
                #[cfg(feature = "dev-logs")]
                record_site_check(page.media_dir.borrow().as_deref(), &seen, "lives.saldo.sinal", "#scope");
                page.clear_chat_balance();
                return gtk::glib::ControlFlow::Continue;
            }
            if idleterino::enabled() && channel.platform == Platform::Twitch && view.width() > 0 {
                // The native points panel needs 295 CSS pixels plus the chat gutters.
                let zoom = (f64::from(view.width()) / 320.0).clamp(0.64, 1.0);
                if (view.zoom_level() - zoom).abs() > 0.001 {
                    view.set_zoom_level(zoom);
                }
            }
            pending.set(true);
            #[cfg(feature = "dev-logs")]
            let started = std::time::Instant::now();
            let revision = page.chat_balance_revision.get();
            let weak_page = Rc::downgrade(&page);
            let weak_view = view.downgrade();
            let channel = channel.clone();
            let pending_done = pending.clone();
            #[cfg(feature = "dev-logs")]
            let seen = seen.clone();
            #[cfg(feature = "dev-logs")]
            let sign_in_visible = sign_in_visible.clone();
            let script = match channel.platform { Platform::Twitch => TWITCH_CHAT_BALANCE, Platform::Kick => KICK_CHAT_BALANCE };
            #[cfg(feature = "dev-logs")]
            let kick_name = if channel.platform == Platform::Kick && page.channel_pilot.borrow()
                .as_ref().is_some_and(|pilot| pilot.view == view)
            {
                page.confirmed_kick_sessions.borrow().get(usize::from(account.saturating_sub(1)))
                    .and_then(Option::as_ref).map(|(_, name)| name.clone())
            } else { None };
            #[cfg(feature = "dev-logs")]
            let owned_script = kick_name.as_ref().map(|name| {
                let expected = serde_json::to_string(name).expect("a string serializes to JSON");
                let identity = crate::chrome_lives_media::login_identity_script(false);
                format!("(()=>{{const identity=({identity});return identity==={expected}?({script}):typeof identity==='string'&&!identity.startsWith('#')?'#kick_identity_mismatch':identity;}})()")
            });
            #[cfg(feature = "dev-logs")]
            let script = owned_script.as_deref().unwrap_or(script);
            #[cfg(test)]
            let script = if page.chat_balance_test_error.replace(false) { "throw new Error('fixture')" } else { script };
            let world = if channel.platform == Platform::Twitch { twitch_balance_world() } else { Some("pokehub-chat-balance") };
            view.evaluate_javascript(script, world, None, gtk::gio::Cancellable::NONE, move |result| {
                pending_done.set(false);
                let (Some(page), Some(view)) = (weak_page.upgrade(), weak_view.upgrade()) else { return };
                let raw = result.ok().filter(|value| value.is_string()).map(|value| value.to_str());
                let points = raw.as_deref().and_then(parse_chat_balance);
                #[cfg(feature = "dev-logs")]
                if points.is_some() && channel.platform == Platform::Twitch
                    && !page.current_points_read(account, &channel.name, started) { return }
                if let Some(scope) = parked {
                    if page.chat_balance_revision.get() == revision && view.is_mapped()
                        && page.parked_manual_scope(account,&channel,&view).as_ref()==Some(&scope)
                    {
                        if raw.as_deref()==Some("#twitch_signin") {page.forget_twitch_confirmation(account);return}
                        if points.is_some() {page.paint_auto_balance(account,&channel.url(),points);}
                    }
                    return;
                }
                #[cfg(feature = "dev-logs")]
                if page.chat_balance_revision.get() == revision
                    && page.account.get() == account && page.shown_account.get() == account
                    && !page.balance_login_suspended.get()[channel.platform.index()]
                    && page.selected.borrow().as_ref() == Some(&channel)
                    && page.loaded_channel.borrow().as_ref() == Some(&channel)
                    && page.root.is_mapped() && view.is_mapped() && !view.is_loading()
                    && view.uri().as_deref() == Some(uri.as_str())
                    && page.owns_visible_chat(account, &view)
                    && page.accepts_visible_chat_uri(account, &channel, &view, &uri)
                {
                    let code = match raw.as_deref() {
                        Some(raw) if raw.starts_with('#') => raw,
                        Some(_) if points.is_some() => "#detected",
                        Some(_) => "#invalid_number",
                        None => "#read_failed",
                    };
                    record_site_check(page.media_dir.borrow().as_deref(), &seen, "lives.saldo.sinal", code);
                    if channel.platform == Platform::Twitch {
                        let signed_out = code == "#twitch_signin";
                        if !sign_in_visible.replace(signed_out) && signed_out
                            && page.confirmed_twitch_chat_session(account, &view)
                        {
                            page.recheck_twitch_profile();
                        }
                    }
                    if let Some(expected_name) = kick_name.as_deref().filter(|_| points.is_none()) {
                        page.clear_platform_balance_history(channel.platform);
                        if code == "#kick_identity_mismatch"
                            && let Some(confirmed) = page.confirmed_kick_sessions.borrow_mut().get_mut(usize::from(account.saturating_sub(1)))
                            && confirmed.as_ref().is_some_and(|(_, name)| name == expected_name)
                        {
                            confirmed.take();
                        }
                        page.invalidate_chat_balance();
                        return;
                    }
                }
                #[cfg(test)]
                if page.chat_balance_test_hold.replace(false) {
                    page.chat_balance_test_value.set(points);
                    let page_weak = Rc::downgrade(&page);
                    page.chat_balance_test_delivery.replace(Some(Box::new(move || {
                        if let Some(page) = page_weak.upgrade() {
                            #[cfg(feature = "dev-logs")]
                            if points.is_some() && channel.platform == Platform::Twitch
                                && !page.current_points_read(account, &channel.name, started) { return }
                            page.apply_chat_balance(account, &channel, &view, revision, &uri, points);
                        }
                    })));
                    return;
                }
                page.apply_chat_balance(account, &channel, &view, revision, &uri, points);
            });
            gtk::glib::ControlFlow::Continue
        });
    }

    #[cfg(feature = "lives-media")]
    fn observe_media_errors(
        self: &Rc<Self>,
        view: &webkit6::WebView,
        account: u8,
        code: &'static str,
        message: &'static str,
    ) {
        let diagnostic_dir = self.media_dir.borrow().clone();
        let clear_balance_on_error = {
            let page = Rc::downgrade(self);
            move |view: &webkit6::WebView, terminated: bool| {
                if code == "chat" && let Some(page) = page.upgrade()
                    && page.account.get() == account && page.shown_account.get() == account
                    && page.owns_visible_chat(account, view)
                {
                    let selected = page.selected.borrow().clone();
                    let platform = selected.as_ref().filter(|channel| page.loaded_channel.borrow().as_ref() == Some(*channel)).map(|channel| channel.platform);
                    if let Some(platform) = platform
                        && (terminated || platform != Platform::Twitch || page.direct_points_session().is_none()) {
                        page.clear_platform_balance_history(platform);
                    }
                    page.invalidate_chat_balance();
                }
            }
        };
        let pending_uri = Rc::new(RefCell::new(None::<String>));
        view.connect_load_changed({
            let pending_uri = pending_uri.clone();
            move |view, event| match event {
                webkit6::LoadEvent::Started | webkit6::LoadEvent::Redirected => {
                    pending_uri.replace(view.uri().map(|uri| uri.to_string()));
                }
                webkit6::LoadEvent::Finished => { pending_uri.borrow_mut().take(); }
                _ => {}
            }
        });
        view.connect_load_failed({
            let toast = self.error.clone();
            let dir = diagnostic_dir.clone();
            let pending_uri = pending_uri.clone();
            let page = Rc::downgrade(self);
            let clear_balance_on_error = clear_balance_on_error.clone();
            move |view, _, uri, error| {
                if error.matches(webkit6::NetworkError::Cancelled) {
                    return true;
                }
                let pending = pending_uri.borrow();
                let current = pending.as_deref().map_or_else(|| view.uri().as_deref() == Some(uri), |pending| pending == uri);
                if view.parent().is_some() && current && uri != "about:blank" {
                    let was_mapped = view.is_mapped();
                    let owned = page.upgrade().is_some_and(|page| {
                        page.account.get() == account && page.shown_account.get() == account
                            && page.media.borrow().as_ref().is_some_and(|(owner, media)| {
                                *owner == account && media.player == view.clone()
                            })
                    });
                    if code == "video" && was_mapped && owned
                        && let Some(dir) = dir.as_deref()
                    {
                        crate::chrome_telemetry::report_failure(
                            dir.parent().unwrap_or(dir),
                            crate::chrome_telemetry::Diagnostic::LivePlaybackLoadFailed,
                        );
                    }
                    view.set_visible(false);
                    if was_mapped {
                        let offered = code == "video" && page.upgrade().is_some_and(|page| {
                            page.offer_video_retry(view, account, message)
                        });
                        if !offered {
                            toast.show(message, "Selecione o canal para tentar de novo.");
                        }
                    }
                    clear_balance_on_error(view, false);
                }
                true
            }
        });
        view.connect_web_process_terminated({
            let toast = self.error.clone();
            let dir = diagnostic_dir.clone();
            let page = Rc::downgrade(self);
            move |view, reason| {
                if view.parent().is_none() || view.uri().is_none_or(|uri| uri == "about:blank") {
                    return;
                }
                if let Some(dir) = dir.as_deref() {
                    let detail = match reason {
                        webkit6::WebProcessTerminationReason::Crashed => "Processo WebKit encerrou inesperadamente.",
                        webkit6::WebProcessTerminationReason::ExceededMemoryLimit => "Processo WebKit excedeu o limite de memória.",
                        webkit6::WebProcessTerminationReason::TerminatedByApi => "Processo WebKit encerrado pela API.",
                        _ => "Processo WebKit encerrado por motivo desconhecido.",
                    };
                    crate::chrome_activity::emit(dir, Some(account), "erro",
                        &format!("lives.{code}.processo_encerrado"), detail);
                }
                let was_mapped = view.is_mapped();
                view.set_visible(false);
                clear_balance_on_error(view, true);
                if !was_mapped {
                    return;
                }
                if code == "video" && reason == webkit6::WebProcessTerminationReason::Crashed
                    && page.upgrade().is_some_and(|page| !page.video_crash_retried.get())
                {
                    let Some(revision) = page.upgrade().map(|page| page.video_recovery_revision.get()) else { return };
                    let page = page.clone();
                    let failed = view.downgrade();
                    gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(350), move || {
                        let (Some(page), Some(failed)) = (page.upgrade(), failed.upgrade()) else {
                            return;
                        };
                        if !page.root.is_mapped() || page.video_crash_retried.get()
                            || page.video_recovery_revision.get() != revision
                            || !page.media.borrow().as_ref().is_some_and(|(owner, media)| {
                                *owner == account && media.player == failed && !failed.is_visible()
                            })
                        {
                            return;
                        }
                        let selected = page.selected.borrow().clone();
                        if let Some(channel) = selected {
                            page.video_crash_retried.set(true);
                            page.retry_video(&channel);
                        }
                    });
                    return;
                }
                let offered = code == "video"
                    && matches!(reason, webkit6::WebProcessTerminationReason::Crashed | webkit6::WebProcessTerminationReason::ExceededMemoryLimit)
                    && page.upgrade().is_some_and(|page| page.offer_video_retry(view, account, message));
                if !offered {
                    toast.show(message, "Selecione o canal para tentar de novo.");
                }
            }
        });
    }

    #[cfg(feature = "lives-media")]
    fn offer_video_retry(self: &Rc<Self>, view: &webkit6::WebView, account: u8, message: &str) -> bool {
        let Some(uri) = view.uri().map(|uri| uri.to_string()).filter(|uri| uri != "about:blank") else {
            return false;
        };
        let Some(channel) = self.selected.borrow().clone()
            .filter(|channel| self.loaded_channel.borrow().as_ref() == Some(channel)) else {
            return false;
        };
        let current_view = self.media.try_borrow().is_ok_and(|slot| slot.as_ref().is_some_and(|(owner, media)| {
            *owner == account && media.player == *view
        }));
        if self.account.get() != account || self.shown_account.get() != account
            || !self.root.is_mapped() || self.video_cover.is_visible()
            || view.parent().is_none() || view.is_visible() || !current_view
        {
            return false;
        }
        let revision = self.video_recovery_revision.get();
        self.error.show_action(message, "Tentar novamente o vídeo", {
            let page = Rc::downgrade(self);
            let failed = view.downgrade();
            move || {
                let (Some(page), Some(view)) = (page.upgrade(), failed.upgrade()) else { return };
                let current_view = page.media.try_borrow().is_ok_and(|slot| slot.as_ref().is_some_and(|(owner, media)| {
                    *owner == account && media.player == view
                }));
                let valid = page.account.get() == account && page.shown_account.get() == account
                    && page.root.is_mapped() && !page.video_cover.is_visible()
                    && page.video_recovery_revision.get() == revision
                    && page.selected.borrow().as_ref() == Some(&channel)
                    && page.loaded_channel.borrow().as_ref() == Some(&channel)
                    && view.parent().is_some() && !view.is_visible() && !view.is_loading()
                    && view.uri().as_deref() == Some(uri.as_str()) && current_view;
                if valid {
                    page.retry_video(&channel);
                }
            }
        });
        true
    }

    #[cfg(feature = "lives-media")]
    fn attach_video(self: &Rc<Self>, player: &webkit6::WebView, account: u8) {
        self.player.root.add_overlay(player);
        if !self.twitch_pair.get() {
            self.single_video_cover.observe(player, &self.player.root);
        }
        if self.video_cover.parent().is_some() {
            self.player.root.remove_overlay(&self.video_cover);
        }
        self.player.root.add_overlay(&self.video_cover);
        player.set_can_focus(!self.video_cover.is_visible());
        player.set_can_target(!self.video_cover.is_visible());
        if idleterino::enabled() {
            if !self.direct_players.borrow().values().any(|owner| owner.player == *player) {
                self.observe_media_errors(player, account, "video", "Não foi possível carregar o vídeo.");
            }
            return;
        }
        player.connect_map({
            let page = Rc::downgrade(self);
            move |_| if let Some(page) = page.upgrade() { page.resume_automatic_pause(); }
        });
        player.connect_load_changed({
            let page = Rc::downgrade(self);
            move |view, event| {
                if event == webkit6::LoadEvent::Started && view.parent().is_some() {
                    if let Some(page) = page.upgrade() {
                        page.invalidate_video_recovery();
                        page.error.clear_action();
                    }
                }
            }
        });
        let manager = player.user_content_manager();
        let monitor = TwitchMonitor::new();
        #[cfg(feature = "dev-logs")]
        if let Some(dir) = self.media_dir.borrow().as_deref() {
            if manager.is_none() { crate::chrome_activity::emit(dir, None, "info", "lives.video.monitor", "manager_unavailable"); }
            if monitor.is_none() { crate::chrome_activity::emit(dir, None, "info", "lives.video.monitor", "seed_unavailable"); }
        }
        if let (Some(manager), Some(monitor)) = (manager, monitor) {
            let page = Rc::downgrade(self);
            let view = player.downgrade();
            let state = monitor.clone();
            if manager.register_script_message_handler("pokehubStall", Some("pokehub-lives-v1")) {
                manager.connect_script_message_received(Some("pokehubStall"), move |_, value| {
                    let (Some(page), Some(view)) = (page.upgrade(), view.upgrade()) else { return };
                    let channel = page.selected.borrow().clone();
                    let valid = page.account.get() == account && page.shown_account.get() == account
                        && page.root.is_mapped() && view.is_mapped() && view.is_visible() && !view.is_loading()
                        && !page.video_cover.is_visible()
                        && view.uri().as_deref() == Some(crate::chrome_lives_media::EMBED_ORIGIN)
                        && channel.as_ref().is_some_and(|c| c.platform == Platform::Twitch)
                        && page.loaded_channel.borrow().as_ref() == channel.as_ref()
                        && page.media.borrow().as_ref().is_some_and(|(owner, m)| *owner == account && m.player == view);
                    let message = value.to_str().to_string();
                    #[cfg(feature = "dev-logs")]
                    {
                        let owned = page.account.get() == account && page.shown_account.get() == account
                            && page.media.borrow().as_ref().is_some_and(|(owner, m)| *owner == account && m.player == view);
                        if owned {
                            if message.split(':').nth(1) == Some("summary") && !valid { return; }
                            if let Some(code) = state.borrow_mut().diagnostic(&message) {
                                if let Some(dir) = page.media_dir.borrow().as_deref() {
                                    crate::chrome_activity::emit(dir, None, "info", "lives.video.monitor", &code.to_string());
                                }
                                return;
                            }
                            if !valid { page.trace_twitch(&state, "scope_inactive"); }
                        }
                    }
                    if !valid || !state.borrow_mut().begin_stall(&message) { return }
                    let Some(channel) = channel else { return };
                    let revision = page.video_recovery_revision.get();
                    let weak_page = Rc::downgrade(&page);
                    let weak_view = view.downgrade();
                    let check_state = state.clone();
                    view.call_async_javascript_function(
                        "return window.twitchRecoveryEligible?.() === true;",
                        None, None, None, gtk::gio::Cancellable::NONE,
                        move |result| {
                            let (Some(page), Some(view)) = (weak_page.upgrade(), weak_view.upgrade()) else { return };
                            let current = page.account.get() == account && page.shown_account.get() == account
                                && page.video_recovery_revision.get() == revision
                                && page.selected.borrow().as_ref() == Some(&channel)
                                && page.loaded_channel.borrow().as_ref() == Some(&channel)
                                && page.root.is_mapped() && view.is_mapped() && view.is_visible() && !view.is_loading()
                                && !page.video_cover.is_visible()
                                && view.uri().as_deref() == Some(crate::chrome_lives_media::EMBED_ORIGIN)
                                && page.media.borrow().as_ref().is_some_and(|(owner, m)| *owner == account && m.player == view);
                            let technically_eligible = current && result.is_ok_and(|v| v.is_boolean() && v.to_boolean());
                            #[cfg(feature = "dev-logs")]
                            if current {
                                let code = if technically_eligible { "program_phase_unknown" } else { "ineligible" };
                                page.trace_twitch(&check_state, code);
                            }
                            // The SDK cannot verify the ad phase of this player.
                            if !check_state.borrow_mut().finish_stall(&message, false) { return }
                            if current && !technically_eligible { page.reset_twitch_observation(); }
                        },
                    );
                });
                let state = monitor.clone();
                #[cfg(feature = "dev-logs")]
                let page = Rc::downgrade(self);
                player.connect_decide_policy(move |view, _, kind| {
                    if kind == webkit6::PolicyDecisionType::NavigationAction {
                        #[cfg(feature = "dev-logs")]
                        state.borrow_mut().set_install_reason(crate::chrome_lives_media::InstallReason::Navigation);
                        let installed = state.borrow_mut().install(view, true);
                        #[cfg(feature = "dev-logs")]
                        if !installed { if let Some(page) = page.upgrade() { page.trace_twitch(&state, "install_failed"); } }
                        #[cfg(not(feature = "dev-logs"))]
                        let _ = installed;
                    }
                    false
                });
                #[cfg(feature = "dev-logs")]
                monitor.borrow_mut().set_install_reason(crate::chrome_lives_media::InstallReason::Initial);
                let installed = monitor.borrow_mut().install(player, false);
                #[cfg(feature = "dev-logs")]
                self.trace_twitch(&monitor, if installed { "installed" } else { "install_failed" });
                #[cfg(not(feature = "dev-logs"))]
                let _ = installed;
                let state = monitor.clone();
                player.connect_visible_notify(move |view| {
                    #[cfg(feature = "dev-logs")]
                    state.borrow_mut().set_install_reason(crate::chrome_lives_media::InstallReason::Visibility);
                    state.borrow_mut().install(view, false);
                });
                self.twitch_monitor.replace(Some((player.clone(), monitor)));
            } else {
                #[cfg(feature = "dev-logs")]
                if let Some(dir) = self.media_dir.borrow().as_deref() {
                    crate::chrome_activity::emit(dir, None, "info", "lives.video.monitor", "handler_unavailable");
                }
            }
        }
        self.observe_media_errors(player, account, "video", "Não foi possível carregar o vídeo.");
    }

    #[cfg(feature = "lives-media")]
    fn retry_video(self: &Rc<Self>, channel: &Channel) {
        #[cfg(feature = "dev-logs")]
        if self.channel_fallback_deferred.get()
            || self.video_cover.parent().as_ref() == Some(self.channel_pilot_surface.upcast_ref()) {
            return;
        }
        if !self.root.is_mapped() || self.loaded_channel.borrow().as_ref() != Some(channel) {
            return;
        }
        if idleterino::enabled() {
            let current = self.media.borrow().as_ref().map(|(slot, media)| (*slot, media.player.clone()));
            let Some((account, view)) = current.filter(|(slot, _)| *slot == self.shown_account.get() && *slot == self.account.get()) else { return };
            if self.direct_registered(account, &channel.url(), &view) {
                self.invalidate_video_recovery();
                view.set_visible(true);
                view.load_uri(&channel.direct_routes().player);
                return;
            }
        }
        let mut slot = self.media.borrow_mut();
        let Some((account, media)) = slot.as_mut().filter(|(owner, _)| {
            *owner == self.shown_account.get() && *owner == self.account.get()
        }) else {
            return;
        };
        let Some(session) = media.player.network_session() else {
            return;
        };
        self.invalidate_video_recovery();
        self.twitch_monitor.borrow_mut().take();
        self.detach_video(&media.player);
        media.player.stop_loading();
        media.player.load_uri("about:blank");
        media.player = Media::new_view(&session);
        self.attach_video(&media.player, *account);
        if idleterino::enabled() {
            idleterino::start(self, *account, &channel.url(), &media.player, &channel.direct_routes().player);
            drop(slot);
            self.refresh_previews();
        } else {
            media.load_video(channel.platform == Platform::Twitch, &channel.name);
        }
    }

    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    fn trace_twitch(&self, state: &Rc<RefCell<TwitchMonitor>>, code: &str) {
        if let Some(dir) = self.media_dir.borrow().as_deref() {
            if let Some(code) = state.borrow_mut().report(code) {
                crate::chrome_activity::emit(dir, None, "info", "lives.video.monitor", code);
            }
        }
    }

    #[cfg(feature = "lives-media")]
    fn reset_twitch_observation(&self) {
        if let Some((view, monitor)) = self.twitch_monitor.borrow().as_ref() {
            #[cfg(feature = "dev-logs")]
            monitor.borrow_mut().set_install_reason(crate::chrome_lives_media::InstallReason::Reset);
            monitor.borrow_mut().install(view, false);
        }
    }

    #[cfg(feature = "lives-media")]
    fn invalidate_video_visibility(&self) {
        self.video_recovery_revision.set(self.video_recovery_revision.get().wrapping_add(1));
        self.manual_video_revision.set(None);
        if let Some(pending) = self.pending_automatic_pause.borrow_mut().as_mut() { pending.checking = false; }
    }

    #[cfg(feature = "lives-media")]
    fn invalidate_video_recovery(&self) {
        self.invalidate_video_visibility();
        self.pending_automatic_pause.borrow_mut().take();
    }

    #[cfg(feature = "lives-media")]
    fn resume_automatic_pause(self: &Rc<Self>) {
        use webkit6::prelude::*;
        let Some(pending) = self.pending_automatic_pause.borrow().clone() else { return };
        if pending.checking || !self.root.is_mapped() || self.video_cover.is_visible() || !pending.view.is_mapped() || !pending.view.is_visible() { return; }
        let valid = self.account.get() == pending.account && self.shown_account.get() == pending.account
            && self.selected.borrow().as_ref() == Some(&pending.channel)
            && self.loaded_channel.borrow().as_ref() == Some(&pending.channel)
            && self.media.borrow().as_ref().is_some_and(|(owner, m)| *owner == pending.account && m.player == pending.view)
            && !pending.view.is_loading() && pending.view.uri().as_deref() == Some(crate::chrome_lives_media::EMBED_ORIGIN)
            && pending.monitor.borrow().navigation_generation() == pending.navigation
            && std::time::Instant::now() < pending.deadline;
        if !valid { self.pending_automatic_pause.borrow_mut().take(); return; }
        if let Some(p) = self.pending_automatic_pause.borrow_mut().as_mut() { p.checking = true; }
        let revision = self.video_recovery_revision.get();
        let weak = Rc::downgrade(self);
        pending.view.clone().call_async_javascript_function(
            "return await (window.pendingTwitchAutomaticPause?.() ?? null);", None, None, None,
            gtk::gio::Cancellable::NONE, move |result| {
                let Some(page) = weak.upgrade() else { return };
                if page.video_recovery_revision.get() != revision { return; }
                let same = page.pending_automatic_pause.borrow().as_ref().is_some_and(|p| p.id == pending.id)
                    && page.account.get() == pending.account && page.shown_account.get() == pending.account
                    && page.selected.borrow().as_ref() == Some(&pending.channel)
                    && page.loaded_channel.borrow().as_ref() == Some(&pending.channel)
                    && page.root.is_mapped() && pending.view.is_mapped() && pending.view.is_visible() && !page.video_cover.is_visible()
                    && !pending.view.is_loading() && pending.view.uri().as_deref() == Some(crate::chrome_lives_media::EMBED_ORIGIN)
                    && pending.monitor.borrow().navigation_generation() == pending.navigation
                    && page.media.borrow().as_ref().is_some_and(|(owner, m)| *owner == pending.account && m.player == pending.view)
                    && std::time::Instant::now() < pending.deadline;
                if !same { page.pending_automatic_pause.borrow_mut().take(); return; }
                page.pending_automatic_pause.borrow_mut().take();
                let Some(id) = result.ok().map(|v| v.to_str()).filter(|id| gtk::glib::uuid_string_is_valid(id)) else { return };
                let args = gtk::glib::VariantDict::new(None);
                args.insert("request", id.as_str());
                let weak = Rc::downgrade(&page);
                pending.view.clone().call_async_javascript_function(
                    "return await (window.playTwitchAfterRecoveryPause?.(request, true) ?? 'interrupted');",
                    Some(&args.end()), None, None, gtk::gio::Cancellable::NONE, move |result| {
                        let Some(page) = weak.upgrade() else { return };
                        if page.video_recovery_revision.get() != revision || page.account.get() != pending.account
                            || page.selected.borrow().as_ref() != Some(&pending.channel) { return; }
                        if !result.is_ok_and(|value| matches!(value.to_str().as_str(), "requested" | "interrupted")) {
                            if let Some(dir) = page.media_dir.borrow().as_deref() {
                                crate::chrome_activity::emit(dir, Some(pending.account), "erro", "lives.video.retomada", "Reprodução sem confirmação.");
                            }
                            page.error.show("Não foi possível retomar o vídeo.", "Use o controle de reprodução da Twitch.");
                        }
                    });
            },
        );
    }

    #[cfg(feature = "lives-media")]
    fn cancel_selection_resume(&self) {
        if let Some(timer) = self.selection_resume_timer.borrow_mut().take() {
            timer.remove();
        }
    }

    #[cfg(feature = "lives-media")]
    fn resume_video(self: &Rc<Self>, channel: &Channel, auto_attempt: Option<(Rc<RefCell<TwitchMonitor>>, String)>) {
        use webkit6::prelude::*;

        if idleterino::enabled() {
            if auto_attempt.is_none() { self.resume_direct(channel); }
            return;
        }
        let automatic = auto_attempt.is_some();
        if !automatic && self.manual_video_revision.get() == Some(self.video_recovery_revision.get()) { return; }
        if channel.platform != Platform::Twitch {
            if !automatic { self.invalidate_video_recovery(); self.reset_twitch_observation(); }
            self.retry_video(channel);
            return;
        }
        #[cfg(feature = "dev-logs")]
        if !automatic && let Some(pilot) = self.channel_pilot.borrow().as_ref()
            .filter(|p| p.channel == *channel && p.view.can_target())
        {
            let view = &pilot.view;
            let (ticket, rects, navigation) = (pilot.ticket, pilot.rects, pilot.navigation.get());
            if self.video_cover.is_visible() || !view.is_mapped() || view.is_loading()
                || view.uri().as_deref() != Some(&pilot.uri)
                || !self.channel_pilot_current(ticket, view, rects) { return; }
            let weak = Rc::downgrade(self);
            let revision = self.video_recovery_revision.get();
            self.manual_video_revision.set(Some(revision));
            view.call_async_javascript_function(
                "return await globalThis.pokehubResumeChannel?.();",
                None, Some("pokehub-channel-fit"), None, gtk::gio::Cancellable::NONE,
                move |result| {
                    let Some(page) = weak.upgrade() else { return };
                    if page.manual_video_revision.get() != Some(revision) { return; }
                    page.manual_video_revision.set(None);
                    let owner = page.channel_pilot.borrow();
                    let Some(p) = owner.as_ref() else { return };
                    if p.navigation.get() != navigation || page.video_cover.is_visible()
                        || p.view.uri().as_deref() != Some(&p.uri)
                        || !page.channel_pilot_current(ticket, &p.view, rects) { return; }
                    if !result.is_ok_and(|v| v.is_boolean() && v.to_boolean()) {
                        if let Some(dir) = page.media_dir.borrow().as_deref() {
                            crate::chrome_activity::emit(dir, None, "erro", "lives.video.retomada", "Canal sem confirmação de reprodução.");
                        }
                        page.error.show("Não foi possível retomar o vídeo.", "Use o controle de reprodução da Twitch.");
                    }
                },
            );
            return;
        }
        let account = self.account.get();
        let player = self.media.borrow().as_ref()
            .filter(|(owner, _)| *owner == account && self.shown_account.get() == account)
            .map(|(_, media)| media.player.clone());
        let Some(player) = player else { return };
        if !player.is_visible() {
            if !automatic { self.retry_video(channel); }
            return;
        }
        let origin = crate::chrome_lives_media::EMBED_ORIGIN;
        if !player.is_mapped() || player.is_loading() || self.video_cover.is_visible()
            || player.uri().as_deref() != Some(origin)
        {
            return;
        }
        let page = Rc::downgrade(self);
        let view = player.downgrade();
        let channel = channel.clone();
        let revision = self.video_recovery_revision.get();
        if !automatic { self.manual_video_revision.set(Some(revision)); }
        let active_revision = Rc::new(Cell::new(revision));
        if let Some((monitor, _)) = auto_attempt.as_ref() {
            let id = self.automatic_pause_serial.get().wrapping_add(1);
            self.automatic_pause_serial.set(id);
            self.pending_automatic_pause.replace(Some(PendingAutomaticPause {
                account, channel: channel.clone(), view: player.clone(), monitor: monitor.clone(),
                navigation: monitor.borrow().navigation_generation(), id,
                deadline: std::time::Instant::now() + std::time::Duration::from_secs(34), checking: false,
            }));
            let weak = Rc::downgrade(self);
            gtk::glib::timeout_add_local_once(std::time::Duration::from_secs(34), move || {
                if let Some(page) = weak.upgrade() {
                    if page.pending_automatic_pause.borrow().as_ref().is_some_and(|p| p.id == id) {
                        page.pending_automatic_pause.borrow_mut().take();
                    }
                }
            });
        }
        let callback_channel = channel.clone();
        let auto_scope = auto_attempt.clone();
        let scope_revision = active_revision.clone();
        let current = move || {
            let (page, view) = (page.upgrade()?, view.upgrade()?);
            (page.account.get() == account && page.shown_account.get() == account
                && page.selected.borrow().as_ref() == Some(&callback_channel)
                && page.video_recovery_revision.get() == scope_revision.get()
                && auto_scope.as_ref().is_none_or(|(state, message)| state.borrow().is_current_attempt(message))
                && view.is_mapped() && !page.video_cover.is_visible() && !view.is_loading()
                && view.uri().as_deref() == Some(origin)
                && page.media.borrow().as_ref().is_some_and(|(_, media)| media.player == view))
                .then_some((page, view))
        };
        #[cfg(feature = "dev-logs")]
        if let Some((state, _)) = auto_attempt.as_ref() { self.trace_twitch(state, "pause_sent"); }
        let manual_page = Rc::downgrade(self);
        player.call_async_javascript_function(
            if automatic { "return await (window.pauseTwitchForRecovery?.(true) ?? 'unavailable');" }
            else { "return await (window.pauseTwitchForRecovery?.() ?? 'unavailable');" },
            None, None, None, gtk::gio::Cancellable::NONE,
            move |result| {
                let finish_revision = active_revision.clone();
                let finish_manual = move || {
                    if !automatic {
                        if let Some(page) = manual_page.upgrade() {
                            if page.manual_video_revision.get() == Some(finish_revision.get()) { page.manual_video_revision.set(None); }
                        }
                    }
                };
                let Some((page, view)) = current() else { finish_manual(); return };
                if automatic { page.pending_automatic_pause.borrow_mut().take(); }
                let status = result.ok().map(|value| value.to_str());
                #[cfg(feature = "dev-logs")]
                if let Some((state, _)) = auto_attempt.as_ref() {
                    let code = match status.as_deref() {
                        Some(id) if gtk::glib::uuid_string_is_valid(id) => "pause_confirmed",
                        Some("unavailable") => "pause_unavailable",
                        _ => "pause_rejected",
                    };
                    page.trace_twitch(state, code);
                }
                let report = |detail: &'static str| {
                    if let Some(dir) = page.media_dir.borrow().as_deref() {
                        crate::chrome_activity::emit(dir, Some(account), "erro",
                            "lives.video.retomada", detail);
                    }
                    page.error.show("Não foi possível retomar o vídeo.",
                        "Use o controle de reprodução da Twitch.");
                };
                match status.as_deref() {
                    Some("busy" | "waiting") => {
                        if let Some((state, message)) = auto_attempt.as_ref() {
                            state.borrow_mut().release_attempt(message);
                            page.reset_twitch_observation();
                        }
                        finish_manual();
                    },
                    Some("interrupted") => { if let Some((state, message)) = auto_attempt.as_ref() { state.borrow_mut().mark_attempt(message); } finish_manual(); },
                    Some("unavailable") => {
                        if let Some((state, message)) = auto_attempt.as_ref() { state.borrow_mut().release_attempt(message); }
                        else { report("Player indisponível para retomada."); }
                        finish_manual();
                    },
                    Some(id) if gtk::glib::uuid_string_is_valid(id) => {
                        if let Some((state, message)) = auto_attempt.as_ref() { state.borrow_mut().mark_attempt(message); }
                        else {
                            page.invalidate_video_recovery();
                            page.reset_twitch_observation();
                            active_revision.set(page.video_recovery_revision.get());
                            page.manual_video_revision.set(Some(active_revision.get()));
                        }
                        let args = gtk::glib::VariantDict::new(None);
                        args.insert("request", id);
                        #[cfg(feature = "dev-logs")]
                        if let Some((state, _)) = auto_attempt.as_ref() { page.trace_twitch(state, "play_sent"); }
                        view.call_async_javascript_function(
                            if automatic { "return await (window.playTwitchAfterRecoveryPause?.(request, true) ?? 'interrupted');" }
                            else { "return await (window.playTwitchAfterRecoveryPause?.(request) ?? 'interrupted');" },
                            Some(&args.end()), None, None, gtk::gio::Cancellable::NONE,
                            move |result| {
                                finish_manual();
                                if let Some((page, _)) = current() {
                                    #[cfg(feature = "dev-logs")]
                                    if let Some((state, _)) = auto_attempt.as_ref() {
                                        let ok = result.as_ref().is_ok_and(|value| value.to_str().as_str() == "requested");
                                        page.trace_twitch(state, if ok { "play_event" } else { "play_rejected" });
                                    }
                                    if !result.is_ok_and(|value| matches!(
                                        value.to_str().as_str(), "requested" | "interrupted"
                                    )) {
                                        if let Some(dir) = page.media_dir.borrow().as_deref() {
                                            crate::chrome_activity::emit(dir, Some(account), "erro",
                                                "lives.video.retomada", "Reprodução sem confirmação.");
                                        }
                                        page.error.show("Não foi possível retomar o vídeo.",
                                            "Use o controle de reprodução da Twitch.");
                                    }
                                }
                            },
                        );
                    }
                    _ => {
                        if let Some((state, message)) = auto_attempt.as_ref() { state.borrow_mut().mark_attempt(message); }
                        report("Pausa sem confirmação.");
                        finish_manual();
                    },
                }
            },
        );
    }

    #[cfg(feature = "lives-media")]
    fn load_selected_video(&self, media: &Media, channel: &Channel) {
        media.load_video(channel.platform == Platform::Twitch, &channel.name);
        #[cfg(test)]
        self.fixture_media_loads.set((self.fixture_media_loads.get().0 + 1, self.fixture_media_loads.get().1));
    }

    #[cfg(feature = "lives-media")]
    fn update_media(self: &Rc<Self>, selected: Option<&Channel>, recover: bool) -> bool {
        if idleterino::enabled() { return self.update_direct(selected, recover); }
        let mut surface = self.media.borrow_mut();
        let account = self.shown_account.get();
        if surface.as_ref().is_some_and(|(owner, _)| *owner != account) {
            if let Some((_, media)) = surface.take() {
                self.discard_media(media);
            }
            self.loaded_channel.borrow_mut().take();
        }
        let same_account = self.shown_account.get() == self.account.get();
        if !same_account || selected.is_none() { self.invalidate_chat_balance(); }
        let Some(channel) = selected.filter(|_| same_account) else {
            #[cfg(feature = "dev-logs")]
            self.channel_fallback_deferred.set(false);
            self.invalidate_video_recovery();
            if let Some((_, media)) = surface.as_ref() {
                self.restore_video(&media.player);
                media.player.set_visible(false);
                media.chat.set_visible(false);
                if self.loaded_channel.borrow_mut().take().is_some() {
                    media.clear_main();
                }
            }
            self.composer.set_visible(true);
            return false;
        };
        if !self.root.is_mapped() {
            let same = self.loaded_channel.borrow().as_ref() == Some(channel);
            if !same {
                self.loaded_channel.borrow_mut().take();
                if let Some((_, media)) = surface.take() { self.discard_media(media); }
            }
            return same;
        }
        #[cfg(feature = "dev-logs")]
        if self.published_channel() || (!cfg!(test) && channel.platform == Platform::Kick
            && self.channel_pilot.borrow().as_ref().is_some_and(|owner| owner.account == account && owner.channel == *channel)) {
            self.composer.set_visible(false);
            return true;
        }
        let changed = self.loaded_channel.borrow().as_ref() != Some(channel);
        let replacing = changed && self.loaded_channel.borrow().is_some();
        if surface.is_none() || replacing {
            #[cfg(test)]
            if FIXTURE_REFUSE_MANUAL_MOUNT.with(Cell::get) {
                eprintln!("AUTO_MANUAL_MOUNT fixture_refused=true account={account}");
                return false;
            }
            let session = surface.as_ref().and_then(|(_, media)| media.player.network_session())
                .or_else(|| self.media_session(account));
            let Some(session) = session else { return false };
            // A deferred mount can run after Auto refills a previously released slot.
            if !self.prepare_manual_admission(channel) { return false; }
            let media = Media::with_session(&session);
            if let Some((_, previous)) = surface.take() {
                self.discard_media(previous);
            }
            self.attach_video(&media.player, account);
            self.chat.root.add_overlay(&media.chat);
            self.chat_cover.observe(&media.chat, &self.chat.root);
            self.observe_media_errors(&media.chat, account, "chat", "Não foi possível carregar o chat.");
            self.observe_chat_balance(&media.chat, account);
            *surface = Some((account, media));
        }
        let Some((_, media)) = surface.as_ref() else { return false };
        let twitch = channel.platform == Platform::Twitch;
        #[cfg(feature = "dev-logs")]
        if changed {
            self.channel_fallback_deferred.set(uses_official_first(channel.platform)
                && self.channel_pilot_can_load(account, channel) && !self.video_cover.is_visible());
        }
        #[cfg(feature = "dev-logs")]
        let deferred = self.channel_fallback_deferred.get();
        #[cfg(not(feature = "dev-logs"))]
        let deferred = false;
        if deferred {
            media.player.set_visible(false);
        } else if changed || (recover && !media.player.is_visible()) {
            media.player.set_visible(true);
            self.load_selected_video(media, channel);
        }
        if changed || (recover && !media.chat.is_visible()) {
            media.chat.set_visible(true);
            media.load_chat(twitch, &channel.name);
            #[cfg(test)]
            self.fixture_media_loads.set((self.fixture_media_loads.get().0, self.fixture_media_loads.get().1 + 1));
        }
        if changed {
            self.video_crash_retried.set(false);
            self.loaded_channel.replace(Some(channel.clone()));
        }
        self.composer.set_visible(false);
        true
    }

    // The provider catalog stays independent of each viewer's display preferences.
    fn listed_channels(&self) -> (Vec<Channel>, Vec<Channel>) {
        let catalog = self.display_catalog.borrow().clone();
        let manual = self.manual.borrow()[self.account_index()].clone();
        #[cfg(all(feature="lives-media",feature="dev-logs"))]
        if self.shown_twitch_profile().is_some() {
            let states = self.program.borrow();
            let prefs = &states[self.account_index()].saved.prefs;
            let keep = |c:&Channel| c.platform != Platform::Twitch || !prefs.removed.contains(&c.name);
            let mut manual = manual;
            manual.retain(keep);
            for slug in &prefs.added {
                if let Some(c) = Channel::named(Platform::Twitch,slug) && !manual.contains(&c) {manual.push(c);}
            }
            return (catalog.into_iter().filter(keep).collect(),manual);
        }
        (catalog,manual)
    }

    fn refresh_empty(&self, catalog: &[Channel], manual: &[Channel]) -> bool {
        let filter = self.filter.get();
        let has_channels = catalog
            .iter()
            .chain(manual)
            .any(|c| filter.is_none_or(|platform| c.platform == platform));
        #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
        let has_channels = has_channels || (filter != Some(Platform::Kick)
            && self.shown_twitch_profile().is_some() && {
                let accounts = self.program.borrow();
                let prefs = &accounts[self.account_index()].saved.prefs;
                prefs.favorites.union(&prefs.excluded).any(|name| !prefs.removed.contains(name))
            });
        if has_channels || self.complete.get() { self.catalog_pending(false); }
        let empty = self.complete.get() && !has_channels;
        self.empty.root.set_visible(empty);
        self.list_scroll.set_visible(!empty);
        empty
    }

    fn update_tabs(&self, catalog: &[Channel]) {
        let filter = self.filter.get();
        for ((tab, badge), scope) in
            self.tabs
                .iter()
                .zip(&self.counts)
                .zip([None, Some(Platform::Twitch), Some(Platform::Kick)])
        {
            let count = catalog.iter().filter(|c| scope.is_none_or(|p| c.platform == p)).count();
            badge.set_label(&count.to_string());
            badge.set_visible(self.complete.get() || count > 0);
            let name = scope.map_or("Todas", Platform::title);
            let description = if badge.is_visible() {
                format!("{name} · {count} canais ao vivo")
            } else {
                name.to_owned()
            };
            tab.update_property(&[gtk::accessible::Property::Label(&description)]);
            if scope == filter {
                tab.add_css_class("selected");
            } else {
                tab.remove_css_class("selected");
            }
            tab.update_state(&[gtk::accessible::State::Pressed(if scope == filter {
                gtk::AccessibleTristate::True
            } else {
                gtk::AccessibleTristate::False
            })]);
        }

    }

    fn refresh(self: &Rc<Self>) {
        #[cfg(test)]
        self.fixture_list_builds.set(self.fixture_list_builds.get() + 1);
        #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
        let action_focus = self.channel_tools.focused_action();
        let scroll = self.list_scroll.vadjustment().value();
        while let Some(child) = self.list.first_child() {
            self.list.remove(&child);
        }
        self.selection_buttons.borrow_mut().clear();
        self.balance_rows.borrow_mut().clear();
        #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
        {
            self.twitch_details.borrow_mut().clear();
            self.sync_channel_tools();
            if idleterino::enabled() {
                self.refresh_dashboard();
            }
        }
        self.audience_rows.borrow_mut().clear();
        #[cfg(all(feature="lives-media",feature="dev-logs"))]
        self.points.list_changed.set(false);
        let (catalog,manual) = self.listed_channels();
        let filter = self.filter.get();
        self.update_tabs(&catalog);

        if self.refresh_empty(&catalog,&manual) {
            #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
            self.channel_tools.restore_focus(action_focus);
            self.show_selection(false);
            return;
        }

        for p in Platform::ALL {
            if filter.is_some_and(|scope| scope != p) {
                continue;
            }
            #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
            let twitch_group = p == Platform::Twitch && idleterino::enabled();
            #[cfg(not(all(feature = "lives-media", feature = "dev-logs")))]
            let twitch_group = false;
            if twitch_group {
                if !self.expanded[p.index()].get() { continue; }
            } else if filter.is_none() {
                let open = self.expanded[p.index()].get();
                let header = gtk::Button::new();
                let caption = gtk::Box::new(gtk::Orientation::Horizontal, 4);
                caption.append(&p.icon());
                let brand = label(p.title(), "lives-platform-name");
                brand.set_hexpand(true);
                caption.append(&brand);
                caption.append(&gtk::Image::from_icon_name(if open {
                    "pan-up-symbolic"
                } else {
                    "pan-down-symbolic"
                }));
                header.set_child(Some(&caption));
                header.update_property(&[gtk::accessible::Property::Label(p.title())]);
                header.update_state(&[gtk::accessible::State::Expanded(Some(open))]);
                header.add_css_class("lives-platform");
                header.add_css_class(p.class());
                header.set_cursor_from_name(Some("pointer"));
                let weak = Rc::downgrade(self);
                header.connect_clicked(move |button| {
                    if let Some(page) = weak.upgrade().filter(|page| button.is_ancestor(&page.list)) {
                        page.expanded[p.index()].set(!page.expanded[p.index()].get());
                        page.refresh();
                    }
                });
                self.list.append(&header);
                if !open {
                    continue;
                }
            }
            let rows = catalog
                .iter()
                .map(|c| (c, true))
                .chain(
                    manual
                        .iter()
                        .filter(|c| !catalog.contains(c))
                        .map(|c| (c, false)),
                )
                .filter(|(c, _)| c.platform == p);
            #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
            if p==Platform::Twitch && idleterino::enabled() {
                let mut items:Vec<_>=rows.collect();
                self.sort_twitch_rows(&mut items);
                for (channel,live) in items { self.append_channel(channel,live); }
                self.append_saved_twitch_channels();
                continue;
            }
            for (channel,live) in rows {self.append_channel(channel,live);}
        }
        #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
        self.channel_tools.restore_focus(action_focus);
        self.list_scroll.vadjustment().set_value(scroll);
        self.show_selection(false);
    }

    fn select_channel(self: &Rc<Self>, item: &Channel) {
        #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
        if item.platform == Platform::Twitch && self.twitch_disconnecting.get() == Some(self.account.get()) { return; }
        self.forget_saved_selection(self.shown_account.get());
        let reselecting = self.selected.borrow().as_ref() == Some(item);
        if reselecting {
            #[cfg(feature = "lives-media")]
            {
                if self.can_release_to_auto(item) {
                    self.cancel_selection_resume();
                    self.selected.take();
                    // The other player keeps its current rotation deadline.
                    self.show_selection(false);
                    return;
                }
                if self.loaded_channel.borrow().as_ref() == Some(item) {
                    self.video_crash_retried.set(false);
                    self.resume_video(item, None);
                } else {
                    self.show_selection(true);
                }
            }
        } else {
            #[cfg(feature = "lives-media")]
            if !self.prepare_manual_admission(item) { return; }
            #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
            if item.platform == Platform::Twitch && idleterino::enabled() {
                self.program.borrow_mut()[self.account_index()].rotate_after =
                    Some(std::time::Instant::now() + points::INTERVAL);
            }
            #[cfg(feature = "lives-media")]
            let previous = self.selected.borrow().clone();
            #[cfg(feature = "lives-media")]
            {
                self.cancel_selection_resume();
                self.invalidate_chat_balance();
            }
            self.set_video_hidden(false);
            #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
            if self.channel_pilot_stable_count.get() == u8::MAX {
                self.channel_pilot_stable_count.set(0);
            }
            self.selected.replace(Some(item.clone()));
            #[cfg(feature = "lives-media")]
            self.paint_saved_balance(item);
            #[cfg(feature = "lives-media")]
            if let Some(previous) = previous {
                if let Some(points) = self.historical_balance(&previous) {
                    self.paint_chat_balance(&previous, Some(points), true);
                    let remaining = self.balance_history.borrow().iter().find(|(channel, _, _)| *channel == previous)
                        .map(|(_, _, at)| std::time::Duration::from_secs(60).saturating_sub(at.elapsed()));
                    if let Some(remaining) = remaining.filter(|_| !idleterino::enabled() || previous.platform != Platform::Twitch) {
                        let weak = Rc::downgrade(self);
                        gtk::glib::timeout_add_local_once(remaining, move || {
                            if let Some(page) = weak.upgrade() { page.expire_balance_history(); }
                        });
                    }
                }
            }
            #[cfg(feature = "lives-media")]
            if item.platform == Platform::Twitch && !idleterino::enabled() {
                let weak = Rc::downgrade(self);
                let timer = gtk::glib::timeout_add_local(std::time::Duration::from_secs(30), move || {
                    let Some(page) = weak.upgrade() else { return gtk::glib::ControlFlow::Break };
                    page.video_resume.emit_clicked();
                    gtk::glib::ControlFlow::Continue
                });
                self.selection_resume_timer.replace(Some(timer));
            }
        }
        self.show_selection(true);
    }

    fn append_channel(self: &Rc<Self>, channel: &Channel, live: bool) {
        let item_root = gtk::Box::new(gtk::Orientation::Vertical, 0);
        item_root.add_css_class("lives-channel-item");
        let row = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        row.add_css_class("lives-channel-row");
        let select = gtk::Button::new();
        select.set_hexpand(true);
        select.add_css_class("lives-channel");
        select.set_cursor_from_name(Some("pointer"));
        let title = gtk::Box::new(gtk::Orientation::Horizontal, if live { 2 } else { 6 });
        let indicator = gtk::CenterBox::new();
        indicator.set_valign(gtk::Align::Center);
        indicator.add_css_class(if live { "lives-signal" } else { "lives-signal-manual" });
        let dot = gtk::Box::new(gtk::Orientation::Horizontal, 0);
        dot.set_halign(gtk::Align::Center);
        dot.set_valign(gtk::Align::Center);
        dot.add_css_class("lives-signal-dot");
        indicator.set_center_widget(Some(&dot));
        title.append(&indicator);
        let name = label(&channel.name, "lives-name");
        name.set_hexpand(true);
        name.set_ellipsize(gtk::pango::EllipsizeMode::End);
        title.append(&name);
        if !live {
            title.append(&label("Manual", "lives-caption"));
        }
        select.set_child(Some(&title));
        let item = channel.clone();
        let weak = Rc::downgrade(self);
        select.connect_clicked(move |button| {
            if let Some(page) = weak.upgrade().filter(|page| {
                page.shown_account.get() == page.account.get() && button.is_ancestor(&page.list)
            }) {
                page.select_channel(&item);
            }
        });
        self.selection_buttons
            .borrow_mut()
            .push((channel.clone(), select.clone()));
        row.append(&select);
        #[cfg(feature = "lives-media")]
        let points = self.chat_balance.borrow().as_ref().filter(|(account, selected, _)|
            *account == self.account.get() && *account == self.shown_account.get()
                && selected == channel && self.selected.borrow().as_ref() == Some(selected)).map(|(_, _, points)| *points);
        #[cfg(not(feature = "lives-media"))]
        let points: Option<u64> = None;
        #[cfg(feature = "lives-media")]
        let historical = points.is_none() && self.historical_balance(channel).is_some();
        #[cfg(not(feature = "lives-media"))]
        let historical = false;
        #[cfg(feature = "lives-media")]
        let points = points.or_else(|| self.historical_balance(channel));
        let inline_balance = label(&points.map(grouped_digits).unwrap_or_else(|| "—".into()), "lives-balance-inline");
        let reading = gtk::Box::new(gtk::Orientation::Horizontal, 3);
        let coin = balance_coin();
        coin.set_visible(points.is_some());
        reading.append(&coin);
        reading.append(&inline_balance);
        let description = points.map(|p| if historical { format!("Último saldo observado: {} pontos; pode ter mudado", grouped_digits(p)) } else { format!("Saldo: {} pontos", grouped_digits(p)) })
            .unwrap_or_else(|| "Saldo indisponível".to_owned());
        inline_balance.set_tooltip_text(Some(&description));
        inline_balance.update_property(&[gtk::accessible::Property::Label(&description)]);
        select.update_property(&[gtk::accessible::Property::Description(&description)]);
        #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
        let twitch_row = channel.platform == Platform::Twitch && idleterino::enabled();
        #[cfg(not(all(feature = "lives-media", feature = "dev-logs")))]
        let twitch_row = false;
        if !twitch_row {
            let inline_group = gtk::CenterBox::new();
            inline_group.set_width_request(74);
            inline_group.set_valign(gtk::Align::Center);
            inline_group.set_center_widget(Some(&reading));
            inline_group.set_visible(self.balance_inline.get());
            row.append(&inline_group);
        }

        let actions = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        actions.set_hexpand(false);
        actions.set_halign(gtk::Align::Fill);
        let open = (!twitch_row).then(|| {
            let open = gtk::Button::new();
            open.set_valign(gtk::Align::Center);
            let arrow = gtk::DrawingArea::new();
            arrow.set_content_width(13);
            arrow.set_content_height(13);
            arrow.set_halign(gtk::Align::Center);
            arrow.set_valign(gtk::Align::Center);
            arrow.set_draw_func(|widget, cr, _, _| {
                let color = widget.color();
                cr.set_source_rgb(
                    color.red().into(),
                    color.green().into(),
                    color.blue().into(),
                );
                cr.set_line_width(1.3);
                cr.move_to(6.0, 3.0);
                cr.line_to(2.0, 3.0);
                cr.line_to(2.0, 11.0);
                cr.line_to(10.0, 11.0);
                cr.line_to(10.0, 7.0);
                cr.move_to(6.5, 1.5);
                cr.line_to(11.5, 1.5);
                cr.line_to(11.5, 6.5);
                cr.move_to(11.5, 1.5);
                cr.line_to(6.0, 7.0);
                let _ = cr.stroke();
            });
            open.set_child(Some(&arrow));
            open.add_css_class("lives-official");
            open.set_cursor_from_name(Some("pointer"));
            open.set_tooltip_text(Some("Abrir no canal oficial"));
            let accessible = format!("Abrir {} no canal oficial", channel.name);
            open.update_property(&[gtk::accessible::Property::Label(&accessible)]);
            let weak = Rc::downgrade(self);
            let url = channel.url();
            open.connect_clicked(move |button| {
                if let Some(page) = weak.upgrade().filter(|page| {
                    page.shown_account.get() == page.account.get() && button.is_ancestor(&page.list)
                }) {
                    (page.open_official)(page.account.get(), url.clone(), &page.error);
                }
            });
            open
        });
        let viewers = live.then(|| self.viewers.borrow().get(&channel.url()).copied()).flatten();
        if live {
            let metric = gtk::Box::new(gtk::Orientation::Horizontal, 3);
            metric.add_css_class("lives-audience");
            metric.set_hexpand(true);
            metric.set_halign(gtk::Align::End);
            let eye = gtk::DrawingArea::new();
            eye.set_content_width(14);
            eye.set_content_height(14);
            eye.set_valign(gtk::Align::Center);
            eye.set_draw_func(|widget, cr, _, _| {
                let color = widget.color();
                cr.set_source_rgb(color.red().into(), color.green().into(), color.blue().into());
                cr.set_line_width(1.2);
                cr.move_to(1.0, 7.0);
                cr.curve_to(4.0, 2.0, 10.0, 2.0, 13.0, 7.0);
                cr.curve_to(10.0, 12.0, 4.0, 12.0, 1.0, 7.0);
                cr.close_path();
                cr.new_sub_path();
                cr.arc(7.0, 7.0, 1.9, 0.0, std::f64::consts::TAU);
                let _ = cr.stroke();
            });
            metric.append(&eye);
            let value = label(&viewers.map(|v| grouped_digits(u64::from(v))).unwrap_or_default(), "lives-viewers");
            if twitch_row {
                value.set_ellipsize(gtk::pango::EllipsizeMode::End);
            }
            metric.append(&value);
            metric.set_tooltip_text(Some("Espectadores"));
            metric.set_visible(viewers.is_some());
            actions.append(&metric);
            self.audience_rows.borrow_mut().push((channel.clone(), metric, value, open.clone()));
        }
        if let Some(open) = open {
            open.set_halign(gtk::Align::End);
            open.set_hexpand(viewers.is_none());
            actions.append(&open);
            self.channel_actions_width.add_widget(&actions);
            row.append(&actions);
        }
        item_root.append(&row);
        let compact_balance = balance_strip_state(points);
        if !twitch_row {
            item_root.append(&compact_balance.root);
            let wide = self.balance_inline.get();
            inline_balance.set_visible(wide);
            compact_balance.root.set_visible(!wide);
        }
        #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
        if twitch_row {
            inline_balance.add_css_class("tw-points");
            inline_balance.set_ellipsize(gtk::pango::EllipsizeMode::End);
            reading.append(&label("pts", "tw-unit"));
            reading.set_tooltip_text(Some(&description));
            actions.prepend(&reading);
            self.append_twitch_line(&item_root, &row, &channel.name, &actions);
        }
        self.balance_rows.borrow_mut().push((inline_balance, compact_balance));
        self.list.append(&item_root);
    }

    fn add(self: &Rc<Self>) {
        if self.shown_account.get() != self.account.get() {
            return;
        }
        let account = self.account_index();
        let (catalog,manual) = self.listed_channels();
        let result = manual_batch(&self.input.text(), self.filter.get(), &catalog, &manual);
        match result {
            Ok(batch) => {
                #[cfg(all(feature="lives-media", feature="dev-logs"))]
                let persisted = if let Some(profile) = self.shown_twitch_profile()
                    && batch.iter().any(|c| c.platform == Platform::Twitch) {
                    if !self.set_twitch_option(&profile, |prefs| {
                        for c in batch.iter().filter(|c| c.platform==Platform::Twitch) {
                            prefs.removed.remove(&c.name);
                            prefs.added.insert(c.name.clone());
                        }
                    }) {return;}
                    true
                } else {false};
                #[cfg(not(all(feature="lives-media", feature="dev-logs")))]
                let persisted = false;
                for channel in &batch {
                    self.expanded[channel.platform.index()].set(true);
                }
                if self
                    .filter
                    .get()
                    .is_some_and(|p| batch.iter().any(|c| c.platform != p))
                {
                    self.filter.set(None);
                }
                self.manual.borrow_mut()[account].extend(batch.into_iter()
                    .filter(|c| !persisted || c.platform != Platform::Twitch));
                self.input.set_text("");
                self.error.inform("Canais adicionados.");
                self.refresh();
            }
            Err(error) => {
                self.error.show("Não foi possível adicionar os canais.", error);
            }
        }
    }
}

fn lives_inset(width: i32, pair: bool) -> i32 {
    let inset = crate::chrome_pages::content_inset(width);
    if width < 760 || (pair && width <= 910) { inset } else { inset.max(width / 20) }
}

pub(crate) fn build(
    account: Rc<Cell<u8>>,
    open_official: Rc<OpenOfficial>,
    automation_dir: Option<&Path>,
) -> Rc<LivesPage> {
    // Without a physical diagonal or font DPI, WebKitGTK can calculate an infinite zoom.
    #[cfg(feature = "lives-media")]
    if let Some(settings) = gtk::Settings::default()
        && settings.gtk_xft_dpi() == -1
        && let Some(monitor) = gtk::gdk::Display::default()
            .and_then(|display| display.monitors().item(0))
            .and_downcast::<gtk::gdk::Monitor>()
        && monitor.width_mm() <= 0 && monitor.height_mm() <= 0
    {
        settings.set_gtk_xft_dpi(96 * 1024);
    }
    let root = gtk::Overlay::new();
    root.add_css_class("lives-page");
    skeleton::first_layout(&root);
    crate::chrome_summary::fonts::install(&root);
    let scroll = gtk::ScrolledWindow::builder()
        .hexpand(true)
        .vexpand(true)
        .hscrollbar_policy(gtk::PolicyType::External)
        .vscrollbar_policy(gtk::PolicyType::External)
        .build();
    root.set_child(Some(&scroll));
    let error = ErrorToast::new();
    root.add_overlay(&error.root);
    let hide_error = error.clone();
    root.connect_unmap(move |_| hide_error.hide());
    let content = gtk::Box::new(gtk::Orientation::Vertical, 11);
    content.add_css_class("lives-content");
    content.set_valign(gtk::Align::Start);
    scroll.set_child(Some(&content));

    let header = gtk::Box::new(gtk::Orientation::Horizontal, 12);
    let intro = gtk::Box::new(gtk::Orientation::Vertical, 1);
    let title = heading("Lives e bônus");
    title.add_css_class("lives-title");
    intro.append(&title);
    let subtitle = note("");
    subtitle.set_markup(
        "Vincule a conta e confira os canais parceiros em <b>Jogo → BÔNUS DE LIVE</b>.",
    );
    intro.append(&subtitle);
    intro.set_hexpand(true);
    intro.set_valign(gtk::Align::Center);
    header.append(&intro);
    let auto = gtk::ToggleButton::new();
    let auto_labels = gtk::Box::new(gtk::Orientation::Horizontal, 8);
    auto_labels.set_halign(gtk::Align::Center);
    let rail = gtk::DrawingArea::new();
    rail.set_content_width(22);
    rail.set_content_height(12);
    rail.set_valign(gtk::Align::Center);
    let auto_weak = auto.downgrade();
    rail.set_draw_func(move |_, cr, _, _| {
        let active = auto_weak.upgrade().is_some_and(|toggle| toggle.is_active());
        cr.set_source_rgb(0.10, 0.12, 0.13);
        cr.rectangle(0.0, 0.0, 22.0, 12.0);
        let _ = cr.fill();
        cr.set_source_rgb(0.44, 0.47, 0.49);
        cr.rectangle(0.5, 0.5, 21.0, 11.0);
        cr.set_line_width(1.0);
        let _ = cr.stroke();
        if active {
            cr.set_source_rgb(0.79, 1.0, 0.28);
        } else {
            cr.set_source_rgb(0.74, 0.76, 0.78);
        }
        cr.rectangle(if active { 12.0 } else { 3.0 }, 3.0, 7.0, 6.0);
        let _ = cr.fill();
    });
    auto_labels.append(&rail);
    auto_labels.append(&label("Auto", "lives-auto-label"));
    let auto_state = label("Desligado", "lives-auto-state");
    auto_labels.append(&auto_state);
    auto.set_child(Some(&auto_labels));
    auto.update_property(&[gtk::accessible::Property::Label("Auto de reprodução")]);
    auto.add_css_class("lives-auto");
    auto.set_width_request(132);
    auto.set_valign(gtk::Align::Center);
    auto.set_halign(gtk::Align::End);
    auto.set_sensitive(false);
    let actions_frame = gtk::Overlay::new();
    actions_frame.set_valign(gtk::Align::Center);
    actions_frame.set_halign(gtk::Align::End);
    let corners = gtk::DrawingArea::new();
    corners.set_draw_func(|_, cr, width, height| {
        let (w, h) = (f64::from(width) - 0.5, f64::from(height) - 0.5);
        cr.set_source_rgb(0.706, 0.769, 0.671);
        cr.set_line_width(1.0);
        for (x, y, dx, dy) in [(0.5, 0.5, 1.0, 1.0), (w, 0.5, -1.0, 1.0),
            (0.5, h, 1.0, -1.0), (w, h, -1.0, -1.0)] {
            cr.move_to(x, y + 11.0 * dy); cr.line_to(x, y); cr.line_to(x + 11.0 * dx, y);
        }
        let _ = cr.stroke();
    });
    corners.set_can_target(false);
    let title_actions = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    title_actions.add_css_class("lives-title-actions");
    let login_group = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    login_group.set_halign(gtk::Align::End);
    title_actions.append(&login_group);
    let login_controls = Platform::ALL.map(|platform| {
        let button = gtk::Button::new();
        button.add_css_class("lives-login");
        button.set_cursor_from_name(Some("pointer"));
        let contents = gtk::Box::new(gtk::Orientation::Horizontal, 5);
        let icon = platform.icon();
        icon.set_pixel_size(14);
        contents.append(&icon);
        let text = label(&format!("Logar na {}", platform.title()), "lives-login-name");
        text.set_ellipsize(gtk::pango::EllipsizeMode::End);
        text.set_max_width_chars(18);
        contents.append(&text);
        let check = label("✓", "lives-login-check");
        check.set_margin_start(3);
        check.set_visible(false);
        contents.append(&check);
        button.set_child(Some(&contents));
        show_login_identity(&button, platform, None);
        login_group.append(&button);
        button
    });
    title_actions.append(&auto);
    actions_frame.set_child(Some(&title_actions));
    actions_frame.add_overlay(&corners);
    header.append(&actions_frame);
    content.append(&header);

    let panels = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    panels.add_css_class("lives-panels");
    panels.set_vexpand_set(true);
    let (directory, _directory_header, _directory_title) = panel("// CANAIS AO VIVO", false, true);
    directory.set_hexpand_set(true);
    let directory_body = gtk::Box::new(gtk::Orientation::Vertical, 5);
    directory_body.add_css_class("lives-directory");
    directory_body.set_vexpand(true);
    let filters = gtk::Box::new(gtk::Orientation::Horizontal, 3);
    filters.set_homogeneous(true);
    let counts = std::array::from_fn(|_| label("", "lives-count"));
    let tabs = std::array::from_fn(|i| {
        let tab = gtk::Button::new();
        let items = gtk::Box::new(gtk::Orientation::Horizontal, 4);
        items.set_halign(gtk::Align::Center);
        let title = ["Todas", "Twitch", "Kick"][i];
        items.append(&label(title, "lives-filter-name"));
        counts[i].set_halign(gtk::Align::Center);
        counts[i].set_valign(gtk::Align::Center);
        counts[i].set_xalign(0.5);
        items.append(&counts[i]);
        tab.set_child(Some(&items));
        tab.add_css_class("lives-filter");
        tab.set_cursor_from_name(Some("pointer"));
        filters.append(&tab);
        tab
    });
    directory_body.append(&filters);
    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    let channel_tools = {
        let tools = Rc::new(options::ChannelTools::default());
        if idleterino::enabled() {
            _directory_title.set_ellipsize(gtk::pango::EllipsizeMode::End);
            directory_body.set_spacing(8);
            directory_body.append(&tools.bar);
            directory_body.append(&tools.accordion);
        }
        tools
    };
    let list_scroll = gtk::ScrolledWindow::builder()
        .propagate_natural_width(false)
        .vexpand(true)
        .min_content_height(75)
        .hscrollbar_policy(gtk::PolicyType::Never)
        .vscrollbar_policy(gtk::PolicyType::External)
        .build();
    let list = gtk::Box::new(gtk::Orientation::Vertical, 0);
    list_scroll.set_child(Some(&list));
    let catalog_host = gtk::Overlay::new();
    let catalog_body = gtk::Box::new(gtk::Orientation::Vertical, 0);
    catalog_body.append(&list_scroll);
    catalog_host.set_child(Some(&catalog_body));
    let catalog_cover = Cover::new(&catalog_host, Shape::Rows);
    directory_body.append(&catalog_host);
    let empty = EmptySlot::new(
        EmptyPanel::Channels,
        "Nenhum canal ao vivo",
        "Adicione um canal ou aguarde a atualização.",
    );
    catalog_body.append(&empty.root);

    let form = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    let input = gtk::Entry::new();
    input.add_css_class("lives-entry");
    input.set_hexpand(true);
    input.set_width_chars(5);
    input.set_max_length(220);
    input.set_placeholder_text(Some("Adicionar canal"));
    input.set_tooltip_text(Some("Até 2 por plataforma, separados por vírgula."));
    input.update_property(&[gtk::accessible::Property::Label("Adicionar canal")]);
    form.append(&input);
    let add = gtk::Button::with_label("+");
    add.add_css_class("lives-add");
    add.set_tooltip_text(Some("Adicionar canal"));
    add.update_property(&[gtk::accessible::Property::Label("Adicionar canal à lista")]);
    form.append(&add);
    directory_body.append(&form);
    directory.append(&directory_body);

    let (middle, middle_header, middle_title) = panel("// AO VIVO", true, true);
    let (side_panel, _side_header, side_title) = panel("// CHAT", true, false);
    let twitch_pair = Rc::new(Cell::new(false));
    let actions = gtk::Box::new(gtk::Orientation::Horizontal, 6);
    actions.set_halign(gtk::Align::End);
    actions.set_valign(gtk::Align::Center);
    actions.set_margin_end(12);
    #[cfg(feature = "lives-media")]
    let video_resume = {
        let button = gtk::Button::from_icon_name("view-refresh-symbolic");
        button.add_css_class("lives-video-action");
        button.set_cursor_from_name(Some("pointer"));
        button.set_tooltip_text(Some("Tentar retomar vídeo"));
        button.update_property(&[gtk::accessible::Property::Label("Tentar retomar vídeo")]);
        button.set_visible(false);
        actions.append(&button);
        button
    };
    let video_toggle = gtk::Button::new();
    let chest = gtk::Button::new();
    chest.add_css_class("lives-chest");
    let chest_label = if cfg!(all(feature = "lives-media", feature = "dev-logs")) {
        "Coleta automática de baús gratuitos da Twitch"
    } else { "Conferir baú na Twitch" };
    chest.set_tooltip_text(Some(chest_label));
    chest.update_property(&[gtk::accessible::Property::Label(chest_label)]);
    for (control, is_chest) in [(&video_toggle, false), (&chest, true)] {
        control.add_css_class("lives-video-action");
        control.set_cursor_from_name(Some("pointer"));
        control.set_child(Some(&video_action_glyph(is_chest, control)));
        control.set_visible(false);
        actions.append(control);
    }
    middle_header.add_overlay(&actions);
    let player = EmptySlot::new(
        EmptyPanel::Video,
        "Nenhuma live selecionada",
        "O vídeo aparece ao selecionar um canal.",
    );
    // Only cover the empty states. A mounted player or chat always sits above them.
    let empty_video_cover = Cover::new(&player.root, Shape::Video);
    let video_cover = gtk::Box::new(gtk::Orientation::Vertical, 0);
    video_cover.add_css_class("lives-video-cover");
    let status = label("Vídeo oculto", "lives-empty-title");
    status.set_halign(gtk::Align::Center);
    status.set_valign(gtk::Align::Center);
    status.set_vexpand(true);
    video_cover.append(&status);
    video_cover.set_visible(false);
    player.root.add_overlay(&video_cover);
    let video_frame = |content: &gtk::Overlay| {
        let frame = gtk::AspectFrame::builder()
            .ratio(16.0 / 9.0)
            .obey_child(false)
            .child(content)
            .vexpand(true)
            .build();
        frame.add_css_class("lives-media");
        frame
    };
    let media = video_frame(&player.root);
    // AspectFrame's natural width grows with its height. Keep that request out
    // of the column calculation so the chat gets the original center width.
    let videos = gtk::Box::new(gtk::Orientation::Vertical, 0);
    let stack = gtk::Overlay::new();
    stack.set_vexpand(true);
    stack.set_child(Some(&gtk::Box::new(gtk::Orientation::Vertical, 0)));
    stack.add_overlay(&videos);
    stack.set_clip_overlay(&videos, true);
    middle.append(&stack);
    #[cfg(feature = "lives-media")]
    let previews = {
        let first = idleterino::Preview::new(&player.root);
        let second = gtk::Overlay::new();
        let next = idleterino::Preview::new(&second);
        videos.set_homogeneous(true);
        for (preview, frame) in [(&first, &media), (&next, &video_frame(&second))] {
            let tile = &preview.tile;
            let picture = &preview.picture;
            picture.set_child(Some(frame));
            tile.append(picture);
            tile.append(&preview.footer.root);
            tile.set_visible(preview.button == first.button);
            videos.append(tile);
        }
        [first, next]
    };
    // A refresh of the Twitch pair can only dismiss the pair's own covers.
    #[cfg(feature = "lives-media")]
    let single_video_cover = Cover::new(&previews[0].picture, Shape::Video);
    #[cfg(not(feature = "lives-media"))]
    videos.append(&media);
    middle.set_hexpand(true);
    side_panel.set_hexpand(false);
    let chat_body = gtk::Box::new(gtk::Orientation::Vertical, 0);
    chat_body.add_css_class("lives-chat");
    chat_body.set_vexpand(true);
    let chat = EmptySlot::new(
        EmptyPanel::Chat,
        "Chat em espera",
        "O chat aparece ao selecionar um canal.",
    );
    let catalog_covers = [catalog_cover, empty_video_cover, Cover::new(&chat.root, Shape::Rows)];
    #[cfg(feature = "lives-media")]
    let chat_cover = {
        let host = gtk::Overlay::new();
        host.set_child(Some(&chat.root));
        chat_body.append(&host);
        Cover::new(&host, Shape::Rows)
    };
    #[cfg(not(feature = "lives-media"))]
    chat_body.append(&chat.root);
    let composer = gtk::Box::new(gtk::Orientation::Horizontal, 0);
    composer.add_css_class("lives-composer");
    let message = gtk::Entry::new();
    message.add_css_class("lives-entry");
    message.set_placeholder_text(Some("Mensagem"));
    message.set_width_chars(5);
    message.set_hexpand(true);
    message.set_sensitive(false);
    composer.append(&message);
    let send = gtk::Button::new();
    let arrow = gtk::DrawingArea::new();
    arrow.set_content_width(16);
    arrow.set_content_height(16);
    arrow.set_valign(gtk::Align::Center);
    arrow.set_halign(gtk::Align::Center);
    arrow.set_draw_func(|_, cr, _, _| {
        cr.set_source_rgb(0.79, 1.0, 0.28);
        cr.set_line_width(1.1);
        cr.move_to(1.0, 6.0);
        cr.line_to(14.0, 1.0);
        cr.line_to(10.0, 14.0);
        cr.line_to(8.0, 8.0);
        cr.close_path();
        cr.move_to(8.0, 8.0);
        cr.line_to(14.0, 1.0);
        let _ = cr.stroke();
    });
    send.set_child(Some(&arrow));
    send.add_css_class("lives-add");
    send.update_property(&[gtk::accessible::Property::Label("Enviar mensagem")]);
    send.set_sensitive(false);
    composer.append(&send);
    chat_body.append(&composer);
    side_panel.append(&chat_body);
    panels.append(&directory);
    panels.append(&middle);
    panels.append(&side_panel);
    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    let channel_pilot_surface = {
        let surface: gtk::Fixed = gtk::glib::Object::new::<channel_surface::ChannelSurface>().upcast();
        surface.set_can_target(false);
        if Platform::ALL.into_iter().any(channel_pilot_enabled) {
            let panel_host = gtk::Overlay::new();
            panel_host.set_child(Some(&panels));
            panel_host.add_overlay(&surface);
            panel_host.set_measure_overlay(&surface, false);
            panel_host.set_clip_overlay(&surface, true);
            content.append(&panel_host);
        } else { content.append(&panels); }
        surface
    };
    #[cfg(not(all(feature = "lives-media", feature = "dev-logs")))]
    content.append(&panels);
    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    let dashboard = dashboard::Dashboard::new();
    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    if idleterino::enabled() {
        content.append(&dashboard.root);
    }
    let checklist = checklist();
    content.append(&checklist);

    let layout = twitch_pair.clone();
    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    let list_tools = channel_tools.clone();
    let last_layout = Cell::new((0, false));
    let directory_layout = directory.downgrade();
    let content = content.downgrade();
    let arrange: Rc<dyn Fn(i32)> = Rc::new(move |width| {
        let pair = layout.get();
        if width <= 0 || last_layout.get() == (width, pair) {
            return;
        }
        if last_layout.replace((width, pair)).1 != pair {
            let (from, to, left_title, right_title) = if pair {
                side_panel.add_css_class("lives-watching");
                (&middle, &side_panel, "// CHAT", "// AO VIVO")
            } else {
                side_panel.remove_css_class("lives-watching");
                (&side_panel, &middle, "// AO VIVO", "// CHAT")
            };
            from.remove(&stack);
            to.remove(&chat_body);
            from.append(&chat_body);
            to.append(&stack);
            middle_title.set_label(left_title);
            side_title.set_label(right_title);
        }
        let narrow = width < 760;
        let direction = if narrow {
            gtk::Orientation::Vertical
        } else {
            gtk::Orientation::Horizontal
        };
        header.set_orientation(if width <= 910 {
            gtk::Orientation::Vertical
        } else {
            gtk::Orientation::Horizontal
        });
        title_actions.set_orientation(if width <= 400 {
            gtk::Orientation::Vertical
        } else {
            gtk::Orientation::Horizontal
        });
        panels.set_orientation(direction);
        panels.set_spacing(if narrow { 10 } else { 0 });
        let padding = lives_inset(width, pair);
        if let Some(content) = content.upgrade() {
            content.set_margin_start(padding);
            content.set_margin_end(padding);
        }
        let inside = width - 2 * padding;
        let side = if narrow {
            0
        } else if pair && width <= 910 {
            (inside * 23 / 100).max(164)
        } else {
            (inside * 24 / 100).max(164)
        };
        let gap = if narrow {
            0
        } else {
            (f64::from(width) * 0.0145).round().clamp(10.0, 22.0) as i32
        };
        let center_width = inside - 2 * (side + gap);
        let height = center_width * 9 / 16 + 46;
        // Two 16:9 views and their 54 px captions share the narrow column.
        let video_height = 46 + 2 * ((if narrow { inside } else { side }) * 9 / 16 + 54);
        let height = if pair && !narrow { height.max(video_height) } else { height };
        #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
        // Both the search bar and the rows use the panel's inner width from first allocation.
        list_tools.layout((if narrow { inside } else { side }) - 20);
        directory.set_width_request(side);
        side_panel.set_width_request(side);
        directory.set_margin_end(gap);
        side_panel.set_margin_start(gap);
        middle.set_height_request(height);
        directory.set_height_request(if narrow { 278 } else { height });
        side_panel.set_height_request(if narrow && pair { video_height } else if narrow { 278 } else { height });
        checklist.set_orientation(direction);
        for widget in [checklist.upcast_ref::<gtk::Widget>(), panels.upcast_ref()] {
            if width < 1181 {
                widget.remove_css_class("wide");
            } else {
                widget.add_css_class("wide");
            }
        }
    });

    let page = Rc::new(LivesPage {
        layout: arrange,
        catalog_covers,
        #[cfg(feature = "lives-media")]
        chat_cover,
        #[cfg(feature = "lives-media")]
        single_video_cover,
        root,
        error,
        list,
        tabs,
        counts,
        empty,
        list_scroll,
        player,
        #[cfg(feature = "lives-media")]
        previews,
        #[cfg(feature = "lives-media")]
        twitch_pair,
        #[cfg(feature = "lives-media")]
        live_videos: RefCell::default(),
        #[cfg(feature = "lives-media")]
        watches: RefCell::new(Vec::new()),
        chat,
        #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
        default_chat: Default::default(),
        video_toggle,
        #[cfg(feature = "lives-media")]
        video_resume,
        login_controls,
        balance_rows: RefCell::new(Vec::new()),
        #[cfg(feature = "lives-media")]
        chat_balance: RefCell::new(None),
        #[cfg(feature = "lives-media")]
        balance_history: RefCell::new(Vec::new()),
        #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
        points: points::Refresh::default(),
        #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
        store_task: RefCell::default(),
        #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
        program: RefCell::default(),
        #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
        twitch_menu: gtk::MenuButton::new(),
        #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
        twitch_overview: crate::chrome_summary::TwitchOverview::new(),
        #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
        twitch_feed: gtk::ListBox::new(),
        #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
        twitch_alert_store: Cell::default(),
        #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
        channel_tools,
        #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
        dashboard,
        #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
        twitch_details: RefCell::default(),
        #[cfg(feature = "lives-media")]
        auto_balance_history: RefCell::new(Vec::new()),
        #[cfg(feature = "lives-media")]
        balance_login_suspended: Cell::new([false; 2]),
        #[cfg(feature = "lives-media")]
        balance_resume_revision: Cell::new([None; 2]),
        #[cfg(feature = "lives-media")]
        chat_balance_revision: Cell::new(0),
        #[cfg(all(test, feature = "lives-media"))]
        chat_balance_test_error: Cell::new(false),
        #[cfg(all(test, feature = "lives-media"))]
        chat_balance_test_hold: Cell::new(false),
        #[cfg(all(test, feature = "lives-media"))]
        chat_balance_test_value: Cell::new(None),
        #[cfg(all(test, feature = "lives-media"))]
        chat_balance_test_delivery: RefCell::new(None),
        balance_inline: Cell::new(false),
        channel_actions_width: gtk::SizeGroup::new(gtk::SizeGroupMode::None),
        video_cover,
        chest,
        #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
        bonus: bonus::Queue::default(),
        #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
        rewards: rewards::Queue::default(),
        auto,
        auto_state,
        auto_dir: automation_dir.map(Path::to_path_buf),
        auto_scope: RefCell::new(None),
        updating_auto: Cell::new(false),
        #[cfg(feature = "lives-media")]
        media: RefCell::new(None),
        #[cfg(feature = "lives-media")]
        direct_players: RefCell::new(BTreeMap::new()),
        #[cfg(feature = "lives-media")]
        media_sessions: RefCell::new(Default::default()),
        #[cfg(feature = "lives-media")]
        confirmed_twitch_sessions: RefCell::new(Default::default()),
        #[cfg(feature = "lives-media")]
        twitch_logged_out: Cell::new([false; 4]),
        #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
        twitch_disconnecting: Cell::new(None),
        #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
        confirmed_kick_sessions: RefCell::new(Default::default()),
        #[cfg(feature = "lives-media")]
        profile_recheck: RefCell::new(None),
        #[cfg(feature = "lives-media")]
        profile_recheck_generation: Cell::new(0),
        #[cfg(feature = "lives-media")]
        auto_twitch_work: RefCell::new(None),
        #[cfg(feature = "lives-media")]
        auto_twitch_generation: Cell::new(0),
        #[cfg(feature = "lives-media")]
        twitch_directory: Default::default(),
        #[cfg(feature = "lives-media")]
        twitch_profiles: RefCell::new(Default::default()),
        #[cfg(feature = "lives-media")]
        twitch_profile_generation: Cell::new([0; 4]),
        #[cfg(feature = "lives-media")]
        auto_twitch_proofs: RefCell::new(Default::default()),
        #[cfg(feature = "lives-media")]
        auto_twitch_scopes: RefCell::new(Default::default()),
        #[cfg(feature = "lives-media")]
        auto_twitch_next: RefCell::new(Default::default()),
        #[cfg(feature = "lives-media")]
        auto_twitch_cursor: Cell::new(0),
        #[cfg(feature = "lives-media")]
        auto_twitch_foreground_waiting: Cell::new(false),
        #[cfg(all(feature = "lives-media", test))]
        auto_twitch_starts: Cell::new(0),
        #[cfg(all(feature = "lives-media", test))]
        auto_twitch_hold: Cell::new(false),
        #[cfg(all(feature = "lives-media", test))]
        auto_twitch_delivery: RefCell::new(None),
        #[cfg(all(feature = "lives-media", test))]
        profile_recheck_fixture: RefCell::new(Default::default()),
        #[cfg(all(feature = "lives-media", test))]
        profile_recheck_hold: Cell::new(false),
        #[cfg(all(feature = "lives-media", test))]
        profile_recheck_delivery: RefCell::new(None),
        #[cfg(all(feature = "lives-media", test))]
        profile_test_hook: RefCell::new(None),
        #[cfg(feature = "lives-media")]
        login_window: RefCell::new(None),
        #[cfg(feature = "lives-media")]
        login_surface: RefCell::new(None),
        #[cfg(feature = "lives-media")]
        login_owner: Cell::new(None),
        #[cfg(feature = "lives-media")]
        login_generation: Cell::new(0),
        #[cfg(feature = "lives-media")]
        loaded_channel: RefCell::new(None),
        #[cfg(feature = "lives-media")]
        video_parking: RefCell::new(None),
        #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
        channel_pilot_surface,
        #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
        channel_pilot_parking: RefCell::new(None),
        #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
        channel_pilot: RefCell::new(None),
        #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
        channel_fallback_deferred: Cell::new(false),
        #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
        channel_pilot_ticket: Cell::new(0),
        #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
        channel_pilot_stable: Cell::new(None),
        #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
        channel_pilot_stable_count: Cell::new(0),
        #[cfg(all(test, feature = "lives-media", feature = "dev-logs"))]
        channel_pilot_hold: Cell::new(false),
        #[cfg(all(test, feature = "lives-media", feature = "dev-logs"))]
        channel_pilot_delivery: RefCell::new(None),
        #[cfg(all(test, feature = "lives-media", feature = "dev-logs"))]
        fixture_channel_pilot_load_starts: Cell::new(0),
        #[cfg(feature = "lives-media")]
        auto_video_parking: RefCell::new(None),
        #[cfg(feature = "lives-media")]
        auto_manual_admission: RefCell::new(None),
        #[cfg(all(test, feature = "lives-media"))]
        fixture_media_loads: Cell::new((0, 0)),
        #[cfg(feature = "lives-media")]
        video_crash_retried: Cell::new(false),
        #[cfg(feature = "lives-media")]
        video_recovery_revision: Cell::new(0),
        #[cfg(feature = "lives-media")]
        selection_resume_timer: RefCell::new(None),
        #[cfg(feature = "lives-media")]
        manual_video_revision: Cell::new(None),
        #[cfg(feature = "lives-media")]
        pending_automatic_pause: RefCell::new(None),
        #[cfg(feature = "lives-media")]
        automatic_pause_serial: Cell::new(0),
        #[cfg(feature = "lives-media")]
        twitch_monitor: RefCell::new(None),
        #[cfg(feature = "lives-media")]
        media_dir: RefCell::new(None),
        #[cfg(feature = "lives-media")]
        composer,
        input,
        shown_account: Cell::new(account.get()),
        account,
        open_official,
        catalog: RefCell::new(Vec::new()),
        display_catalog: RefCell::new(Vec::new()),
        stale_catalog: RefCell::new([None, None]),
        viewers: RefCell::new(BTreeMap::new()),
        manual: RefCell::new(std::array::from_fn(|_| Vec::new())),
        selected: RefCell::new(None),
        saved_selection: RefCell::new(std::array::from_fn(|_| None)),
        filter: Cell::new(None),
        expanded: [Cell::new(true), Cell::new(false)],
        complete: Cell::new(false),
        selection_buttons: RefCell::new(Vec::new()),
        #[cfg(test)]
        fixture_list_builds: Cell::new(0),
        audience_rows: RefCell::new(Vec::new()),
    });
    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    if idleterino::enabled() {
        page.setup_twitch_menu();
        page.refresh_dashboard();
    }
    page.set_video_hidden(false);
    page.show_auto_preference(false);
    let weak = Rc::downgrade(&page);
    scroll.hadjustment().connect_changed(move |adj| {
        if let Some(page) = weak.upgrade() {
            page.prepare_width(adj.page_size() as i32);
        }
    });
    let weak = Rc::downgrade(&page);
    page.root.connect_map(move |root| {
        if let Some(page) = weak.upgrade() {
            let width = root.parent().map_or(root.width(), |p| p.width());
            page.prepare_width(width);
        }
    });
    {
        let weak = Rc::downgrade(&page);
        page.root.add_tick_callback(move |_, _| {
            if let Some((page, directory)) = weak.upgrade().zip(directory_layout.upgrade()) {
                let wide = page.root.width() >= 1180 && directory.width() >= 300;
                if page.balance_inline.replace(wide) != wide {
                    page.channel_actions_width.set_mode(if wide {
                        gtk::SizeGroupMode::Horizontal
                    } else {
                        gtk::SizeGroupMode::None
                    });
                    for (inline, compact) in page.balance_rows.borrow().iter() {
                        if inline.has_css_class("tw-points") { continue; }
                        inline.set_visible(wide);
                        if let Some(group) = inline.parent().and_then(|reading| reading.parent()) { group.set_visible(wide); }
                        compact.root.set_visible(!wide);
                    }
                }
            }
            gtk::glib::ControlFlow::Continue
        });
    }
    #[cfg(feature = "lives-media")]
    for (index, preview) in page.previews.iter().enumerate() {
        let weak = Rc::downgrade(&page);
        preview.mode.connect_toggled(move |_| {
            if let Some(page) = weak.upgrade() {
                page.previews[index].toggle_mode(&page);
            }
        });
        let weak = Rc::downgrade(&page);
        preview.official.connect_clicked(move |button| {
            if let Some(page) = weak.upgrade()
                && button.is_mapped()
                && let Some((account, channel)) = page.previews[index].action_target(&page)
            {
                (page.open_official)(account, channel.url(), &page.error);
            }
        });
        for (control,sound) in [(&preview.footer.sound,true),(&preview.footer.pause,false)] {
            let weak=Rc::downgrade(&page);
            control.connect_clicked(move |button| {
                if let Some(page)=weak.upgrade(){page.player_control(button,sound);}
            });
        }
        let button = preview.button.downgrade();
        let mode = preview.mode.downgrade();
        preview.photo.connect_clicked(move |_| {
            if let Some(button) = button.upgrade().filter(|button| button.is_visible()) {
                button.emit_clicked();
            } else if let Some(mode) = mode.upgrade() {
                mode.set_active(true);
            }
        });
        let weak = Rc::downgrade(&page);
        preview.button.connect_clicked(move |button| {
            if let Some(page) = weak.upgrade() {
                page.focus_preview(button);
            }
        });
    }
    #[cfg(feature = "lives-media")]
    page.root.connect_unmap({
        let weak = Rc::downgrade(&page);
        move |_| {
            if let Some(page) = weak.upgrade() {
                page.cancel_selection_resume();
                page.silence_twitch();
                page.park_previews();
                page.auto_twitch_foreground_waiting.set(false);
                page.cancel_profile_recheck();
                page.close_login();
                page.invalidate_chat_balance();
                page.invalidate_video_visibility();
                page.reset_twitch_observation();
                #[cfg(feature = "dev-logs")]
                if !page.published_channel() { page.cancel_channel_pilot(); }
            }
        }
    });
    #[cfg(feature = "lives-media")]
    page.root.connect_map({
        let weak = Rc::downgrade(&page);
        move |_| if let Some(page) = weak.upgrade() {
            page.refresh_previews();
            #[cfg(feature = "dev-logs")]
            if idleterino::enabled() { page.refresh_dashboard(); }
            page.reset_twitch_observation();
            page.resume_automatic_pause();
            page.recheck_twitch_profile();
        }
    });
    for (platform, button) in Platform::ALL.into_iter().zip(&page.login_controls) {
        let weak = Rc::downgrade(&page);
        button.connect_clicked(move |_| {
            if let Some(page) = weak.upgrade().filter(|page| {
                page.root.is_mapped() && page.shown_account.get() == page.account.get()
            }) {
                #[cfg(feature = "lives-media")]
                page.open_login(platform);
                #[cfg(not(feature = "lives-media"))]
                (page.open_official)(page.account.get(), platform.login_url().to_owned(), &page.error);
            }
        });
    }
    #[cfg(feature = "lives-media")]
    {
        let weak = Rc::downgrade(&page);
        page.video_resume.connect_clicked(move |button| {
            let Some(page) = weak.upgrade().filter(|page| page.root.is_mapped() && button.is_mapped()
                && page.account.get() == page.shown_account.get() && !page.video_cover.is_visible()) else { return };
            let channel = page.selected.borrow().clone();
            if let Some(channel) = channel.filter(|channel| channel.platform == Platform::Twitch
                && page.loaded_channel.borrow().as_ref() == Some(channel)) {
                page.resume_video(&channel, None);
            }
        });
    }
    let weak = Rc::downgrade(&page);
    page.video_toggle.connect_clicked(move |_| {
        if let Some(page) = weak.upgrade().filter(|p| p.shown_account.get() == p.account.get()) {
            if page.selected.borrow().is_some() {
                page.set_video_hidden(!page.video_cover.is_visible());
            }
        }
    });
    let weak = Rc::downgrade(&page);
    page.chest.connect_clicked(move |_| {
        if let Some(page) = weak.upgrade().filter(|p| p.shown_account.get() == p.account.get()) {
            if page.selected.borrow().as_ref().is_some_and(|channel| channel.platform == Platform::Twitch) {
                #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
                if !page.program.borrow()[page.account_index()].saved.prefs.auto_chest {
                    page.error.inform("Coleta pausada nas opções da Twitch.");
                } else if page.auto.is_active() {
                    page.error.inform("Auto ligado. Coleta de baús gratuitos da Twitch.");
                } else {
                    page.error.inform("Ligue o Auto para coletar baús gratuitos da Twitch.");
                }
                #[cfg(not(all(feature = "lives-media", feature = "dev-logs")))]
                page.error.show("Baú indisponível no Hub.", "Confira o baú na página do canal.");
            }
        }
    });
    let weak = Rc::downgrade(&page);
    page.auto.connect_toggled(move |toggle| {
        rail.queue_draw();
        let Some(page) = weak.upgrade().filter(|p| !p.updating_auto.get()) else {
            return;
        };
        let account = page.shown_account.get();
        if account != page.account.get() || page.auto_dir.is_none() {
            page.show_auto_preference(false);
            return;
        }
        let enabled = toggle.is_active();
        #[cfg(feature = "lives-media")]
        let saved = page.set_twitch_auto_enabled(account, enabled);
        #[cfg(not(feature = "lives-media"))]
        let saved = page.auto_scope.borrow().as_ref().zip(page.auto_dir.as_deref()).is_some_and(|((character, session), dir)| {
            crate::chrome_restock::save_live_playback_preference(dir, account, character, session, enabled).is_ok()
        });
        if saved {
            #[cfg(feature = "lives-media")]
            if let Some(index) = account.checked_sub(1).map(usize::from).filter(|index| *index < 4) {
                page.auto_twitch_proofs.borrow_mut()[index] = None;
                if let Some(profile) = page.twitch_profiles.borrow_mut()[index].as_mut() { profile.auto_until = None; }
                page.auto_twitch_next.borrow_mut()[index] = None;
                let cancel = page.auto_twitch_work.borrow().as_ref().is_some_and(|work| work.scope.account == account);
                if cancel { page.cancel_auto_twitch_work(); page.resume_deferred_profile(); }
            }
            page.show_auto_preference(enabled);
        } else {
            #[cfg(feature = "lives-media")]
            let previous = page.twitch_auto_enabled(account);
            #[cfg(not(feature = "lives-media"))]
            let previous = page.auto_scope.borrow().as_ref().zip(page.auto_dir.as_deref()).is_some_and(|((character, _), dir)| {
                crate::chrome_restock::live_playback_preference(dir, account, character)
            });
            page.show_auto_preference(previous);
            page.error.show("Não foi possível salvar o Auto.", "Confira a conta selecionada e tente de novo.");
        }
    });
    #[cfg(feature = "lives-media")]
    {
        let weak = Rc::downgrade(&page);
        page.root.add_tick_callback(move |_, _| {
            if let Some(page) = weak.upgrade() {
                if page.shown_account.get() != page.account.get() {
                    page.update_media(None, false);
                }
            }
            gtk::glib::ControlFlow::Continue
        });
        #[cfg(feature = "dev-logs")]
        if !idleterino::enabled() {
            let weak = Rc::downgrade(&page);
            // Background workspaces can stop frame-clock ticks while the GLib main loop stays live.
            gtk::glib::timeout_add_local(std::time::Duration::from_millis(100), move || {
                let Some(page) = weak.upgrade() else { return gtk::glib::ControlFlow::Break };
                page.tick_channel_pilot();
                gtk::glib::ControlFlow::Continue
            });
        }
        let weak = Rc::downgrade(&page);
        page.root.connect_map(move |_| {
            if let Some(page) = weak.upgrade() {
                page.show_selection(true);
            }
        });
    }
    for (tab, filter) in page
        .tabs
        .iter()
        .zip([None, Some(Platform::Twitch), Some(Platform::Kick)])
    {
        let weak = Rc::downgrade(&page);
        tab.connect_clicked(move |_| {
            if let Some(page) = weak.upgrade() {
                page.filter.set(filter);
                #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
                if filter == Some(Platform::Twitch) && idleterino::enabled() {
                    page.expanded[Platform::Twitch.index()].set(true);
                }
                page.refresh();
            }
        });
    }
    let weak = Rc::downgrade(&page);
    add.connect_clicked(move |_| {
        if let Some(page) = weak.upgrade() {
            page.add();
        }
    });
    let weak = Rc::downgrade(&page);
    page.input.connect_activate(move |_| {
        if let Some(page) = weak.upgrade() {
            page.add();
        }
    });
    page.refresh();
    page.catalog_pending(true);
    page
}

#[cfg(test)]
mod tests {
    use super::*;

    fn unavailable_balance(label: &gtk::Label) -> bool {
        label.text() == "—" && label.tooltip_text().as_deref() == Some("Saldo indisponível")
    }

    #[cfg(feature = "lives-media")]
    struct DrainWebKit;

    #[cfg(feature = "lives-media")]
    impl Drop for DrainWebKit {
        fn drop(&mut self) {
            // Finish pending WebPageProxy closes before the test thread releases its GLib loop.
            let context = gtk::glib::MainContext::default();
            while context.pending() { context.iteration(false); }
        }
    }

    #[cfg(feature = "lives-media")]
    fn fixture_wait(name: &str, ready: &dyn Fn() -> bool) {
        fixture_wait_with_timeout(name, 8, ready);
    }

    #[cfg(feature = "lives-media")]
    fn fixture_wait_with_timeout(name: &str, seconds: u64, ready: &dyn Fn() -> bool) {
        let end = std::time::Instant::now() + std::time::Duration::from_secs(seconds);
        while !ready() && std::time::Instant::now() < end {
            while gtk::glib::MainContext::default().pending() { gtk::glib::MainContext::default().iteration(false); }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(ready(), "fixture timed out: {name}");
    }

    #[cfg(feature = "lives-media")]
    fn fixture_quiet(ms: u64) {
        let loop_ = gtk::glib::MainLoop::new(None, false);
        let quit = loop_.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(ms), move || quit.quit());
        loop_.run();
    }

    #[cfg(feature = "lives-media")]
    fn fixture_attach_media(page: &Rc<LivesPage>, channel: &Channel) -> (webkit6::WebView, webkit6::WebView) {
        use gtk::prelude::*;
        let account = page.account.get();
        let session = page.media_session(account).expect("fixture network session");
        let media = Media::with_session(&session);
        page.attach_video(&media.player, account);
        page.chat.root.add_overlay(&media.chat);
        page.observe_media_errors(&media.chat, account, "chat", "Não foi possível carregar o chat.");
        page.selected.replace(Some(channel.clone()));
        page.loaded_channel.replace(Some(channel.clone()));
        page.observe_chat_balance(&media.chat, account);
        media.player.set_visible(true);
        media.chat.set_visible(true);
        let player = media.player.clone();
        let chat = media.chat.clone();
        page.media.replace(Some((account, media)));
        (player, chat)
    }

    #[cfg(feature = "lives-media")]
    fn fixture_confirm_twitch(page: &Rc<LivesPage>, name: &str) {
        use webkit6::prelude::*;
        page.login_controls[Platform::Twitch.index()].emit_clicked();
        let window = page.login_window.borrow().as_ref().unwrap().clone();
        let view = window.child().unwrap().downcast::<webkit6::WebView>().unwrap();
        fixture_wait("Twitch login fixture", &|| view.is_mapped() && !view.is_loading());
        let profile = format!("<title>Profile Settings</title><h1>Profile Settings</h1><label id='label' for='field'>Username</label><input id='field' aria-labelledby='label' value='{name}' disabled>");
        view.load_html(&profile, Some("https://www.twitch.tv/settings/profile"));
        fixture_wait("manual Twitch identity", &|| page.login_window.borrow().is_none());
        let owner = page.twitch_owner(page.account.get()).expect("trusted settings profile owns this slot");
        assert_eq!(owner.viewer, name.to_ascii_lowercase());
        assert!(page.twitch_profiles.borrow()[usize::from(owner.account - 1)].as_ref().unwrap().auto_until.is_none(),
            "manual login cannot grant Auto");
        assert_eq!(page.login_controls[Platform::Twitch.index()].tooltip_text().as_deref(), Some(format!("Twitch conectada como {name}").as_str()));
    }

    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    fn fixture_verified_twitch(page: &LivesPage, slot: u8, viewer: &str) {
        page.fixture_auto_html(slot, &format!("<h1>Profile Settings</h1><label id='label' for='field'>Username</label><input id='field' aria-labelledby='label' value='{viewer}' disabled>"));
        let session = page.media_session(slot).expect("isolated WebKit session");
        page.publish_twitch_profile(slot, &session, viewer);
        assert_eq!(page.twitch_owner(slot).unwrap().viewer, viewer);
    }

    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    fn fixture_twitch_feed(page: &LivesPage, slot: u8, urls: &[String]) {
        let until = std::time::Instant::now() + std::time::Duration::from_secs(120);
        page.remember_twitch_partners(slot, urls, until);
        let online = page.twitch_candidates(slot);
        assert!(urls.iter().all(|url| online.contains(url)));
    }

    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    include!("idleterino_fixture.rs");
    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    include!("chrome_lives_default_chat_fixture.rs");
    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    include!("chrome_lives_dashboard_fixture.rs");
    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    include!("chrome_lives_rotation_fixture.rs");
    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    include!("chrome_lives_chest_fixture.rs");
    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    include!("chrome_lives_rewards_fixture.rs");
    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    include!("chrome_lives_chat_redemption_fixture.rs");

    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    #[test]
    #[ignore = "private GTK/WebKit, loopback only"]
    fn manual_twitch_confirmed_channel_resumes_in_place() {
        use webkit6::prelude::*;
        gtk::init().unwrap();
        let _drain = DrainWebKit;
        let css = gtk::CssProvider::new();
        css.load_from_data(STYLE);
        gtk::style_context_add_provider_for_display(
            &gtk::gdk::Display::default().unwrap(), &css, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        let session = webkit6::NetworkSession::new_ephemeral();
        let dir = std::env::temp_dir().join(format!("pk-native-twitch-{}/automacao", std::process::id()));
        page.enable_media(&dir);
        page.fixture_account_session(1, session.clone());
        let window = gtk::Window::builder().default_width(1250).default_height(820).child(&page.root).build();
        window.present();
        fixture_wait("real panels", &|| page.root.is_mapped() && page.player.root.width() > 200);
        fixture_confirm_twitch(&page, "fixture_viewer");
        assert!(channel_page_override(Platform::Twitch).is_none());
        assert!(uses_official_first(Platform::Twitch), "normal selection must use the channel page");
        page.fixture_select_alpha();
        fixture_wait("selected channel started loading", &|| page.fixture_channel_pilot_load_starts.get() > 0);
        fixture_wait("selected channel finished loading", &|| page.channel_pilot.borrow().as_ref()
            .is_some_and(|pilot| !pilot.view.is_loading()));
        // The official channel allows 25 s for playback, then 12 s for layout.
        // Preserve the host's upper bound and fail early if it discards the document.
        fixture_wait_with_timeout("native video and chat published together", 45, &|| {
            assert!(page.channel_pilot.borrow().is_some(), "selected channel discarded before publication");
            page.published_channel()
        });
        fixture_wait("confirmed channel owns the visible balance", &|| page.published_channel() && page.fixture_balance() == Some(650));
        let native = page.fixture_published_channel_view().unwrap();
        let (player, popout) = page.fixture_default_views().unwrap();
        assert!(page.confirmed_twitch_chat_session(1, &native));
        assert_eq!(native.network_session(), Some(session));
        assert!(native.is_mapped() && native.is_muted() && native.can_target() && native.can_focus());
        assert!(!player.is_visible() && !popout.is_visible());
        assert!(!page.confirmed_twitch_chat_session(2, &native));
        assert_eq!(page.fixture_media_load_count().0, 0);
        let evaluate = |script: &str| gtk::glib::MainContext::default()
            .block_on(native.evaluate_javascript_future(script, None, None)).unwrap().to_boolean();
        assert!(evaluate(r#"(() => {
            const v = document.querySelector('video');
            v.pause();
            const before = v.currentTime;
            // WebKit can reset the decoded frame counter on resume. Compare two
            // playing samples from this same element after the pause.
            let first;
            v.addEventListener('timeupdate', function advanced() {
                if (v.paused || v.currentTime <= before) return;
                const frames = v.getVideoPlaybackQuality().totalVideoFrames;
                if (!first) first = { time: v.currentTime, frames };
                if (v.currentTime > first.time && frames > first.frames) {
                    v.removeEventListener('timeupdate', advanced);
                    document.querySelector('[data-test-selector="copo-balance-string"]').textContent = '660';
                }
            });
            return v.paused;
        })()"#), "paused on the channel");
        page.video_resume.emit_clicked();
        fixture_wait("frames and time advanced in the same document and counter updated", &|| page.fixture_balance() == Some(660));
        assert_eq!(page.fixture_channel_pilot_load_starts.get(), 1);
        assert_eq!(page.fixture_media_load_count().0, 0);
        assert_eq!(page.fixture_published_channel_view(), Some(native.clone()));
        fixture_wait("fresh paired signal", &|| std::fs::read_to_string(dir.join("atividade/eventos.jsonl"))
            .unwrap_or_default().contains("Quadros avançando e controle da conta presente."));
        page.profile_recheck_fixture.borrow_mut()[0] = Some(
            "<header><button data-a-target='login-button'>Log In</button></header>".into());
        assert!(evaluate(r#"(() => {
            document.querySelector('nav').innerHTML = '<button data-a-target="login-button">Log In</button>';
            return !!document.querySelector('[data-a-target="login-button"]')
                && document.querySelector('[data-test-selector="copo-balance-string"]').textContent === '660';
        })()"#), "anonymous channel still has the previous numeric counter");
        fixture_wait("profile rechecked after sign-out with stale counter", &|| {
            page.fixture_balance().is_none() && !page.confirmed_twitch_chat_session(1, &native)
        });
        assert!(page.twitch_logged_out.get()[0]);
        assert_eq!(page.fixture_published_channel_view(), Some(native));
        let events = std::fs::read_to_string(dir.join("atividade/eventos.jsonl")).unwrap();
        assert!(events.contains("lives.twitch.canal") && events.contains("Quadros avançando e controle da conta presente."));
        assert!(!events.contains("fixture_viewer"));
        eprintln!("TWITCH_CHANNEL profile_session=true native_video_and_chat=true advanced=true synthetic_balance=650->660 fallback_video_loads=0");
        window.close();
    }

    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    #[test]
    #[ignore = "private GTK/WebKit, loopback only"]
    fn manual_twitch_retired_channel_cannot_start_late() {
        use webkit6::prelude::*;
        gtk::init().unwrap();
        let _drain = DrainWebKit;
        let css = gtk::CssProvider::new();
        css.load_from_data(STYLE);
        gtk::style_context_add_provider_for_display(
            &gtk::gdk::Display::default().unwrap(), &css, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        page.enable_media(&std::env::temp_dir().join("retired-channel/automacao"));
        page.fixture_account_session(1, webkit6::NetworkSession::new_ephemeral());
        let window = gtk::Window::builder().default_width(1024).default_height(760).child(&page.root).build();
        window.present();
        fixture_wait("live panels", &|| page.root.is_mapped() && page.player.root.width() > 200);
        page.fixture_select_stream("twitch", "beta");
        fixture_wait("pending channel", &|| page.channel_pilot.borrow().as_ref().is_some_and(|p| {
            p.view.uri().as_deref() == Some("http://127.0.0.1:18771/beta") && !p.view.is_loading()
        }));
        let previous = page.channel_pilot.borrow().as_ref().unwrap().view.clone();
        previous.evaluate_javascript(r#"{
            const video = document.querySelector('video');
            video.addEventListener('play', () => document.title='retired-playing');
            document.title='waiting';
            setTimeout(() => { video.src='/sample.webm'; }, 1000);
        }"#, None, None, gtk::gio::Cancellable::NONE, |r| { r.unwrap(); });
        fixture_wait("old player has no media", &|| previous.title().as_deref() == Some("waiting"));
        let played = Rc::new(Cell::new(false));
        previous.connect_title_notify({ let played = played.clone(); move |view| {
            if view.title().as_deref() == Some("retired-playing") { played.set(true); }
        }});
        page.fixture_select_stream("twitch", "alpha");
        fixture_wait("new owner", &|| page.channel_pilot.borrow().as_ref().is_some_and(|p| {
            p.channel.name == "alpha" && p.view != previous && p.view.parent().is_some()
        }));
        fixture_quiet(2300);
        assert!(previous.parent().is_none());
        assert!(!played.get(), "retired channel started playing after selection changed");
        assert_eq!(previous.uri().as_deref(), Some("about:blank"));
        assert_eq!(page.fixture_channel_pilot_load_starts.get(), 2);
        assert!(page.channel_pilot.borrow().as_ref().is_some_and(|p| p.channel.name == "alpha"));
        eprintln!("TWITCH_RETIRED old_plays=0 old_document=blank current=alpha selections=2");
        window.close();
    }

    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    #[test]
    #[ignore = "private GTK/WebKit, loopback only"]
    fn twitch_chest_stays_inside_the_current_official_chat() {
        use webkit6::prelude::*;
        gtk::init().unwrap();
        let _drain = DrainWebKit;
        const URL: &str = "https://www.twitch.tv/alpha";
        let view = Media::new_view(&webkit6::NetworkSession::new_ephemeral());
        let window = gtk::Window::builder().default_width(900).default_height(700).child(&view).build();
        window.present();
        view.load_html(r#"<title>ready</title><nav></nav>
            <main><div class="community-points-summary">Other</div></main>
            <div class="right-column"><div class="chat-shell"><div class="chat-room">
              <div class="community-points-summary"><button aria-label="Claim Bonus"
                onclick="document.title='unexpected'"><span class="claimable-bonus__icon">Free</span></button></div>
            </div></div></div>"#, Some(URL));
        fixture_wait("official chat fixture", &|| view.title().as_deref() == Some("ready") && !view.is_loading());
        let script = crate::chrome_lives_chest::observe_script("alpha", URL).unwrap();
        let read = |setup: &str| {
            let result = Rc::new(RefCell::new(None));
            let output = result.clone();
            view.evaluate_javascript(&format!("{setup};{script}"), Some("pokehub-free-bonus"),
                None, gtk::gio::Cancellable::NONE, move |v| {
                    output.replace(Some(v.unwrap().to_str().to_string()));
                });
            fixture_wait("read free offer", &|| result.borrow().is_some());
            result.take().unwrap()
        };
        let mut observer = crate::chrome_lives_chest::Observer::default();
        use crate::chrome_lives_chest::Observation;
        assert!(matches!(observer.observe(1, "alpha", URL, 1, &read("")), Observation::Found(_)));
        assert_eq!(observer.observe(1, "alpha", URL, 1, &read("")), Observation::Duplicate);
        assert_eq!(read("document.querySelector('button').dataset.cost='1'"), "#paid");
        assert_eq!(read("document.querySelector('nav').innerHTML='<button data-a-target=login-button>Log In</button>'"), "#scope");
        assert_eq!(read("document.querySelector('nav').replaceChildren();document.querySelector('.chat-room').hidden=true"), "#summary-missing");
        assert_eq!(view.title().as_deref(), Some("ready"));
        window.close();
    }

    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    #[test]
    #[ignore = "private GTK/WebKit, loopback only"]
    fn manual_twitch_explicit_fallback_uses_player_and_chat_on_selection() {
        use webkit6::prelude::*;
        gtk::init().unwrap();
        let _drain = DrainWebKit;
        assert!(!uses_official_first(Platform::Twitch));
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        let session = webkit6::NetworkSession::new_ephemeral();
        page.fixture_account_session(1, session.clone());
        let window = gtk::Window::builder().default_width(1250).default_height(820).child(&page.root).build();
        window.present();
        fixture_wait("Lives mapped", &|| page.root.is_mapped());
        page.fixture_select_alpha();
        let (player, chat) = page.fixture_default_views().unwrap();
        fixture_wait("separate player and chat loaded", &|| {
            player.title().as_deref() == Some("Player fixture")
                && chat.title().as_deref() == Some("Chat fixture")
                && player.is_visible() && chat.is_visible()
        });
        assert_eq!(player.network_session(), Some(session.clone()));
        assert_eq!(chat.network_session(), Some(session));
        assert_eq!(page.fixture_media_load_count(), (1, 1));
        assert_eq!(page.fixture_channel_pilot_load_starts.get(), 0);
        assert!(page.channel_pilot.borrow().is_none());
        eprintln!("LIVES_DEFAULT_PLAYER player_loads=1 chat_loads=1 channel_page_loads=0");
        window.close();
    }

    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    #[test]
    #[ignore = "private GTK/WebKit, loopback only"]
    fn manual_twitch_waits_for_allocated_panels_before_loading() {
        gtk::init().unwrap();
        let _drain = DrainWebKit;
        let css = gtk::CssProvider::new();
        css.load_from_data(STYLE);
        gtk::style_context_add_provider_for_display(
            &gtk::gdk::Display::default().unwrap(), &css, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        page.fixture_account_session(1, webkit6::NetworkSession::new_ephemeral());
        let window = gtk::Window::builder().default_width(1250).default_height(820).child(&page.root).build();
        window.present();
        fixture_wait("real panels", &|| page.root.is_mapped() && page.player.root.width() > 200);
        page.fixture_select_alpha();
        page.player.root.allocate(0, 0, -1, None);
        page.chat.root.allocate(0, 0, -1, None);
        assert_eq!((page.player.root.width(), page.player.root.height()), (0, 0));
        assert_eq!((page.chat.root.width(), page.chat.root.height()), (0, 0));
        for _ in 0..5 { page.tick_channel_pilot(); }
        assert!(page.loaded_channel.borrow().is_some(), "selection must be ready while layout is empty");
        assert!(page.channel_pilot.borrow().is_none(), "invalid GTK panels must not start the official player");
        assert_eq!(page.fixture_channel_pilot_load_starts.get(), 0);
        page.player.root.queue_resize();
        page.chat.root.queue_resize();
        fixture_wait("official video starts after allocation", &|| page.fixture_channel_pilot_load_starts.get() == 1);
        fixture_wait("official video publishes after allocation", &|| page.published_channel());
        assert_eq!(page.fixture_channel_pilot_load_starts.get(), 1);
        assert_eq!(page.fixture_media_load_count().0, 0, "no embed in parallel with official video");
        eprintln!("LIVES_ALLOCATION zero_loads_while_empty=true official_loads_after_allocation=1");
        window.close();
    }

    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    #[test]
    #[ignore = "private GTK/WebKit, loopback only"]
    fn manual_channel_navigation_starts_hidden_and_ignores_stale_selection_result() {
        use webkit6::prelude::*;
        gtk::init().unwrap();
        let css = gtk::CssProvider::new();
        css.load_from_data(STYLE);
        gtk::style_context_add_provider_for_display(
            &gtk::gdk::Display::default().unwrap(), &css, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        assert!(page.channel_pilot_surface.parent().is_some(), "set FIXTURE_TWITCH_PILOT in the private runner");
        page.fixture_account_session(1, webkit6::NetworkSession::new_ephemeral());
        let window = gtk::Window::builder().default_width(1024).default_height(760).child(&page.root).build();
        window.present();
        fixture_wait("Lives mapped", &|| page.root.is_mapped());
        assert!(page.channel_pilot_rects().is_some(), "the live panels must have real GTK geometry");
        page.channel_pilot_surface.set_visible(false);
        assert!(page.root.is_mapped() && !page.channel_pilot_surface.is_mapped());

        let twitch = ["https://www.twitch.tv/alpha".to_owned(), "https://www.twitch.tv/beta".to_owned()];
        page.set_catalog(&twitch, &[], true);
        page.channel_pilot_hold.set(true);
        let row = |name: &str| page.selection_buttons.borrow().iter()
            .find(|(channel, _)| channel.name == name).unwrap().1.clone();
        row("alpha").emit_clicked();
        fixture_wait("manual selection admitted", &|| page.selected.borrow().as_ref().is_some_and(|c| c.name == "alpha"));
        fixture_wait("alpha owner created", &|| page.channel_pilot.borrow().is_some());
        let (alpha_ticket, alpha_view) = page.channel_pilot.borrow().as_ref().map(|pilot| (pilot.ticket, pilot.view.clone())).unwrap();
        let alpha_uri = "http://127.0.0.1:18771/alpha";
        fixture_wait("alpha navigation begins while the host is hidden", &|| {
            alpha_view.uri().as_deref() == Some(alpha_uri) && page.fixture_channel_pilot_load_starts.get() == 1
        });
        assert_eq!(alpha_view.width(), 0, "the hidden host must not receive an artificial allocation");
        assert_eq!(alpha_view.uri().as_deref(), Some(alpha_uri));
        let alpha_chat = page.media.borrow().as_ref().unwrap().1.chat.clone();
        let alpha_chat_uri = alpha_chat.uri();
        let alpha_loads = page.fixture_media_load_count();
        page.channel_pilot_surface.set_visible(true);
        page.show_selection(true);
        fixture_wait("alpha fit callback is held after exposure", &|| page.channel_pilot_delivery.borrow().is_some());
        assert_eq!(page.fixture_channel_pilot_load_starts.get(), 1, "exposing Lives must not reload the hidden candidate");
        assert_eq!(page.fixture_media_load_count(), alpha_loads, "exposing Lives must not reload existing media");
        assert_eq!(alpha_chat.uri(), alpha_chat_uri);
        let stale = page.channel_pilot_delivery.borrow_mut().take().unwrap();
        let beta_uri = "http://127.0.0.1:18771/beta";
        row("beta").emit_clicked();
        fixture_wait("manual selection changed to beta", &|| page.selected.borrow().as_ref().is_some_and(|c| c.name == "beta"));
        fixture_wait("beta owner created", &|| page.channel_pilot.borrow().as_ref().is_some_and(|pilot| pilot.channel.name == "beta"));
        let beta_ticket = page.channel_pilot.borrow().as_ref().unwrap().ticket;
        assert_ne!(alpha_ticket, beta_ticket, "selection change must advance the owner ticket");
        let beta_view = page.channel_pilot.borrow().as_ref().unwrap().view.clone();
        fixture_wait("beta navigation begins once while the host is hidden", &|| {
            beta_view.uri().as_deref() == Some(beta_uri) && page.fixture_channel_pilot_load_starts.get() == 2
        });
        fixture_wait("beta fit callback is held", &|| page.channel_pilot_delivery.borrow().is_some());
        let beta_chat = page.media.borrow().as_ref().unwrap().1.chat.clone();
        let beta_chat_uri = beta_chat.uri();
        let counts_before_stale = page.fixture_media_load_count();
        stale();
        assert!(page.channel_pilot.borrow().as_ref().is_some_and(|pilot| pilot.ticket == beta_ticket && pilot.view == beta_view && pilot.channel.name == "beta"),
            "late alpha result must not cancel or publish over beta");
        assert_eq!(page.selected.borrow().as_ref().unwrap().name, "beta");
        assert_eq!(page.fixture_channel_pilot_load_starts.get(), 2, "stale result must not start another navigation");
        assert_eq!(page.fixture_media_load_count(), counts_before_stale, "stale result must not reload video or chat");
        assert_eq!(beta_chat.uri(), beta_chat_uri);
        eprintln!("HIDDEN_SELECTION root_mapped=true surface_mapped=false alpha_starts=1 beta_starts=1 stale_alpha=ignored media_loads={counts_before_stale:?}");

        page.channel_pilot_delivery.borrow_mut().take();
        page.channel_pilot_hold.set(false);
        page.cancel_channel_pilot();
        page.channel_pilot_surface.set_visible(true);
        page.show_selection(true);
        fixture_wait("visible fallback retains beta", &|| page.loaded_channel.borrow().as_ref().is_some_and(|c| c.name == "beta"));
        fixture_quiet(800);
        assert_eq!(page.fixture_channel_pilot_load_starts.get(), 2, "exposing Lives must not load the candidate again");
        assert_eq!(page.fixture_media_load_count().1, counts_before_stale.1, "exposing Lives must not reload beta chat");
        assert!(page.media.borrow().as_ref().is_some_and(|(_, media)| media.player.is_visible() && media.chat.is_visible()),
            "normal player and chat fallback must be visible after exposure");
        eprintln!("VISIBLE_AGAIN pilot_starts=2 chat_loads={} fallback_visible=true selected=beta", counts_before_stale.1);
        window.close();
    }

    #[test]
    #[ignore = "private GTK, no media, real Summary button and synthetic data"]
    fn fixture_summary_account_button_preserves_lives_selection() {
        gtk::init().unwrap();
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        let twitch = ["https://www.twitch.tv/alpha".to_string()];
        let kick = ["https://kick.com/beta".to_string()];
        page.set_auto_scope(1, Some(("fixture-a", "session-a")));
        page.set_catalog(&twitch, &kick, true);
        page.tabs[2].emit_clicked();
        let stale_row=page.selection_buttons.borrow().iter().find(|(channel, _)| channel.name == "beta").unwrap().1.clone();
        stale_row.emit_clicked();
        let observed = Rc::new(Cell::new(false));
        let callback = { let page=page.clone(); let observed=observed.clone(); Rc::new(move |account| {observed.set(page.select_account(account));}) };
        let dir=std::env::temp_dir().join(format!("fixture-summary-account-{}",std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let summary=crate::chrome_summary::build(&dir,page.account.clone(),callback,Rc::new(|| {}), None);
        fn collect(widget:&gtk::Widget, found:&mut Vec<gtk::Button>) {
            if widget.has_css_class("resumo-account") { found.push(widget.clone().downcast::<gtk::Button>().unwrap()); }
            let mut child=widget.first_child();
            while let Some(w)=child {child=w.next_sibling();collect(&w,found);}
        }
        let mut cards=Vec::new(); collect(summary.upcast_ref(),&mut cards); assert_eq!(cards.len(),4);
        cards[1].emit_clicked();
        eprintln!("SUMMARY_REAL_CLICK current={} shown={} callback_changed={} saved={:?}",page.account.get(),page.shown_account.get(),observed.get(),page.saved_selection.borrow()[0]);
        assert!(observed.get(),"account transition must run from Summary");
        assert_eq!(page.account.get(),2); assert_eq!(page.shown_account.get(),2);
        assert!(page.selected.borrow().is_none(), "leaving A clears the shown selection");
        assert!(page.auto_scope.borrow().is_none(), "leaving A clears its active scope");
        stale_row.emit_clicked(); assert!(page.selected.borrow().is_none(), "old row cannot select in B");
        assert_eq!(page.saved_selection.borrow()[0].as_ref().map(|c|c.name.as_str()),Some("beta"));
        assert!(cards[1].has_css_class("selected"), "Summary refresh must select B immediately");
        cards[1].emit_clicked();
        assert!(!observed.get(), "same B must not reset again");
        assert_eq!(page.saved_selection.borrow()[0].as_ref().map(|c|c.name.as_str()),Some("beta"));
        cards[0].emit_clicked();
        assert!(observed.get()); assert_eq!(page.shown_account.get(),1);
        assert!(cards[0].has_css_class("selected"), "Summary refresh must select A immediately");
        page.set_auto_scope(1,Some(("fixture-a","session-a")));
        page.set_catalog(&twitch,&kick,true);
        assert_eq!(page.selected.borrow().as_ref().map(|c|c.name.as_str()),Some("beta"));
        cards[0].emit_clicked();
        assert!(!observed.get(), "same A must not reset again");
        assert_eq!(page.selected.borrow().as_ref().map(|c|c.name.as_str()),Some("beta"));
        #[cfg(feature = "lives-media")]
        assert!(page.media.borrow().is_none(), "unmapped synthetic fixture creates no media views");
        eprintln!("SUMMARY_REAL_RETURN selected=beta repeated_same=no_reset refresh=correct media=not_tested");
    }

    #[test]
    #[ignore = "private GTK, no media, synthetic catalog and identity"]
    fn fixture_return_partial_platform_selection_no_media() {
        gtk::init().unwrap();
        let twitch = ["https://www.twitch.tv/alpha".to_string()];
        let kick = ["https://kick.com/beta".to_string()];
        let make = || {
            let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
            page.set_auto_scope(1, Some(("fixture-a", "session-a")));
            page.set_catalog(&twitch, &kick, true);
            page.tabs[2].emit_clicked();
            page.selection_buttons.borrow().iter().find(|(c, _)| c.name == "beta").unwrap().1.emit_clicked();
            assert_eq!(page.selected.borrow().as_ref().map(|c| c.name.as_str()), Some("beta"));
            assert!(page.select_account(2));
            assert!(page.selected.borrow().is_none());
            assert_eq!(page.saved_selection.borrow()[0].as_ref().map(|c|c.name.as_str()), Some("beta"));
            assert!(page.select_account(1));
            page.set_auto_scope(1, Some(("fixture-a", "session-a")));
            page
        };
        for stale in [false, true] {
            let page=make();
            page.update_catalog_with_history(&twitch, &[], &BTreeMap::new(), false, None, stale.then_some(kick.as_slice()));
            assert!(page.selected.borrow().is_none());
            assert_eq!(page.saved_selection.borrow()[0].as_ref().map(|c|c.name.as_str()), Some("beta"));
            eprintln!("RETURN_UNKNOWN stale_presentation={stale} pending=beta selected=none");
            page.update_catalog_with_history(&twitch, &kick, &BTreeMap::new(), true, None, None);
            assert_eq!(page.selected.borrow().as_ref().map(|c|c.name.as_str()), Some("beta"));
            assert!(page.saved_selection.borrow()[0].is_none());
            eprintln!("RETURN_CONFIRMED stale_presentation={stale} restored=beta");
        }
        let page = make();
        page.update_catalog_with_history(&[], &kick, &BTreeMap::new(), false, None, None);
        assert_eq!(page.selected.borrow().as_ref().map(|channel| channel.name.as_str()), Some("beta"),
            "fresh Kick confirms the saved channel even when Twitch is unknown");
        eprintln!("RETURN_OTHER_PLATFORM_UNKNOWN fresh_kick=beta");
        let page=make();
        page.update_catalog_with_history(&twitch, &[], &BTreeMap::new(), true, None, None);
        assert!(page.selected.borrow().is_none() && page.saved_selection.borrow()[0].is_none());
        page.update_catalog_with_history(&twitch, &kick, &BTreeMap::new(), true, None, None);
        assert!(page.selected.borrow().is_none());
        eprintln!("RETURN_EMPTY confirmed=true pending=discarded later=not_restored");
        let page=make();
        page.update_catalog_with_history(&twitch, &[], &BTreeMap::new(), false, None, Some(&kick));
        page.forget_saved_selection(1); // toolbar clears a changed account/document/session scope
        page.set_auto_scope(1, Some(("fixture-a", "session-b")));
        page.update_catalog_with_history(&twitch, &kick, &BTreeMap::new(), true, None, None);
        assert!(page.selected.borrow().is_none() && page.saved_selection.borrow()[0].is_none());
        eprintln!("RETURN_SCOPE_CHANGED selection=discarded");
        let page=make();
        page.update_catalog_with_history(&twitch, &[], &BTreeMap::new(), true, None, Some(&kick));
        assert!(page.selected.borrow().is_none() && page.saved_selection.borrow()[0].is_none());
        eprintln!("COUNTERFACTUAL_INCONSISTENT_API complete=true kick_stale=true saved=discarded; NOT_PROVEN_TOOLBAR_OUTPUT");

        let page=build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        page.set_auto_scope(1, Some(("fixture-a", "session-a")));
        page.set_catalog(&twitch, &kick, true);
        page.tabs[2].emit_clicked();
        page.selection_buttons.borrow().iter().find(|(c, _)| c.name == "beta").unwrap().1.emit_clicked();
        page.account.set(2); // Summary writes the shared cell before the callback.
        assert!(page.select_account(2));
        assert_eq!(page.account.get(), 2); assert_eq!(page.shown_account.get(), 2);
        assert!(page.selected.borrow().is_none());
        assert_eq!(page.saved_selection.borrow()[0].as_ref().map(|c|c.name.as_str()), Some("beta"));
        page.set_auto_scope(2, Some(("fixture-b", "session-b")));
        page.account.set(1); assert!(page.select_account(1));
        page.set_auto_scope(1, Some(("fixture-a", "session-a")));
        page.set_catalog(&twitch, &kick, true);
        assert_eq!(page.selected.borrow().as_ref().map(|c|c.name.as_str()), Some("beta"));
        eprintln!("SUMMARY_PREWRITE corrected=true selection=restored");
        let page=build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        page.set_catalog(&twitch, &kick, true);
        page.tabs[2].emit_clicked();
        page.selection_buttons.borrow().iter().find(|(c, _)| c.name == "beta").unwrap().1.emit_clicked();
        assert!(page.auto_scope.borrow().is_none());
        assert!(page.select_account(2)); assert!(page.saved_selection.borrow()[0].is_none());
        assert!(page.select_account(1)); page.set_auto_scope(1, Some(("fixture-a", "session-a")));
        page.set_catalog(&twitch, &kick, true);
        assert!(page.selected.borrow().is_none());
        eprintln!("PICKER_NO_SCOPE selection_lost=true later_complete=not_restored; scenario_synthetic=true");


    }

    #[test]
    #[ignore = "requires a private GTK display"]
    fn fixture_expiry_keeps_exact_visible_row() {
        gtk::init().unwrap();
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        let window = gtk::Window::builder().default_width(1024).default_height(760).child(&page.root).build();
        window.present();
        let twitch = ["https://www.twitch.tv/alpha".to_string()];
        let kick = ["https://kick.com/beta".to_string()];
        let viewers = BTreeMap::from([(twitch[0].clone(), 300), (kick[0].clone(), 12)]);
        page.update_catalog_with_history(&twitch, &kick, &viewers, true, None, None);
        let before = page.selection_buttons.borrow().iter().find(|(c, _)| c.name == "alpha").unwrap().1.clone();
        before.grab_focus();
        page.update_catalog_with_history(&[], &kick, &viewers, false, Some(&twitch), None);
        let after = page.selection_buttons.borrow().iter().find(|(c, _)| c.name == "alpha").map(|(_, b)| b.clone());
        assert_eq!(after.as_ref(), Some(&before), "expiry must retain the exact selectable row");
        assert_eq!(gtk::prelude::GtkWindowExt::focus(&window).as_ref(), Some(before.upcast_ref()));
        assert_eq!(page.viewers.borrow().get(&twitch[0]), Some(&300));
        assert_eq!(page.fixture_list_builds.get(), 2, "no rebuild on expiry");
        window.close();
    }

    #[test]
    #[ignore = "requires a private GTK display"]
    fn fixture_expiry_preserves_scroll_and_focus() {
        gtk::init().unwrap();
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        let window = gtk::Window::builder().default_width(1024).default_height(760).child(&page.root).build(); window.present();
        let wait = || { let l = gtk::glib::MainLoop::new(None, false); let q = l.clone(); gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(250), move || q.quit()); l.run(); };
        let twitch: Vec<_> = (0..30).map(|i| format!("https://www.twitch.tv/channel{i}")).collect();
        page.update_catalog_with_history(&twitch, &[], &BTreeMap::new(), true, None, None); wait();
        let button = page.selection_buttons.borrow().iter().find(|(c, _)| c.name == "channel20").unwrap().1.clone();
        button.grab_focus(); wait();
        let adjustment = page.list_scroll.vadjustment(); adjustment.set_value(adjustment.upper() - adjustment.page_size()); wait();
        let before = adjustment.value(); assert!(before > 0.0, "fixture must really scroll");
        page.update_catalog_with_history(&[], &[], &BTreeMap::new(), false, Some(&twitch), None); wait();
        assert_eq!(adjustment.value(), before, "expiry must not move the list");
        assert_eq!(gtk::prelude::GtkWindowExt::focus(&window).as_ref(), Some(button.upcast_ref()));
        assert!(page.selection_buttons.borrow().iter().any(|(_, current)| *current == button));
        eprintln!("SILENT_SCROLL offset={before} focus=unchanged"); window.close();
    }

    #[test]
    #[ignore = "requires a private GTK display"]
    fn fixture_fresh_twitch_update_preserves_kick_focus_and_scroll() {
        gtk::init().unwrap();
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        let window = gtk::Window::builder().default_width(1024).default_height(760).child(&page.root).build(); window.present();
        let wait = || { let l = gtk::glib::MainLoop::new(None, false); let q = l.clone(); gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(250), move || q.quit()); l.run(); };
        let kick: Vec<_> = (0..30).map(|i| format!("https://kick.com/channel{i}")).collect();
        let twitch = ["https://www.twitch.tv/alpha".to_string()];
        page.update_catalog_with_history(&twitch, &kick, &BTreeMap::new(), true, None, None);
        page.tabs[2].emit_clicked(); wait();
        let row = || page.selection_buttons.borrow().iter().find(|(c, _)| c.name == "channel20").unwrap().1.clone();
        let button = row(); button.grab_focus(); wait();
        let adjustment = page.list_scroll.vadjustment(); adjustment.set_value(adjustment.upper() - adjustment.page_size()); wait();
        let before = adjustment.value(); assert!(before > 0.0, "fixture must really scroll");
        let changed = ["https://www.twitch.tv/gamma".to_string()];
        page.update_catalog_with_history(&changed, &kick, &BTreeMap::new(), true, None, None); wait();
        assert_eq!(gtk::prelude::GtkWindowExt::focus(&window).as_ref(), Some(row().upcast_ref()), "fresh Twitch response must preserve equivalent Kick focus");
        assert_eq!(adjustment.value(), before, "fresh Twitch response must preserve Kick scroll");
        assert_eq!(row(), button, "hidden Twitch change must not rebuild visible Kick widgets");
        page.input.set_text("https://kick.com/manual"); page.add(); wait();
        let manual = page.selection_buttons.borrow().iter().find(|(c, _)| c.name == "manual").unwrap().1.clone();
        manual.grab_focus(); wait(); adjustment.set_value(adjustment.upper() - adjustment.page_size()); wait();
        let manual_scroll = adjustment.value(); assert!(manual_scroll > 0.0);
        page.update_catalog_with_history(&twitch, &kick, &BTreeMap::new(), true, None, None); wait();
        assert_eq!(gtk::prelude::GtkWindowExt::focus(&window).as_ref(), Some(manual.upcast_ref()), "manual row must retain focus");
        assert_eq!(adjustment.value(), manual_scroll, "manual row must retain scroll");
        assert!(page.selection_buttons.borrow().iter().any(|(_, b)| *b == manual));
        page.expanded[1].set(true); page.tabs[0].emit_clicked(); wait();
        let all_row = row(); all_row.grab_focus(); wait();
        adjustment.set_value(adjustment.upper() - adjustment.page_size()); wait();
        let all_scroll = adjustment.value(); assert!(all_scroll > 0.0);
        page.update_catalog_with_history(&changed, &kick, &BTreeMap::new(), true, None, None); wait();
        assert_eq!(gtk::prelude::GtkWindowExt::focus(&window).as_ref(), Some(row().upcast_ref()), "all view must restore equivalent Kick focus");
        assert_eq!(adjustment.value(), all_scroll, "all view must preserve scroll after Twitch rebuild");
        eprintln!("FRESH_OTHER_PLATFORM filtered_offset={before} manual_offset={manual_scroll} all_offset={all_scroll} focus=kick_and_manual retained=true"); window.close();
    }

    #[test]
    #[ignore = "requires a private GTK display"]
    fn catalog_reorder_keeps_platform_header_focus() {
        gtk::init().unwrap();
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        let window = gtk::Window::builder().default_width(1024).default_height(760).child(&page.root).build(); window.present();
        let wait = || { let l = gtk::glib::MainLoop::new(None, false); let q = l.clone(); gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(200), move || q.quit()); l.run(); };
        let twitch = ["https://www.twitch.tv/alpha".to_string(), "https://www.twitch.tv/beta".to_string()];
        let kick = ["https://kick.com/gamma".to_string(), "https://kick.com/delta".to_string()];
        page.update_catalog_with_history(&twitch, &kick, &BTreeMap::new(), true, None, None); wait();
        let header = |platform: Platform| { let mut child = page.list.first_child(); while let Some(w) = child {
            child = w.next_sibling(); if w.has_css_class("lives-platform") && w.has_css_class(platform.class()) { return w.downcast::<gtk::Button>().unwrap(); }
        } panic!("missing header") };
        let kick_header = header(Platform::Kick); assert!(kick_header.grab_focus()); wait();
        assert_eq!(gtk::prelude::GtkWindowExt::focus(&window).as_ref(), Some(kick_header.upcast_ref()));
        page.update_catalog_with_history(&[twitch[1].clone(), twitch[0].clone()], &kick, &BTreeMap::new(), true, None, None); wait();
        assert_eq!(gtk::prelude::GtkWindowExt::focus(&window).as_ref(), Some(header(Platform::Kick).upcast_ref()), "Kick header focus survives Twitch reorder");
        let twitch_header = header(Platform::Twitch); assert!(twitch_header.grab_focus()); wait();
        page.update_catalog_with_history(&twitch, &kick, &BTreeMap::new(), true, None, None); wait();
        assert_eq!(gtk::prelude::GtkWindowExt::focus(&window).as_ref(), Some(header(Platform::Twitch).upcast_ref()), "Twitch header focus survives reorder");
        eprintln!("HEADER_FOCUS twitch=preserved kick=preserved"); window.close();
    }

    #[test]
    #[ignore = "requires a private GTK display"]
    fn catalog_reorder_keeps_official_button_focus() {
        gtk::init().unwrap();
        let calls = Rc::new(Cell::new(0)); let counter = calls.clone();
        let page = build(Rc::new(Cell::new(1)), Rc::new(move |_, _, _| counter.set(counter.get() + 1)), None);
        let window = gtk::Window::builder().default_width(1024).default_height(760).child(&page.root).build(); window.present();
        let wait = || { let l = gtk::glib::MainLoop::new(None, false); let q = l.clone(); gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(200), move || q.quit()); l.run(); };
        let twitch = ["https://www.twitch.tv/alpha".to_string(), "https://www.twitch.tv/beta".to_string()];
        page.update_catalog_with_history(&twitch, &[], &BTreeMap::new(), true, None, None); wait();
        let official = |name: &str| { let selection = page.selection_buttons.borrow().iter().find(|(c, _)| c.name == name).unwrap().1.clone();
            selection.parent().unwrap().last_child().unwrap().last_child().unwrap().downcast::<gtk::Button>().unwrap() };
        let open = official("beta"); assert!(open.grab_focus()); wait();
        assert_eq!(gtk::prelude::GtkWindowExt::focus(&window).as_ref(), Some(open.upcast_ref()));
        page.update_catalog_with_history(&[twitch[1].clone(), twitch[0].clone()], &[], &BTreeMap::new(), true, None, None); wait();
        assert_eq!(gtk::prelude::GtkWindowExt::focus(&window).as_ref(), Some(official("beta").upcast_ref()), "official action retains equivalent focus");
        assert_eq!(calls.get(), 0, "focus restoration never opens a channel");
        eprintln!("OFFICIAL_FOCUS retained=true opened=0"); window.close();
    }

    #[test]
    #[ignore = "requires a private GTK display"]
    fn removed_catalog_row_moves_focus_to_its_platform() {
        gtk::init().unwrap();
        let calls = Rc::new(Cell::new(0)); let counter = calls.clone();
        let page = build(Rc::new(Cell::new(1)), Rc::new(move |_, _, _| counter.set(counter.get() + 1)), None);
        let window = gtk::Window::builder().default_width(1024).default_height(760).child(&page.root).build(); window.present();
        let wait = || { let l = gtk::glib::MainLoop::new(None, false); let q = l.clone(); gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(200), move || q.quit()); l.run(); };
        let twitch = ["https://www.twitch.tv/alpha".to_string(), "https://www.twitch.tv/beta".to_string()];
        page.update_catalog_with_history(&twitch, &[], &BTreeMap::new(), true, None, None); wait();
        let row = page.selection_buttons.borrow().iter().find(|(c, _)| c.name == "beta").unwrap().1.clone();
        assert!(row.grab_focus()); wait();
        page.update_catalog_with_history(&[twitch[0].clone()], &[], &BTreeMap::new(), true, None, None); wait();
        let header = page.list.first_child().unwrap();
        assert!(header.has_css_class("lives-platform") && header.has_css_class("twitch"));
        assert_eq!(gtk::prelude::GtkWindowExt::focus(&window).as_ref(), Some(&header), "removed row must focus its platform header");
        assert_eq!(calls.get(), 0, "removal must not open a channel");
        eprintln!("REMOVED_ROW fallback=platform opened=0"); window.close();
    }

    #[test]
    #[ignore = "requires a private GTK display"]
    fn removed_official_button_moves_focus_to_platform_filter() {
        gtk::init().unwrap(); let calls = Rc::new(Cell::new(0)); let counter = calls.clone();
        let page = build(Rc::new(Cell::new(1)), Rc::new(move |_, _, _| counter.set(counter.get() + 1)), None);
        let window = gtk::Window::builder().default_width(1024).default_height(760).child(&page.root).build(); window.present();
        let wait = || { let l = gtk::glib::MainLoop::new(None, false); let q = l.clone(); gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(200), move || q.quit()); l.run(); };
        let twitch = ["https://www.twitch.tv/alpha".to_string(), "https://www.twitch.tv/beta".to_string()];
        page.update_catalog_with_history(&twitch, &[], &BTreeMap::new(), true, None, None); page.tabs[1].emit_clicked(); wait();
        let row = page.selection_buttons.borrow().iter().find(|(c, _)| c.name == "beta").unwrap().1.clone();
        let open = row.parent().unwrap().last_child().unwrap().last_child().unwrap(); assert!(open.grab_focus()); wait();
        assert_eq!(gtk::prelude::GtkWindowExt::focus(&window).as_ref(), Some(&open));
        page.update_catalog_with_history(&[twitch[0].clone()], &[], &BTreeMap::new(), true, None, None); wait();
        assert_eq!(gtk::prelude::GtkWindowExt::focus(&window).as_ref(), Some(page.tabs[1].upcast_ref()), "removed official button must focus the platform filter");
        assert_eq!(calls.get(), 0, "removal must not open a channel");
        eprintln!("REMOVED_OFFICIAL fallback=filter opened=0"); window.close();
    }

    #[test]
    #[ignore = "requires a private GTK display"]
    fn stale_catalog_widgets_cannot_fire_after_two_rebuilds() {
        gtk::init().unwrap(); let calls = Rc::new(Cell::new(0)); let counter = calls.clone();
        let page = build(Rc::new(Cell::new(1)), Rc::new(move |_, _, _| counter.set(counter.get() + 1)), None);
        let window = gtk::Window::builder().default_width(1024).default_height(760).child(&page.root).build(); window.present();
        let twitch = ["https://www.twitch.tv/alpha".to_string(), "https://www.twitch.tv/beta".to_string()];
        page.update_catalog_with_history(&twitch, &[], &BTreeMap::new(), true, None, None);
        let old_header = page.list.first_child().unwrap().downcast::<gtk::Button>().unwrap();
        let old_row = page.selection_buttons.borrow().iter().find(|(c, _)| c.name == "beta").unwrap().1.clone();
        let old_open = old_row.parent().unwrap().last_child().unwrap().last_child().unwrap().downcast::<gtk::Button>().unwrap();
        let builds = page.fixture_list_builds.get();
        page.update_catalog_with_history(&[twitch[1].clone(), twitch[0].clone()], &[], &BTreeMap::new(), true, None, None);
        page.update_catalog_with_history(&twitch, &[], &BTreeMap::new(), true, None, None);
        assert_eq!(page.fixture_list_builds.get() - builds, 2);
        let expanded = page.expanded[0].get(); let after = page.fixture_list_builds.get();
        old_header.emit_clicked(); old_row.emit_clicked(); old_open.emit_clicked();
        assert_eq!(page.expanded[0].get(), expanded, "detached header must not change group");
        assert_eq!(page.fixture_list_builds.get(), after, "detached header must not rebuild");
        assert!(page.selected.borrow().is_none(), "detached row must not select"); assert_eq!(calls.get(), 0, "detached action must not open");
        let row = page.selection_buttons.borrow().iter().find(|(c, _)| c.name == "beta").unwrap().1.clone();
        row.parent().unwrap().last_child().unwrap().last_child().unwrap().downcast::<gtk::Button>().unwrap().emit_clicked();
        assert_eq!(calls.get(), 1, "current action reaches only the synthetic closure");
        eprintln!("STALE_WIDGETS rebuilds=2 detached_actions=0 current_closure=1"); window.close();
    }

    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires a private GTK display and isolated network"]
    fn confirmed_empty_moves_header_focus_and_keeps_media() {
        gtk::init().unwrap();
        let actions = Rc::new(Cell::new(0)); let count = actions.clone();
        let page = build(Rc::new(Cell::new(1)), Rc::new(move |_, _, _| count.set(count.get()+1)), None);
        let session = webkit6::NetworkSession::new_ephemeral();
        let proxy = webkit6::NetworkProxySettings::new(Some("http://127.0.0.1:9"), &[]);
        session.set_proxy_settings(webkit6::NetworkProxyMode::Custom, Some(&proxy));
        page.media_sessions.borrow_mut()[0] = Some(session);
        let window = gtk::Window::builder().default_width(1024).default_height(760).child(&page.root).build(); window.present();
        let wait = |ms| { let l = gtk::glib::MainLoop::new(None, false); let q = l.clone(); gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(ms), move || q.quit()); l.run(); };
        let twitch = ["https://www.twitch.tv/alpha".to_string()];
        page.set_auto_scope(1, Some(("fixture", "session")));
        page.update_catalog_with_history(&twitch, &[], &BTreeMap::new(), true, None, None);
        page.selection_buttons.borrow()[0].1.emit_clicked();
        let (player, chat) = { let slot = page.media.borrow(); let (_, m) = slot.as_ref().unwrap(); (m.player.clone(), m.chat.clone()) };
        player.load_html("<title>fixture video</title>", Some("http://localhost/")); chat.load_html("<title>fixture chat</title>", Some("http://localhost/"));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
        while (player.title().as_deref() != Some("fixture video") || chat.title().as_deref() != Some("fixture chat")) && std::time::Instant::now() < deadline { wait(30); }
        assert_eq!(player.title().as_deref(), Some("fixture video")); assert_eq!(chat.title().as_deref(), Some("fixture chat"));
        let header = page.list.first_child().unwrap(); assert!(header.has_css_class("twitch"));
        assert!(header.grab_focus()); wait(200);
        assert_eq!(gtk::prelude::GtkWindowExt::focus(&window).as_ref(), Some(&header));
        let loads = page.fixture_media_loads.get();
        page.update_catalog_with_history(&[], &[], &BTreeMap::new(), true, None, None); wait(200);
        assert!(page.tabs[0].is_visible() && page.tabs[0].is_sensitive());
        assert_eq!(gtk::prelude::GtkWindowExt::focus(&window).as_ref(), Some(page.tabs[0].upcast_ref()), "empty list must focus visible All filter");
        assert_eq!(actions.get(), 0); assert_eq!(page.fixture_media_loads.get(), loads);
        assert_eq!(page.selected.borrow().as_ref().map(|c| c.name.as_str()), Some("alpha"));
        { let slot = page.media.borrow(); let (_, m) = slot.as_ref().unwrap(); assert_eq!(m.player, player); assert_eq!(m.chat, chat); }
        assert_eq!(player.title().as_deref(), Some("fixture video")); assert_eq!(chat.title().as_deref(), Some("fixture chat"));
        eprintln!("EMPTY_HEADER fallback=all_filter actions=0 video_chat=same loads=unchanged"); window.close();
    }

    fn assert_accessible_label(button: &gtk::Button, text: &str) {
        use gtk::glib::translate::ToGlibPtr;
        let value = std::ffi::CString::new(text).unwrap();
        let accessible = button.upcast_ref::<gtk::Accessible>();
        let error = unsafe { gtk::ffi::gtk_test_accessible_check_property(accessible.to_glib_none().0, gtk::ffi::GTK_ACCESSIBLE_PROPERTY_LABEL, value.as_ptr()) };
        if !error.is_null() {
            let message = unsafe { std::ffi::CStr::from_ptr(error) }.to_string_lossy().into_owned();
            unsafe { gtk::glib::ffi::g_free(error.cast()); }
            panic!("accessible label: {message}");
        }
    }

    #[test]
    #[ignore = "requires a private GTK display"]
    fn history_header_announces_stale_status() {
        gtk::init().unwrap();
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        let window = gtk::Window::builder().default_width(1024).default_height(760).child(&page.root).build();
        window.present();
        let twitch = ["https://www.twitch.tv/alpha".to_string()];
        let kick = ["https://kick.com/beta".to_string()];
        page.update_catalog_with_history(&[], &kick, &BTreeMap::new(), false, Some(&twitch), None);
        let header = page.list.first_child().unwrap().downcast::<gtk::Button>().unwrap();
        assert_accessible_label(&header, "Twitch");
        page.update_catalog_with_history(&[], &kick, &BTreeMap::new(), true, None, None);
        let header = page.list.first_child().unwrap().downcast::<gtk::Button>().unwrap();
        assert_accessible_label(&header, "Twitch");
        window.close();
    }

    #[test]
    #[ignore = "requires a private GTK display"]
    fn history_and_current_change_rebuild_only_once() {
        gtk::init().unwrap();
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        let kick = ["https://kick.com/beta".to_string()];
        let twitch = ["https://www.twitch.tv/alpha".to_string()];
        page.update_catalog_with_history(&[], &kick, &BTreeMap::new(), true, None, None);
        let before = page.fixture_list_builds.get();
        let both = [kick[0].clone(), "https://kick.com/delta".to_string()];
        page.update_catalog_with_history(&[], &both, &BTreeMap::new(), false, Some(&twitch), None);
        assert_eq!(page.fixture_list_builds.get() - before, 1, "current and history changes must rebuild once");
    }

    #[test]
    #[ignore = "requires a private GTK display"]
    fn history_update_preserves_focus_and_accessible_status() {
        gtk::init().unwrap();
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        let window = gtk::Window::builder().default_width(1024).default_height(760).child(&page.root).build();
        window.present();
        let wait = || { let l = gtk::glib::MainLoop::new(None, false); let q = l.clone();
            gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(250), move || q.quit()); l.run(); };
        let kick = ["https://kick.com/beta".to_string()];
        let twitch = ["https://www.twitch.tv/alpha".to_string()];
        page.update_catalog_with_history(&[], &kick, &BTreeMap::new(), true, None, None);
        page.tabs[2].emit_clicked();
        page.input.set_text("https://kick.com/manual"); page.add(); wait();
        let row = |name: &str| page.selection_buttons.borrow().iter().find(|(c, _)| c.name == name).unwrap().1.clone();
        let focused = |button: &gtk::Button| gtk::prelude::GtkWindowExt::focus(&window).as_ref() == Some(button.upcast_ref());
        let selected = row("beta"); assert!(selected.grab_focus()); wait(); assert!(focused(&selected), "GTK focus must initially target beta");
        let before = page.fixture_list_builds.get();
        page.update_catalog_with_history(&[], &kick, &BTreeMap::new(), false, Some(&twitch), None); wait();
        assert_eq!(page.fixture_list_builds.get() - before, 0, "hidden platform must not rebuild visible rows");
        assert!(focused(&row("beta")), "equivalent current row must retain GTK focus");
        let manual = row("manual"); assert!(manual.grab_focus()); wait(); assert!(focused(&manual));
        let stale_other = ["https://www.twitch.tv/gamma".to_string()];
        let before = page.fixture_list_builds.get();
        page.update_catalog_with_history(&[], &kick, &BTreeMap::new(), false, Some(&stale_other), None); wait();
        assert_eq!(page.fixture_list_builds.get() - before, 0);
        assert!(focused(&row("manual")), "equivalent manual row must retain GTK focus");
        let before = page.fixture_list_builds.get();
        let two_kick = [kick[0].clone(), "https://kick.com/delta".to_string()];
        page.update_catalog_with_history(&[], &two_kick, &BTreeMap::new(), false, Some(&twitch), None); wait();
        assert_eq!(page.fixture_list_builds.get() - before, 1, "current and history changes must not rebuild twice");
        assert!(focused(&row("manual")));
        page.tabs[0].emit_clicked(); wait();
        let header = || page.list.first_child().unwrap().downcast::<gtk::Button>().unwrap();
        assert_accessible_label(&header(), "Twitch");
        page.update_catalog_with_history(&[], &two_kick, &BTreeMap::new(), true, None, None); wait();
        assert_accessible_label(&header(), "Twitch");
        eprintln!("FOCUS_HISTORY live=equivalent manual=equivalent hidden_rebuild=none accessible=unchanged");
        window.close();
    }

    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires private GTK and network namespace"]
    fn retained_catalog_keeps_selected_media_and_rows() {
        gtk::init().unwrap();
        let css = gtk::CssProvider::new(); css.load_from_data(STYLE);
        gtk::style_context_add_provider_for_display(&gtk::gdk::Display::default().unwrap(), &css, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
        let width: i32 = std::env::var("FIXTURE_WIDTH").unwrap_or_else(|_| "1024".into()).parse().unwrap();
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        let session = webkit6::NetworkSession::new_ephemeral();
        let proxy = webkit6::NetworkProxySettings::new(Some("http://127.0.0.1:9"), &[]);
        session.set_proxy_settings(webkit6::NetworkProxyMode::Custom, Some(&proxy));
        page.media_sessions.borrow_mut()[0] = Some(session);
        let window = gtk::Window::builder().default_width(width).default_height(760).child(&page.root).build(); window.present();
        let wait = |ms| { let l = gtk::glib::MainLoop::new(None, false); let q = l.clone(); gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(ms), move || q.quit()); l.run(); };
        wait(250);
        let twitch = ["https://www.twitch.tv/alpha".to_string()]; let kick = ["https://kick.com/beta".to_string()];
        let viewers = BTreeMap::from([(twitch[0].clone(), 300), (kick[0].clone(), 13)]);
        page.set_auto_scope(1, Some(("fixture-a", "session-a")));
        page.update_catalog_with_history(&twitch, &kick, &viewers, true, None, None);
        let row = |name: &str| page.selection_buttons.borrow().iter().find(|(c, _)| c.name == name).unwrap().1.clone();
        let alpha = row("alpha"); alpha.emit_clicked();
        let (player, chat) = { let slot = page.media.borrow(); let (_, m) = slot.as_ref().unwrap(); (m.player.clone(), m.chat.clone()) };
        player.load_html("<title>fixture video</title>", Some("http://localhost/")); chat.load_html("<title>fixture chat</title>", Some("http://localhost/"));
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
        while (player.title().as_deref() != Some("fixture video") || chat.title().as_deref() != Some("fixture chat")) && std::time::Instant::now() < deadline { wait(30); }
        assert_eq!(player.title().as_deref(), Some("fixture video")); assert_eq!(chat.title().as_deref(), Some("fixture chat"));
        alpha.grab_focus(); wait(200);
        let captures = |suffix: &str| if let Some(base) = std::env::var_os("FIXTURE_CAPTURE") {
            let path = format!("{}-{}.png", base.to_string_lossy(), suffix);
            assert!(std::process::Command::new("/usr/bin/grim").arg(path).status().unwrap().success());
        };
        captures("before");
        let loads = page.fixture_media_loads.get(); let builds = page.fixture_list_builds.get();
        page.update_catalog_with_history(&[], &kick, &viewers, false, Some(&twitch), None); wait(200);
        assert_eq!(row("alpha"), alpha, "the exact prior button stays");
        assert_eq!(gtk::prelude::GtkWindowExt::focus(&window).as_ref(), Some(alpha.upcast_ref()));
        assert_eq!(page.fixture_list_builds.get(), builds); assert_eq!(page.fixture_media_loads.get(), loads);
        assert!(page.catalog.borrow().iter().all(|c| c.name != "alpha"), "display is not current authority");
        assert_eq!(page.viewers.borrow().get(&twitch[0]), Some(&300));
        assert_accessible_label(&page.list.first_child().unwrap().downcast::<gtk::Button>().unwrap(), "Twitch");
        captures("expired");
        page.tabs[2].emit_clicked(); let beta = row("beta"); beta.emit_clicked();
        assert_eq!(page.selected.borrow().as_ref().unwrap().name, "beta");
        page.tabs[0].emit_clicked(); row("alpha").emit_clicked();
        assert_eq!(page.selected.borrow().as_ref().unwrap().name, "alpha", "retained row accepts explicit selection");
        page.update_catalog_with_history(&[], &kick, &BTreeMap::from([(kick[0].clone(), 13)]), false, None, None);
        assert!(page.selection_buttons.borrow().iter().all(|(c, _)| c.name != "alpha"), "confirmed empty replaces Twitch only");
        page.tabs[2].emit_clicked();
        assert!(page.selection_buttons.borrow().iter().any(|(c, _)| c.name == "beta"));
        assert!(page.select_account(2)); assert!(page.select_account(1));
        page.set_auto_scope(1, Some(("fixture-a", "session-a")));
        page.update_catalog_with_history(&[], &kick, &viewers, false, Some(&twitch), None);
        assert!(page.selected.borrow().is_none(), "expired list cannot restore selection");
        page.reset(1); assert!(page.display_catalog.borrow().is_empty(), "new scope clears presentation");
        eprintln!("SILENT_CATALOG width={width} exact_row=retained focus=gtk metrics=retained media=unchanged manual=ok empty=per_platform scope=cleared restore=denied");
        window.close();
    }

    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires private GTK and network namespace"]
    fn return_to_account_restores_current_valid_catalog_selection() {
        gtk::init().unwrap();
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        let window = gtk::Window::builder().default_width(1024).default_height(900).child(&page.root).build();
        window.present();
        let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
        while !page.root.is_mapped() && std::time::Instant::now() < end {
            gtk::glib::MainContext::default().iteration(false);
            std::thread::sleep(std::time::Duration::from_millis(5));
        }
        assert!(page.root.is_mapped());
        let new_session = || {
            let session = webkit6::NetworkSession::new_ephemeral();
            let proxy = webkit6::NetworkProxySettings::new(Some("http://127.0.0.1:9"), &[]);
            session.set_proxy_settings(webkit6::NetworkProxyMode::Custom, Some(&proxy));
            session
        };
        page.media_sessions.borrow_mut()[0] = Some(new_session());
        page.set_auto_scope(1, Some(("fixture-a", "session-a")));
        let twitch = ["https://www.twitch.tv/alpha".to_string()];
        let kick = ["https://kick.com/beta".to_string()];
        page.set_catalog(&twitch, &kick, true);
        page.tabs[2].emit_clicked();
        let stale_row = page.selection_buttons.borrow().iter().find(|(channel, _)| channel.name == "beta").unwrap().1.clone();
        stale_row.emit_clicked();
        assert_eq!(page.fixture_media_loads.get(), (1, 1));
        assert_eq!(page.loaded_channel.borrow().as_ref().map(|c| c.name.as_str()), Some("beta"));
        let (old_player, old_chat) = {
            let media = page.media.borrow(); let (_, media) = media.as_ref().unwrap();
            (media.player.clone(), media.chat.clone())
        };
        assert!(page.select_account(2));
        assert!(old_player.parent().is_none() && old_chat.parent().is_none());
        stale_row.emit_clicked();
        assert!(page.selected.borrow().is_none(), "old row must not select in account B");
        assert!(page.select_account(1));
        page.media_sessions.borrow_mut()[0] = Some(new_session());
        page.set_auto_scope(1, Some(("fixture-a", "session-a")));
        page.set_catalog(&twitch, &[], false);
        assert!(page.selected.borrow().is_none(), "incomplete catalog must not restore");
        assert!(page.select_account(2));
        assert!(page.selected.borrow().is_none(), "account B must remain empty");
        assert_eq!(page.saved_selection.borrow()[0].as_ref().map(|c| c.name.as_str()), Some("beta"), "pending choice must survive departure while catalog is incomplete");
        assert!(page.select_account(1));
        assert!(page.selected.borrow().is_none());
        assert!(page.select_account(2)); // leave before this account receives a new scope observation
        assert!(page.selected.borrow().is_none());
        assert_eq!(page.saved_selection.borrow()[0].as_ref().map(|c| c.name.as_str()), Some("beta"), "pending choice must survive an immediate return and departure");
        assert!(page.select_account(1));
        page.media_sessions.borrow_mut()[0] = Some(new_session());
        page.set_auto_scope(1, Some(("fixture-a", "session-a")));
        page.set_catalog(&twitch, &[], false);
        assert!(page.selected.borrow().is_none());
        page.set_catalog(&[], &kick, false);
        assert_eq!(page.selected.borrow().as_ref().map(|c| c.name.as_str()), Some("beta"), "fresh Kick can restore without Twitch");
        assert_eq!(page.loaded_channel.borrow().as_ref().map(|c| c.name.as_str()), Some("beta"));
        let media = page.media.borrow(); let (owner, new) = media.as_ref().unwrap();
        assert_eq!(*owner, 1); assert_ne!(old_player, new.player); assert_ne!(old_chat, new.chat);
        drop(media);
        assert_eq!(page.fixture_media_loads.get(), (2, 2), "one load per view on return");
        page.set_catalog(&twitch, &kick, true);
        assert_eq!(page.fixture_media_loads.get(), (2, 2), "unchanged catalog must not reload");
        eprintln!("RETURN_RAPID account=1 channel=beta account2=empty fresh_media=true video_loads=1 chat_loads=1");

        assert!(page.select_account(2));
        assert!(page.select_account(1));
        page.set_auto_scope(1, Some(("fixture-a", "session-a")));
        page.set_catalog(&twitch, &[], false);
        assert!(page.select_account(2));
        page.forget_saved_selection(1); // toolbar observed an account/document/session scope change
        assert!(page.select_account(1));
        page.set_auto_scope(1, Some(("fixture-a", "new-session")));
        page.set_catalog(&twitch, &kick, true);
        assert!(page.selected.borrow().is_none(), "scope change must discard the old selection");
        assert_eq!(page.fixture_media_loads.get(), (2, 2));
        eprintln!("RETURN_SCOPE_LOST selection=none stale_row=refused");

        page.media_sessions.borrow_mut()[0] = Some(new_session());
        page.selection_buttons.borrow().iter().find(|(channel, _)| channel.name == "beta").unwrap().1.emit_clicked();
        assert!(page.select_account(2));
        assert!(page.select_account(1));
        page.set_auto_scope(1, Some(("fixture-a", "new-session")));
        page.set_catalog(&twitch, &[], false);
        assert!(page.select_account(2));
        assert!(page.select_account(1));
        page.set_auto_scope(1, Some(("fixture-a", "new-session")));
        page.set_catalog(&twitch, &[], false);
        page.tabs[1].emit_clicked();
        page.selection_buttons.borrow().iter().find(|(channel, _)| channel.name == "alpha").unwrap().1.emit_clicked();
        page.set_catalog(&twitch, &kick, true);
        assert_eq!(page.selected.borrow().as_ref().map(|c| c.name.as_str()), Some("alpha"), "manual choice takes precedence over pending restore");
        eprintln!("RETURN_PENDING manual_choice=preserved");
        page.tabs[2].emit_clicked();
        page.media_sessions.borrow_mut()[0] = Some(new_session());
        page.selection_buttons.borrow().iter().find(|(channel, _)| channel.name == "beta").unwrap().1.emit_clicked();
        assert!(page.select_account(2));
        assert!(page.select_account(1));
        page.set_auto_scope(1, Some(("fixture-a", "new-session")));
        page.set_catalog(&twitch, &[], false);
        assert!(page.selected.borrow().is_none(), "incomplete catalog must not restore");
        assert!(page.select_account(2));
        assert!(page.select_account(1));
        page.set_auto_scope(1, Some(("fixture-a", "new-session")));
        page.set_catalog(&twitch, &[], false);
        page.set_catalog(&twitch, &[], true);
        assert!(page.selected.borrow().is_none(), "missing channel must discard saved selection");
        page.set_catalog(&twitch, &kick, true);
        assert!(page.selected.borrow().is_none(), "later reappearance must not revive discarded selection");
        eprintln!("RETURN_CATALOG incomplete=wait missing=discard reappearance=no_restore");

        page.input.set_text("https://kick.com/manual");
        page.add();
        page.selection_buttons.borrow().iter().find(|(channel, _)| channel.name == "manual").unwrap().1.emit_clicked();
        assert_eq!(page.selected.borrow().as_ref().map(|c| c.name.as_str()), Some("manual"));
        assert!(page.select_account(2));
        assert!(page.select_account(1));
        page.set_auto_scope(1, Some(("fixture-a", "new-session")));
        page.set_catalog(&twitch, &kick, true);
        assert!(page.selected.borrow().is_none(), "manual channel absent from complete catalog must not restore");
        assert!(page.manual.borrow()[0].iter().any(|c| c.name == "manual"), "manual entry remains available");
        eprintln!("RETURN_MANUAL absent=no_restore entry=preserved");
        window.close();
    }

    #[cfg(feature = "lives-media")]
    #[test]
    fn kick_login_neutral_navigation_policy() {
        let origin = Some("https://kick.com/login");
        assert!(kick_login_allows_blank(Platform::Kick, "about:blank", origin, || true));
        assert!(!kick_login_allows_blank(Platform::Kick, "about:blank", origin, || false));
        assert!(!kick_login_allows_blank(Platform::Twitch, "about:blank", origin, || true));
        for target in ["about:blank#x", "about:blank?x", "about:srcdoc", "ABOUT:BLANK", "data:text/html,x"] {
            assert!(!kick_login_allows_blank(Platform::Kick, target, origin, || true), "{target}");
        }
        for origin in [None, Some("http://kick.com/"), Some("https://kick.com.invalid/"),
            Some("https://user@kick.com/"), Some("about:blank")] {
            assert!(!kick_login_allows_blank(Platform::Kick, "about:blank", origin, || true), "{origin:?}");
        }
    }

    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires private loopback TLS and GTK"]
    fn kick_blank_navigation_is_limited_to_current_drawer() {
        gtk::init().unwrap();
        let _drain = DrainWebKit;
        let dir = std::env::temp_dir().join(format!("pokehub-kick-blank-{}", std::process::id()));
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        page.enable_media(&dir);
        let session = webkit6::NetworkSession::new_ephemeral();
        let cert = gtk::gio::TlsCertificate::from_file(std::env::var("FIXTURE_TLS_CERT").unwrap()).unwrap();
        session.allow_tls_certificate_for_host(&cert, "kick.com");
        page.media_sessions.borrow_mut()[0] = Some(session.clone());
        let main = gtk::Window::builder().default_width(800).default_height(600).child(&page.root).build();
        let surface = gtk::Window::builder().default_width(540).default_height(760).build();
        page.set_login_surface(&surface); main.present(); page.open_login(Platform::Kick);
        let view = surface.child().unwrap().first_child().unwrap().last_child().unwrap().downcast::<webkit6::WebView>().unwrap();
        let passed = Rc::new(Cell::new(0u32));
        view.connect_decide_policy({ let passed=passed.clone(); move |_, decision, kind| {
            if kind == webkit6::PolicyDecisionType::NavigationAction
                && decision.downcast_ref::<webkit6::NavigationPolicyDecision>().and_then(|d| d.navigation_action())
                    .and_then(|a| a.request()).and_then(|r| r.uri()).as_deref() == Some("about:blank") {
                passed.set(passed.get()+1);
            }
            false
        }});
        let wait = |label: &str, ready: &dyn Fn() -> bool| {
            let end = std::time::Instant::now() + std::time::Duration::from_secs(8);
            while !ready() && std::time::Instant::now() < end {
                while gtk::glib::MainContext::default().pending() { gtk::glib::MainContext::default().iteration(false); }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            assert!(ready(), "blank fixture timeout: {label}");
        };
        let eval = |script: &str| {
            let result=Rc::new(RefCell::new(None::<String>)); let done=result.clone();
            view.evaluate_javascript(script, None, None, gtk::gio::Cancellable::NONE, move |r| { done.replace(Some(r.unwrap().to_str().to_string())); });
            wait("script", &|| result.borrow().is_some());
            let value=result.borrow().clone().unwrap(); value
        };
        let quiet = || { let l=gtk::glib::MainLoop::new(None,false); let q=l.clone();
            gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(600), move || q.quit()); l.run(); };
        view.load_uri("https://kick.com:18443/blank-parent");
        wait("parent", &|| view.title().as_deref()==Some("blank-parent") && !view.is_loading());
        assert_eq!(eval("document.querySelector('#frame').contentWindow.location.pathname"), "/login");
        let _ = eval("document.querySelector('#frame').src='about:blank'; 'sent'"); quiet();
        assert_eq!(eval("document.querySelector('#frame').contentWindow.location.href"), "about:blank", "neutral iframe navigation must be allowed");
        assert!(passed.get()>0, "the actual WebKit action must reach the allowed policy path");
        for near in ["about:blank#x", "about:blank?x", "about:blank/extra", "about:srcdoc", "data:text/html,x"] {
            let _=eval("document.querySelector('#frame').src='/login'; 'sent'"); quiet();
            assert_eq!(eval("document.querySelector('#frame').contentWindow.location.pathname"), "/login");
            let script=format!("document.querySelector('#frame').src={}; 'sent'", serde_json::to_string(near).unwrap());
            let _=eval(&script); quiet();
            assert_eq!(eval("document.querySelector('#frame').contentWindow.location.pathname"), "/login", "near-case must remain blocked");
        }
        let _=eval("document.querySelector('#frame').src='/login'; 'sent'"); quiet();
        page.account.set(2);
        let _=eval("document.querySelector('#frame').src='about:blank'; 'sent'"); quiet();
        assert_eq!(eval("document.querySelector('#frame').contentWindow.location.pathname"), "/login", "old account must not allow the neutral action");
        page.account.set(1);
        page.media_sessions.borrow_mut()[0] = Some(webkit6::NetworkSession::new_ephemeral());
        let _=eval("document.querySelector('#frame').src='about:blank'; 'sent'"); quiet();
        assert_eq!(eval("document.querySelector('#frame').contentWindow.location.pathname"), "/login", "replaced session must not allow the neutral action");
        page.media_sessions.borrow_mut()[0] = Some(session.clone());
        assert!(!page.login_controls[1].has_css_class("connected"));
        assert_eq!(view.network_session(), Some(session.clone()));
        let before_top = passed.get();
        view.load_uri("about:blank"); quiet();
        if passed.get() > before_top {
            wait("top neutral", &|| view.uri().as_deref() == Some("about:blank") && !view.is_loading());
            assert!(!page.confirm_login_identity(1, Platform::Kick, &surface, &view, page.login_generation.get(), "fixture_name"));
            eprintln!("fixture: top neutral accepted, identity refused");
        } else {
            eprintln!("fixture: top neutral conservatively refused");
        }
        view.load_html("<title>foreign-fixture</title>", Some("https://foreign.invalid/")); quiet();
        assert_ne!(view.title().as_deref(), Some("foreign-fixture"), "an unrelated origin cannot become the current document");
        view.load_uri("https://kick.com:18443/blank-parent");
        wait("restore official document", &|| view.title().as_deref() == Some("blank-parent") && !view.is_loading());
        let before = passed.get();
        page.close_login(); view.load_uri("about:blank"); quiet();
        assert_eq!(passed.get(), before, "closed drawer must not allow the action");
        page.open_login(Platform::Kick);
        let panel = surface.child().unwrap().first_child().unwrap().downcast::<gtk::Box>().unwrap();
        let original = panel.last_child().unwrap().downcast::<webkit6::WebView>().unwrap();
        panel.remove(&original);
        let blank = Media::new_view(&session);
        panel.append(&blank);
        blank.load_uri("about:blank");
        wait("neutral synthetic view", &|| blank.uri().as_deref() == Some("about:blank") && !blank.is_loading() && blank.is_mapped());
        assert!(page.is_current_login_view(&surface, &blank));
        assert_eq!(page.login_owner.get(), Some((1, Platform::Kick)));
        assert!(!page.confirm_login_identity(1, Platform::Kick, &surface, &blank, page.login_generation.get(), "fixture_name"), "a blank document cannot confirm identity");
        page.close_login(); page.open_login(Platform::Twitch);
        let twitch = surface.child().unwrap().first_child().unwrap().last_child().unwrap().downcast::<webkit6::WebView>().unwrap();
        twitch.load_html("<title>twitch-fixture</title>", Some("https://www.twitch.tv/login"));
        wait("twitch synthetic document", &|| twitch.title().as_deref() == Some("twitch-fixture") && !twitch.is_loading());
        let twitch_passed = Rc::new(Cell::new(false));
        twitch.connect_decide_policy({ let twitch_passed=twitch_passed.clone(); move |_, decision, kind| {
            if kind == webkit6::PolicyDecisionType::NavigationAction
                && decision.downcast_ref::<webkit6::NavigationPolicyDecision>().and_then(|d| d.navigation_action())
                    .and_then(|a| a.request()).and_then(|r| r.uri()).as_deref() == Some("about:blank") { twitch_passed.set(true); }
            false
        }});
        twitch.load_uri("about:blank"); quiet();
        assert!(!twitch_passed.get(), "the Twitch policy must remain unchanged");
        surface.close(); main.close(); drop(page); let _=std::fs::remove_dir_all(dir);
    }

    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    #[test]
    #[ignore = "requires isolated GTK and network namespace"]
    fn kick_login_policy_subframe_fixture() {
        gtk::init().unwrap();
        let dir = std::env::temp_dir().join(format!("pokehub-policy-frame-{}", std::process::id()));
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        page.enable_media(&dir);
        let main = gtk::Window::builder().default_width(800).default_height(600).child(&page.root).build();
        let surface = gtk::Window::builder().default_width(540).default_height(760).build();
        page.set_login_surface(&surface); main.present(); page.open_login(Platform::Kick);
        let content = surface.child().unwrap();
        let view = content.first_child().unwrap().last_child().unwrap().downcast::<webkit6::WebView>().unwrap();
        view.stop_loading();
        let toast_debug = |surface: &gtk::Window| surface.child().unwrap().last_child().unwrap().is_visible();
        let wait = |ready: &dyn Fn() -> bool| {
            let end = std::time::Instant::now() + std::time::Duration::from_secs(8);
            while !ready() && std::time::Instant::now() < end {
                while gtk::glib::MainContext::default().pending() { gtk::glib::MainContext::default().iteration(false); }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            assert!(ready(), "fixture timed out title={:?} loading={} toast={}", view.title(), view.is_loading(), toast_debug(&surface));
        };
        use gtk::glib::translate::IntoGlib;
        unsafe extern "C" fn count_navigation(_: *mut gtk::glib::gobject_ffi::GSignalInvocationHint,
            n: u32, values: *const gtk::glib::gobject_ffi::GValue, data: gtk::glib::ffi::gpointer) -> gtk::glib::ffi::gboolean {
            unsafe {
                if n >= 3 && gtk::glib::gobject_ffi::g_value_get_enum(values.add(2))
                    == webkit6::ffi::WEBKIT_POLICY_DECISION_TYPE_NAVIGATION_ACTION {
                    let count = &*(data as *const Cell<u32>);
                    count.set(count.get() + 1);
                }
            }
            1
        }
        struct Hook(u32, std::ffi::c_ulong);
        impl Drop for Hook {
            fn drop(&mut self) { unsafe { gtk::glib::gobject_ffi::g_signal_remove_emission_hook(self.0, self.1); } }
        }
        let decisions = Cell::new(0u32);
        let signal = unsafe { gtk::glib::gobject_ffi::g_signal_lookup(c"decide-policy".as_ptr(), webkit6::WebView::static_type().into_glib()) };
        assert_ne!(signal, 0);
        let hook = unsafe { gtk::glib::gobject_ffi::g_signal_add_emission_hook(signal, 0, Some(count_navigation), &decisions as *const _ as *mut _, None) };
        assert_ne!(hook, 0);
        let _hook = Hook(signal, hook);
        let blocked_count = || crate::chrome_activity::recent(&dir).unwrap_or_default().iter().filter(|entry| entry.event == "lives.login.politica_bloqueada").count();
        let quiet = || { let l = gtk::glib::MainLoop::new(None, false); let q = l.clone(); gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(300), move || q.quit()); l.run(); };
        let toast = content.last_child().unwrap();
        view.load_html("<title>main fixture</title>", Some("https://kick.com/login"));
        wait(&|| view.title().as_deref() == Some("main fixture") && !view.is_loading());
        quiet();
        let before_decisions = decisions.get();
        let before_blocked = blocked_count();
        view.evaluate_javascript("let f=document.createElement('iframe');f.src='https://frame.invalid/frame';document.body.appendChild(f)", None, None, gtk::gio::Cancellable::NONE, |_| {});
        wait(&|| blocked_count() > before_blocked);
        quiet();
        assert_eq!(decisions.get() - before_decisions, 1, "only the iframe action must be decided");
        assert_eq!(blocked_count() - before_blocked, 1, "the iframe action must be blocked");
        assert_eq!(view.title().as_deref(), Some("main fixture"));
        assert!(!toast.is_visible(), "a rejected subframe must not show a main-document error");
        eprintln!("FRAME: decisions=1 blocked=1 main-visible=true toast=false");
        page.open_login(Platform::Kick);
        let next = surface.child().unwrap();
        let next_view = next.first_child().unwrap().last_child().unwrap().downcast::<webkit6::WebView>().unwrap();
        next_view.stop_loading();
        next_view.load_html("<title>main control</title>", Some("https://kick.com/login"));
        wait(&|| next_view.title().as_deref() == Some("main control") && !next_view.is_loading());
        quiet();
        let before_decisions = decisions.get();
        let before_blocked = blocked_count();
        next_view.evaluate_javascript("location.href='https://frame.invalid/frame'", None, None, gtk::gio::Cancellable::NONE, |_| {});
        wait(&|| blocked_count() > before_blocked);
        quiet();
        assert_eq!(decisions.get() - before_decisions, 1, "only the top action must be decided");
        assert_eq!(blocked_count() - before_blocked, 1, "the top action must be blocked");
        let next_toast = next.last_child().unwrap();
        assert!(!next_toast.is_visible(), "a policy decision with unknown frame must not invent a main failure");
        eprintln!("MAIN: decisions=1 blocked=1 toast=false");
        surface.close(); main.close(); drop(page);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires isolated GTK and network namespace"]
    fn kick_login_reports_unhandled_policy_failure() {
        gtk::init().unwrap();
        let css = gtk::CssProvider::new();
        css.load_from_data(crate::chrome_pages::TOAST_STYLE);
        gtk::style_context_add_provider_for_display(&gtk::gdk::Display::default().unwrap(), &css,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
        let dir = std::env::temp_dir().join(format!("pokehub-kick-policy-{}", std::process::id()));
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        page.enable_media(&dir);
        let main = gtk::Window::builder().default_width(800).default_height(600).child(&page.root).build();
        let surface = gtk::Window::builder().default_width(540).default_height(760).build();
        page.set_login_surface(&surface);
        main.present();
        page.open_login(Platform::Kick);
        let content = surface.child().unwrap();
        let view = content.first_child().unwrap().last_child().unwrap().downcast::<webkit6::WebView>().unwrap();
        view.stop_loading();
        view.load_html("<title>fixture</title>", Some("https://kick.com/login"));
        let until = |ready: &dyn Fn() -> bool| {
            let end = std::time::Instant::now() + std::time::Duration::from_secs(8);
            while !ready() && std::time::Instant::now() < end {
                while gtk::glib::MainContext::default().pending() { gtk::glib::MainContext::default().iteration(false); }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            assert!(ready(), "fixture timeout");
        };
        until(&|| view.title().as_deref() == Some("fixture") && !view.is_loading());
        let toast = content.last_child().unwrap();
        let labels = || {
            let copy = toast.last_child().unwrap().first_child().unwrap().next_sibling().unwrap();
            let title = copy.first_child().unwrap();
            let detail = title.next_sibling().unwrap();
            (title.downcast::<gtk::Label>().unwrap(), detail.downcast::<gtk::Label>().unwrap())
        };
        let fits = || {
            until(&|| surface.width() == 540 && labels().0.width() > 0
                && labels().0.attributes().is_some() && !labels().0.layout().is_ellipsized());
            for label in [labels().0, labels().1] {
                let layout = label.layout();
                assert!(!layout.is_ellipsized(), "toast text must fit at 540px: {}", label.text());
                assert!(layout.pixel_size().0 <= 166, "toast line exceeds available width: {}", label.text());
            }
        };
        assert!(!toast.is_visible());
        #[cfg(feature = "dev-logs")]
        let failures_before_cancel = crate::chrome_activity::recent(&dir).unwrap_or_default().iter().filter(|entry| entry.event == "lives.login.carga_nativa_falhou").count();
        let cancelled = gtk::glib::Error::new(webkit6::NetworkError::Cancelled, "fixture");
        toast.set_visible(false);
        view.emit_by_name::<bool>("load-failed", &[&webkit6::LoadEvent::Started, &"https://kick.com/login", &cancelled]);
        assert!(!toast.is_visible(), "cancelled load must not show an error");
        #[cfg(feature = "dev-logs")]
        assert_eq!(crate::chrome_activity::recent(&dir).unwrap_or_default().iter().filter(|entry| entry.event == "lives.login.carga_nativa_falhou").count(), failures_before_cancel);
        let cause = gtk::glib::Error::new(webkit6::PolicyError::FrameLoadInterruptedByPolicyChange, "fixture");
        toast.set_visible(false);
        view.emit_by_name::<bool>("load-failed", &[&webkit6::LoadEvent::Committed, &"https://kick.com/login", &cause]);
        assert!(toast.is_visible(), "unreported main-document interruption needs an error");
        assert_eq!(labels().0.text(), "Página de login");
        assert_eq!(labels().1.text(), "não carregou.");
        fits();
        let transport = gtk::glib::Error::new(webkit6::NetworkError::Transport, "fixture");
        toast.set_visible(false);
        view.emit_by_name::<bool>("load-failed", &[&webkit6::LoadEvent::Started, &"https://kick.com/login", &transport]);
        assert!(toast.is_visible());
        assert_eq!(labels().0.text(), "Página de login");
        assert_eq!(labels().1.text(), "não carregou.");
        let blocked = "http://127.0.0.1:9/blocked";
        toast.set_visible(false);
        view.load_uri(blocked);
        #[cfg(feature = "dev-logs")]
        until(&|| crate::chrome_activity::recent(&dir).unwrap_or_default().iter().any(|entry| entry.event == "lives.login.politica_bloqueada"));
        assert!(!toast.is_visible());
        toast.set_visible(false);
        view.emit_by_name::<bool>("load-failed", &[&webkit6::LoadEvent::Started, &blocked, &cause]);
        assert!(toast.is_visible(), "main-document failure must remain visible");
        assert_eq!(labels().0.text(), "Página de login");
        assert_eq!(labels().1.text(), "não carregou.");
        view.load_html("<title>popup fixture</title>", Some("https://kick.com/login"));
        until(&|| view.title().as_deref() == Some("popup fixture") && !view.is_loading());
        webkit6::prelude::WebViewExt::settings(&view).unwrap().set_javascript_can_open_windows_automatically(true);
        view.evaluate_javascript("window.open('about:blank')", None, None, gtk::gio::Cancellable::NONE, |_| {});
        until(&|| labels().0.text() == "Janela bloqueada.");
        fits();
        toast.set_visible(false);
        for title in ["HTTP 200 fixture", "HTTP 429 fixture"] {
            view.load_html(&format!("<title>{title}</title><p>Too many attempts</p>"), Some("https://kick.com/login"));
            until(&|| view.title().as_deref() == Some(title) && !view.is_loading());
            assert!(!toast.is_visible(), "page content must not create a native failure");
        }
        page.open_login(Platform::Kick);
        let next = surface.child().unwrap();
        let next_view = next.first_child().unwrap().last_child().unwrap().downcast::<webkit6::WebView>().unwrap();
        next_view.stop_loading();
        let next_toast = next.last_child().unwrap();
        view.emit_by_name::<bool>("load-failed", &[&webkit6::LoadEvent::Committed, &"https://kick.com/login", &cause]);
        assert!(!next_toast.is_visible(), "stale view cannot report on the reopened login");
        #[cfg(feature = "dev-logs")]
        {
            let entries = crate::chrome_activity::recent(&dir).unwrap();
            for event in ["lives.login.carga_nativa_falhou", "lives.login.politica_bloqueada", "lives.login.popup_bloqueado"] {
                assert!(entries.iter().any(|entry| entry.event == event && entry.account.is_none()), "missing {event}");
            }
        }
        surface.close(); main.close(); drop(page);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires isolated GTK and loopback"]
    fn loopback_http_refusals_stay_pages_and_subframe_failures_stay_secondary() {
        use std::{
            io::{Read, Write},
            net::TcpListener,
            sync::{Arc, atomic::{AtomicBool, Ordering}},
            thread,
            time::{Duration, Instant},
        };
        use webkit6::prelude::*;

        gtk::init().unwrap();
        let closed = TcpListener::bind("127.0.0.1:0").unwrap();
        let closed_address = closed.local_addr().unwrap();
        drop(closed);

        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let address = listener.local_addr().unwrap();
        let frame_requested = Arc::new(AtomicBool::new(false));
        let server_frame_requested = frame_requested.clone();
        let stopping = Arc::new(AtomicBool::new(false));
        let server_stopping = stopping.clone();
        let server = thread::spawn(move || {
            while !server_stopping.load(Ordering::Relaxed) {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        let mut bytes = [0; 4096];
                        let n = stream.read(&mut bytes).unwrap_or(0);
                        let request = String::from_utf8_lossy(&bytes[..n]);
                        let path = request.lines().next().and_then(|line| line.split_whitespace().nth(1)).unwrap_or("/");
                        if path == "/frame" {
                            server_frame_requested.store(true, Ordering::Relaxed);
                            continue;
                        }
                        let (status, body) = if path.starts_with("/login?status=429") {
                            ("429 Too Many Requests", "<title>limit-429</title><p>Too many attempts</p>".to_owned())
                        } else if path.starts_with("/login?status=200") {
                            ("200 OK", "<title>limit-200</title><p>Too many attempts</p>".to_owned())
                        } else if path.starts_with("/login?status=frame") {
                            ("200 OK", "<title>frame-page</title><iframe src='/frame'></iframe>".to_owned())
                        } else {
                            ("200 OK", "<title>local</title>".to_owned())
                        };
                        let response = format!(
                            "HTTP/1.1 {status}\r\nContent-Type: text/html; charset=utf-8\r\nSet-Cookie: fixture=kept; Path=/\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
                            body.len(),
                        );
                        let _ = stream.write_all(response.as_bytes());
                    }
                    Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => thread::sleep(Duration::from_millis(5)),
                    Err(_) => break,
                }
            }
        });
        struct StopServer(Arc<AtomicBool>);
        impl Drop for StopServer {
            fn drop(&mut self) { self.0.store(true, Ordering::Relaxed); }
        }
        let _stop_server = StopServer(stopping.clone());

        let session = webkit6::NetworkSession::new_ephemeral();
        let view = Media::new_view(&session);
        let failures = Rc::new(RefCell::new(Vec::<String>::new()));
        let statuses = Rc::new(RefCell::new(Vec::<u32>::new()));
        let finished = Rc::new(Cell::new(0));
        view.connect_load_changed({
            let finished = finished.clone();
            move |_, event| if event == webkit6::LoadEvent::Finished { finished.set(finished.get() + 1); }
        });
        view.connect_decide_policy({
            let statuses = statuses.clone();
            move |_, decision, kind| {
                if kind == webkit6::PolicyDecisionType::Response {
                    if let Some(response) = decision.downcast_ref::<webkit6::ResponsePolicyDecision>().and_then(|d| d.response()) {
                        statuses.borrow_mut().push(response.status_code());
                    }
                }
                false
            }
        });
        view.connect_load_failed({
            let failures = failures.clone();
            move |_, _, uri, _| {
                failures.borrow_mut().push(uri.to_owned());
                true
            }
        });
        let window = gtk::Window::builder().default_width(640).default_height(480).child(&view).build();
        window.present();
        let until = |ready: &dyn Fn() -> bool| {
            let deadline = Instant::now() + Duration::from_secs(8);
            while !ready() && Instant::now() < deadline {
                while gtk::glib::MainContext::default().pending() {
                    gtk::glib::MainContext::default().iteration(false);
                }
                thread::sleep(Duration::from_millis(10));
            }
            assert!(ready(), "loopback WebKit fixture timed out");
        };
        let evaluate = |view: &webkit6::WebView, script: &str| {
            let value = Rc::new(RefCell::new(None::<String>));
            let done = Rc::new(Cell::new(false));
            view.evaluate_javascript(script, None, None, gtk::gio::Cancellable::NONE, {
                let value = value.clone();
                let done = done.clone();
                move |result| {
                    *value.borrow_mut() = result.ok().map(|value| value.to_str().to_string());
                    done.set(true);
                }
            });
            until(&|| done.get());
            value.borrow().clone().unwrap()
        };

        for (status, title, code) in [("429", "limit-429", 429), ("200", "limit-200", 200)] {
            view.load_uri(&format!("http://{address}/login?status={status}"));
            until(&|| view.title().as_deref() == Some(title) && !view.is_loading());
            assert!(evaluate(&view, "document.body.innerText").contains("Too many attempts"));
            assert_eq!(statuses.borrow().last(), Some(&code));
            assert!(failures.borrow().is_empty(), "HTTP {status} must remain page content, not a transport failure");
        }
        assert!(evaluate(&view, "document.cookie").contains("fixture=kept"));
        let before_reload = finished.get();
        view.reload();
        until(&|| finished.get() > before_reload && !view.is_loading());
        assert!(evaluate(&view, "document.cookie").contains("fixture=kept"), "reload must preserve the session");
        assert!(failures.borrow().is_empty());

        let transport_uri = format!("http://{closed_address}/login?status=transport");
        view.load_uri(&transport_uri);
        until(&|| failures.borrow().iter().any(|uri| uri == &transport_uri));

        failures.borrow_mut().clear();
        view.load_uri(&format!("http://{address}/login?status=frame"));
        until(&|| view.title().as_deref() == Some("frame-page") && !view.is_loading());
        assert!(frame_requested.load(Ordering::Relaxed), "fixture must request and disconnect the iframe");
        assert!(failures.borrow().is_empty(), "iframe failure must not emit WebView load-failed");
        assert_eq!(view.title().as_deref(), Some("frame-page"), "frame failure must leave the login document open");

        window.close();
        stopping.store(true, Ordering::Relaxed);
        server.join().unwrap();
    }

    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    #[test]
    fn login_diagnostics_use_fixed_account_free_messages() {
        let dir = std::env::temp_dir().join(format!("pokehub-login-diagnostic-{}", std::process::id()));
        crate::private_dir(&dir).unwrap();
        let seen = RefCell::new(std::collections::BTreeSet::new());
        record_login_diagnostic(Some(&dir), &seen, "lives.login.carga_nativa_falhou", "WebKit falhou ao carregar o documento principal do login.");
        record_login_diagnostic(Some(&dir), &seen, "lives.login.carga_nativa_falhou", "texto bruto deve ser ignorado");
        let entries = crate::chrome_activity::recent(&dir).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].account, None);
        assert_eq!(entries[0].message, "WebKit falhou ao carregar o documento principal do login.");
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    #[test]
    fn twitch_menu_diagnostic_records_only_known_structure() {
        let mut sample = serde_json::json!({
            "scope": "official-origin",
            "counts": {"toggle": 1, "profile": 1, "channel": 1, "dashboard": 1, "exit": 1, "menus": 0},
            "relation": {
                "expanded": true, "controls_present": false, "controls_resolved": false,
                "controls_contains_panel": false, "labelledby_toggle": true, "profile_is_channel": true,
                "panel_is_menu": false, "common_kind": "header", "panel_kind": "other",
                "toggle_to_common": 2, "panel_to_common": "9+"
            },
            "profile": "never log this"
        });
        let (stage, message) = twitch_menu_structure(&sample).unwrap();
        assert_eq!(stage, "expanded");
        assert!(message.contains("rotulado=1 próprio=1"));
        assert!(message.contains("ancestral=header painel_dom=other"));
        assert!(!message.contains("never log this"));
        sample["relation"]["panel_kind"] = serde_json::json!("unrecognized text");
        assert!(twitch_menu_structure(&sample).is_none());
        sample["scope"] = serde_json::json!("rejected");
        assert!(twitch_menu_structure(&sample).is_none());
    }

    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    #[test]
    fn twitch_profile_diagnostic_rejects_other_documents_and_untrusted_values() {
        assert!(is_twitch_profile_document("https://www.twitch.tv/settings/profile"));
        for uri in ["http://www.twitch.tv/settings/profile", "https://other.twitch.tv/settings/profile",
            "https://www.twitch.tv/settings/profile/", "https://www.twitch.tv:444/settings/profile",
            "https://example.com/settings/profile"] { assert!(!is_twitch_profile_document(uri)); }
        let mut sample = serde_json::json!({"scope":"profile","headings":1,"labels":1,"inputs":2,"signin":0,
            "explicit":1,"nested":0,"labelled":0,"aria":0,"id_ambiguous":0,"candidates":1,"disabled":2,"value":"private-sentinel"});
        let result = twitch_profile_structure(&sample).unwrap();
        assert!(result.contains("explícito=1"));
        assert!(!result.contains("private-sentinel"));
        sample["candidates"] = serde_json::json!("private-sentinel");
        assert!(twitch_profile_structure(&sample).is_none());
        sample["scope"] = serde_json::json!("rejected");
        assert!(twitch_profile_structure(&sample).is_none());
        let mut progress = TwitchProfileProbeProgress::default();
        for attempt in 1..=10 { assert_eq!(progress.next(7), Some(attempt)); }
        assert_eq!(progress.next(7), None, "empty or rejected samples are bounded");
        assert_eq!(progress.next(8), Some(1), "a new document has its own budget");
        progress.record(7);
        assert_eq!(progress.next(8), Some(2), "an old result must not consume the new document");
        progress.record(8);
        assert_eq!(progress.next(8), None, "an informative result is recorded once");
    }

    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    #[test]
    #[ignore = "requires isolated GTK and synthetic WebKit documents"]
    fn twitch_profile_probe_reports_only_current_session_structure() {
        gtk::init().unwrap();
        let dir = std::env::temp_dir().join(format!("pokehub-profile-fixture-{}", std::process::id()));
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        page.enable_media(&dir.join("automacao"));
        let a = webkit6::NetworkSession::new_ephemeral();
        let b = webkit6::NetworkSession::new_ephemeral();
        page.media_sessions.borrow_mut()[0] = Some(a.clone());
        page.media_sessions.borrow_mut()[1] = Some(b.clone());
        let main = gtk::Window::builder().default_width(1024).default_height(900).child(&page.root).build();
        main.present();
        let wait = |name: &str, ready: &dyn Fn() -> bool| {
            let end = std::time::Instant::now() + std::time::Duration::from_secs(13);
            while !ready() && std::time::Instant::now() < end {
                while gtk::glib::MainContext::default().pending() { gtk::glib::MainContext::default().iteration(false); }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            assert!(ready(), "fixture timeout: {name}");
        };
        let events = || crate::chrome_activity::recent(&dir.join("automacao")).unwrap_or_default().into_iter()
            .filter(|entry| entry.event == "lives.login.twitch_profile").collect::<Vec<_>>();
        wait("main", &|| page.root.is_mapped());
        page.login_controls[0].emit_clicked();
        let window = page.login_window.borrow().as_ref().unwrap().clone();
        let view = window.child().unwrap().downcast::<webkit6::WebView>().unwrap();
        assert_eq!(view.network_session(), Some(a.clone()));
        page.media_sessions.borrow_mut()[0] = Some(b.clone());
        view.load_html("<title>profile-fixture</title><h1>Profile Settings</h1><label for='field'>Username</label><input id='field' value='private-sentinel' disabled>", Some("https://www.twitch.tv/settings/profile"));
        wait("profile", &|| view.title().as_deref() == Some("profile-fixture") && !view.is_loading());
        let quiet = gtk::glib::MainLoop::new(None, false);
        let quit = quiet.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(1400), move || quit.quit()); quiet.run();
        assert!(events().is_empty(), "a replaced session must not emit diagnostics");
        view.load_html("<title>shell-fixture</title><div id='hydrate'></div>", Some("https://www.twitch.tv/settings/profile"));
        wait("empty shell", &|| view.title().as_deref() == Some("shell-fixture") && !view.is_loading());
        page.media_sessions.borrow_mut()[0] = Some(a);
        let quiet = gtk::glib::MainLoop::new(None, false);
        let quit = quiet.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(1400), move || quit.quit()); quiet.run();
        assert!(events().is_empty(), "an empty shell must not consume the observation");
        let login_visible = Rc::new(Cell::new(false));
        let done = login_visible.clone();
        view.evaluate_javascript("document.querySelector('#hydrate').innerHTML='<button>Log In</button>'",
            None, None, gtk::gio::Cancellable::NONE, move |result| {
                assert!(result.is_ok()); done.set(true);
            });
        wait("temporary sign-in prompt", &|| login_visible.get());
        let quiet = gtk::glib::MainLoop::new(None, false);
        let quit = quiet.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(1400), move || quit.quit()); quiet.run();
        assert!(events().is_empty(), "a temporary sign-in prompt must not consume the observation");
        let hydrated = Rc::new(Cell::new(false));
        let done = hydrated.clone();
        view.evaluate_javascript("document.querySelector('#hydrate').innerHTML=\"<h1>Profile Settings</h1><label for='field'>Username</label><input id='field' value='private-sentinel' disabled>\"", None, None, gtk::gio::Cancellable::NONE, move |result| {
            assert!(result.is_ok()); done.set(true);
        });
        wait("hydrate same document", &|| hydrated.get());
        wait("profile diagnostic", &|| !events().is_empty());
        assert_eq!(events().len(), 1);
        assert!(events()[0].message.contains("explícito=1"));
        assert!(events()[0].message.contains("candidatos=1 estado=2"));
        assert!(!events()[0].message.contains("private-sentinel"));
        assert!(!page.login_controls[0].has_css_class("connected"), "a structural probe must not confirm identity");
        let quiet = gtk::glib::MainLoop::new(None, false);
        let quit = quiet.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(1400), move || quit.quit()); quiet.run();
        assert_eq!(events().len(), 1, "informative structure must be emitted once per document");
        view.load_html("<title>empty-fixture</title><h1>Profile Settings</h1><label for='field'>Username</label><input id='field' value=''>", Some("https://www.twitch.tv/settings/profile"));
        wait("empty diagnostic", &|| events().len() == 2);
        assert!(!page.login_controls[0].has_css_class("connected"), "an empty field must not confirm identity");
        page.select_account(2);
        page.login_controls[0].emit_clicked();
        let other = page.login_window.borrow().as_ref().unwrap().clone();
        let other_view = other.child().unwrap().downcast::<webkit6::WebView>().unwrap();
        assert_eq!(other_view.network_session(), Some(b));
        other_view.load_html("<title>anonymous-fixture</title><button>Log In</button>", Some("https://www.twitch.tv/settings/profile"));
        wait("anonymous diagnostic", &|| events().len() == 3);
        assert!(events().iter().any(|entry| entry.message.contains("título=0") && entry.message.contains("entrar=1") && entry.message.contains("candidatos=0")));
        assert!(!page.login_controls[0].has_css_class("connected"));
        main.close(); drop(page);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    #[test]
    #[ignore = "requires isolated GTK and synthetic WebKit documents"]
    fn twitch_profile_probe_rejects_wrong_document_and_ambiguous_fields() {
        gtk::init().unwrap();
        let view = Media::new_view(&webkit6::NetworkSession::new_ephemeral());
        let window = gtk::Window::builder().child(&view).build();
        window.present();
        let wait = |ready: &dyn Fn() -> bool| {
            let end = std::time::Instant::now() + std::time::Duration::from_secs(8);
            while !ready() && std::time::Instant::now() < end {
                while gtk::glib::MainContext::default().pending() { gtk::glib::MainContext::default().iteration(false); }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            assert!(ready(), "fixture timed out");
        };
        let evaluate = |script: &str| {
            let result = Rc::new(RefCell::new(None::<String>));
            let output = result.clone();
            view.evaluate_javascript(script, None, None, gtk::gio::Cancellable::NONE, move |value| {
                output.replace(Some(value.unwrap().to_str().to_string()));
            });
            wait(&|| result.borrow().is_some());
            let value = result.borrow().clone().unwrap();
            value
        };
        let load = |html: &str, uri: &str, title: &str| {
            view.load_html(html, Some(uri));
            wait(&|| view.title().as_deref() == Some(title) && !view.is_loading());
        };
        let script = crate::chrome_lives_media::TWITCH_PROFILE_STRUCTURE;
        load("<title>ambiguous</title><h1>Profile Settings</h1><label for='a'>Username</label><input id='a' value='private-sentinel'><label for='b'>Username</label><input id='b'>", "https://www.twitch.tv/settings/profile", "ambiguous");
        let raw = evaluate(script);
        assert!(!raw.contains("private-sentinel"));
        let value: serde_json::Value = serde_json::from_str(&raw).unwrap();
        assert_eq!(value["labels"], 2); assert_eq!(value["candidates"], 2); assert_eq!(value["disabled"], 0);
        load("<title>duplicate-id</title><h1>Profile Settings</h1><label for='same'>Username</label><input id='same'><input id='same'>", "https://www.twitch.tv/settings/profile", "duplicate-id");
        let value: serde_json::Value = serde_json::from_str(&evaluate(script)).unwrap();
        assert_eq!(value["id_ambiguous"], 1);
        load("<title>aria</title><h1>Profile Settings</h1><span id='label'>Username</span><input aria-labelledby='label'>", "https://www.twitch.tv/settings/profile", "aria");
        let value: serde_json::Value = serde_json::from_str(&evaluate(script)).unwrap();
        assert_eq!(value["labelled"], 1); assert_eq!(value["candidates"], 1);
        load("<title>other</title>", "https://www.twitch.tv/settings/profile/", "other");
        assert_eq!(evaluate(script), r#"{"scope":"rejected"}"#);
        load("<title>foreign</title>", "https://other.twitch.tv/settings/profile", "foreign");
        assert_eq!(evaluate(script), r#"{"scope":"rejected"}"#);
        load("<title>iframe</title><iframe srcdoc='<p>child</p>'></iframe>", "https://www.twitch.tv/settings/profile", "iframe");
        let iframe_script = format!("document.querySelector('iframe').contentWindow.eval({})", serde_json::to_string(script).unwrap());
        assert_eq!(evaluate(&iframe_script), r#"{"scope":"rejected"}"#);
        window.close();
    }

    #[test]
    #[ignore = "requires an isolated GTK display"]
    fn audience_only_updates_preserve_real_keyboard_focus() {
        gtk::init().unwrap();
        let account = Rc::new(Cell::new(1));
        let page = build(account.clone(), Rc::new(|_, _, _| {}), None);
        let window = gtk::Window::builder().default_width(1440).default_height(900).child(&page.root).build();
        let twitch = vec!["https://www.twitch.tv/alpha".to_owned(), "https://www.twitch.tv/beta".to_owned()];
        let kick = vec!["https://kick.com/gamma".to_owned()];
        let mut viewers = BTreeMap::from([(twitch[0].clone(), 10)]);
        page.update_catalog(&twitch, &kick, &viewers, true);
        window.present();
        let wait = || { let l = gtk::glib::MainLoop::new(None,false); let q = l.clone();
            gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(300),move || q.quit()); l.run(); };
        wait();
        let first = page.selection_buttons.borrow()[0].1.clone();
        assert!(first.grab_focus()); wait();
        assert!(first.has_focus(), "fixture must start with real keyboard focus");
        viewers.insert(twitch[0].clone(), 25);
        page.update_catalog(&twitch, &kick, &viewers, true); wait();
        assert_eq!(page.selection_buttons.borrow()[0].1, first, "audience update must keep the button");
        assert!(first.has_focus(), "audience update must keep keyboard focus");
        let actions = first.parent().unwrap().last_child().unwrap();
        let metric = actions.first_child().unwrap();
        let value = metric.last_child().unwrap().downcast::<gtk::Label>().unwrap();
        assert_eq!(value.text(), "25");
        page.update_catalog(&twitch, &kick, &viewers, false); wait();
        assert_eq!(page.selection_buttons.borrow()[0].1, first, "freshness metadata must not replace a row");
        assert!(first.has_focus());
        page.update_catalog(&twitch, &kick, &viewers, true); wait();
        assert_eq!(page.selection_buttons.borrow()[0].1, first);
        assert!(first.has_focus());
        viewers.remove(&twitch[0]); viewers.insert(twitch[1].clone(), 0);
        page.update_catalog(&twitch, &kick, &viewers, true); wait();
        assert_eq!(page.selection_buttons.borrow()[0].1, first);
        assert!(first.has_focus());
        assert!(!metric.is_visible(), "missing count hides only its audience");
        let second = page.selection_buttons.borrow()[1].1.clone();
        let second_actions = second.parent().unwrap().last_child().unwrap();
        assert!(second_actions.first_child().unwrap().is_visible());
        assert_eq!(second_actions.first_child().unwrap().last_child().unwrap().downcast::<gtk::Label>().unwrap().text(), "0");
        page.update_catalog(&[twitch[1].clone(), twitch[0].clone()], &kick, &viewers, true);
        assert_ne!(page.selection_buttons.borrow()[0].1, first, "order change replaces the rows");
        let before_filter = page.selection_buttons.borrow()[0].1.clone();
        page.tabs[1].emit_clicked();
        assert_ne!(page.selection_buttons.borrow()[0].1, before_filter, "group change replaces rows");
        let before_account = page.selection_buttons.borrow()[0].1.clone();
        page.select_account(2);
        assert!(!before_account.is_ancestor(&page.list), "account change detaches old rows");
        window.close();
    }

    #[test]
    #[ignore = "requires a private GTK display"]
    fn expired_catalog_preserves_manual_channel_and_selection() {
        gtk::init().unwrap();
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        page.set_catalog(&["https://www.twitch.tv/alpha".into()], &[], true);
        page.input.set_text("https://kick.com/manual");
        page.add();
        page.tabs[2].emit_clicked();
        let manual = page.selection_buttons.borrow().iter().find(|(channel, _)| channel.name == "manual").unwrap().1.clone();
        manual.emit_clicked();
        assert_eq!(page.selected.borrow().as_ref().unwrap().name, "manual");
        page.update_catalog(&[], &[], &BTreeMap::new(), false);
        assert!(page.catalog.borrow().is_empty(), "expired catalog must be removed");
        assert!(page.manual.borrow()[0].iter().any(|channel| channel.name == "manual"));
        assert_eq!(page.selected.borrow().as_ref().unwrap().name, "manual");
        assert!(page.selection_buttons.borrow().iter().any(|(channel, _)| channel.name == "manual"));
    }

    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires a private GTK display"]
    fn expired_catalog_does_not_cancel_user_selected_partner() {
        gtk::init().unwrap();
        let dir = std::env::temp_dir().join(format!("pokehub-expire-selection-{}", std::process::id()));
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        page.enable_media(&dir.join("automacao"));
        let window = gtk::Window::builder().default_width(1024).default_height(900).child(&page.root).build();
        window.present();
        let end = std::time::Instant::now() + std::time::Duration::from_secs(3);
        while !page.root.is_mapped() && std::time::Instant::now() < end { gtk::glib::MainContext::default().iteration(false); std::thread::sleep(std::time::Duration::from_millis(5)); }
        assert!(page.root.is_mapped());
        page.set_catalog(&["https://www.twitch.tv/alpha".into()], &[], true);
        page.selection_buttons.borrow()[0].1.emit_clicked();
        assert_eq!(page.selected.borrow().as_ref().unwrap().name, "alpha");
        let (player, chat) = { let media = page.media.borrow(); let (_, media) = media.as_ref().unwrap(); (media.player.clone(), media.chat.clone()) };
        page.update_catalog(&[], &[], &BTreeMap::new(), false);
        assert!(page.catalog.borrow().is_empty(), "expired row must disappear");
        assert_eq!(page.selected.borrow().as_ref().map(|channel| channel.name.as_str()), Some("alpha"), "the user's selection must survive expiry");
        {
            let media = page.media.borrow();
            let (_, media) = media.as_ref().unwrap();
            assert_eq!(media.player, player, "expiry must not replace the video");
            assert_eq!(media.chat, chat, "expiry must not replace the chat");
        }
        window.close();
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires isolated GTK and WebKit"]
    fn official_menu_fixture_confirms_only_visible_unique_owned_account() {
        gtk::init().unwrap();
        let dir = std::env::temp_dir().join(format!("pokehub-menu-{}", std::process::id()));
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        page.enable_media(&dir.join("automacao"));
        let main = gtk::Window::builder().default_width(1024).default_height(900).child(&page.root).build();
        main.present();
        let wait = |ready: &dyn Fn() -> bool| {
            let end = std::time::Instant::now() + std::time::Duration::from_secs(6);
            while !ready() && std::time::Instant::now() < end {
                while gtk::glib::MainContext::default().pending() { gtk::glib::MainContext::default().iteration(false); }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            assert!(ready(), "timed out waiting for fixture");
        };
        wait(&|| page.root.is_mapped());
        for (platform, origin, menu, expected) in [
            (Platform::Twitch, "https://www.twitch.tv/", "<header><button data-a-target='user-menu-toggle' aria-expanded='true' aria-controls='ownmenu'>Menu</button></header><div id='ownmenu' role='menu'><a data-a-target='user-menu-profile' href='/viewer_one'>Channel</a><button>Log Out</button></div>", "viewer_one"),
            (Platform::Kick, "https://kick.com/", "<header><button data-testid='dropdown-trigger' aria-expanded='true' aria-controls='ownmenu'>Menu</button></header><div id='ownmenu' role='menu'><a href='/viewer-two'>View your channel</a><button>Log out</button></div>", "viewer-two"),
        ] {
            page.login_controls[platform.index()].emit_clicked();
            let window = page.login_window.borrow().as_ref().unwrap().clone();
            let view = window.child().unwrap().downcast::<webkit6::WebView>().unwrap();
            view.load_html("<title>fixture-anonymous</title><a href='/other'>Other</a>", Some(origin));
            wait(&|| view.title().as_deref() == Some("fixture-anonymous") && !view.is_loading());
            let quiet = gtk::glib::MainLoop::new(None, false);
            let quit = quiet.clone();
            gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(2300), move || quit.quit());
            quiet.run();
            assert!(page.login_window.borrow().is_some());
            assert!(!page.login_controls[platform.index()].has_css_class("connected"));
            let foreign = match platform {
                Platform::Twitch => "<header><button data-a-target='user-menu-toggle' aria-expanded='true' aria-controls='ownmenu'>Menu</button></header><div id='ownmenu' role='menu'><a data-a-target='user-menu-profile' href='/other'>Channel</a></div><button>Log Out</button>",
                Platform::Kick => "<header><button data-testid='dropdown-trigger' aria-expanded='true' aria-controls='ownmenu'>Menu</button></header><div id='ownmenu' role='menu'><a href='/other'>View your channel</a></div><button>Log out</button>",
            };
            view.load_html(&format!("<title>fixture-foreign</title>{foreign}"), Some(origin));
            wait(&|| view.title().as_deref() == Some("fixture-foreign") && !view.is_loading());
            let quiet = gtk::glib::MainLoop::new(None, false);
            let quit = quiet.clone();
            gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(1300), move || quit.quit());
            quiet.run();
            assert!(page.login_window.borrow().is_some(), "logout outside menu cannot confirm a channel");
            assert!(!page.login_controls[platform.index()].has_css_class("connected"));
            view.load_html(&format!("<title>fixture-ambiguous</title>{menu}<div role='menu'><button>Log Out</button></div>"), Some(origin));
            wait(&|| view.title().as_deref() == Some("fixture-ambiguous") && !view.is_loading());
            let quiet = gtk::glib::MainLoop::new(None, false);
            let quit = quiet.clone();
            gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(1300), move || quit.quit());
            quiet.run();
            assert!(page.login_window.borrow().is_some(), "multiple account menus cannot confirm identity");
            let cross_origin = match platform {
                Platform::Twitch => "<header><button data-a-target='user-menu-toggle' aria-expanded='true' aria-controls='ownmenu'>Menu</button></header><div id='ownmenu' role='menu'><a data-a-target='user-menu-profile' href='https://other.invalid/viewer'>Channel</a><button>Log Out</button></div>",
                Platform::Kick => "<header><button data-testid='dropdown-trigger' aria-expanded='true' aria-controls='ownmenu'>Menu</button></header><div id='ownmenu' role='menu'><a href='https://other.invalid/viewer'>View your channel</a><button>Log out</button></div>",
            };
            view.load_html(&format!("<title>fixture-cross-origin</title>{cross_origin}"), Some(origin));
            wait(&|| view.title().as_deref() == Some("fixture-cross-origin") && !view.is_loading());
            let quiet = gtk::glib::MainLoop::new(None, false);
            let quit = quiet.clone();
            gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(1300), move || quit.quit());
            quiet.run();
            assert!(page.login_window.borrow().is_some(), "foreign origin cannot confirm identity");
            let unlinked = match platform {
                Platform::Twitch => "<header><button data-a-target='user-menu-toggle' aria-expanded='false' aria-controls='ownmenu'>Menu</button></header><div id='othermenu' role='menu'><a data-a-target='user-menu-profile' href='/other'>Channel</a><button>Log Out</button></div>",
                Platform::Kick => "<header><button data-testid='dropdown-trigger' aria-expanded='false' aria-controls='ownmenu'>Menu</button></header><div id='othermenu' role='menu'><a href='/other'>View your channel</a><button>Log out</button></div>",
            };
            view.load_html(&format!("<title>fixture-unlinked</title>{unlinked}"), Some(origin));
            wait(&|| view.title().as_deref() == Some("fixture-unlinked") && !view.is_loading());
            let quiet = gtk::glib::MainLoop::new(None, false);
            let quit = quiet.clone();
            gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(1300), move || quit.quit());
            quiet.run();
            assert!(page.login_window.borrow().is_some(), "unrelated menu must not confirm identity");
            view.load_html(&format!("<title>fixture-menu</title>{menu}"), Some(origin));
            wait(&|| page.login_window.borrow().is_none());
            assert!(page.login_controls[platform.index()].has_css_class("connected"));
            assert_eq!(page.login_controls[platform.index()].tooltip_text().as_deref(), Some(format!("{} conectada como {expected}", platform.title()).as_str()));
        }
        main.close();
        drop(page);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires isolated GTK and WebKit"]
    fn auto_twitch_does_not_start_on_two_closed_surface_ticks() {
        gtk::init().unwrap();
        let dir = std::env::temp_dir().join(format!("pokehub-auto-closed-{}", std::process::id()));
        crate::private_dir(&dir).unwrap();
        let host = std::fs::File::create(dir.join("conta-1.lock")).unwrap();
        host.try_lock().unwrap();
        let mut status = crate::chrome_restock::Status::default();
        status.connected = true;
        status.character = Some("fixture".into());
        status.session = Some(format!("{}:1", std::process::id()));
        status.document_href = Some("https://pokeafk.io/".into());
        status.document_token = Some("document-1".into());
        std::fs::write(dir.join("conta-1-status.json"), serde_json::to_vec(&status).unwrap()).unwrap();
        assert!(!crate::chrome_restock::live_playback_preference(&dir, 1, "fixture"));
        assert!(auto_twitch_scope(1, &status).is_some(), "fixture has a current scope without a saved playback preference");
        assert!(crate::chrome_restock::load_lives_status(&dir, 1).connected, "fixture host lock and process are valid");
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        page.enable_media(&dir);
        page.media_sessions.borrow_mut()[0] = Some(webkit6::NetworkSession::new_ephemeral());
        page.fixture_auto_html(1, "<title>local profile</title><label for='u'>Username</label><input id='u' value='fixture_twitch' disabled>");
        let statuses = std::array::from_fn(|index| if index == 0 { status.clone() } else { Default::default() });

        assert!(!page.root.is_mapped(), "the media surface is closed");
        assert!(page.selected.borrow().is_none(), "no channel is selected");
        for _ in 0..2 {
            page.fixture_auto_due(1);
            page.tick_auto_twitch(&dir, &statuses, false);
        }

        let starts = page.fixture_auto_starts();
        let work = page.fixture_auto_work();
        let session_reused = page.fixture_session(1).is_some();
        drop(page);
        drop(host);
        let _ = std::fs::remove_dir_all(&dir);
        assert_eq!(starts, 0, "closed surface must not start an Auto profile read across two due ticks");
        assert_eq!(work, None, "closed surface must not retain Auto work");
        assert!(session_reused, "fixture begins with the connected account's existing session");
        eprintln!("AUTO_CLOSED_TICKS count=2 starts={starts} work={work:?} session_reused={session_reused}");
    }

    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires isolated GTK and WebKit"]
    fn profile_recheck_requests_revalidate_cached_documents() {
        use std::io::{Read, Write};
        gtk::init().unwrap();
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        listener.set_nonblocking(true).unwrap();
        let uri = format!("http://{}/profile", listener.local_addr().unwrap());
        let (tx, rx) = std::sync::mpsc::channel();
        let server = std::thread::spawn(move || {
            let until = std::time::Instant::now() + std::time::Duration::from_secs(12);
            let mut requests = 0;
            while requests < 2 && std::time::Instant::now() < until {
                match listener.accept() {
                    Ok((mut stream, _)) => {
                        stream.set_read_timeout(Some(std::time::Duration::from_secs(2))).unwrap();
                        let mut bytes = [0u8; 8192]; let mut data = Vec::new();
                        while !data.windows(4).any(|w| w == b"\r\n\r\n") {
                            let n = stream.read(&mut bytes).unwrap(); if n == 0 { break } data.extend_from_slice(&bytes[..n]);
                        }
                        let text = String::from_utf8_lossy(&data).to_ascii_lowercase();
                        tx.send(text.lines().any(|line| line.trim() == "cache-control: no-cache")).unwrap();
                        requests += 1;
                        let body = format!("<title>fresh-{requests}</title>");
                        write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nCache-Control: max-age=3600\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}", body.len(), body).unwrap();
                    }
                    Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => std::thread::sleep(std::time::Duration::from_millis(10)),
                    Err(e) => panic!("fixture listener: {e}"),
                }
            }
        });
        let session = webkit6::NetworkSession::new_ephemeral();
        let view = Media::new_view(&session);
        let window = gtk::Window::builder().child(&view).build(); window.present();
        let wait = |name: &str, ready: &dyn Fn() -> bool| {
            let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while !ready() && std::time::Instant::now() < end {
                while gtk::glib::MainContext::default().pending() { gtk::glib::MainContext::default().iteration(false); }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            assert!(ready(), "{name} timeout");
        };
        view.load_request(&profile_recheck_request(&uri).unwrap());
        wait("first HTTP response", &|| view.title().as_deref() == Some("fresh-1") && !view.is_loading());
        view.load_request(&profile_recheck_request(&uri).unwrap());
        wait("second HTTP response", &|| view.title().as_deref() == Some("fresh-2") && !view.is_loading());
        assert_eq!(rx.recv_timeout(std::time::Duration::from_secs(1)).unwrap(), true);
        assert_eq!(rx.recv_timeout(std::time::Duration::from_secs(1)).unwrap(), true);
        server.join().unwrap();
        eprintln!("PROFILE_FRESHNESS http_requests=2 cache_control_no_cache=2 shared_session=true");
        window.close();
    }

    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires isolated GTK and WebKit"]
    fn twitch_profile_recheck_recovers_a_reopened_account_without_login() {
        gtk::init().unwrap();
        let dir = std::env::temp_dir().join(format!("pokehub-twitch-reopened-{}", std::process::id()));
        let automation = dir.join("automacao");
        crate::private_dir(&automation).unwrap();
        let host = std::fs::File::create(automation.join("conta-1.lock")).unwrap();
        host.try_lock().unwrap();
        let mut status = crate::chrome_restock::Status::default();
        status.connected = true;
        status.session = Some(format!("{}:1", std::process::id()));
        std::fs::write(automation.join("conta-1-status.json"), serde_json::to_vec(&status).unwrap()).unwrap();
        assert!(crate::chrome_restock::load_lives_status(&automation, 1).connected);
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), Some(&automation));
        page.enable_media(&automation);
        let session = page.media_session(1).unwrap();
        assert!(!session.is_ephemeral());
        assert!(page.confirmed_twitch_sessions.borrow()[0].is_none());
        page.profile_recheck_fixture.borrow_mut()[0] = Some("<h1>Profile Settings</h1><label id='label' for='username'>Username</label><input id='username' aria-labelledby='label' value='returning_viewer' disabled>".into());
        let main = gtk::Window::builder().default_width(1024).default_height(900).child(&page.root).build();
        main.present();
        let mapped_by = std::time::Instant::now() + std::time::Duration::from_secs(3);
        while !page.root.is_mapped() && std::time::Instant::now() < mapped_by {
            gtk::glib::MainContext::default().iteration(false);
        }
        assert!(page.root.is_mapped());
        assert!(page.profile_recheck.borrow().is_some(), "mapping must start a fresh profile check");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
        while page.confirmed_twitch_sessions.borrow()[0].is_none() && std::time::Instant::now() < deadline {
            while gtk::glib::MainContext::default().pending() { gtk::glib::MainContext::default().iteration(false); }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(page.confirmed_twitch_sessions.borrow()[0], Some(session), "saved profile requires fresh positive evidence, without a new login");
        assert!(page.login_window.borrow().is_none());
        assert!(page.auto_twitch_proofs.borrow()[0].is_none());
        assert!(!page.login_controls[1].has_css_class("connected"));

        page.root.set_visible(false);
        let session = page.confirmed_twitch_sessions.borrow_mut()[0].take().unwrap();
        page.auto_twitch_work.replace(Some(AutoTwitchWork {
            scope: TwitchCheck { account: 1, game: None },
            generation: page.auto_twitch_generation.get(),
            view: Media::new_view(&session),
            session,
        }));
        page.root.set_visible(true);
        assert!(page.auto_twitch_foreground_waiting.get(), "shared work without a confirmed identity must defer the foreground check");
        page.cancel_auto_twitch_work();
        page.resume_deferred_profile();
        assert!(page.profile_recheck.borrow().is_some(), "completion must allow the foreground check");
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
        while page.confirmed_twitch_sessions.borrow()[0].is_none() && std::time::Instant::now() < deadline {
            while gtk::glib::MainContext::default().pending() { gtk::glib::MainContext::default().iteration(false); }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(page.confirmed_twitch_sessions.borrow()[0].is_some());
        assert!(page.auto_twitch_proofs.borrow()[0].is_none());
        main.close();
        drop(page);
        drop(host);
        std::fs::remove_dir_all(&dir).unwrap();
    }

    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires isolated GTK and WebKit"]
    fn visible_manual_twitch_renews_only_a_current_profile_without_auto() {
        use std::time::{Duration, Instant};
        gtk::init().unwrap();
        let _drain = DrainWebKit;
        let dir = std::env::temp_dir().join(format!("pokehub-manual-renew-{}", std::process::id()));
        crate::private_dir(&dir).unwrap();
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), Some(&dir));
        page.enable_media(&dir);
        assert!(page.set_twitch_auto_enabled(1, false));
        page.fixture_account_session(1, webkit6::NetworkSession::new_ephemeral());
        page.fixture_auto_html(1, "<h1>Profile Settings</h1><label id='l' for='u'>Username</label><input id='u' aria-labelledby='l' value='manual_viewer' disabled>");
        let main = gtk::Window::builder().child(&page.root).build();
        main.present();
        fixture_wait("manual profile on map", &|| page.twitch_owner(1).is_some());
        let owner = page.twitch_owner(1).unwrap();
        let statuses = std::array::from_fn(|_| crate::chrome_restock::Status::default());
        let tick = || page.tick_auto_twitch(&dir, &statuses, true);
        tick();
        assert!(!page.fixture_foreground_recheck_running(), "fresh proof needs no request");

        let due = || {
            let until = Instant::now() + Duration::from_secs(11);
            page.twitch_profiles.borrow_mut()[0].as_mut().unwrap().until = until;
            until
        };
        let prior = due();
        page.suspend_balance_for_login(Platform::Twitch);
        tick();
        assert!(!page.fixture_foreground_recheck_running(), "suspended profile");
        page.balance_login_suspended.set([false; 2]);
        page.profile_recheck_hold.set(true);
        tick();
        fixture_wait("hold manual renewal", &|| page.profile_recheck_delivery.borrow().is_some());
        let generation = page.profile_recheck_generation.get();
        tick();
        assert_eq!(page.profile_recheck_generation.get(), generation, "pending check was not replaced");
        assert_eq!(page.login_controls[0].tooltip_text().as_deref(), Some("Twitch conectada como manual_viewer"));
        assert_eq!(page.twitch_profiles.borrow()[0].as_ref().unwrap().until, prior);
        page.profile_recheck_delivery.borrow_mut().take().unwrap()();
        assert_eq!(page.twitch_owner(1).unwrap(), owner);
        assert!(page.twitch_profiles.borrow()[0].as_ref().unwrap().until > prior);
        assert!(page.twitch_profiles.borrow()[0].as_ref().unwrap().auto_until.is_none());
        assert!(page.current_auto_balance_scope(1).is_none());
        assert!(!page.twitch_auto_enabled(1));

        // The game may still list an ended stream, even with a fresh catalog.
        let game = ["https://www.twitch.tv/beta".to_owned(), "https://www.twitch.tv/alpha".to_owned()];
        let kick = ["https://kick.com/other".to_owned()];
        page.update_catalog_with_history(&game, &kick, &BTreeMap::new(), true, None, None);
        page.remember_twitch_partners(1, &game, Instant::now() + Duration::from_secs(120));
        let listed = || page.display_catalog.borrow().iter().map(Channel::url).collect::<Vec<_>>();
        page.sync_twitch_catalog(&page.twitch_candidates(1));
        assert_eq!(listed(), [game[0].as_str(), game[1].as_str(), kick[0].as_str()]);
        page.fixture_twitch_live(1, &game[1..]);
        page.sync_twitch_catalog(&page.twitch_candidates(1));
        assert_eq!(listed(), [game[1].as_str(), kick[0].as_str()]);
        assert!(page.complete.get());

        due();
        page.profile_recheck_hold.set(true);
        tick();
        fixture_wait("hold late renewal", &|| page.profile_recheck_delivery.borrow().is_some());
        page.fixture_auto_expire(1);
        page.profile_recheck_delivery.borrow_mut().take().unwrap()();
        assert!(page.twitch_owner(1).is_none(), "late answer cannot restore expired proof");
        tick();
        assert!(!page.fixture_foreground_recheck_running());
        assert_eq!(page.fixture_auto_starts(), 0);
        main.close();
        drop(page);
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires isolated GTK and WebKit"]
    fn profile_recheck_is_scoped_to_current_account_and_session() {
        gtk::init().unwrap();
        let _drain = DrainWebKit;
        let dir = std::env::temp_dir().join(format!("pokehub-profile-return-{}", std::process::id()));
        let auto_dir = dir.join("automacao");
        crate::private_dir(&auto_dir).unwrap();
        let host = std::fs::File::create(auto_dir.join("conta-1.lock")).unwrap();
        host.try_lock().unwrap();
        let auto_session = format!("{}:1", std::process::id());
        let mut auto_status = crate::chrome_restock::Status::default();
        auto_status.connected = true;
        auto_status.character = Some("Account A".into());
        auto_status.session = Some(auto_session.clone());
        auto_status.document_href = Some("https://pokeafk.io/".into());
        auto_status.document_token = Some("document-a".into());
        std::fs::write(auto_dir.join("conta-1-status.json"), serde_json::to_vec(&auto_status).unwrap()).unwrap();
        assert!(!crate::chrome_restock::live_playback_preference(&auto_dir, 1, "Account A"));
        assert!(crate::chrome_restock::load_lives_status(&auto_dir, 1).connected, "fixture host lock and process are valid");
        assert!(auto_twitch_scope(1, &auto_status).is_some(), "current game scope does not depend on the obsolete playback preference");
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), Some(&auto_dir));
        page.enable_media(&auto_dir);
        assert!(page.set_twitch_auto_enabled(1, false));
        let html = |name: &str| format!("<title>profile</title><h1>Profile Settings</h1><label id='l' for='u'>Username</label><input id='u' aria-labelledby='l' value='{name}' disabled>");
        page.fixture_auto_html(1, "<title>initial</title><main></main>");
        page.fixture_auto_html(2, &html("restored_b"));
        let a = webkit6::NetworkSession::new_ephemeral();
        let b = webkit6::NetworkSession::new_ephemeral();
        page.media_sessions.borrow_mut()[0] = Some(a.clone());
        page.media_sessions.borrow_mut()[1] = Some(b.clone());
        let main = gtk::Window::builder().default_width(1024).default_height(900).child(&page.root).build();
        main.present();
        let wait = |name: &str, ready: &dyn Fn() -> bool| {
            let end = std::time::Instant::now() + std::time::Duration::from_secs(8);
            while !ready() && std::time::Instant::now() < end {
                while gtk::glib::MainContext::default().pending() { gtk::glib::MainContext::default().iteration(false); }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            assert!(ready(), "{name} timeout");
        };
        wait("mapped", &|| page.root.is_mapped());
        let confirm = |name: &str| {
            page.open_login(Platform::Twitch);
            let window = page.login_window.borrow().as_ref().unwrap().clone();
            let view = window.child().unwrap().downcast::<webkit6::WebView>().unwrap();
            view.load_html(&html(name), Some("https://www.twitch.tv/settings/profile"));
            wait("explicit confirmation", &|| page.login_window.borrow().is_none());
        };
        confirm("initial_a");
        assert_eq!(page.confirmed_twitch_sessions.borrow()[0], Some(a.clone()));
        let owner_a = page.twitch_owner(1).unwrap();
        page.profile_recheck_hold.set(true);
        page.select_account(2);
        wait("hold first B reply", &|| page.profile_recheck_delivery.borrow().is_some());
        assert!(page.profile_recheck.borrow().as_ref().is_some_and(|(slot, _, session, view)|
            *slot == 2 && session == &b && view.network_session().as_ref() == Some(&b)));
        assert!(!page.login_controls[0].has_css_class("connected"));
        assert!(page.confirmed_twitch_sessions.borrow()[1].is_none() && page.twitch_owner(2).is_none());
        page.profile_recheck_delivery.borrow_mut().take().unwrap()();
        assert_eq!(page.login_controls[0].tooltip_text().as_deref(), Some("Twitch conectada como restored_b"));
        assert_eq!(page.twitch_owner(2).unwrap().viewer, "restored_b");
        assert_eq!(page.twitch_owner(1), Some(owner_a));
        assert!(page.twitch_profiles.borrow()[1].as_ref().unwrap().auto_until.is_none());
        assert!(page.current_auto_balance_scope(2).is_none());
        confirm("initial_b");
        assert_eq!(page.confirmed_twitch_sessions.borrow()[1], Some(b.clone()));
        page.profile_recheck_fixture.borrow_mut()[0] = Some(html("fresh_a"));
        page.profile_recheck_fixture.borrow_mut()[1] = Some(html("fresh_b"));
        page.select_account(1);
        assert!(!page.login_controls[0].has_css_class("connected"), "old name cannot appear while waiting");
        wait("fresh A", &|| page.login_controls[0].tooltip_text().as_deref() == Some("Twitch conectada como fresh_a"));
        page.select_account(2);
        wait("fresh B", &|| page.login_controls[0].tooltip_text().as_deref() == Some("Twitch conectada como fresh_b"));
        page.profile_recheck_hold.set(true);
        page.select_account(1);
        wait("hold A reply", &|| page.profile_recheck_delivery.borrow().is_some());
        page.select_account(2);
        let delayed = page.profile_recheck_delivery.borrow_mut().take().unwrap();
        delayed();
        wait("B after old A", &|| page.login_controls[0].tooltip_text().as_deref() == Some("Twitch conectada como fresh_b"));
        page.profile_recheck_fixture.borrow_mut()[0] = Some("<title>deferred</title><main></main>".into());
        page.select_account(1);
        wait("deferred document", &|| page.profile_recheck.borrow().as_ref().is_some_and(|(_, _, _, v)| v.title().as_deref() == Some("deferred") && !v.is_loading()));
        assert!(!page.login_controls[0].has_css_class("connected"));
        let delayed_view = page.profile_recheck.borrow().as_ref().unwrap().3.clone();
        let mutation_done = Rc::new(Cell::new(false)); let finished = mutation_done.clone();
        delayed_view.evaluate_javascript("document.querySelector('main').innerHTML = `<h1>Profile Settings</h1><label id='l' for='u'>Username</label><input id='u' aria-labelledby='l' value='delayed_a' disabled>`", None, None, gtk::gio::Cancellable::NONE, move |result| { assert!(result.is_ok()); finished.set(true); });
        wait("mutation", &|| mutation_done.get());
        let diagnostic = Rc::new(RefCell::new(None::<String>)); let out = diagnostic.clone();
        let js = format!("JSON.stringify([!!globalThis.__pk_recheck_script,document.readyState,{}])", crate::chrome_lives_media::TWITCH_PROFILE_IDENTITY);
        delayed_view.evaluate_javascript(&js, Some("pokehub-profile-recheck"), None, gtk::gio::Cancellable::NONE, move |result| { out.replace(Some(result.unwrap().to_str().to_string())); });
        wait("observer diagnostic", &|| diagnostic.borrow().is_some());
        eprintln!("PROFILE_DELAYED_DIAGNOSTIC {}", diagnostic.borrow().as_ref().unwrap());
        wait("deferred identity", &|| page.login_controls[0].tooltip_text().as_deref() == Some("Twitch conectada como delayed_a"));
        page.select_account(2);
        wait("B after deferred", &|| page.login_controls[0].tooltip_text().as_deref() == Some("Twitch conectada como fresh_b"));
        page.profile_recheck_fixture.borrow_mut()[0] = Some(html("fresh_a"));
        page.profile_recheck_hold.set(true);
        page.select_account(1);
        wait("hold changed document", &|| page.profile_recheck_delivery.borrow().is_some());
        let navigating = page.profile_recheck.borrow().as_ref().unwrap().3.clone();
        navigating.evaluate_javascript("history.pushState({},'', '/other')", None, None, gtk::gio::Cancellable::NONE, |_| {});
        wait("profile route changed", &|| page.profile_recheck.borrow().is_none());
        page.profile_recheck_delivery.borrow_mut().take().unwrap()();
        assert!(!page.login_controls[0].has_css_class("connected"), "old document must not repaint");
        page.select_account(2);
        wait("B after route change", &|| page.login_controls[0].tooltip_text().as_deref() == Some("Twitch conectada como fresh_b"));
        page.profile_recheck_hold.set(true);
        page.select_account(1);
        wait("hold replaced session", &|| page.profile_recheck_delivery.borrow().is_some());
        page.media_sessions.borrow_mut()[0] = Some(webkit6::NetworkSession::new_ephemeral());
        page.profile_recheck_delivery.borrow_mut().take().unwrap()();
        assert!(!page.login_controls[0].has_css_class("connected"), "replaced session cannot repaint");
        assert!(page.profile_recheck.borrow().is_none(), "replaced session releases its view");
        page.select_account(2);
        wait("B restored", &|| page.login_controls[0].tooltip_text().as_deref() == Some("Twitch conectada como fresh_b"));
        page.media_sessions.borrow_mut()[0] = Some(a);
        page.profile_recheck_fixture.borrow_mut()[0] = Some("<title>anonymous</title><header><button data-a-target='login-button'>Log In</button></header>".into());
        page.select_account(1);
        assert!(page.profile_recheck.borrow().is_some(), "fresh anonymous check started");
        wait("anonymous released", &|| page.profile_recheck.borrow().is_none());
        assert!(!page.login_controls[0].has_css_class("connected"), "anonymous result stays unconfirmed");
        page.select_account(2);
        wait("B again", &|| page.login_controls[0].tooltip_text().as_deref() == Some("Twitch conectada como fresh_b"));
        page.select_account(1);
        assert!(page.profile_recheck.borrow().is_none(), "a logged-out slot cannot start a confirmed profile recheck");
        confirm("new_login_a");
        page.select_account(2);
        wait("B after A signs in", &|| page.login_controls[0].tooltip_text().as_deref() == Some("Twitch conectada como fresh_b"));
        page.profile_recheck_fixture.borrow_mut()[0] = Some(html("manual_valid_a"));
        page.profile_recheck_hold.set(true);
        page.select_account(1);
        wait("manual reply held while Auto is off", &|| page.profile_recheck_delivery.borrow().is_some());
        assert!(!page.twitch_auto_enabled(1));
        assert!(page.set_twitch_auto_enabled(1, true) && page.twitch_auto_enabled(1));
        assert!(!crate::chrome_restock::live_playback_preference(&auto_dir, 1, "Account A"), "the account Auto toggle does not synthesize playback state");
        assert!(auto_twitch_scope(1, &auto_status).is_some(), "current scope is independent of the account Auto preference");
        page.profile_recheck_delivery.borrow_mut().take().unwrap()();
        wait("manual identity after Auto is enabled", &|| page.login_controls[0].tooltip_text().as_deref() == Some("Twitch conectada como manual_valid_a"));
        assert!(page.login_controls[0].has_css_class("connected"), "valid manual identity remains visible");
        assert!(page.auto_twitch_confirmation(&auto_dir, 1).is_none(), "visual completion cannot authorize Auto");
        assert!(page.current_auto_balance_scope(1).is_none());
        eprintln!("PROFILE_MANUAL held_started=off delivered=on identity=visible auto_proof=absent");
        page.select_account(2);
        wait("B after manual A", &|| page.login_controls[0].tooltip_text().as_deref() == Some("Twitch conectada como fresh_b"));
        page.set_catalog(&["https://www.twitch.tv/alpha".into()], &[], true);
        page.selection_buttons.borrow()[0].1.emit_clicked();
        let (player, chat) = { let media = page.media.borrow(); let m = &media.as_ref().unwrap().1; (m.player.clone(), m.chat.clone()) };
        player.load_html("<title>video-neutral</title>", Some("http://localhost/"));
        chat.load_html("<title>chat-neutral</title>", Some("http://localhost/"));
        wait("neutral media", &|| player.title().as_deref() == Some("video-neutral") && chat.title().as_deref() == Some("chat-neutral") && !player.is_loading() && !chat.is_loading());
        let starts = Rc::new(Cell::new(0));
        for view in [&player, &chat] { let starts = starts.clone(); view.connect_load_changed(move |_, e| if e == webkit6::LoadEvent::Started { starts.set(starts.get()+1); }); }
        page.root.set_visible(false);
        page.root.set_visible(true);
        assert!(page.input.grab_focus());
        let focus = gtk::prelude::GtkWindowExt::focus(&main);
        wait("return to lives", &|| page.root.is_mapped() && page.login_controls[0].tooltip_text().as_deref() == Some("Twitch conectada como fresh_b"));
        assert_eq!(starts.get(), 0, "profile return must not reload video or chat");
        assert_eq!(gtk::prelude::GtkWindowExt::focus(&main), focus, "profile return must not steal focus");
        assert!(page.profile_recheck.borrow().is_none());

        page.profile_recheck_fixture.borrow_mut()[0] = Some("<title>empty-profile</title><main></main>".into());
        page.select_account(1);
        wait("empty document loaded", &|| page.profile_recheck.borrow().as_ref().is_some_and(|(_, _, _, view)| {
            view.title().as_deref() == Some("empty-profile") && !view.is_loading()
        }));
        let end = std::time::Instant::now() + std::time::Duration::from_secs(12);
        while page.profile_recheck.borrow().is_some() && std::time::Instant::now() < end {
            gtk::glib::MainContext::default().iteration(false);
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(page.profile_recheck.borrow().is_none(), "unresolved profile must be released");
        assert!(!page.login_controls[0].has_css_class("connected"));
        page.select_account(2);
        wait("fresh B after timeout", &|| page.login_controls[0].tooltip_text().as_deref() == Some("Twitch conectada como fresh_b"));
        eprintln!("PROFILE_RECHECK A_B_A=fresh asynchronous_dom=observed anonymous=unconfirmed_and_released stale=rejected changed_route=rejected replaced_session=rejected timeout=released media_reloads=0 focus=unchanged");
        main.close(); drop(page); drop(host); let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires isolated GTK and WebKit"]
    fn recheck_unmapped_profile_document_control() {
        gtk::init().unwrap();
        let session = webkit6::NetworkSession::new_ephemeral();
        let html = "<title>neutral</title><h1>Profile Settings</h1><label id='l' for='u'>Username</label><input id='u' aria-labelledby='l' value='fixture_viewer' disabled>";
        let uri = "https://www.twitch.tv/settings/profile";
        let wait = |name: &str, ready: &dyn Fn() -> bool| {
            let end = std::time::Instant::now() + std::time::Duration::from_secs(8);
            while !ready() && std::time::Instant::now() < end {
                while gtk::glib::MainContext::default().pending() { gtk::glib::MainContext::default().iteration(false); }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            assert!(ready(), "{name} timeout");
        };
        let eval = |view: &webkit6::WebView| {
            let result = Rc::new(RefCell::new(None::<String>)); let done = result.clone();
            let script = format!("JSON.stringify([{},innerWidth,innerHeight,document.querySelector('input').getClientRects().length])", crate::chrome_lives_media::TWITCH_PROFILE_IDENTITY);
            view.evaluate_javascript(&script, None, None, gtk::gio::Cancellable::NONE, move |value| {
                done.replace(Some(value.map(|v| v.to_str().to_string()).unwrap_or_else(|_| "EVAL_ERROR".to_string())));
            });
            wait("eval", &|| result.borrow().is_some());
            let output = result.borrow().clone().unwrap(); output
        };
        let control = Media::new_view(&session);
        let window = gtk::Window::builder().default_width(540).default_height(760).child(&control).build();
        window.present();
        control.load_html(html, Some(uri));
        wait("control", &|| control.is_mapped() && control.title().as_deref() == Some("neutral") && !control.is_loading());
        let mapped = eval(&control); eprintln!("PROFILE_MAPPED {mapped}");
        assert!(mapped.contains("fixture_viewer"));
        let hidden = Media::new_view(&session);
        assert_eq!(hidden.network_session(), Some(session));
        assert!(hidden.parent().is_none() && !hidden.is_mapped());
        hidden.load_html(html, Some(uri));
        wait("unmapped", &|| hidden.title().as_deref() == Some("neutral") && !hidden.is_loading());
        let result = eval(&hidden); eprintln!("PROFILE_UNMAPPED {result}");
        assert!(result.contains("fixture_viewer"), "unmapped profile must be readable by existing decoder");
        window.close();
    }

    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires isolated GTK and WebKit"]
    fn twitch_profile_identity_rejects_ambiguous_and_anonymous_documents() {
        gtk::init().unwrap();
        let view = Media::new_view(&webkit6::NetworkSession::new_ephemeral());
        let window = gtk::Window::builder().child(&view).build();
        window.present();
        let wait = |ready: &dyn Fn() -> bool| {
            let end = std::time::Instant::now() + std::time::Duration::from_secs(8);
            while !ready() && std::time::Instant::now() < end {
                while gtk::glib::MainContext::default().pending() { gtk::glib::MainContext::default().iteration(false); }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            assert!(ready(), "profile fixture timed out");
        };
        let eval = |script: &str| {
            let result = Rc::new(RefCell::new(None::<String>));
            let done = result.clone();
            view.evaluate_javascript(script, None, None, gtk::gio::Cancellable::NONE, move |value| {
                done.replace(Some(value.unwrap().to_str().to_string()));
            });
            wait(&|| result.borrow().is_some());
            let result = result.borrow().clone().unwrap(); result
        };
        let good = "<h1>Profile Settings</h1><label id='l' for='u'>Username</label><input id='u' aria-labelledby='l' value='viewer_one' disabled><label for='d'>Display Name</label><input id='d' value='not_the_owner'>";
        let variants = [
            (good.to_owned(), "https://www.twitch.tv/settings/profile", "viewer_one"),
            ("<button>Log In</button>".to_owned(), "https://www.twitch.tv/settings/profile", "#profile_field"),
            (format!("{good}<button>Log In</button>"), "https://www.twitch.tv/settings/profile", "#profile_field"),
            (format!("{good}<input id='u'>"), "https://www.twitch.tv/settings/profile", "#profile_field"),
            (format!("{good}<span id='l'></span>"), "https://www.twitch.tv/settings/profile", "#profile_field"),
            (format!("{good}<input aria-label='Username'>"), "https://www.twitch.tv/settings/profile", "#profile_field"),
            (good.replace("aria-labelledby='l'", "aria-labelledby='d'"), "https://www.twitch.tv/settings/profile", "#profile_field"),
            (good.replace("viewer_one", ""), "https://www.twitch.tv/settings/profile", "#profile_field"),
            (good.replace("viewer_one", "bad/name"), "https://www.twitch.tv/settings/profile", "#profile_field"),
            (good.replace(" disabled", ""), "https://www.twitch.tv/settings/profile", "#profile_field"),
            (good.to_owned(), "https://www.twitch.tv/settings/profile/", "#profile_field"),
            (good.to_owned(), "https://other.twitch.tv/settings/profile", "#profile_field"),
        ];
        for (i, (html, uri, expected)) in variants.iter().enumerate() {
            let title = format!("fixture-{i}");
            view.load_html(&format!("<title>{title}</title>{html}"), Some(uri));
            wait(&|| view.title().as_deref() == Some(title.as_str()) && !view.is_loading());
            assert_eq!(eval(crate::chrome_lives_media::TWITCH_PROFILE_IDENTITY), *expected, "case {i}");
        }
        view.load_html("<title>iframe</title><iframe srcdoc='<p>child</p>'></iframe>", Some("https://www.twitch.tv/settings/profile"));
        wait(&|| view.title().as_deref() == Some("iframe") && !view.is_loading());
        let child = format!("document.querySelector('iframe').contentWindow.eval({})", serde_json::to_string(crate::chrome_lives_media::TWITCH_PROFILE_IDENTITY).unwrap());
        assert_eq!(eval(&child), "#profile_field");
        window.close();
    }

    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires isolated GTK and WebKit"]
    fn twitch_profile_confirms_current_session_without_reloading_media() {
        gtk::init().unwrap();
        let dir = std::env::temp_dir().join(format!("pokehub-profile-confirm-{}", std::process::id()));
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        page.enable_media(&dir.join("automacao"));
        let a = webkit6::NetworkSession::new_ephemeral();
        let b = webkit6::NetworkSession::new_ephemeral();
        page.media_sessions.borrow_mut()[0] = Some(a.clone());
        page.media_sessions.borrow_mut()[1] = Some(b.clone());
        let main = gtk::Window::builder().default_width(1024).default_height(900).child(&page.root).build();
        main.present();
        let wait = |name: &str, ready: &dyn Fn() -> bool| {
            let end = std::time::Instant::now() + std::time::Duration::from_secs(7);
            while !ready() && std::time::Instant::now() < end {
                while gtk::glib::MainContext::default().pending() { gtk::glib::MainContext::default().iteration(false); }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            assert!(ready(), "fixture timeout: {name}");
        };
        let quiet = || { let l = gtk::glib::MainLoop::new(None, false); let q = l.clone();
            gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(1400), move || q.quit()); l.run(); };
        wait("main", &|| page.root.is_mapped());
        page.set_catalog(&["https://www.twitch.tv/alpha".into()], &[], true);
        page.selection_buttons.borrow()[0].1.emit_clicked();
        let (player, chat) = { let slot = page.media.borrow(); let media = &slot.as_ref().unwrap().1; (media.player.clone(), media.chat.clone()) };
        player.load_html("<title>video</title>", Some("http://localhost/"));
        chat.load_html("<title>chat</title>", Some("http://localhost/"));
        wait("media", &|| player.title().as_deref() == Some("video") && chat.title().as_deref() == Some("chat") && !player.is_loading() && !chat.is_loading());
        player.set_visible(true); chat.set_visible(true);
        let starts = Rc::new(Cell::new(0));
        for view in [&player, &chat] { view.connect_load_changed({ let starts = starts.clone(); move |_, e| if e == webkit6::LoadEvent::Started { starts.set(starts.get()+1); } }); }
        show_login_identity(&page.login_controls[1], Platform::Kick, Some("kick_fixture"));
        page.login_controls[0].emit_clicked();
        let window = page.login_window.borrow().as_ref().unwrap().clone();
        let view = window.child().unwrap().downcast::<webkit6::WebView>().unwrap();
        assert_eq!(view.network_session(), Some(a.clone()));
        let profile = "<title>fixture</title><h1>Profile Settings</h1><label id='label' for='field'>Username</label><input id='field' aria-labelledby='label' value='viewer_one' disabled><label for='other'>Display Name</label><input id='other' value='other'>";
        page.media_sessions.borrow_mut()[0] = Some(b.clone());
        view.load_html(profile, Some("https://www.twitch.tv/settings/profile"));
        wait("profile", &|| view.title().as_deref() == Some("fixture") && !view.is_loading());
        quiet();
        assert!(page.login_window.borrow().is_some(), "replaced session must not confirm");
        page.media_sessions.borrow_mut()[0] = Some(a.clone());
        let observed = Rc::new(Cell::new(false));
        *page.profile_test_hook.borrow_mut() = Some(Box::new({
            let weak = Rc::downgrade(&page); let observed = observed.clone();
            move || { let page = weak.upgrade().unwrap(); page.login_generation.set(page.login_generation.get().wrapping_add(1)); observed.set(true); }
        }));
        wait("stale generation callback", &|| observed.get());
        assert!(page.login_window.borrow().is_some(), "stale generation must not confirm");
        observed.set(false);
        *page.profile_test_hook.borrow_mut() = Some(Box::new({
            let weak = Rc::downgrade(&page); let observed = observed.clone();
            move || { weak.upgrade().unwrap().media_sessions.borrow_mut()[0] = Some(b); observed.set(true); }
        }));
        wait("stale session callback", &|| observed.get());
        quiet();
        assert!(page.login_window.borrow().is_some(), "session replaced during callback must not confirm");
        page.media_sessions.borrow_mut()[0] = Some(a);
        wait("identity", &|| page.login_window.borrow().is_none());
        assert_eq!(page.login_controls[0].tooltip_text().as_deref(), Some("Twitch conectada como viewer_one"));
        quiet();
        assert_eq!(starts.get(), 0, "profile confirmation must preserve playback and chat");
        assert_eq!(page.twitch_owner(1).unwrap().viewer, "viewer_one");
        assert!(page.twitch_owner(2).is_none());
        assert_eq!(page.login_controls[1].tooltip_text().as_deref(), Some("Kick conectada como kick_fixture"));

        page.login_controls[0].emit_clicked();
        let window = page.login_window.borrow().as_ref().unwrap().clone();
        let view = window.child().unwrap().downcast::<webkit6::WebView>().unwrap();
        let profile = profile.replace("aria-labelledby='label'", "aria-labelledby='other'");
        let menu = "<header><button data-a-target='user-menu-toggle' aria-expanded='true' aria-controls='ownmenu'>Menu</button></header><div id='ownmenu' role='menu'><a data-a-target='user-menu-profile' href='/menu_viewer'>Channel</a><button>Log Out</button></div>";
        view.load_html(&format!("{profile}{menu}"), Some("https://www.twitch.tv/settings/profile"));
        wait("legacy menu on profile", &|| page.login_window.borrow().is_none());
        assert!(page.twitch_owner(1).is_none(), "menu fallback cannot prove the settings field");
        assert_eq!(page.login_controls[0].tooltip_text().as_deref(), Some("Twitch conectada como menu_viewer"));
        assert_eq!(starts.get(), 0, "menu confirmation on the profile must preserve playback and chat");

        page.select_account(2);
        assert!(!page.login_controls[0].has_css_class("connected"), "another account must not inherit the name");
        main.close(); drop(page); let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires isolated GTK and WebKit"]
    fn twitch_login_discards_old_points_until_confirmed_chat_reloads() {
        use gtk::prelude::*;
        use webkit6::prelude::*;
        gtk::init().unwrap();
        let dir = std::env::temp_dir().join(format!("pokehub-login-balance-{}", std::process::id()));
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        page.enable_media(&dir.join("automacao"));
        page.set_auto_scope(1, Some(("fixture", "session")));
        page.expanded[Platform::Kick.index()].set(true);
        page.set_catalog(
            &["https://www.twitch.tv/alpha".into(), "https://www.twitch.tv/beta".into()],
            &["https://kick.com/kappa".into()], true,
        );
        let main = gtk::Window::builder().default_width(1024).default_height(900).child(&page.root).build();
        main.present();
        fixture_wait("mapped", &|| page.root.is_mapped());
        let alpha = Channel::named(Platform::Twitch, "alpha").unwrap();
        let beta = Channel::named(Platform::Twitch, "beta").unwrap();
        let kappa = Channel::named(Platform::Kick, "kappa").unwrap();
        let (player, chat) = fixture_attach_media(&page, &beta);
        player.load_html("<title>fixture player</title>", Some(crate::chrome_lives_media::EMBED_ORIGIN));
        chat.load_html("<title>beta</title><div class='community-points-summary'><span data-test-selector='copo-balance-string'>700</span></div>", Some("https://www.twitch.tv/popout/beta/chat"));
        fixture_wait("initial beta balance", &|| page.balance_rows.borrow()[1].0.text() == "700");
        page.balance_history.borrow_mut().extend([
            (alpha.clone(), 300, std::time::Instant::now()),
            (kappa.clone(), 42, std::time::Instant::now()),
        ]);
        page.paint_chat_balance(&alpha, Some(300), true);
        page.paint_chat_balance(&kappa, Some(42), true);
        chat.load_html("<title>old beta balance</title><div class='community-points-summary'><span data-test-selector='copo-balance-string'>777</span></div>", Some("https://www.twitch.tv/popout/beta/chat"));
        page.fixture_hold_chat_balance();
        fixture_wait("held old result", &|| page.fixture_held_chat_balance() == Some(777));
        let delayed = page.chat_balance_test_delivery.borrow_mut().take().unwrap();

        let player_starts = Rc::new(Cell::new(0));
        let chat_starts = Rc::new(Cell::new(0));
        player.connect_load_changed({ let starts = player_starts.clone(); move |_, event| if event == webkit6::LoadEvent::Started { starts.set(starts.get() + 1); } });
        chat.connect_load_changed({ let starts = chat_starts.clone(); move |_, event| if event == webkit6::LoadEvent::Started { starts.set(starts.get() + 1); } });
        page.login_controls[Platform::Twitch.index()].emit_clicked();
        let window = page.login_window.borrow().as_ref().unwrap().clone();
        let view = window.child().unwrap().downcast::<webkit6::WebView>().unwrap();
        fixture_wait("login fixture", &|| view.is_mapped() && !view.is_loading());
        page.fixture_hold_chat_balance();
        let profile = "<title>Profile Settings</title><h1>Profile Settings</h1><label id='label' for='field'>Username</label><input id='field' aria-labelledby='label' value='viewer_two' disabled><label for='other'>Display Name</label><input id='other' value='other'>";
        view.load_html(profile, Some("https://www.twitch.tv/settings/profile"));
        fixture_wait("new profile identity", &|| page.login_window.borrow().is_none());
        assert_eq!(page.login_controls[0].tooltip_text().as_deref(), Some("Twitch conectada como viewer_two"));
        assert_eq!((player_starts.get(), chat_starts.get()), (0, 0), "profile confirmation keeps the current player and chat document");

        delayed();
        assert!(unavailable_balance(&page.balance_rows.borrow()[1].0), "delayed 777 from the old user is discarded");
        assert!(unavailable_balance(&page.balance_rows.borrow()[0].0), "old Twitch history is unavailable");
        assert_eq!(page.balance_rows.borrow()[2].0.text(), "42", "Kick history survives Twitch login");
        assert!(page.balance_history.borrow().iter().all(|(channel, _, _)| channel.platform != Platform::Twitch));
        assert!(page.balance_history.borrow().iter().any(|(channel, value, _)| channel == &kappa && *value == 42));
        assert!(page.chat_balance.borrow().is_none(), "old current balance is unavailable");
        fixture_quiet(1300);
        assert!(page.chat_balance_test_hold.get(), "no Twitch points read runs against the old chat document");
        assert!(page.chat_balance_test_delivery.borrow().is_none());
        assert!(unavailable_balance(&page.balance_rows.borrow()[1].0));

        chat.load_html("<title>revalidated beta</title><div class='community-points-summary'><span data-test-selector='copo-balance-string'>650</span></div>", Some("https://www.twitch.tv/popout/beta/chat"));
        fixture_wait("fresh chat result held", &|| page.fixture_held_chat_balance() == Some(650));
        assert!(unavailable_balance(&page.balance_rows.borrow()[1].0), "fresh evidence is held before display");
        page.fixture_deliver_chat_balance();
        assert_eq!(page.balance_rows.borrow()[1].0.text(), "650", "confirmed session plus a fresh selected chat resumes points");
        assert!(page.balance_history.borrow().iter().any(|(channel, value, _)| channel == &beta && *value == 650));
        assert!(unavailable_balance(&page.balance_rows.borrow()[0].0), "history from the old Twitch identity does not return");
        assert_eq!(player_starts.get(), 0, "login does not restart playback");
        eprintln!("LOGIN_BALANCE old_777_rejected=true profile_no_reload=true same_document_read=blocked fresh_chat=650 old_twitch_history=cleared kick_history=preserved playback=preserved");
        main.close(); drop(page); let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires isolated GTK and WebKit"]
    fn cancelling_kick_login_preserves_twitch_history_and_next_read() {
        use gtk::prelude::*;
        use webkit6::prelude::*;
        gtk::init().unwrap();
        let dir = std::env::temp_dir().join(format!("pokehub-kick-login-balance-{}", std::process::id()));
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        page.enable_media(&dir.join("automacao"));
        page.set_auto_scope(1, Some(("fixture", "session")));
        page.expanded[Platform::Kick.index()].set(true);
        page.set_catalog(
            &["https://www.twitch.tv/alpha".into(), "https://www.twitch.tv/beta".into()],
            &["https://kick.com/kappa".into()], true,
        );
        let main = gtk::Window::builder().default_width(1024).default_height(900).child(&page.root).build();
        main.present();
        fixture_wait("mapped", &|| page.root.is_mapped());
        let alpha = Channel::named(Platform::Twitch, "alpha").unwrap();
        let beta = Channel::named(Platform::Twitch, "beta").unwrap();
        let (player, chat) = fixture_attach_media(&page, &beta);
        player.load_html("<title>fixture player</title>", Some(crate::chrome_lives_media::EMBED_ORIGIN));
        chat.load_html("<title>beta</title><div class='community-points-summary'><span data-test-selector='copo-balance-string'>700</span></div>", Some("https://www.twitch.tv/popout/beta/chat"));
        fixture_wait("initial beta balance", &|| page.balance_rows.borrow()[1].0.text() == "700");
        page.balance_history.borrow_mut().push((alpha.clone(), 300, std::time::Instant::now()));
        page.paint_chat_balance(&alpha, Some(300), true);
        let player_starts = Rc::new(Cell::new(0));
        let chat_starts = Rc::new(Cell::new(0));
        player.connect_load_changed({ let starts = player_starts.clone(); move |_, event| if event == webkit6::LoadEvent::Started { starts.set(starts.get() + 1); } });
        chat.connect_load_changed({ let starts = chat_starts.clone(); move |_, event| if event == webkit6::LoadEvent::Started { starts.set(starts.get() + 1); } });

        page.login_controls[Platform::Kick.index()].emit_clicked();
        let login = page.login_window.borrow().as_ref().unwrap().clone();
        let view = login.child().unwrap().downcast::<webkit6::WebView>().unwrap();
        fixture_wait("Kick login fixture", &|| view.is_mapped() && !view.is_loading());
        page.close_login();
        assert!(page.login_window.borrow().is_none());
        assert_eq!(page.balance_rows.borrow()[0].0.text(), "300", "cancelled Kick login preserves valid Twitch A history");
        assert_eq!(page.balance_rows.borrow()[1].0.text(), "700", "Twitch B remains available during Kick login");
        assert!(unavailable_balance(&page.balance_rows.borrow()[2].0));
        assert_eq!((player_starts.get(), chat_starts.get()), (0, 0), "Kick login open and cancel do not reload Twitch media");

        chat.load_html("<title>beta next read</title><div class='community-points-summary'><span data-test-selector='copo-balance-string'>800</span></div>", Some("https://www.twitch.tv/popout/beta/chat"));
        fixture_wait("next Twitch read", &|| page.balance_rows.borrow()[1].0.text() == "800");
        assert_eq!(page.balance_rows.borrow()[0].0.text(), "300", "A history survives the next Twitch read");
        assert!(page.balance_history.borrow().iter().any(|(channel, value, _)| channel == &alpha && *value == 300));
        assert!(page.balance_history.borrow().iter().any(|(channel, value, _)| channel == &beta && *value == 800), "future Twitch points remain eligible for history");
        assert_eq!(player_starts.get(), 0, "Twitch playback remains untouched");
        eprintln!("KICK_LOGIN_CANCEL twitch_a_history=preserved beta_next=800 future_history=true player=preserved");
        main.close(); drop(page); let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires isolated GTK and WebKit"]
    fn twitch_balance_rechecks_after_cancelled_login() {
        use gtk::prelude::*;
        use webkit6::prelude::*;
        gtk::init().unwrap();
        let dir = std::env::temp_dir().join(format!("pokehub-recheck-balance-{}", std::process::id()));
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        page.enable_media(&dir.join("automacao"));
        assert!(page.auto_scope.borrow().is_none(), "manual Twitch identity is independent of Auto");
        page.expanded[Platform::Kick.index()].set(true);
        page.set_catalog(
            &["https://www.twitch.tv/alpha".into(), "https://www.twitch.tv/beta".into()],
            &["https://kick.com/kappa".into()], true,
        );
        let main = gtk::Window::builder().default_width(1024).default_height(900).child(&page.root).build();
        main.present();
        fixture_wait("mapped", &|| page.root.is_mapped());
        let beta = Channel::named(Platform::Twitch, "beta").unwrap();
        let (player, chat) = fixture_attach_media(&page, &beta);
        player.load_html("<title>fixture player</title>", Some(crate::chrome_lives_media::EMBED_ORIGIN));
        chat.load_html("<title>initial beta</title><div class='community-points-summary'><span data-test-selector='copo-balance-string'>700</span></div>", Some("https://www.twitch.tv/popout/beta/chat"));
        fixture_wait("initial beta balance", &|| page.balance_rows.borrow()[1].0.text() == "700");

        fixture_confirm_twitch(&page, "viewer_one");
        chat.load_html("<title>manual revalidation</title><div class='community-points-summary'><span data-test-selector='copo-balance-string'>710</span></div>", Some("https://www.twitch.tv/popout/beta/chat"));
        fixture_wait("balance after manual identity", &|| page.balance_rows.borrow()[1].0.text() == "710");
        assert!(!page.balance_login_suspended.get()[Platform::Twitch.index()]);
        let player_starts = Rc::new(Cell::new(0));
        player.connect_load_changed({ let starts = player_starts.clone(); move |_, event| if event == webkit6::LoadEvent::Started { starts.set(starts.get() + 1); } });

        page.login_controls[Platform::Twitch.index()].emit_clicked();
        let login = page.login_window.borrow().as_ref().unwrap().clone();
        let login_view = login.child().unwrap().downcast::<webkit6::WebView>().unwrap();
        fixture_wait("second Twitch login", &|| login_view.is_mapped() && !login_view.is_loading());
        page.close_login();
        assert!(page.balance_login_suspended.get()[Platform::Twitch.index()]);
        assert!(unavailable_balance(&page.balance_rows.borrow()[1].0));

        page.profile_recheck_fixture.borrow_mut()[0] = Some(
            "<title>fresh profile</title><h1>Profile Settings</h1><label id='label' for='field'>Username</label><input id='field' aria-labelledby='label' value='viewer_one' disabled>".into(),
        );
        page.recheck_twitch_profile();
        fixture_wait("fresh current Twitch identity", &|| page.profile_recheck.borrow().is_none()
            && page.login_controls[Platform::Twitch.index()].tooltip_text().as_deref() == Some("Twitch conectada como viewer_one"));
        page.fixture_hold_chat_balance();
        fixture_quiet(1300);
        assert!(page.chat_balance_test_hold.get(), "profile recheck alone cannot reuse the old chat document");
        assert!(unavailable_balance(&page.balance_rows.borrow()[1].0));

        chat.load_html("<title>fresh beta after profile check</title><div class='community-points-summary'><span data-test-selector='copo-balance-string'>650</span></div>", Some("https://www.twitch.tv/popout/beta/chat"));
        fixture_wait("fresh balance read held", &|| page.fixture_held_chat_balance() == Some(650));
        page.fixture_deliver_chat_balance();
        assert_eq!(page.balance_rows.borrow()[1].0.text(), "650", "fresh confirmed profile plus a fresh selected chat resumes balance");
        assert!(!page.balance_login_suspended.get()[Platform::Twitch.index()]);
        assert_eq!(player_starts.get(), 0, "manual profile recheck preserves playback");
        eprintln!("PROFILE_RECHECK_BALANCE manual_identity=true auto_scope=false old_document=blocked fresh_chat=650 resumed=true");
        main.close(); drop(page); let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires isolated GTK and WebKit"]
    fn twitch_chat_load_resumes_during_kick_login() {
        use gtk::prelude::*;
        use webkit6::prelude::*;
        gtk::init().unwrap();
        let dir = std::env::temp_dir().join(format!("pokehub-kick-login-resume-{}", std::process::id()));
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        page.enable_media(&dir.join("automacao"));
        assert!(page.auto_scope.borrow().is_none(), "manual Twitch identity is independent of Auto");
        page.expanded[Platform::Kick.index()].set(true);
        page.set_catalog(
            &["https://www.twitch.tv/beta".into()],
            &["https://kick.com/kappa".into()], true,
        );
        let main = gtk::Window::builder().default_width(1024).default_height(900).child(&page.root).build();
        main.present();
        fixture_wait("mapped", &|| page.root.is_mapped());
        let beta = Channel::named(Platform::Twitch, "beta").unwrap();
        let (_, chat) = fixture_attach_media(&page, &beta);
        chat.load_html("<title>initial beta</title><div class='community-points-summary'><span data-test-selector='copo-balance-string'>700</span></div>", Some("https://www.twitch.tv/popout/beta/chat"));
        fixture_wait("initial beta balance", &|| page.balance_rows.borrow()[0].0.text() == "700");

        fixture_confirm_twitch(&page, "viewer_one");
        assert!(page.balance_login_suspended.get()[Platform::Twitch.index()]);
        assert!(page.balance_resume_revision.get()[Platform::Twitch.index()].is_some());
        page.login_controls[Platform::Kick.index()].emit_clicked();
        let kick_login = page.login_window.borrow().as_ref().unwrap().clone();
        let kick_view = kick_login.child().unwrap().downcast::<webkit6::WebView>().unwrap();
        fixture_wait("Kick login fixture", &|| kick_view.is_mapped() && !kick_view.is_loading());
        assert_eq!(page.login_owner.get(), Some((1, Platform::Kick)));

        page.fixture_hold_chat_balance();
        chat.load_html("<title>fresh beta during Kick login</title><div class='community-points-summary'><span data-test-selector='copo-balance-string'>650</span></div>", Some("https://www.twitch.tv/popout/beta/chat"));
        fixture_wait("fresh balance read held during unrelated login", &|| page.fixture_held_chat_balance() == Some(650));
        assert!(page.login_window.borrow().is_some(), "Kick login remains open while Twitch chat revalidates");
        assert!(unavailable_balance(&page.balance_rows.borrow()[0].0), "held fresh response is not displayed early");

        page.close_login();
        page.fixture_deliver_chat_balance();
        assert_eq!(page.balance_rows.borrow()[0].0.text(), "650", "Twitch resumes from its confirmed identity without a second chat load");
        assert!(!page.balance_login_suspended.get()[Platform::Twitch.index()]);
        assert!(page.balance_login_suspended.get()[Platform::Kick.index()], "unconfirmed Kick stays suspended");
        eprintln!("PLATFORM_LOGIN_RESUME twitch_chat_finished_during_kick=true kick_open=true twitch=650 kick_stays_suspended=true");
        main.close(); drop(page); let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires isolated GTK and WebKit"]
    fn login_confirmation_refreshes_only_current_platform_media() {
        gtk::init().unwrap();
        let dir = std::env::temp_dir().join(format!("pokehub-login-refresh-{}", std::process::id()));
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        page.enable_media(&dir.join("automacao"));
        let main = gtk::Window::builder().default_width(1024).default_height(900).child(&page.root).build();
        main.present();
        let wait = |ready: &dyn Fn() -> bool| {
            let end = std::time::Instant::now() + std::time::Duration::from_secs(6);
            while !ready() && std::time::Instant::now() < end {
                while gtk::glib::MainContext::default().pending() { gtk::glib::MainContext::default().iteration(false); }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            assert!(ready(), "timed out waiting for fixture");
        };
        wait(&|| page.root.is_mapped());
        page.set_catalog(&["https://www.twitch.tv/alpha".into()], &[], true);
        page.selection_buttons.borrow()[0].1.emit_clicked();
        let (player, chat) = { let slot = page.media.borrow(); let media = &slot.as_ref().unwrap().1; (media.player.clone(), media.chat.clone()) };
        let video_starts = Rc::new(Cell::new(0));
        let chat_starts = Rc::new(Cell::new(0));
        player.connect_load_changed({ let starts = video_starts.clone(); move |_, event| if event == webkit6::LoadEvent::Started { starts.set(starts.get() + 1); } });
        chat.connect_load_changed({ let starts = chat_starts.clone(); move |_, event| if event == webkit6::LoadEvent::Started { starts.set(starts.get() + 1); } });
        for platform in Platform::ALL {
            player.load_html("<title>fixture-video</title>", Some("http://localhost/"));
            chat.load_html("<title>fixture-chat</title>", Some("http://localhost/"));
            wait(&|| player.title().as_deref() == Some("fixture-video") && chat.title().as_deref() == Some("fixture-chat") && !player.is_loading() && !chat.is_loading());
            player.set_visible(true); chat.set_visible(true);
            page.set_video_hidden(true);
            page.login_controls[platform.index()].emit_clicked();
            let window = page.login_window.borrow().as_ref().unwrap().clone();
            let view = window.child().unwrap().downcast::<webkit6::WebView>().unwrap();
            let origin = if platform == Platform::Twitch { "https://www.twitch.tv/" } else { "https://kick.com/" };
            view.load_html("<title>fixture-login</title>", Some(origin));
            wait(&|| view.title().as_deref() == Some("fixture-login") && !view.is_loading() && view.is_mapped());
            let before = (video_starts.get(), chat_starts.get());
            assert!(page.confirm_login_identity(1, platform, &window, &view, page.login_generation.get(), "fixture_name"));
            if platform == Platform::Twitch {
                wait(&|| video_starts.get() > before.0 && chat_starts.get() > before.1);
                assert_eq!((video_starts.get(), chat_starts.get()), (before.0 + 1, before.1 + 1));
            } else {
                let quiet = gtk::glib::MainLoop::new(None, false);
                let quit = quiet.clone();
                gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(500), move || quit.quit());
                quiet.run();
                assert_eq!((video_starts.get(), chat_starts.get()), before, "other platform must not refresh current video or chat");
            }
            assert!(page.video_cover.is_visible());
            assert_eq!(page.selected.borrow().as_ref().unwrap().name, "alpha");
            let slot = page.media.borrow();
            let media = &slot.as_ref().unwrap().1;
            assert_eq!(media.player, player); assert_eq!(media.chat, chat);
        }
        main.close(); drop(page);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(feature = "lives-media")]
    const TWITCH_LOGIN_PROBE: &str = r#"(()=>{const v=e=>!!e&&e.getClientRects().length>0&&getComputedStyle(e).visibility==='visible';const t=document.querySelector('button[data-a-target="user-menu-toggle"]');const p=document.querySelector('a[data-a-target="user-menu-profile"]');return JSON.stringify([!!t,v(t),!!p,v(p),!!t?.querySelector('img[alt]')])})()"#;
    #[cfg(feature = "lives-media")]
    const KICK_LOGIN_PROBE: &str = r#"(()=>{const v=e=>!!e&&e.getClientRects().length>0&&getComputedStyle(e).visibility==='visible';const t=document.querySelector('[data-testid="dropdown-trigger"]');const p=document.querySelector('a[href="/settings/profile"]');return JSON.stringify([!!t,v(t),!!p,v(p),!!t?.querySelector('img[alt]')])})()"#;

    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires isolated GTK and WebKit"]
    fn fixture_login_confirmation_is_scoped_and_closes_owned_window() {
        gtk::init().unwrap();
        let dir = std::env::temp_dir().join(format!("pokehub-login-contract-{}", std::process::id()));
        let account = Rc::new(Cell::new(1));
        let page = build(account.clone(), Rc::new(|_, _, _| {}), None);
        page.enable_media(&dir.join("automacao"));
        let main = gtk::Window::builder().default_width(1024).default_height(900).child(&page.root).build();
        main.present();
        let wait = |name: &str, ready: &dyn Fn() -> bool| {
            let end = std::time::Instant::now() + std::time::Duration::from_secs(7);
            while !ready() && std::time::Instant::now() < end {
                while gtk::glib::MainContext::default().pending() { gtk::glib::MainContext::default().iteration(false); }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            assert!(ready(), "fixture timeout: {name}");
        };
        wait("mapped", &|| page.root.is_mapped());
        for (platform, fixture_name) in [(Platform::Twitch, "viewer_one"), (Platform::Kick, "viewer-two")] {
            page.login_controls[platform.index()].emit_clicked();
            let window = page.login_window.borrow().as_ref().unwrap().clone();
            let view = window.child().unwrap().downcast::<webkit6::WebView>().unwrap();
            let origin = match platform { Platform::Twitch => "https://www.twitch.tv/", Platform::Kick => "https://kick.com/" };
            view.load_html("<html><title>fixture anonymous</title></html>", Some(origin));
            wait("anonymous", &|| view.title().as_deref() == Some("fixture anonymous") && !view.is_loading());
            let old_generation = page.login_generation.get();
            let sibling = Media::new_view(&view.network_session().unwrap());
            sibling.load_html("<title>other view</title>", Some(origin));
            wait("sibling", &|| sibling.title().as_deref() == Some("other view") && !sibling.is_loading());
            assert!(!page.confirm_login_identity(1, platform, &window, &view, old_generation, ""));
            assert!(!page.confirm_login_identity(2, platform, &window, &view, old_generation, fixture_name));
            assert!(!page.confirm_login_identity(1, platform, &window, &view, old_generation, "bad/name"));
            assert!(!page.confirm_login_identity(1, platform, &window, &sibling, old_generation, fixture_name), "another view cannot confirm");
            let wrong_platform = if platform == Platform::Twitch { Platform::Kick } else { Platform::Twitch };
            assert!(!page.confirm_login_identity(1, wrong_platform, &window, &view, old_generation, fixture_name));
            assert!(page.login_window.borrow().is_some());
            assert!(!page.login_controls[platform.index()].has_css_class("connected"));
            let markers = match platform {
                Platform::Twitch => "<button data-a-target='user-menu-toggle'><img alt='fixture'></button><a data-a-target='user-menu-profile'>fixture</a>",
                Platform::Kick => "<button data-testid='dropdown-trigger'><img alt='fixture'></button><a href='/settings/profile'>fixture</a>",
            };
            let html = format!("<html><title>fixture authenticated</title>{markers}<div data-fixture-own-name>{fixture_name}</div></html>");
            view.load_html(&html, Some(origin));
            wait("authenticated fixture", &|| view.title().as_deref() == Some("fixture authenticated") && !view.is_loading());
            assert!(!page.confirm_login_identity(1, platform, &window, &view, old_generation, fixture_name), "old document cannot confirm a new document");
            let generation = page.login_generation.get();
            let marker_result = Rc::new(RefCell::new(None::<Vec<bool>>));
            let marker_done = marker_result.clone();
            let probe = match platform { Platform::Twitch => TWITCH_LOGIN_PROBE, Platform::Kick => KICK_LOGIN_PROBE };
            view.evaluate_javascript(probe, Some("pokehub-login-probe"), None, gtk::gio::Cancellable::NONE, move |value| {
                if let Ok(value) = value { marker_done.replace(serde_json::from_str(&value.to_str()).ok()); }
            });
            wait("marker probe", &|| marker_result.borrow().is_some());
            assert_eq!(marker_result.borrow().as_deref(), Some([true, true, true, true, true].as_slice()));
            let done = Rc::new(Cell::new(false));
            let result = Rc::new(Cell::new(false));
            let expected_page = Rc::downgrade(&page);
            let expected_window = window.downgrade();
            let expected_view = view.downgrade();
            let done2 = done.clone();
            let result2 = result.clone();
            view.evaluate_javascript("document.querySelector('[data-fixture-own-name]')?.textContent || ''", Some("pokehub-fixture-login"), None, gtk::gio::Cancellable::NONE, move |value| {
                if let (Some(page), Some(window), Some(view), Ok(value)) = (expected_page.upgrade(), expected_window.upgrade(), expected_view.upgrade(), value) {
                    result2.set(page.confirm_login_identity(1, platform, &window, &view, generation, &value.to_str()));
                }
                done2.set(true);
            });
            wait("fixture signal", &|| done.get());
            assert!(result.get(), "valid synthetic signal must close the owned window");
            assert!(page.login_window.borrow().is_none());
            assert!(!window.is_visible());
            assert!(page.login_controls[platform.index()].has_css_class("connected"));
            assert_eq!(page.login_controls[platform.index()].tooltip_text().as_deref(), Some(format!("{} conectada como {fixture_name}", platform.title()).as_str()));
            assert!(!page.confirm_login_identity(1, platform, &window, &view, generation, fixture_name), "late result must not reuse a closed window");
        }
        page.select_account(2);
        assert!(!page.login_controls[0].has_css_class("connected"));
        assert!(!page.login_controls[1].has_css_class("connected"));
        let surface = gtk::Window::new();
        page.set_login_surface(&surface);
        page.login_controls[0].emit_clicked();
        let view_for = |window: &gtk::Window| {
            window.child().unwrap().first_child().unwrap().last_child().unwrap().downcast::<webkit6::WebView>().unwrap()
        };
        let old_view = view_for(&surface);
        assert!(page.is_current_login_view(&surface, &old_view));
        page.login_controls[0].emit_clicked();
        let view = view_for(&surface);
        let generation = page.login_generation.get();
        assert!(!page.is_current_login_view(&surface, &old_view));
        assert!(page.is_current_login_view(&surface, &view));
        view.load_uri("http://localhost/blocked-login-destination");
        let toast = surface.child().unwrap().last_child().unwrap();
        wait("login toast", &|| toast.is_visible() && toast.is_mapped());
        assert!(toast.has_css_class("hub-error-toast"));
        main.set_child(gtk::Widget::NONE);
        wait("unmapped", &|| !page.root.is_mapped());
        assert!(!surface.is_visible());
        assert!(page.login_window.borrow().is_none());
        assert_ne!(page.login_generation.get(), generation);
        assert!(!page.confirm_login_identity(2, Platform::Twitch, &surface, &view, generation, "viewer_one"));
        surface.close();
        main.close();
        drop(page);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires isolated GTK and WebKit"]
    fn selected_kick_chat_reflects_visible_own_points() {
        gtk::init().unwrap();
        let dir = std::env::temp_dir().join(format!("pokehub-kick-balance-{}", std::process::id()));
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        page.enable_media(&dir.join("automacao"));
        let window = gtk::Window::builder().default_width(1024).default_height(900).child(&page.root).build();
        window.present();
        let wait = |name: &str, ready: &dyn Fn() -> bool| {
            let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while !ready() && std::time::Instant::now() < end {
                while gtk::glib::MainContext::default().pending() { gtk::glib::MainContext::default().iteration(false); }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            assert!(ready(), "fixture timed out: {name}");
        };
        wait("mapped", &|| page.root.is_mapped());
        page.set_catalog(&[], &["https://kick.com/alpha".into(), "https://kick.com/beta".into()], true);
        page.tabs[2].emit_clicked();
        page.selection_buttons.borrow()[0].1.emit_clicked();
        let chat = page.media.borrow().as_ref().unwrap().1.chat.clone();
        chat.load_html("<title>kick</title><button data-testid='channel-points-button'><span data-testid='channel-points-value'>300</span></button><button>500</button>", Some("https://kick.com/popout/alpha/chat"));
        wait("Kick 300", &|| page.balance_rows.borrow()[0].0.text() == "300");
        chat.load_html("<title>nested</title><button data-testid='channel-points-button'><span data-testid='channel-points-value'><span style='display:none'>999</span><span>301</span></span></button>", Some("https://kick.com/popout/alpha/chat"));
        wait("Kick nested 301", &|| chat.title().as_deref() == Some("nested") && page.balance_rows.borrow()[0].0.text() == "301");

        assert!(unavailable_balance(&page.balance_rows.borrow()[1].0));
        chat.load_html("<title>zero</title><button data-testid='channel-points-button'><span data-testid='channel-points-value'>0</span></button><button>500</button>", Some("https://kick.com/popout/alpha/chat"));
        wait("Kick zero", &|| page.balance_rows.borrow()[0].0.tooltip_text().as_deref() == Some("Saldo: 0 pontos"));
        chat.load_html("<title>old</title><button data-testid='channel-points-button'><span data-testid='channel-points-value'>777</span></button>", Some("https://kick.com/popout/alpha/chat"));
        wait("old document", &|| chat.title().as_deref() == Some("old") && !chat.is_loading());
        page.chat_balance_test_hold.set(true);
        wait("old JS response", &|| page.chat_balance_test_delivery.borrow().is_some());
        assert_eq!(page.chat_balance_test_value.get(), Some(777));
        page.selected.borrow_mut().take();
        page.update_media(None, false);
        page.selection_buttons.borrow()[1].1.emit_clicked();
        assert_eq!(page.media.borrow().as_ref().unwrap().1.chat, chat);
        page.chat_balance_test_delivery.borrow_mut().take().unwrap()();
        assert!(page.balance_rows.borrow().iter().all(|(inline, _)| unavailable_balance(inline)), "stale Kick response must not reach beta");
        chat.load_html("<title>beta</title><button data-testid='channel-points-button'><span data-testid='channel-points-value'>55</span></button>", Some("https://kick.com/popout/beta/chat"));
        wait("Kick beta 55", &|| page.balance_rows.borrow()[1].0.text() == "55");
        chat.terminate_web_process();
        wait("chat hidden after renderer exit", &|| !chat.is_visible());
        assert!(unavailable_balance(&page.balance_rows.borrow()[1].0), "a failed chat cannot supply a current balance");
        chat.set_visible(true);
        chat.load_html("<title>missing</title><button data-testid='channel-points-button'>500</button>", Some("https://kick.com/popout/beta/chat"));
        wait("missing document", &|| chat.title().as_deref() == Some("missing") && !chat.is_loading());
        let quiet = |ms| {
            let loop_ = gtk::glib::MainLoop::new(None, false);
            let quit = loop_.clone();
            gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(ms), move || quit.quit()); loop_.run();
        };
        quiet(1300);
        assert!(unavailable_balance(&page.balance_rows.borrow()[1].0), "cost alone is not balance");
        for (title, value) in [
            ("abbreviation", "<span title='1200'>1.2K</span>"),
            ("conflict", "<span title='500'>300</span>"),
            ("duplicate titles", "<span title='300'>300</span><span title='300'></span>"),
            ("hidden number", "<span style='display:none'>300</span>"),
            ("independent numbers", "<span>300</span><span style='margin-left:2em'>500</span>"),
            ("direct and nested numbers", "300<span style='margin-left:2em'>500</span>"),
        ] {
            let body = format!("<title>{title}</title><button data-testid='channel-points-button'><span data-testid='channel-points-value'>{value}</span></button>");
            chat.load_html(&body, Some("https://kick.com/popout/beta/chat"));
            wait(title, &|| chat.title().as_deref() == Some(title) && !chat.is_loading());
            quiet(1250);
            assert!(unavailable_balance(&page.balance_rows.borrow()[1].0), "{title} must not supply a balance");
        }

        chat.load_html("<title>ambiguous</title><button data-testid='channel-points-button'><span data-testid='channel-points-value'>1</span></button><button data-testid='channel-points-button'><span data-testid='channel-points-value'>2</span></button>", Some("https://kick.com/popout/beta/chat"));
        wait("ambiguous document", &|| chat.title().as_deref() == Some("ambiguous") && !chat.is_loading());
        quiet(1300);
        assert!(unavailable_balance(&page.balance_rows.borrow()[1].0), "multiple buttons are ambiguous");
        chat.load_html("<title>foreign</title><button data-testid='channel-points-button'><span data-testid='channel-points-value'>888</span></button>", Some("https://kick.com/popout/alpha/chat"));
        wait("foreign document", &|| chat.title().as_deref() == Some("foreign") && !chat.is_loading());
        quiet(1300);
        assert!(unavailable_balance(&page.balance_rows.borrow()[1].0), "another channel URL must not supply beta");
        chat.load_html("<title>old account</title><button data-testid='channel-points-button'><span data-testid='channel-points-value'>444</span></button>", Some("https://kick.com/popout/beta/chat"));
        wait("old account document", &|| chat.title().as_deref() == Some("old account") && !chat.is_loading());
        page.chat_balance_test_hold.set(true);
        wait("old account response", &|| page.chat_balance_test_delivery.borrow().is_some());
        assert_eq!(page.chat_balance_test_value.get(), Some(444));
        page.select_account(2);
        page.chat_balance_test_delivery.borrow_mut().take().unwrap()();
        assert!(page.chat_balance.borrow().is_none(), "account switch clears balance");
        eprintln!("fixture Kick 300/0/beta 55; stale, absent, ambiguous, foreign and account switch rejected");
        window.close();
    }

    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires isolated GTK and WebKit"]
    fn history_revoked_after_inconclusive_current_chat() {
        gtk::init().unwrap();
        let dir = std::env::temp_dir().join(format!("pokehub-history-revoke-{}", std::process::id()));
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        page.enable_media(&dir.join("automacao"));
        page.fixture_auto_mark_confirmed(1);
        page.set_auto_scope(1, Some(("fixture", "session")));
        let window = gtk::Window::builder().default_width(1024).default_height(760).child(&page.root).build();
        window.present();
        let wait = |name: &str, ready: &dyn Fn() -> bool| {
            let end = std::time::Instant::now() + std::time::Duration::from_secs(7);
            while !ready() && std::time::Instant::now() < end {
                while gtk::glib::MainContext::default().pending() { gtk::glib::MainContext::default().iteration(false); }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            assert!(ready(), "fixture timed out: {name}");
        };
        wait("mapped", &|| page.root.is_mapped());
        page.set_catalog(&["https://www.twitch.tv/alpha".into(), "https://www.twitch.tv/beta".into()], &[], true);
        page.selection_buttons.borrow()[0].1.emit_clicked();
        let alpha = page.media.borrow().as_ref().unwrap().1.chat.clone();
        alpha.load_html("<title>alpha</title><div class='community-points-summary'><span data-test-selector='copo-balance-string'>300</span></div>", Some("https://www.twitch.tv/popout/alpha/chat"));
        wait("alpha 300", &|| page.balance_rows.borrow()[0].0.text() == "300");
        let old_revision = page.chat_balance_revision.get();
        let old_channel = page.selected.borrow().clone().unwrap();
        page.selection_buttons.borrow()[1].1.emit_clicked();
        assert_eq!(page.balance_rows.borrow()[0].0.text(), "300", "normal transition preserves previous sample");
        let beta = page.media.borrow().as_ref().unwrap().1.chat.clone();
        beta.load_html("<title>beta</title><div class='community-points-summary'><span data-test-selector='copo-balance-string'>0</span></div>", Some("https://www.twitch.tv/popout/beta/chat"));
        wait("beta 0", &|| page.balance_rows.borrow()[1].0.tooltip_text().as_deref() == Some("Saldo: 0 pontos"));
        assert_eq!(page.balance_rows.borrow()[0].0.text(), "300", "healthy B retains A");
        {
            use gtk::glib::translate::ToGlibPtr;
            let rows = page.balance_rows.borrow();
            let accessible: &gtk::Accessible = rows[0].0.upcast_ref();
            let ptr: *mut gtk::ffi::GtkAccessible = accessible.to_glib_none().0;
            let mismatch = unsafe { gtk::ffi::gtk_test_accessible_check_property(ptr, gtk::ffi::GTK_ACCESSIBLE_PROPERTY_LABEL,
                c"Último saldo observado: 300 pontos; pode ter mudado".as_ptr()) };
            assert!(mismatch.is_null(), "history accessible label");
            let selected = page.selection_buttons.borrow();
            for (index, value) in [(0, c"Último saldo observado: 300 pontos; pode ter mudado"), (1, c"Saldo: 0 pontos")] {
                let button: &gtk::Accessible = selected[index].1.upcast_ref();
                let error = unsafe { gtk::ffi::gtk_test_accessible_check_property(button.to_glib_none().0,
                    gtk::ffi::GTK_ACCESSIBLE_PROPERTY_DESCRIPTION, value.as_ptr()) };
                assert!(error.is_null(), "accessible channel balance {index}");
            }
            let wrong = unsafe { gtk::ffi::gtk_test_accessible_check_property(ptr, gtk::ffi::GTK_ACCESSIBLE_PROPERTY_LABEL,
                c"incorrect accessible label".as_ptr()) };
            assert!(!wrong.is_null(), "a11y test backend rejects an incorrect label");
            unsafe { gtk::glib::ffi::g_free(wrong.cast()); }
        }
        page.balance_history.borrow_mut().push((Channel::named(Platform::Kick, "other").unwrap(), 42, std::time::Instant::now()));
        page.apply_chat_balance(1, &old_channel, &alpha, old_revision, "https://www.twitch.tv/popout/alpha/chat", None);
        assert_eq!(page.balance_rows.borrow()[0].0.text(), "300", "stale inconclusive result must not revoke current history");
        beta.load_html("<title>unknown</title><p>saldo indisponível</p>", Some("https://www.twitch.tv/popout/beta/chat"));
        wait("unknown loaded", &|| beta.title().as_deref() == Some("unknown") && !beta.is_loading());
        assert_eq!(page.balance_rows.borrow()[0].0.text(), "300", "navigation alone is not logout");
        page.chat_balance_test_hold.set(true);
        wait("inconclusive result", &|| page.chat_balance_test_delivery.borrow().is_some());
        assert_eq!(page.chat_balance_test_value.get(), None, "real WebKit result is inconclusive");
        assert_eq!(page.balance_rows.borrow()[0].0.text(), "300", "pending result does not revoke early");
        page.chat_balance_test_delivery.borrow_mut().take().unwrap()();
        assert!(unavailable_balance(&page.balance_rows.borrow()[0].0), "uncertain Twitch session must revoke A history");
        assert!(unavailable_balance(&page.balance_rows.borrow()[1].0), "B is unavailable");
        assert_eq!(page.balance_rows.borrow()[0].0.tooltip_text().as_deref(), Some("Saldo indisponível"));
        assert!(page.balance_history.borrow().iter().all(|(channel, _, _)| channel.platform != Platform::Twitch));
        assert!(page.balance_history.borrow().iter().any(|(channel, value, _)| channel.platform == Platform::Kick && *value == 42), "other provider is preserved");
        {
            use gtk::glib::translate::ToGlibPtr;
            let rows = page.balance_rows.borrow();
            let accessible: &gtk::Accessible = rows[0].0.upcast_ref();
            let ptr: *mut gtk::ffi::GtkAccessible = accessible.to_glib_none().0;
            let mismatch = unsafe { gtk::ffi::gtk_test_accessible_check_property(ptr, gtk::ffi::GTK_ACCESSIBLE_PROPERTY_LABEL,
                c"Saldo indisponível".as_ptr()) };
            assert!(mismatch.is_null(), "revoked accessible label");
        }
        page.selection_buttons.borrow()[0].1.emit_clicked();
        let alpha_again = page.media.borrow().as_ref().unwrap().1.chat.clone();
        alpha_again.load_html("<title>alpha-again</title><div class='community-points-summary'><span data-test-selector='copo-balance-string'>300</span></div>", Some("https://www.twitch.tv/popout/alpha/chat"));
        wait("alpha again", &|| page.balance_rows.borrow()[0].0.text() == "300");
        page.selection_buttons.borrow()[1].1.emit_clicked();
        let beta_again = page.media.borrow().as_ref().unwrap().1.chat.clone();
        beta_again.load_html("<title>beta-again</title><div class='community-points-summary'><span data-test-selector='copo-balance-string'>0</span></div>", Some("https://www.twitch.tv/popout/beta/chat"));
        wait("beta again", &|| page.balance_rows.borrow()[1].0.tooltip_text().as_deref() == Some("Saldo: 0 pontos"));
        assert_eq!(page.balance_rows.borrow()[0].0.text(), "300");
        beta_again.terminate_web_process();
        wait("failed chat hidden", &|| !beta_again.is_visible());
        assert!(unavailable_balance(&page.balance_rows.borrow()[0].0), "failed current chat revokes platform history");
        assert!(page.balance_history.borrow().iter().any(|(channel, value, _)| channel.platform == Platform::Kick && *value == 42));
        eprintln!("HISTORY_REVOKE healthy_A=300 B=0 navigation=preserved pending=preserved uncertain=revoked A_and_B=unavailable other_provider=preserved gtk_a11y=checked process_failure=revoked");
        window.close();
        drop(page);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires isolated GTK and WebKit"]
    fn history_marks_previous_twitch_channel_and_expires() {
        gtk::init().unwrap();
        let css = gtk::CssProvider::new();
        css.load_from_data(STYLE);
        gtk::style_context_add_provider_for_display(&gtk::gdk::Display::default().unwrap(), &css,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
        let dir = std::env::temp_dir().join(format!("pokehub-history-{}", std::process::id()));
        let account = Rc::new(Cell::new(1));
        let page = build(account, Rc::new(|_, _, _| {}), None);
        page.enable_media(&dir.join("automacao"));
        page.fixture_auto_mark_confirmed(1);
        page.set_auto_scope(1, Some(("fixture-a", "session-a")));
        let window = gtk::Window::builder().default_width(1024).default_height(900).child(&page.root).build();
        window.present();
        let wait = |name: &str, ready: &dyn Fn() -> bool| {
            let end = std::time::Instant::now() + std::time::Duration::from_secs(7);
            while !ready() && std::time::Instant::now() < end {
                while gtk::glib::MainContext::default().pending() { gtk::glib::MainContext::default().iteration(false); }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            assert!(ready(), "fixture timed out: {name}");
        };
        wait("mapped", &|| page.root.is_mapped());
        let channels = ["https://www.twitch.tv/alpha".into(), "https://www.twitch.tv/beta".into()];
        page.set_catalog(&channels, &[], true);
        page.selection_buttons.borrow()[0].1.emit_clicked();
        let old = page.media.borrow().as_ref().unwrap().1.chat.clone();
        old.load_html("<div class='community-points-summary'><span data-test-selector='copo-balance-string'>300</span></div>", Some("https://www.twitch.tv/popout/alpha/chat"));
        wait("alpha", &|| page.balance_rows.borrow()[0].0.text() == "300");
        let old_rev = page.chat_balance_revision.get();
        let alpha = page.selected.borrow().clone().unwrap();
        page.selection_buttons.borrow()[1].1.emit_clicked();
        assert_eq!(page.balance_rows.borrow()[0].0.text(), "300");
        assert!(page.balance_rows.borrow()[0].0.tooltip_text().unwrap().contains("Último saldo observado"));
        let chat = page.media.borrow().as_ref().unwrap().1.chat.clone();
        assert_ne!(chat, old, "the normal selection disposes the old chat");
        page.apply_chat_balance(1, &alpha, &old, old_rev, "https://www.twitch.tv/popout/alpha/chat", Some(999));
        assert_eq!(page.balance_rows.borrow()[0].0.text(), "300", "late old callback cannot change history");
        chat.load_html("<div class='community-points-summary'><span data-test-selector='copo-balance-string'>0</span></div>", Some("https://www.twitch.tv/popout/beta/chat"));
        wait("beta zero", &|| page.balance_rows.borrow()[1].0.tooltip_text().as_deref() == Some("Saldo: 0 pontos"));
        if let Ok(path) = std::env::var("BALANCE_HISTORY_SCREENSHOT") {
            let quiet = gtk::glib::MainLoop::new(None, false);
            let quit = quiet.clone();
            gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(400), move || quit.quit());
            quiet.run();
            assert!(std::process::Command::new("/usr/bin/grim").arg(path).status().unwrap().success());
        }
        page.balance_history.borrow_mut().iter_mut().find(|(ch, _, _)| ch.name == "alpha").unwrap().2 = std::time::Instant::now() - std::time::Duration::from_secs(61);
        wait("expiry timer", &|| unavailable_balance(&page.balance_rows.borrow()[0].0));
        page.selection_buttons.borrow()[0].1.emit_clicked();
        assert!(unavailable_balance(&page.balance_rows.borrow()[0].0), "selected channel waits for a current reading");
        assert_eq!(page.balance_rows.borrow()[1].0.tooltip_text().as_deref(), Some("Último saldo observado: 0 pontos; pode ter mudado"));
        page.set_auto_scope(1, Some(("fixture-a", "session-b")));
        assert!(unavailable_balance(&page.balance_rows.borrow()[1].0), "game session change clears history");
        page.select_account(2);
        page.set_catalog(&channels, &[], true);
        assert!(page.balance_rows.borrow().iter().all(|(row, _)| unavailable_balance(row)), "history cannot cross accounts");
        eprintln!("BALANCE_HISTORY A=300 B=0 previous_marked expiry=timer late=rejected session_and_account=cleared");
        window.close();
        drop(page);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires isolated GTK and WebKit"]
    fn auto_balance_follows_verified_twitch_profile_across_game_documents() {
        use std::time::{Duration, Instant};
        gtk::init().unwrap();
        let _drain = DrainWebKit;
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        page.set_auto_scope(1, Some(("alpha", "session-a")));
        page.set_catalog(&["https://www.twitch.tv/alpha".into()], &[], true);
        let channel = Channel::named(Platform::Twitch, "alpha").unwrap();
        let url = channel.url();
        let session = webkit6::NetworkSession::new_ephemeral();
        let scope = AutoTwitchScope {
            account: 1, character: "alpha".into(), session: "session-a".into(),
            href: "https://pokeafk.io/".into(), token: "doc-a".into(),
        };
        page.media_sessions.borrow_mut()[0] = Some(session.clone());
        page.auto_twitch_scopes.borrow_mut()[0] = Some(scope.clone());
        page.publish_twitch_profile(1, &session, "Viewer_A");
        let owner = page.twitch_owner(1).unwrap();
        assert_eq!(owner.viewer, "viewer_a");
        assert!(page.twitch_profiles.borrow()[0].as_ref().unwrap().auto_until.is_none());
        assert!(page.twitch_owner(2).is_none());
        let original_deadline = Instant::now() + Duration::from_secs(5);
        page.twitch_profiles.borrow_mut()[0].as_mut().unwrap().auto_until = Some(original_deadline);
        page.publish_twitch_profile(1, &session, "viewer_a");
        assert_eq!(page.twitch_profiles.borrow()[0].as_ref().unwrap().auto_until, Some(original_deadline));
        assert_eq!(page.twitch_owner(1), Some(owner.clone()));
        assert!(page.auto_balance_script(1, &url).is_some());
        assert!(page.auto_balance_script(1, "https://www.twitch.tv/popout/alpha/chat?darkpopout").is_none());
        assert!(page.auto_balance_script(1, "https://www.twitch.tv/alpha?redirect=bad").is_none());
        assert!(page.auto_balance_script(1, "https://kick.com/alpha").is_none());
        assert!(page.auto_balance_script(1, "https://www.twitch.tv/popout/alpha/chat?redirect=bad").is_none());
        page.paint_auto_balance(1, &url, Some(300));
        assert_eq!(page.balance_rows.borrow()[0].0.text(), "300");
        page.paint_auto_balance(2, &url, Some(900));
        assert_eq!(page.balance_rows.borrow()[0].0.text(), "300");
        page.auto_twitch_scopes.borrow_mut()[0].as_mut().unwrap().token = "doc-b".into();
        assert_eq!(page.historical_balance(&channel), Some(300));
        page.publish_twitch_profile(1, &session, "viewer_b");
        assert_ne!(page.twitch_owner(1).unwrap().generation, owner.generation);
        assert!(page.twitch_profiles.borrow()[0].as_ref().unwrap().auto_until.is_none());
        assert_eq!(page.historical_balance(&channel), None);
        page.twitch_profiles.borrow_mut()[0].as_mut().unwrap().until = Instant::now() - Duration::from_secs(1);
        assert!(page.twitch_owner(1).is_none());
        page.paint_auto_balance(1, &url, None);
        assert!(unavailable_balance(&page.balance_rows.borrow()[0].0));
        page.paint_auto_balance(1, &url, Some(999));
        assert!(unavailable_balance(&page.balance_rows.borrow()[0].0));
    }

    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires isolated GTK and WebKit"]
    fn reused_chat_tracks_new_twitch_channel() {
        gtk::init().unwrap();
        let dir = std::env::temp_dir().join(format!("pokehub-rebind-{}", std::process::id()));
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        page.enable_media(&dir.join("automacao"));
        let window = gtk::Window::builder().default_width(1024).default_height(900).child(&page.root).build();
        window.present();
        let wait = |name: &str, ready: &dyn Fn() -> bool| {
            let end = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while !ready() && std::time::Instant::now() < end {
                while gtk::glib::MainContext::default().pending() { gtk::glib::MainContext::default().iteration(false); }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            assert!(ready(), "fixture timed out: {name}");
        };
        wait("mapped", &|| page.root.is_mapped());
        page.set_catalog(&["https://www.twitch.tv/alpha".into(), "https://www.twitch.tv/beta".into()], &["https://kick.com/kappa".into()], true);
        page.selection_buttons.borrow()[0].1.emit_clicked();
        let chat = page.media.borrow().as_ref().unwrap().1.chat.clone();
        chat.load_html("<title>alpha</title><div class='community-points-summary'><span data-test-selector='copo-balance-string'>300</span></div>", Some("https://www.twitch.tv/popout/alpha/chat"));
        wait("alpha 300", &|| page.balance_rows.borrow()[0].0.text() == "300");
        page.selected.borrow_mut().take();
        page.update_media(None, false);
        page.selection_buttons.borrow()[1].1.emit_clicked();
        assert_eq!(page.media.borrow().as_ref().unwrap().1.chat, chat, "same WebView");
        chat.load_html("<title>beta</title><div class='community-points-summary'><span data-test-selector='copo-balance-string'>700</span></div>", Some("https://www.twitch.tv/popout/beta/chat"));
        wait("beta document", &|| chat.title().as_deref() == Some("beta") && !chat.is_loading());
        wait("beta 700", &|| page.balance_rows.borrow()[1].0.text() == "700");
        assert!(unavailable_balance(&page.balance_rows.borrow()[0].0));
        let compact = page.balance_rows.borrow()[1].1.root.clone();
        let quiet = gtk::glib::MainLoop::new(None, false);
        let quit = quiet.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(1300), move || quit.quit()); quiet.run();
        assert_eq!(page.balance_rows.borrow()[1].1.root, compact, "unchanged sample must not rebuild the compact row");
        eprintln!("fixture A=300 B=700 same WebView; unchanged row preserved");
        chat.load_html("<title>late</title><div class='community-points-summary'><span data-test-selector='copo-balance-string'>777</span></div>", Some("https://www.twitch.tv/popout/beta/chat"));
        wait("late document", &|| chat.title().as_deref() == Some("late") && !chat.is_loading());
        page.chat_balance_test_hold.set(true);
        wait("actual JS response held", &|| page.chat_balance_test_delivery.borrow().is_some());
        assert_eq!(page.chat_balance_test_value.get(), Some(777), "must hold the real old WebKit response");
        page.selected.borrow_mut().take();
        page.update_media(None, false);
        page.tabs[2].emit_clicked();
        page.selection_buttons.borrow()[0].1.emit_clicked();
        let delayed = page.chat_balance_test_delivery.borrow_mut().take().unwrap();
        delayed();
        assert!(unavailable_balance(&page.balance_rows.borrow()[0].0), "old JS callback must not paint Kick");
        eprintln!("fixture old WebKit result 777 rejected after switching to Kick");
        assert_eq!(page.media.borrow().as_ref().unwrap().1.chat, chat, "Twitch to Kick must reuse the chat");
        chat.load_html("<title>kick</title><div class='community-points-summary'><span data-test-selector='copo-balance-string'>999</span></div>", Some("https://kick.com/popout/kappa/chat"));
        wait("Kick document", &|| chat.title().as_deref() == Some("kick") && !chat.is_loading());
        let quiet = gtk::glib::MainLoop::new(None, false);
        let quit = quiet.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(1300), move || quit.quit()); quiet.run();
        assert!(unavailable_balance(&page.balance_rows.borrow()[0].0));
        page.selected.borrow_mut().take();
        page.update_media(None, false);
        page.tabs[1].emit_clicked();
        page.selection_buttons.borrow()[0].1.emit_clicked();
        assert_eq!(page.media.borrow().as_ref().unwrap().1.chat, chat, "Kick to Twitch must reuse the chat");
        chat.load_html("<title>return</title><div class='community-points-summary'><span data-test-selector='copo-balance-string'>900</span></div>", Some("https://www.twitch.tv/popout/alpha/chat"));
        wait("return 900", &|| page.balance_rows.borrow()[0].0.text() == "900");
        eprintln!("fixture Twitch to Kick to Twitch=900 same WebView");
        page.select_account(2);
        page.set_catalog(&["https://www.twitch.tv/alpha".into()], &["https://kick.com/kappa".into()], true);
        page.tabs[2].emit_clicked();
        page.selection_buttons.borrow()[0].1.emit_clicked();
        let first_kick = page.media.borrow().as_ref().unwrap().1.chat.clone();
        page.selected.borrow_mut().take();
        page.update_media(None, false);
        page.tabs[1].emit_clicked();
        page.selection_buttons.borrow()[0].1.emit_clicked();
        assert_eq!(page.media.borrow().as_ref().unwrap().1.chat, first_kick, "initial Kick to Twitch must reuse the chat");
        first_kick.load_html("<title>new account</title><div class='community-points-summary'><span data-test-selector='copo-balance-string'>500</span></div>", Some("https://www.twitch.tv/popout/alpha/chat"));
        wait("initial Kick to Twitch 500", &|| page.balance_rows.borrow()[0].0.text() == "500");
        eprintln!("fixture initial Kick to Twitch=500 same WebView and new account");
        window.close();
    }

    #[cfg(feature = "lives-media")]
    #[test]
    fn chat_balance_parser_rejects_ambiguous_or_abbreviated_values() {
        for (raw, expected) in [("0", Some(0)), ("300", Some(300)), ("1.234", Some(1234)), ("1,234", Some(1234)),
            ("1.2k", None), ("1,2 mil", None), ("1,23", None), ("1.234,00", None), ("300 pts", None), ("", None),
            ("18446744073709551616", None)] { assert_eq!(parse_chat_balance(raw), expected, "{raw}"); }
    }

    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    #[test]
    fn site_check_records_only_fixed_messages() {
        let dir = std::env::temp_dir().join(format!("pokehub-site-check-{}", std::process::id()));
        crate::private_dir(&dir).unwrap();
        let seen = RefCell::new(std::collections::BTreeSet::new());
        for value in ["fixture-private", "#twitch_hidden", "#detected", "#twitch_hidden", "#bad-private"] {
            record_site_check(Some(&dir), &seen, "lives.saldo.sinal", value);
        }
        let entries = crate::chrome_activity::recent(&dir).unwrap();
        assert_eq!(entries.len(), 2);
        assert!(entries.iter().all(|entry| entry.account.is_none() && !entry.message.contains("private")));
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    #[test]
    #[ignore = "requires isolated GTK and WebKit"]
    fn balance_follows_the_chat_published_in_lives() {
        gtk::init().unwrap();
        let dir = std::env::temp_dir().join("pokehub-visible-chat");
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        page.enable_media(&dir.join("automacao"));
        let window = gtk::Window::builder().default_width(1440).default_height(900).child(&page.root).build();
        assert!(page.channel_pilot_surface.parent().is_some(), "enable the Twitch preview in the private runner");
        window.present();
        fixture_wait("Lives mapped", &|| page.root.is_mapped());
        page.set_catalog(&["https://www.twitch.tv/alpha".into()], &[], true);
        let channel = Channel::named(Platform::Twitch, "alpha").unwrap();
        let (player, popout) = fixture_attach_media(&page, &channel);
        let session = popout.network_session().unwrap();
        const POPOUT: &str = "https://www.twitch.tv/popout/alpha/chat";
        let balance_html = |value| format!("<div class='community-points-summary'><span data-test-selector='copo-balance-string'>{value}</span></div>");
        popout.load_html(&balance_html(0), Some(POPOUT));
        fixture_wait("anonymous popout loaded", &|| popout.uri().as_deref() == Some(POPOUT) && !popout.is_loading());
        fixture_quiet(1200);
        assert!(unavailable_balance(&page.balance_rows.borrow()[0].0));
        page.fixture_auto_mark_confirmed(1);
        popout.load_html(&balance_html(300), Some(POPOUT));
        fixture_wait("popout balance", &|| page.balance_rows.borrow()[0].0.text() == "300");
        page.fixture_hold_chat_balance();
        fixture_wait("popout response retained", &|| page.fixture_held_chat_balance() == Some(300));

        // Publish a fixture document through the same owner and balance reader as a selected native channel.
        let native = Media::new_view(&session);
        let (rects, x, y) = page.channel_pilot_rects().unwrap();
        native.set_size_request(rects[0], rects[1]);
        page.channel_pilot_surface.put(&native, x.into(), y.into());
        let url = channel.url();
        native.load_html(&format!("<div class='right-column'><div class='chat-shell'><div class='chat-room'>{}</div></div></div>", balance_html(650)), Some(&url));
        fixture_wait("native document", &|| native.uri().as_deref() == Some(&url) && !native.is_loading());
        let ticket = page.channel_pilot_ticket.get();
        let navigation = Rc::new(Cell::new(1));
        page.channel_pilot.replace(Some(ChannelPilot {
            account: 1, channel, session, view: native.clone(), ticket, rects,
            origin: (x,y), uri: url, navigation: navigation.clone(), accepted: Some(1), separate_chat: false,
        }));
        page.invalidate_chat_balance();
        player.set_visible(false);
        popout.set_visible(false);
        page.observe_chat_balance(&native, 1);
        page.fixture_deliver_chat_balance();
        assert!(unavailable_balance(&page.balance_rows.borrow()[0].0), "old popout reading cannot win");
        fixture_wait("visible native balance", &|| page.balance_rows.borrow()[0].0.text() == "650");
        popout.load_html(&balance_html(999), Some(POPOUT));
        fixture_wait("hidden popout updated", &|| !popout.is_loading());
        page.apply_chat_balance(1, page.selected.borrow().as_ref().unwrap(), &popout,
            page.chat_balance_revision.get(), POPOUT, Some(999));
        page.fixture_hold_chat_balance();
        native.evaluate_javascript("document.querySelector('[data-test-selector]').textContent = '700'; true",
            None, None, gtk::gio::Cancellable::NONE, |_| {});
        fixture_wait("native response retained", &|| page.fixture_held_chat_balance() == Some(700));
        assert_eq!(page.balance_rows.borrow()[0].0.text(), "650", "hidden document cannot overwrite or clear visible balance");
        navigation.set(2);
        page.fixture_deliver_chat_balance();
        assert_eq!(page.balance_rows.borrow()[0].0.text(), "650", "stale delivery cannot replace current value");
        page.cancel_channel_pilot();
        assert!(unavailable_balance(&page.balance_rows.borrow()[0].0));
        assert!(player.is_visible() && popout.is_visible());
        fixture_wait("fallback takes over", &|| page.balance_rows.borrow()[0].0.text() == "999");
        eprintln!("VISIBLE_BALANCE anonymous=unknown popout=300 channel=650 hidden_ignored=true fallback=999");
        window.close();
    }

    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    #[test]
    #[ignore = "requires isolated GTK and WebKit"]
    fn native_kick_balance_requires_current_confirmed_chat() {
        gtk::init().unwrap();
        let account = Rc::new(Cell::new(1));
        let page = build(account.clone(), Rc::new(|_, _, _| {}), None);
        let diagnostic_dir = std::env::temp_dir().join("pokehub-native-kick/automacao");
        page.enable_media(&diagnostic_dir);
        let diagnostic_count = |message: &str| {
            std::fs::read_to_string(diagnostic_dir.join("atividade/eventos.jsonl"))
                .unwrap_or_default().lines()
                .filter_map(|line| serde_json::from_str::<serde_json::Value>(line).ok())
                .filter(|event| event["event"] == "lives.saldo.sinal" && event["message"] == message)
                .count()
        };
        let window = gtk::Window::builder().default_width(1440).default_height(900).child(&page.root).build();
        window.present();
        fixture_wait("Lives mapped", &|| page.root.is_mapped());
        page.set_catalog(&[], &["https://kick.com/alpha".into()], true);
        page.tabs[2].emit_clicked();
        let channel = Channel::named(Platform::Kick, "alpha").unwrap();
        let (player, popout) = fixture_attach_media(&page, &channel);
        let session = popout.network_session().unwrap();
        const POPOUT: &str = "https://kick.com/popout/alpha/chat";
        let balance_html = |value| format!("<button data-testid='channel-points-button'><span data-testid='channel-points-value'>{value}</span></button>");
        popout.load_html(&balance_html(300), Some(POPOUT));
        fixture_wait("popout 300", &|| page.balance_rows.borrow()[0].0.text() == "300");

        let identity_html = "<header><button data-testid='dropdown-trigger' aria-controls='kick-menu' aria-expanded='false'>Conta</button></header><div role='menu' id='kick-menu' hidden><a href='/fixture_kick'>View your channel</a><button>Log out</button></div>";
        let login_identity_html = identity_html.replace("aria-expanded='false'", "aria-expanded='true'").replace(" hidden>", ">");
        let read_identity = |view: &webkit6::WebView| {
            let identity = Rc::new(RefCell::new(None::<String>));
            let delivered = identity.clone();
            view.evaluate_javascript(&crate::chrome_lives_media::login_identity_script(false), Some("pokehub-test"), None,
                gtk::gio::Cancellable::NONE, move |result| {
                    *delivered.borrow_mut() = result.ok().filter(|value| value.is_string()).map(|value| value.to_str().to_string());
                });
            fixture_wait("Kick login identity", &|| identity.borrow().is_some());
            identity.borrow().clone().unwrap()
        };
        let publish = |native: &webkit6::WebView| {
            let (rects, x, y) = page.channel_pilot_rects().unwrap();
            native.set_size_request(rects[0], rects[1]);
            page.channel_pilot_surface.put(native, x.into(), y.into());
            let url = channel.url();
            native.load_html(&format!("<title>native</title>{identity_html}{}<div id='channel-chatroom'>{}</div>", balance_html(999), balance_html(650)), Some(&url));
            fixture_wait("native document", &|| native.title().as_deref() == Some("native") && !native.is_loading());
            let ticket = page.channel_pilot_ticket.get();
            let navigation = Rc::new(Cell::new(1));
            page.channel_pilot.replace(Some(ChannelPilot {
                account: 1, channel: channel.clone(), session: session.clone(), view: native.clone(),
                ticket, rects, origin: (x,y), uri: url, navigation: navigation.clone(), accepted: Some(1), separate_chat: false,
            }));
            page.invalidate_chat_balance();
            player.set_visible(false);
            popout.set_visible(false);
            page.observe_chat_balance(native, 1);
            navigation
        };
        let anonymous = Media::new_view(&session);
        publish(&anonymous);
        fixture_quiet(1250);
        assert!(unavailable_balance(&page.balance_rows.borrow()[0].0), "unconfirmed native session must not publish balance");

        page.open_login(Platform::Kick);
        let login = page.login_window.borrow().as_ref().unwrap().clone();
        let view = login.child().unwrap().downcast::<webkit6::WebView>().unwrap();
        view.load_html(&format!("<title>Kick confirmation fixture</title>{login_identity_html}"), Some("https://kick.com/"));
        fixture_wait("Kick confirmation fixture", &|| view.is_mapped() && view.title().as_deref() == Some("Kick confirmation fixture") && !view.is_loading());
        let identity = read_identity(&view);
        assert_eq!(identity, "fixture_kick");
        assert!(page.confirm_login_identity(1, Platform::Kick, &login, &view, page.login_generation.get(), &identity));
        assert!(page.channel_pilot.borrow().is_none());

        // A fresh popout completes the existing recheck before the official page is selected.
        popout.load_html(&balance_html(310), Some(POPOUT));
        fixture_wait("fresh popout 310", &|| page.balance_rows.borrow()[0].0.text() == "310");
        let native = Media::new_view(&session);
        let navigation = publish(&native);
        fixture_quiet(1250);
        assert!(unavailable_balance(&page.balance_rows.borrow()[0].0), "a closed menu does not prove the owner or expose channel points");
        assert!(page.confirmed_kick_sessions.borrow()[0].as_ref().is_some_and(|(_, name)| name == "fixture_kick"),
            "missing menu evidence must preserve the confirmed login");
        assert!(page.login_window.borrow().is_none(), "checking the current chat must not reopen login");
        native.evaluate_javascript("document.querySelector('button[data-testid=dropdown-trigger]').setAttribute('aria-expanded', 'true'); document.querySelector('#kick-menu').hidden = false; true",
            None, None, gtk::gio::Cancellable::NONE, |_| {});
        fixture_wait("confirmed visible Kick balance", &|| page.balance_rows.borrow()[0].0.text() == "650");
        page.chat_balance_test_error.set(true);
        fixture_wait("Kick identity script failed", &|| unavailable_balance(&page.balance_rows.borrow()[0].0));
        assert_eq!(diagnostic_count("Controle sem indicação de menu aberto."), 1);
        assert_eq!(diagnostic_count("A leitura do documento não retornou texto."), 1);
        assert!(page.confirmed_kick_sessions.borrow()[0].as_ref().is_some_and(|(_, name)| name == "fixture_kick"),
            "a JavaScript read failure must clear the balance without dropping login confirmation");
        fixture_wait("same owner restores balance after JavaScript failure", &|| page.balance_rows.borrow()[0].0.text() == "650");

        page.apply_chat_balance(1, &channel, &popout, page.chat_balance_revision.get(), POPOUT, Some(999));
        assert_eq!(page.balance_rows.borrow()[0].0.text(), "650", "hidden popout cannot replace visible balance");
        page.fixture_hold_chat_balance();
        fixture_wait("native read held", &|| page.fixture_held_chat_balance() == Some(650));
        native.evaluate_javascript("document.querySelector('button[data-testid=dropdown-trigger]').setAttribute('aria-expanded', 'false'); document.querySelector('#kick-menu').hidden = true; true",
            None, None, gtk::gio::Cancellable::NONE, |_| {});
        fixture_wait("Kick identity became inconclusive", &|| unavailable_balance(&page.balance_rows.borrow()[0].0));
        assert!(page.confirmed_kick_sessions.borrow()[0].as_ref().is_some_and(|(_, name)| name == "fixture_kick"),
            "a collapsed menu clears the current balance without dropping login confirmation");
        page.fixture_deliver_chat_balance();
        assert!(unavailable_balance(&page.balance_rows.borrow()[0].0), "a held reading cannot survive inconclusive identity");
        native.evaluate_javascript("document.querySelector('button[data-testid=dropdown-trigger]').setAttribute('aria-expanded', 'true'); document.querySelector('#kick-menu').hidden = false; true",
            None, None, gtk::gio::Cancellable::NONE, |_| {});
        fixture_wait("same owner restores Kick balance", &|| page.balance_rows.borrow()[0].0.text() == "650");
        page.fixture_hold_chat_balance();
        fixture_wait("same-owner response retained", &|| page.fixture_held_chat_balance() == Some(650));
        native.evaluate_javascript("document.querySelector('#kick-menu a[href]').setAttribute('href', '/other_kick'); true",
            None, None, gtk::gio::Cancellable::NONE, |_| {});
        fixture_wait("different Kick owner revokes confirmation", &|| unavailable_balance(&page.balance_rows.borrow()[0].0)
            && page.confirmed_kick_sessions.borrow()[0].is_none());
        assert_eq!(diagnostic_count("A sessão Kick pertence a outro titular."), 1);
        page.fixture_deliver_chat_balance();
        assert!(unavailable_balance(&page.balance_rows.borrow()[0].0), "a held reading cannot publish after owner mismatch");
        native.evaluate_javascript("document.querySelector('#kick-menu a[href]').setAttribute('href', '/fixture_kick'); true",
            None, None, gtk::gio::Cancellable::NONE, |_| {});
        fixture_quiet(1250);
        assert!(unavailable_balance(&page.balance_rows.borrow()[0].0), "a matching identity cannot restore a revoked login without reauthorization");
        page.open_login(Platform::Kick);
        let reauth_login = page.login_window.borrow().as_ref().unwrap().clone();
        let reauth_view = reauth_login.child().unwrap().downcast::<webkit6::WebView>().unwrap();
        reauth_view.load_html(&format!("<title>Kick reauthorization fixture</title>{login_identity_html}"), Some("https://kick.com/"));
        fixture_wait("Kick reauthorization fixture", &|| reauth_view.is_mapped() && reauth_view.title().as_deref() == Some("Kick reauthorization fixture") && !reauth_view.is_loading());
        let identity = read_identity(&reauth_view);
        assert_eq!(identity, "fixture_kick");
        assert!(page.confirm_login_identity(1, Platform::Kick, &reauth_login, &reauth_view, page.login_generation.get(), &identity));
        popout.load_html(&balance_html(320), Some(POPOUT));
        fixture_wait("reauthorized popout recheck", &|| page.balance_rows.borrow()[0].0.text() == "320");
        let reauthorized = Media::new_view(&session);
        let reauth_navigation = publish(&reauthorized);
        fixture_quiet(1250);
        assert!(unavailable_balance(&page.balance_rows.borrow()[0].0), "reauthorization still requires a fresh same-owner proof in the current view");
        reauthorized.evaluate_javascript("document.querySelector('button[data-testid=dropdown-trigger]').setAttribute('aria-expanded', 'true'); document.querySelector('#kick-menu').hidden = false; true",
            None, None, gtk::gio::Cancellable::NONE, |_| {});
        fixture_wait("reauthorized Kick balance", &|| page.balance_rows.borrow()[0].0.text() == "650");
        reauth_navigation.set(2);
        navigation.set(2);
        page.cancel_channel_pilot();
        popout.load_html(&balance_html(980), Some(POPOUT));
        fixture_wait("fallback fresh 980", &|| page.balance_rows.borrow()[0].0.text() == "980");
        window.close();
    }

    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    #[test]
    #[ignore = "requires isolated GTK and WebKit"]
    fn anonymous_twitch_profile_revokes_points_until_new_confirmation() {
        gtk::init().unwrap();
        let css = gtk::CssProvider::new();
        css.load_from_data(STYLE);
        gtk::style_context_add_provider_for_display(
            &gtk::gdk::Display::default().unwrap(), &css, gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        let account_a = webkit6::NetworkSession::new_ephemeral();
        let account_b = webkit6::NetworkSession::new_ephemeral();
        page.fixture_account_session(1, account_a.clone());
        page.fixture_account_session(2, account_b.clone());
        page.confirmed_twitch_sessions.borrow_mut()[1] = Some(account_b.clone());
        let main = gtk::Window::builder().default_width(1440).default_height(900).child(&page.root).build();
        main.present();
        fixture_wait("Lives mapped", &|| page.root.is_mapped());

        fixture_confirm_twitch(&page, "fixture_viewer");
        assert_eq!(page.confirmed_twitch_sessions.borrow()[0], Some(account_a.clone()));
        let channel = Channel::named(Platform::Twitch, "alpha").unwrap();
        page.set_catalog(&[channel.url()], &[], true);
        let (player, chat) = fixture_attach_media(&page, &channel);
        let points = |value| format!("<div class='community-points-summary'><span data-test-selector='copo-balance-string'>{value}</span></div>");
        const CHAT: &str = "https://www.twitch.tv/popout/alpha/chat";
        chat.load_html(&points(310), Some(CHAT));
        fixture_wait("fresh chat after sign-in", &|| page.fixture_balance() == Some(310));
        let (rects, x, y) = page.channel_pilot_rects().unwrap();
        let native = Media::new_view(&account_a);
        native.set_size_request(rects[0], rects[1]);
        page.channel_pilot_surface.put(&native, x.into(), y.into());
        let uri = channel.url();
        native.load_html(&format!("<title>official fixture</title><div class='right-column'><div class='chat-shell'><div class='chat-room'>{}</div></div></div>", points(300)), Some(&uri));
        fixture_wait("official document ready", &|| native.title().as_deref() == Some("official fixture") && !native.is_loading());
        page.channel_pilot.replace(Some(ChannelPilot {
            account: 1, channel: channel.clone(), session: account_a.clone(), view: native.clone(),
            ticket: page.channel_pilot_ticket.get(), rects, origin: (x, y), uri, navigation: Rc::new(Cell::new(1)),
            accepted: Some(1), separate_chat: false,
        }));
        page.invalidate_chat_balance();
        player.set_visible(false);
        chat.set_visible(false);
        page.observe_chat_balance(&native, 1);
        fixture_wait("confirmed balance at start", &|| page.fixture_balance() == Some(300));
        page.fixture_hold_chat_balance();
        fixture_wait("balance held", &|| page.fixture_held_chat_balance() == Some(300));
        let kick = Channel::named(Platform::Kick, "kappa").unwrap();
        page.balance_history.borrow_mut().push((kick.clone(), 44, std::time::Instant::now()));
        page.confirmed_kick_sessions.borrow_mut()[0] = Some((account_a.clone(), "kick_fixture".into()));
        page.profile_recheck_fixture.borrow_mut()[0] = Some("<title>contradictory</title><h1>Profile Settings</h1><label>Username</label><header><button data-a-target='login-button'>Log In</button></header>".into());
        page.recheck_twitch_profile();
        fixture_wait("contradictory profile loaded", &|| page.profile_recheck.borrow().as_ref().is_some_and(|(_, _, _, view)| {
            view.title().as_deref() == Some("contradictory") && !view.is_loading()
        }));
        fixture_quiet(250);
        assert!(page.profile_recheck.borrow().is_some(), "login control alongside profile data is inconclusive");
        assert!(page.confirmed_twitch_chat_session(1, &chat));
        assert_eq!(page.fixture_balance(), Some(300));
        let observed = Rc::new(Cell::new(false));
        let view = page.profile_recheck.borrow().as_ref().unwrap().3.clone();
        view.evaluate_javascript("document.querySelector('h1').remove(); document.querySelector('label').remove(); true",
            None, None, gtk::gio::Cancellable::NONE, {
                let observed = observed.clone();
                move |result| observed.set(result.is_ok())
            });
        fixture_wait("anonymous refreshed profile confirmed", &|| observed.get() && page.profile_recheck.borrow().is_none());
        eprintln!("TWITCH_ANONYMOUS provider=anonymous same_session=true prior_balance=300");
        assert!(!page.confirmed_twitch_chat_session(1, &native), "anonymous profile must revoke the current Twitch confirmation");
        assert_eq!(page.confirmed_twitch_sessions.borrow()[1], Some(account_b));
        assert_eq!(page.confirmed_kick_sessions.borrow()[0], Some((account_a, "kick_fixture".into())));
        assert_eq!(page.fixture_balance(), None);
        page.fixture_deliver_chat_balance();
        assert_eq!(page.fixture_balance(), None, "response from before logout must stay revoked");
        native.evaluate_javascript("document.querySelector('[data-test-selector]').textContent = '999'; true",
            None, None, gtk::gio::Cancellable::NONE, |_| {});
        fixture_quiet(1200);
        assert!(page.published_channel() && native.parent().is_some(), "logout must preserve the official video document");
        assert_eq!(page.fixture_balance(), None, "native chat cannot publish while anonymous");
        page.cancel_channel_pilot();
        chat.load_html(&points(999), Some(CHAT));
        fixture_wait("unconfirmed popout loaded", &|| chat.uri().as_deref() == Some(CHAT) && !chat.is_loading());
        fixture_quiet(1200);
        assert_eq!(page.fixture_balance(), None, "a new chat document cannot reuse revoked confirmation");
        assert!(page.balance_history.borrow().iter().any(|(current, value, _)| current == &kick && *value == 44));

        page.select_account(2);
        page.select_account(1);
        assert!(page.profile_recheck.borrow().is_none());
        assert!(page.twitch_logged_out.get()[0], "switching accounts keeps explicit logout");
        page.set_catalog(&[channel.url()], &[], true);
        let (_, chat) = fixture_attach_media(&page, &channel);
        chat.load_html(&points(999), Some(CHAT));
        fixture_wait("return to revoked account", &|| chat.uri().as_deref() == Some(CHAT) && !chat.is_loading());
        fixture_quiet(1200);
        assert_eq!(page.fixture_balance(), None, "returning to the slot does not clear the logout");
        fixture_confirm_twitch(&page, "fixture_viewer");
        chat.load_html(&points(650), Some(CHAT));
        fixture_wait("fresh chat after explicit confirmation", &|| page.fixture_balance() == Some(650));
        eprintln!("TWITCH_ANONYMOUS old_result=discarded native_video=preserved kick=preserved other_account=preserved fresh_balance=650");
        main.close();
    }

    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires isolated GTK and WebKit"]
    fn selected_twitch_chat_reflects_only_its_channel_points() {
        gtk::init().unwrap();
        let css = gtk::CssProvider::new();
        css.load_from_data(STYLE);
        gtk::style_context_add_provider_for_display(&gtk::gdk::Display::default().unwrap(), &css,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
        let dir = std::env::temp_dir().join(format!("pokehub-balance-{}", std::process::id()));
        let account = Rc::new(Cell::new(1));
        let page = build(account.clone(), Rc::new(|_, _, _| {}), None);
        page.enable_media(&dir.join("automacao"));
        page.fixture_auto_mark_confirmed(1);
        let width: i32 = std::env::var("POKEHUB_BALANCE_WIDTH").unwrap_or_else(|_| "1440".into()).parse().unwrap();
        let window = gtk::Window::builder().default_width(width).default_height(900).child(&page.root).build();
        window.present();
        let wait = |ready: &dyn Fn() -> bool| {
            let end = std::time::Instant::now() + std::time::Duration::from_secs(6);
            while !ready() && std::time::Instant::now() < end {
                while gtk::glib::MainContext::default().pending() { gtk::glib::MainContext::default().iteration(false); }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            assert!(ready(), "balance fixture timed out");
        };
        wait(&|| page.root.is_mapped());
        wait(&|| page.root.width() == width);
        page.set_catalog(&["https://www.twitch.tv/alpha".into(), "https://www.twitch.tv/beta".into()], &[], true);
        let original_strip = page.balance_rows.borrow()[0].1.root.clone();
        page.selection_buttons.borrow()[0].1.emit_clicked();
        let chat = page.media.borrow().as_ref().unwrap().1.chat.clone();
        chat.load_html("<title>fixture</title><div class='community-points-summary'><span data-test-selector='bits-balance-string'>0</span><span data-test-selector='copo-balance-string'><span>300</span><span hidden>400</span></span></div><button>500</button>", Some("https://www.twitch.tv/popout/alpha/chat?darkpopout"));
        wait(&|| chat.title().as_deref() == Some("fixture") && !chat.is_loading());
        wait(&|| page.balance_rows.borrow()[0].0.text() == "300");
        assert_eq!(page.balance_rows.borrow()[0].0.text(), "300");
        page.chat_balance_test_hold.set(true);
        wait(&||page.chat_balance_test_delivery.borrow().is_some());
        assert_eq!(page.chat_balance_test_value.get(),Some(300));
        assert!(unavailable_balance(&page.balance_rows.borrow()[1].0));
        let (inline, compact) = page.balance_rows.borrow()[0].clone();
        assert_eq!(inline.is_visible(), width == 1440);
        assert_eq!(compact.root.is_visible(), width == 1024);
        let coin = inline.prev_sibling().expect("desktop balance has a coin before its value");
        assert!(coin.is::<gtk::DrawingArea>());
        assert_eq!(coin.is_visible(), width == 1440);
        let unknown = page.balance_rows.borrow()[1].0.clone();
        assert!(!unknown.prev_sibling().unwrap().is_visible(), "unknown has no coin");
        let capture = |state: &str| {
            if let Some(dir) = std::env::var_os("POKEHUB_LIVES_CAPTURE_DIR") {
                let paint = gtk::glib::MainLoop::new(None, false);
                let quit = paint.clone();
                gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(300), move || quit.quit());
                paint.run();
                let snapshot = gtk::Snapshot::new();
                window.snapshot_child(&page.root, &snapshot);
                window.renderer().unwrap().render_texture(&snapshot.to_node().unwrap(), None)
                    .save_to_png(std::path::Path::new(&dir).join(format!("coin-{width}-{state}.png"))).unwrap();
            }
        };
        let group = inline.parent().unwrap().parent().unwrap();
        if width == 1440 {
            let row = group.parent().unwrap();
            let bounds = group.compute_bounds(&row).unwrap();
            let actions = group.next_sibling().unwrap().compute_bounds(&row).unwrap();
            assert!(bounds.x() + bounds.width() <= actions.x(), "balance must not overlap actions");
        }
        capture("available-and-unknown");
        let before = if width == 1440 { group.compute_bounds(&page.list) } else { None };
        if width == 1440 {
            let before = before.unwrap();
            let unknown_group = unknown.parent().unwrap().parent().unwrap();
            let unknown_bounds = unknown_group.compute_bounds(&page.list).unwrap();
            assert_eq!((before.x(), before.width()), (unknown_bounds.x(), unknown_bounds.width()));
        }
        let compact_text = |strip: &gtk::Overlay| strip.last_child().unwrap().last_child().unwrap().last_child().unwrap().downcast::<gtk::Label>().unwrap().text();
        assert_eq!(compact.root, original_strip, "the selected row must survive the first balance");
        assert_eq!(compact_text(&compact.root), "300 pts");
        chat.load_html("<title>zero</title><div class='community-points-summary'><span data-test-selector='bits-balance-string'>300</span><span data-test-selector='copo-balance-string'>0</span></div>", Some("https://www.twitch.tv/popout/alpha/chat?darkpopout"));
        wait(&|| chat.title().as_deref() == Some("zero") && !chat.is_loading());
        wait(&|| page.balance_rows.borrow()[0].0.tooltip_text().as_deref() == Some("Saldo: 0 pontos"));
        assert_eq!(compact_text(&page.balance_rows.borrow()[0].1.root), "0 pts");
        assert_eq!(compact_text(&original_strip), "0 pts");
        assert_eq!(coin.is_visible(), width == 1440, "zero is a known balance");
        capture("zero");
        if width == 1440 {
            let after = group.compute_bounds(&page.list).unwrap();
            let before = before.unwrap();
            assert_eq!((before.x(), before.width()), (after.x(), after.width()), "zero does not move the balance column");
        }
        let old_revision = page.chat_balance_revision.get();
        let old_uri = chat.uri().unwrap();
        let alpha = Channel::named(Platform::Twitch, "alpha").unwrap();
        chat.load_html("<title>abbreviated</title><div class='community-points-summary'><span data-test-selector='bits-balance-string'>0</span><span data-test-selector='copo-balance-string'>1.2k</span></div><button>500</button>", Some("https://www.twitch.tv/popout/alpha/chat?darkpopout"));
        wait(&|| chat.title().as_deref() == Some("abbreviated") && !chat.is_loading());
        assert!(unavailable_balance(&page.balance_rows.borrow()[0].0));
        page.apply_chat_balance(1, &alpha, &chat, old_revision, &old_uri, Some(300));
        assert!(unavailable_balance(&page.balance_rows.borrow()[0].0), "old document callback must be rejected");
        let quiet = gtk::glib::MainLoop::new(None, false);
        let quit = quiet.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(1300), move || quit.quit()); quiet.run();
        assert!(unavailable_balance(&page.balance_rows.borrow()[0].0), "abbreviated value is unknown");
        assert_eq!(compact_text(&original_strip), "—");
        #[cfg(feature = "dev-logs")]
        wait(&|| crate::chrome_activity::recent(&dir.join("automacao")).unwrap_or_default()
            .iter().any(|entry| entry.message == "A Twitch abreviou o saldo neste canal."));
        chat.load_html("<title>missing</title><div class='community-points-summary'><span data-test-selector='bits-balance-string'>0</span><button>500</button></div>", Some("https://www.twitch.tv/popout/alpha/chat?darkpopout"));
        wait(&|| chat.title().as_deref() == Some("missing") && !chat.is_loading());
        let quiet = gtk::glib::MainLoop::new(None, false);
        let quit = quiet.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(1300), move || quit.quit()); quiet.run();
        assert!(unavailable_balance(&page.balance_rows.borrow()[0].0), "bits and reward costs are not balance");
        chat.load_html("<title>ambiguous</title><div class='community-points-summary'><span data-test-selector='copo-balance-string'>300</span><span data-test-selector='copo-balance-string'>0</span></div>", Some("https://www.twitch.tv/popout/alpha/chat?darkpopout"));
        wait(&|| chat.title().as_deref() == Some("ambiguous") && !chat.is_loading());
        let quiet = gtk::glib::MainLoop::new(None, false);
        let quit = quiet.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(1300), move || quit.quit()); quiet.run();
        assert!(unavailable_balance(&page.balance_rows.borrow()[0].0), "ambiguous counters are unknown");
        chat.load_html("<title>foreign</title><div class='community-points-summary'><span data-test-selector='copo-balance-string'>300</span></div>", Some("https://www.twitch.tv/popout/beta/chat"));
        wait(&|| chat.title().as_deref() == Some("foreign") && !chat.is_loading());
        let quiet = gtk::glib::MainLoop::new(None, false);
        let quit = quiet.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(1300), move || quit.quit()); quiet.run();
        assert!(unavailable_balance(&page.balance_rows.borrow()[0].0), "other channel URL cannot supply selected balance");
        page.selection_buttons.borrow()[1].1.emit_clicked();
        assert_eq!(page.selected.borrow().as_ref().unwrap().name, "beta");
        page.apply_chat_balance(1, &alpha, &chat, old_revision, &old_uri, Some(300));
        assert!(page.balance_rows.borrow().iter().all(|(inline, _)| unavailable_balance(inline)));
        page.select_account(2);
        page.apply_chat_balance(1, &alpha, &chat, old_revision, &old_uri, Some(300));
        assert!(page.chat_balance.borrow().is_none(), "late result from another account must be discarded");
        assert!(page.select_account(1));
        page.fixture_auto_mark_confirmed(1);
        page.set_catalog(&["https://www.twitch.tv/alpha".into(), "https://www.twitch.tv/beta".into()], &[], true);
        page.selection_buttons.borrow()[0].1.emit_clicked();
        let current=page.media.borrow().as_ref().unwrap().1.chat.clone();assert_ne!(current,chat);
        current.load_html("<title>returned zero</title><div class='community-points-summary'><span data-test-selector='copo-balance-string'>0</span></div>",Some("https://www.twitch.tv/popout/alpha/chat?darkpopout"));
        wait(&||current.title().as_deref()==Some("returned zero")&&!current.is_loading());
        let confirmed_zero = || page.balance_rows.borrow()[0].0.tooltip_text().as_deref() == Some("Saldo: 0 pontos");
        wait(&confirmed_zero);
        assert_eq!(page.fixture_balance(), Some(0));
        page.chat_balance_test_delivery.borrow_mut().take().unwrap()();
        assert_eq!(page.fixture_balance(), Some(0), "old delayed 300 must not replace zero after A-B-A");
        assert!(confirmed_zero());
        assert_eq!(page.balance_rows.borrow()[0].0.text(), "0");
        eprintln!("BALANCE_DEFAULT 300_then_zero=true old_document_rejected=true channel_and_account_changed=true delayed_300_after_A_B_A_rejected=true");
        window.close(); drop(page);
        let _ = std::fs::remove_dir_all(dir);
    }

    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires a GTK display"]
    fn login_buttons_open_fixed_official_urls_for_selected_account() {
        gtk::init().unwrap();
        let temp = std::env::temp_dir().join(format!("pokehub-owned-login-{}", std::process::id()));
        let account = Rc::new(Cell::new(1));
        let opened = Rc::new(RefCell::new(Vec::<(u8, String)>::new()));
        let calls = opened.clone();
        let page = build(account.clone(), Rc::new(move |seat, url, _| calls.borrow_mut().push((seat, url))), None);
        page.enable_media(&temp.join("automacao"));
        let main = gtk::Window::builder().default_width(1024).default_height(900).child(&page.root).build();
        main.present();
        let wait = |ready: &dyn Fn() -> bool| {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while !ready() && std::time::Instant::now() < deadline {
                while gtk::glib::MainContext::default().pending() { gtk::glib::MainContext::default().iteration(false); }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            assert!(ready());
        };
        wait(&|| page.root.is_mapped());
        page.login_controls[0].emit_clicked();
        assert!(opened.borrow().is_empty());
        let first = page.login_window.borrow().as_ref().unwrap().clone();
        let view = first.child().unwrap().downcast::<webkit6::WebView>().unwrap();
        assert_eq!(view.uri().as_deref(), Some("https://www.twitch.tv/login"));
        let session = view.network_session().unwrap();
        assert!(page.selected.borrow().is_none());
        page.set_catalog(&["https://www.twitch.tv/alpha".into()], &[], true);
        page.selection_buttons.borrow()[0].1.emit_clicked();
        let (player, chat) = { let slot = page.media.borrow(); let media = &slot.as_ref().unwrap().1; (media.player.clone(), media.chat.clone()) };
        assert_eq!(player.network_session().as_ref(), Some(&session));
        assert_eq!(chat.network_session().as_ref(), Some(&session));
        page.login_controls[1].emit_clicked();
        let second = page.login_window.borrow().as_ref().unwrap().clone();
        let second_view = second.child().unwrap().downcast::<webkit6::WebView>().unwrap();
        assert_eq!(second_view.uri().as_deref(), Some("https://kick.com/"));
        assert_eq!(second_view.network_session().as_ref(), Some(&session));
        assert!(!first.is_visible());
        assert_eq!(page.media.borrow().as_ref().unwrap().1.player, player);
        assert_eq!(page.media.borrow().as_ref().unwrap().1.chat, chat);
        second.close();
        assert!(page.login_window.borrow().is_none());
        assert!(!page.login_controls[0].has_css_class("connected"));
        assert!(!page.login_controls[1].has_css_class("connected"));
        account.set(2); page.login_controls[0].emit_clicked();
        assert!(page.login_window.borrow().is_none(), "stale account must not open a window");
        account.set(1); assert!(page.select_account(2));
        page.login_controls[1].emit_clicked();
        let other = page.login_window.borrow().as_ref().unwrap().clone();
        let other_session = other.child().unwrap().downcast::<webkit6::WebView>().unwrap().network_session().unwrap();
        assert_ne!(other_session, session, "different accounts must never share the session object");
        let late_error = gtk::glib::Error::new(webkit6::NetworkError::Transport, "fixture late failure");
        second_view.emit_by_name::<bool>("load-failed", &[&webkit6::LoadEvent::Started, &"https://kick.com/login", &late_error]);
        assert!(!page.error.root.is_visible(), "an old window must not report errors in the new account");
        assert_eq!(page.login_window.borrow().as_ref(), Some(&other));
        page.select_account(1);
        assert!(page.login_window.borrow().is_none(), "account change closes only its owned login");
        page.login_controls[0].emit_clicked();
        let returned = page.login_window.borrow().as_ref().unwrap().clone();
        let returned_view = returned.child().unwrap().downcast::<webkit6::WebView>().unwrap();
        assert_eq!(returned_view.network_session().as_ref(), Some(&session), "returning to A must reuse its session object");
        page.reset(1);
        assert!(page.login_window.borrow().is_none());
        page.login_controls[0].emit_clicked();
        let reopened = page.login_window.borrow().as_ref().unwrap().clone();
        let reopened_view = reopened.child().unwrap().downcast::<webkit6::WebView>().unwrap();
        assert_eq!(reopened_view.network_session().as_ref(), Some(&session), "a game reset must not create a second session for the same persistent profile");
        page.close_login();
        main.close();
        drop(page);
        let _ = std::fs::remove_dir_all(temp);
    }

    #[test]
    #[ignore = "requires an isolated GTK display"]
    fn f26_header_and_balances_for_capture() {
        gtk::init().unwrap();
        let css = gtk::CssProvider::new();
        css.load_from_data(STYLE);
        gtk::style_context_add_provider_for_display(&gtk::gdk::Display::default().unwrap(), &css,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        let twitch = ["https://www.twitch.tv/treinador_live".to_owned(), "https://www.twitch.tv/canal_parceiro".to_owned()];
        let kick = ["https://kick.com/rota-verde".into()];
        let viewers = BTreeMap::from([(twitch[0].clone(), 1_248), (twitch[1].clone(), 92)]);
        page.update_catalog(&twitch, &kick, &viewers, true);
        let width: i32 = std::env::var("POKEHUB_FIXTURE_WIDTH").unwrap().parse().unwrap();
        let window = gtk::Window::builder().default_width(width).default_height(900).child(&page.root).build();
        window.present();
        let paint = || {
            let loop_ = gtk::glib::MainLoop::new(None, false);
            let quit = loop_.clone();
            gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(300), move || quit.quit());
            loop_.run();
        };
        let capture = |state: &str| {
            if let Some(dir) = std::env::var_os("POKEHUB_LIVES_CAPTURE_DIR") {
                let snapshot = gtk::Snapshot::new();
                window.snapshot_child(&page.root, &snapshot);
                let node = snapshot.to_node().unwrap();
                window.renderer().unwrap().render_texture(&node, None)
                    .save_to_png(std::path::Path::new(&dir).join(format!("f26-{width}-{state}.png"))).unwrap();
            }
        };
        paint();
        assert_eq!(page.root.width(), width);
        let (inline, compact) = page.balance_rows.borrow()[0].clone();
        if width == 1024 { assert!(!inline.is_visible() && compact.root.is_visible()); }
        if width == 1440 {
            assert!(inline.is_visible() && !compact.root.is_visible());
            let rows = page.balance_rows.borrow();
            let column_x = |i: usize| rows[i].0.compute_bounds(&page.list).unwrap().x();
            assert_eq!(column_x(0), column_x(1), "balance column must align across audience sizes");
        }
        assert_eq!(page.auto_state.text(), "Desligado");
        let auto_width = page.auto.width();
        assert!(auto_width > 0);
        capture("disconnected-off");
        for (platform, button) in Platform::ALL.into_iter().zip(&page.login_controls) {
            let identity = if platform == Platform::Twitch { "treinador_com_nome_muito_longo" } else { "rota_verde" };
            show_login_identity(button, platform, Some(identity));
        }
        page.show_auto_preference(true);
        paint();
        assert_eq!(page.root.width(), width);
        assert_eq!(page.auto.width(), auto_width);
        assert_eq!(page.auto_state.text(), "Ligado");
        assert_eq!(page.login_controls[0].tooltip_text().as_deref(),
            Some("Twitch conectada como treinador_com_nome_muito_longo"));
        let twitch_content = page.login_controls[0].child().unwrap();
        let icon = twitch_content.first_child().unwrap();
        let name = icon.next_sibling().unwrap().downcast::<gtk::Label>().unwrap();
        let check = name.next_sibling().unwrap();
        assert!(name.layout().is_ellipsized());
        let name = name.compute_bounds(&twitch_content).unwrap();
        let check = check.compute_bounds(&twitch_content).unwrap();
        assert_eq!(check.x() - name.x() - name.width(), 8.0);
        capture("connected-on");
        window.close();
    }

    #[test]
    #[ignore = "requires a GTK display"]
    fn auto_choice_and_controls_are_isolated_per_account() {
        gtk::init().unwrap();
        let dir = std::env::temp_dir().join(format!("pokehub-auto-gtk-{}", std::process::id()));
        crate::private_dir(&dir).unwrap();
        for slot in [1, 2] {
            std::fs::write(
                dir.join(format!("conta-{slot}-status.json")),
                r#"{"connected":true,"character":"Treinador A","session":"session-a"}"#,
            ).unwrap();
        }
        let account = Rc::new(Cell::new(1));
        let page = build(account.clone(), Rc::new(|_, _, _| {}), Some(&dir));
        let twitch = vec!["https://www.twitch.tv/alpha".to_owned()];
        let kick = vec!["https://kick.com/beta".to_owned()];
        page.set_auto_scope(1, Some(("Treinador A", "session-a")));
        page.set_catalog(&twitch, &kick, true);
        assert!(!page.auto.is_active());
        assert!(page.selected.borrow().is_none());
        page.auto.set_active(true);
        assert_eq!(page.auto_state.text(), "Ligado");
        assert!(page.selected.borrow().is_none());
        page.refresh();
        assert!(page.selected.borrow().is_none());
        assert!(!page.select_account(1));
        assert!(page.auto.is_active());
        assert_eq!(page.catalog.borrow().len(), 2);
        assert!(page.select_account(2));
        assert_eq!(account.get(), 2);
        assert!(page.catalog.borrow().is_empty());
        assert!(!page.auto.is_active());
        assert!(!page.auto.is_sensitive());
        page.set_auto_scope(2, Some(("Treinador A", "session-a")));
        assert!(!page.auto.is_active());
        assert!(page.selected.borrow().is_none());
        page.set_catalog(&twitch, &kick, true);
        assert!(page.selected.borrow().is_none());
        assert!(page.select_account(1));
        page.set_auto_scope(1, Some(("Outro treinador", "session-a")));
        assert_eq!(page.auto.is_active(), cfg!(feature = "lives-media"));
        page.set_auto_scope(1, Some(("Treinador A", "session-a")));
        assert!(page.auto.is_active());
        let restarted = build(account, Rc::new(|_, _, _| {}), Some(&dir));
        restarted.set_auto_scope(1, Some(("Treinador A", "session-b")));
        assert!(restarted.auto.is_active(), "the preference survives runtime reconstruction");
        assert_eq!(restarted.auto_state.text(), "Ligado");
        assert!(restarted.selected.borrow().is_none());
        restarted.auto.set_active(false);
        #[cfg(feature = "lives-media")]
        {
            assert!(!restarted.twitch_auto_enabled(1), "slot preferences are independent of game sessions");
            restarted.set_auto_scope(1, None);
            assert!(restarted.auto.is_sensitive());
            restarted.auto.set_active(true);
            assert!(restarted.twitch_auto_enabled(1));
            assert!(!restarted.twitch_auto_enabled(2));
            assert!(!crate::chrome_restock::live_playback_preference(&dir, 1, "Treinador A"));
            let offline = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), Some(&dir));
            offline.set_auto_scope(1, None);
            assert!(offline.auto.is_active() && offline.auto.is_sensitive());
            assert!(offline.select_account(2));
            offline.set_auto_scope(2, None);
            assert!(!offline.auto.is_active() && offline.auto.is_sensitive());
        }
        #[cfg(not(feature = "lives-media"))]
        {
            assert!(restarted.auto.is_active(), "a stale session cannot overwrite the preference");
            restarted.reset(1);
            assert!(restarted.auto_scope.borrow().is_none(), "disconnect must drop the old session");
            assert!(!restarted.auto.is_sensitive());
            assert!(!restarted.auto.is_active());
            assert!(crate::chrome_restock::live_playback_preference(&dir, 1, "Treinador A"));
            restarted.set_auto_scope(1, Some(("Treinador A", "session-a")));
            assert!(restarted.auto.is_sensitive());
            assert!(restarted.auto.is_active());
            restarted.auto.set_active(false);
            assert!(!crate::chrome_restock::live_playback_preference(&dir, 1, "Treinador A"));
        }
        std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires a GTK display"]
    fn identity_reset_detaches_the_current_player_and_chat() {
        gtk::init().unwrap();
        let account = Rc::new(Cell::new(1));
        let page = build(account.clone(), Rc::new(|_, _, _| {}), None);
        let session = webkit6::NetworkSession::new_ephemeral();
        let media = Media::with_session(&session);
        let player = media.player.clone();
        let chat = media.chat.clone();
        page.player.root.add_overlay(&player);
        page.chat.root.add_overlay(&chat);
        page.media.replace(Some((1, media)));
        page.selected.replace(Some(Channel::named(Platform::Twitch, "alpha").unwrap()));
        page.loaded_channel.replace(Some(Channel::named(Platform::Twitch, "alpha").unwrap()));
        let prior_revision = page.video_recovery_revision.get();
        page.reset(1);
        assert!(page.media.borrow().is_none(), "identity change must discard both old views");
        assert!(player.parent().is_none() && chat.parent().is_none());
        assert!(page.selected.borrow().is_none());
        assert!(page.loaded_channel.borrow().is_none());
        assert_ne!(page.video_recovery_revision.get(), prior_revision, "late recovery must be cancelled");
        let old = Media::with_session(&session);
        let old_player = old.player.clone();
        page.player.root.add_overlay(&old.player);
        page.chat.root.add_overlay(&old.chat);
        page.media.replace(Some((1, old)));
        assert!(page.select_account(2));
        assert!(page.media.borrow().is_none() && old_player.parent().is_none());
        let other_session = webkit6::NetworkSession::new_ephemeral();
        let other = Media::with_session(&other_session);
        assert_ne!(other.player.network_session().unwrap(), session);
        page.media.replace(Some((2, other)));
        assert_eq!(page.media.borrow().as_ref().unwrap().0, 2);
    }

    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires a GTK display"]
    fn single_player_keeps_documents_between_pages_and_clears_at_account_switch() {
        gtk::init().unwrap();
        let temp = std::env::temp_dir().join(format!("pokehub-lives-auto-{}", std::process::id()));
        std::fs::create_dir_all(&temp).unwrap();
        let account = Rc::new(Cell::new(1));
        let page = build(account.clone(), Rc::new(|_, _, _| {}), None);
        let media = Media::new(&temp.join("automacao"), 1).unwrap();
        assert!(media.player.is_muted(), "the Lives video view must start muted");
        assert!(media.chat.is_muted());
        let proxy = webkit6::NetworkProxySettings::new(Some("http://127.0.0.1:9"), &[]);
        media.player.network_session().unwrap()
            .set_proxy_settings(webkit6::NetworkProxyMode::Custom, Some(&proxy));
        page.player.root.add_overlay(&media.player);
        page.chat.root.add_overlay(&media.chat);
        page.media.replace(Some((1, media)));
        let window = gtk::Window::builder().default_width(2048).default_height(1600)
            .child(&page.root).build();
        window.present();
        let paint = || {
            let loop_ = gtk::glib::MainLoop::new(None, false);
            let quit = loop_.clone();
            gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(250), move || quit.quit());
            loop_.run();
        };
        page.set_catalog(&["https://www.twitch.tv/alpha".into()], &["https://kick.com/beta".into()], true);
        page.selection_buttons.borrow()[0].1.emit_clicked();
        paint();
        page.show_selection(false);
        paint();
        assert_eq!(page.loaded_channel.borrow().as_ref().map(|c| c.name.as_str()), Some("alpha"));
        fn webviews(widget: &gtk::Widget) -> usize {
            let mut count = usize::from(widget.is::<webkit6::WebView>());
            let mut child = widget.first_child();
            while let Some(node) = child {
                count += webviews(&node);
                child = node.next_sibling();
            }
            count
        }
        assert_eq!(webviews(page.root.upcast_ref()), 2, "one video and one chat");
        page.selected.replace(Some(Channel::named(Platform::Kick, "beta").unwrap()));
        page.show_selection(false);
        assert_eq!(page.loaded_channel.borrow().as_ref().map(|c| c.name.as_str()), Some("beta"));
        assert_eq!(webviews(page.root.upcast_ref()), 2);
        let session = page.media.borrow();
        let (_, media) = session.as_ref().unwrap();
        assert!(media.player.is_muted());
        assert!(media.chat.is_muted());
        let player = media.player.clone();
        let chat = media.chat.clone();
        drop(session);
        player.load_html("<title>current video</title>", Some("http://localhost/"));
        chat.load_html("<title>current chat</title>", Some("http://localhost/"));
        for _ in 0..12 {
            paint();
            if player.title().as_deref() == Some("current video")
                && chat.title().as_deref() == Some("current chat")
            {
                break;
            }
        }
        assert_eq!(player.title().as_deref(), Some("current video"));
        assert_eq!(chat.title().as_deref(), Some("current chat"));
        let chat_uri = chat.uri();
        let video_uri = player.uri();
        let navigations = Rc::new(Cell::new(0));
        player.connect_load_changed({
            let navigations = navigations.clone();
            move |_, event| {
                if event == webkit6::LoadEvent::Started {
                    navigations.set(navigations.get() + 1);
                }
            }
        });
        page.video_toggle.emit_clicked();
        assert!(page.video_cover.is_visible());
        assert_eq!(player.uri(), video_uri, "hiding must keep the video document");
        assert!(player.is_mapped(), "hiding must leave the player mapped beneath the cover");
        assert!(!player.can_target());
        assert!(!player.can_focus());
        assert!(chat.is_visible());
        assert_eq!(chat.uri(), chat_uri);
        page.video_toggle.emit_clicked();
        assert!(!page.video_cover.is_visible());
        assert!(player.is_mapped());
        assert!(player.can_target());
        assert!(player.can_focus());
        assert_eq!(player.uri(), video_uri);
        assert_eq!(navigations.get(), 0, "hiding or showing must not start navigation");
        assert_eq!(chat.uri(), chat_uri);
        let stack = gtk::Stack::new();
        window.set_child(gtk::Widget::NONE);
        stack.add_named(&page.root, Some("lives"));
        stack.add_named(&gtk::Box::new(gtk::Orientation::Vertical, 0), Some("jogo"));
        window.set_child(Some(&stack));
        paint();
        stack.set_visible_child_name("jogo");
        paint();
        assert!(!page.root.is_mapped());
        let saved_navigations = navigations.get();
        page.set_catalog(&["https://www.twitch.tv/other".into()], &["https://kick.com/beta".into()], true);
        paint();
        assert_eq!(page.loaded_channel.borrow().as_ref().map(|c| c.name.as_str()), Some("beta"));
        assert_eq!(player.uri(), video_uri);
        assert_eq!(chat.uri(), chat_uri);
        assert_eq!(navigations.get(), saved_navigations);

        stack.set_visible_child_name("lives");
        paint();
        assert!(page.root.is_mapped());
        assert_eq!(navigations.get(), saved_navigations);
        assert_eq!(webviews(page.root.upcast_ref()), 2);
        stack.set_visible_child_name("jogo");
        assert!(page.select_account(2));
        assert!(!player.is_mapped());
        assert!(!chat.is_mapped());
        assert!(page.media.borrow().is_none());
        assert!(!page.auto.is_active());
        window.set_child(gtk::Widget::NONE);
        window.close();
        drop(page);
        std::fs::remove_dir_all(temp).unwrap();
    }

    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires a GTK display"]
    fn twitch_auto_recovery_keeps_player_and_chat() {
        use webkit6::prelude::*;
        gtk::init().unwrap();
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        #[cfg(feature = "dev-logs")]
        let diagnostic_dir = std::env::temp_dir().join(format!("pokehub-stage-test-{}",std::process::id()));
        #[cfg(feature = "dev-logs")]
        page.enable_media(&diagnostic_dir);
        let win = gtk::Window::builder().default_width(1600).default_height(1000).child(&page.root).build();
        win.present();
        let until = |ready: &dyn Fn() -> bool| {
            let deadline=std::time::Instant::now()+std::time::Duration::from_secs(12);
            while !ready() && std::time::Instant::now()<deadline {
                let ctx=gtk::glib::MainContext::default();
                while ctx.pending() {ctx.iteration(false);}
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            assert!(ready(), "fixture did not reach expected state");
        };
        until(&|| page.root.is_mapped());
        let listener=std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let child_origin=format!("http://{}",listener.local_addr().unwrap());
        let server=std::thread::spawn(move || {
            use std::io::{Read, Write};
            let (mut stream, _)=listener.accept().unwrap();
            let mut bytes=[0u8;4096]; let _=stream.read(&mut bytes);
            let body=r#"<video></video><script>addEventListener('message',e=>{if(e.data==='resume')setTimeout(()=>parent.postMessage('resumed-next','*'),100)})</script>"#;
            write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body).unwrap();
        });
        let session=webkit6::NetworkSession::new_ephemeral();
        let media=Media::with_session(&session);
        page.attach_video(&media.player,1);page.chat.root.add_overlay(&media.chat);
        let player=media.player.clone();let chat=media.chat.clone();page.media.replace(Some((1,media)));
        page.set_catalog(&["https://www.twitch.tv/alpha".into()],&[],true);
        page.selection_buttons.borrow()[0].1.emit_clicked();
        let original=crate::chrome_lives_media::TWITCH_MONITOR;
        let start=original.find("      try {\n        const list=document.querySelectorAll('video')").unwrap();
        let end=original[start..].find("      const sample=").unwrap()+start;
        // Fixture media samples model a progressing segment, then a stall with growing buffer.
        let test_metrics="      const v=document.querySelector('video');\n      if(video!==v){video=v;element=random();}\n      const n=window.__sample=(window.__sample||0)+1;\n      metrics=[Math.min(n,2),Math.min(n,2)*10,n,1];\n";
        let mut script=format!("{}{}{}",&original[..start],test_metrics,&original[end..]);
        script=script.replace("https://player.twitch.tv",&child_origin)
            .replace("setTimeout(issue,1000)","setTimeout(issue,150)")
            .replace("},2500)","},800)").replace(">=12000",">=1500");
        page.twitch_monitor.borrow().as_ref().unwrap().1.borrow_mut().set_test_script(script);
        let fixture=crate::chrome_lives_media::twitch_embed("alpha").replace(
            r#"<script src="https://player.twitch.tv/js/embed/v1.js"></script>"#,
            r#"<title>ready</title><script>
                const listeners = new Map(); let paused=false, pauses=0, plays=0;
                function emit(e) { listeners.get(e)?.(); }
                class Player {
                  constructor() {
                    const f=document.createElement('iframe');
                    f.src='__CHILD_URL__/child';
                    addEventListener('message',e=>{if(e.source===f.contentWindow && e.data==='resumed-next')document.title=`resumed-next:${pauses}:${plays}`});
                    document.getElementById('player').appendChild(f);
                    setTimeout(()=>{emit('ready');emit('playing')},0);
                  }
                  getChannel(){return 'alpha'} isPaused(){return paused}
                  addEventListener(e,cb){listeners.set(e,cb)}
                  pause(){pauses++;paused=true;document.title=`pause-wait:${pauses}:${plays}`;setTimeout(()=>emit('pause'),300)}
                  play(){plays++;paused=false;document.title=`pause:${pauses}:play:${plays}`;emit('playing');document.querySelector('iframe').contentWindow.postMessage('resume','*')}
                }
                Object.assign(Player,{READY:'ready',ONLINE:'online',OFFLINE:'offline',PAUSE:'pause',PLAYING:'playing',PLAYBACK_BLOCKED:'blocked'});
                window.Twitch={Player};
            </script>"#,
        );
        let fixture=fixture.replace("__CHILD_URL__",&child_origin);
        let origin=crate::chrome_lives_media::EMBED_ORIGIN;
        chat.load_html("<title>chat-stays</title>",Some(origin));
        player.load_html(&fixture,Some(origin));
        until(&|| player.title().as_deref() == Some("ready"));
        let observed = Rc::new(Cell::new(false));
        let done = observed.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_secs(4), move || done.set(true));
        until(&|| observed.get());
        assert_eq!(player.title().as_deref(), Some("ready"), "an unknown program phase cannot start recovery");
        assert!(page.pending_automatic_pause.borrow().is_none());
        let channel = page.selected.borrow().clone().unwrap();
        let state = page.twitch_monitor.borrow().as_ref().unwrap().1.clone();
        let claim = state.borrow_mut().test_claim();
        page.resume_video(&channel, Some((state, claim)));
        until(&|| player.title().as_deref()==Some("resumed-next:1:1"));
        eprintln!("fixture: first recovery completed without ONLINE");
        let check=Rc::new(Cell::new(None)); let result=check.clone();
        player.call_async_javascript_function("emit('offline'); emit('playing'); return window.twitchRecoveryEligible();",None,None,None,gtk::gio::Cancellable::NONE,move|v| result.set(Some(v.is_ok_and(|v|v.is_boolean() && v.to_boolean()))));
        until(&|| check.get().is_some());
        assert_eq!(check.get(),Some(false),"stale PLAYING must not override OFFLINE");
        let check=Rc::new(Cell::new(None)); let result=check.clone();
        player.call_async_javascript_function("emit('online'); return window.twitchRecoveryEligible();",None,None,None,gtk::gio::Cancellable::NONE,move|v| result.set(Some(v.is_ok_and(|v|v.is_boolean() && v.to_boolean()))));
        until(&|| check.get().is_some());
        assert_eq!(check.get(),Some(true),"ONLINE may restore eligibility");
        assert_eq!(page.media.borrow().as_ref().unwrap().1.player,player);
        assert_eq!(page.media.borrow().as_ref().unwrap().1.chat,chat);
        assert_eq!(chat.title().as_deref(),Some("chat-stays"));
        #[cfg(feature = "dev-logs")]
        {
            let contents=std::fs::read_to_string(diagnostic_dir.join("atividade/eventos.jsonl")).unwrap();
            let events: Vec<serde_json::Value>=contents.lines().map(|line|serde_json::from_str(line).unwrap()).collect();
            let messages: Vec<&str>=events.iter().filter(|e|e["event"]=="lives.video.monitor").map(|e|e["message"].as_str().unwrap()).collect();
            for stage in ["installed","top_ready","child_ready","frame_single","sample_authenticated","sample_active","progress_seen","stall_window","buffer_growing","stall_confirmed","program_phase_unknown","pause_sent","pause_confirmed","play_sent","play_event"] {
                assert_eq!(messages.iter().filter(|&&m|m==stage).count(),1,"stage {stage}");
            }
            assert!(!contents.contains("alpha") && !contents.contains("http"));
            assert!(events.iter().filter(|e|e["event"]=="lives.video.monitor").all(|e|e["account"].is_null()));
        }
        assert_eq!(player.uri().as_deref(),Some(origin));
        let channel=page.selected.borrow().clone().unwrap();
        let state=page.twitch_monitor.borrow().as_ref().unwrap().1.clone();
        let message=state.borrow_mut().test_claim();
        let old_generation=message.clone();
        page.resume_video(&channel,Some((state.clone(),message)));
        until(&|| player.title().as_deref()==Some("pause-wait:2:1"));
        eprintln!("fixture: second pause sent");
        player.evaluate_javascript("document.querySelector('iframe').src='http://127.0.0.1:9/new';",None,None,gtk::gio::Cancellable::NONE, |_| {});
        until(&|| !state.borrow().is_current_attempt(&old_generation));
        eprintln!("fixture: navigation revoked generation");
        let completed=Rc::new(Cell::new(false)); let done=completed.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(1000),move||done.set(true));
        until(&|| completed.get());
        assert_eq!(player.title().as_deref(),Some("pause-wait:2:1"),"late pause must not play the new frame");
        assert_eq!(page.media.borrow().as_ref().unwrap().1.chat,chat);
        server.join().unwrap();
        win.close();
        #[cfg(feature = "dev-logs")]
        std::fs::remove_dir_all(&diagnostic_dir).unwrap();
    }

    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires a GTK display"]
    fn twitch_auto_pause_hidden_and_unmapped_resumes_automatically() {
        use webkit6::prelude::*;
        gtk::init().unwrap();
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        let win = gtk::Window::builder().default_width(1600).default_height(1000).child(&page.root).build();
        win.present();
        let until = |ready: &dyn Fn() -> bool| {
            let deadline=std::time::Instant::now()+std::time::Duration::from_secs(12);
            while !ready() && std::time::Instant::now()<deadline {
                let ctx=gtk::glib::MainContext::default();
                while ctx.pending() {ctx.iteration(false);}
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            assert!(ready(), "fixture did not reach expected state");
        };
        until(&|| page.root.is_mapped());
        let listener=std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let child_origin=format!("http://{}",listener.local_addr().unwrap());
        let server=std::thread::spawn(move || {
            use std::io::{Read, Write};
            let (mut stream, _)=listener.accept().unwrap();
            let mut bytes=[0u8;4096]; let _=stream.read(&mut bytes);
            let body=r#"<video></video><script>addEventListener('message',e=>{if(e.data==='resume')setTimeout(()=>parent.postMessage('resumed-next','*'),100)})</script>"#;
            write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body).unwrap();
        });
        let session=webkit6::NetworkSession::new_ephemeral();
        let media=Media::with_session(&session);
        page.attach_video(&media.player,1);page.chat.root.add_overlay(&media.chat);
        let player=media.player.clone();let chat=media.chat.clone();page.media.replace(Some((1,media)));
        page.set_catalog(&["https://www.twitch.tv/alpha".into()],&[],true);
        page.selection_buttons.borrow()[0].1.emit_clicked();
        let original=crate::chrome_lives_media::TWITCH_MONITOR;
        let start=original.find("      try {\n        const list=document.querySelectorAll('video')").unwrap();
        let end=original[start..].find("      const sample=").unwrap()+start;
        // Fixture media samples model a progressing segment, then a stall with growing buffer.
        let test_metrics="      const v=document.querySelector('video');\n      if(video!==v){video=v;element=random();}\n      const n=window.__sample=(window.__sample||0)+1;\n      metrics=[Math.min(n,2),Math.min(n,2)*10,n,1];\n";
        let mut script=format!("{}{}{}",&original[..start],test_metrics,&original[end..]);
        script=script.replace("https://player.twitch.tv",&child_origin)
            .replace("setTimeout(issue,1000)","setTimeout(issue,150)")
            .replace("},2500)","},800)").replace(">=12000",">=1500");
        page.twitch_monitor.borrow().as_ref().unwrap().1.borrow_mut().set_test_script(script);
        let fixture=crate::chrome_lives_media::twitch_embed("alpha").replace(
            r#"<script src="https://player.twitch.tv/js/embed/v1.js"></script>"#,
            r#"<title>ready</title><script>
                const listeners = new Map(); let paused=false, pauses=0, plays=0;
                function emit(e) { listeners.get(e)?.(); }
                window.fixtureEmit=emit; window.fixtureManualPause=()=>{paused=true;emit("pause");document.title=`manual-paused:${pauses}:${plays}`};
                class Player {
                  constructor() {
                    const f=document.createElement('iframe');
                    f.src='__CHILD_URL__/child';
                    addEventListener('message',e=>{if(e.source===f.contentWindow && e.data==='resumed-next')document.title=`resumed-next:${pauses}:${plays}`});
                    document.getElementById('player').appendChild(f);
                    setTimeout(()=>{emit('ready');emit('online')},0);
                  }
                  getChannel(){return 'alpha'} isPaused(){return paused}
                  addEventListener(e,cb){listeners.set(e,cb)}
                  pause(){pauses++;paused=true;document.title=`pause-wait:${pauses}:${plays}`;setTimeout(()=>emit('pause'),300)}
                  play(){plays++;paused=false;document.title=`pause:${pauses}:play:${plays}`;emit('playing');document.querySelector('iframe').contentWindow.postMessage('resume','*')}
                }
                Object.assign(Player,{READY:'ready',ONLINE:'online',OFFLINE:'offline',PAUSE:'pause',PLAYING:'playing',PLAYBACK_BLOCKED:'blocked'});
                window.Twitch={Player};
            </script>"#,
        );
        let fixture=fixture.replace("__CHILD_URL__",&child_origin);
        let origin=crate::chrome_lives_media::EMBED_ORIGIN;
        chat.load_html("<title>chat-stays</title>",Some(origin));
        player.load_html(&fixture,Some(origin));
        until(&|| player.title().as_deref() == Some("ready"));
        let observed = Rc::new(Cell::new(false));
        let done = observed.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_secs(4), move || done.set(true));
        until(&|| observed.get());
        assert_eq!(player.title().as_deref(), Some("ready"), "an unknown program phase cannot start recovery");
        assert!(page.pending_automatic_pause.borrow().is_none());
        let channel = page.selected.borrow().clone().unwrap();
        let state = page.twitch_monitor.borrow().as_ref().unwrap().1.clone();
        let claim = state.borrow_mut().test_claim();
        page.resume_video(&channel, Some((state, claim)));
        until(&|| player.title().as_deref()==Some("resumed-next:1:1"));
        eprintln!("fixture: first recovery completed");
        assert_eq!(page.media.borrow().as_ref().unwrap().1.player,player);
        assert_eq!(page.media.borrow().as_ref().unwrap().1.chat,chat);
        assert_eq!(chat.title().as_deref(),Some("chat-stays"));
        assert_eq!(player.uri().as_deref(),Some(origin));
        let channel=page.selected.borrow().clone().unwrap();
        let state=page.twitch_monitor.borrow().as_ref().unwrap().1.clone();
        let claim=state.borrow_mut().test_claim();
        page.resume_video(&channel,Some((state.clone(),claim)));
        until(&|| player.title().as_deref()==Some("pause-wait:2:1"));
        page.set_video_hidden(true);
        let done=Rc::new(Cell::new(false)); let done2=done.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(1000),move||done2.set(true));
        until(&|| done.get());
        assert_eq!(player.title().as_deref(),Some("pause-wait:2:1"),"hide must not play");
        page.set_video_hidden(false);
        until(&|| player.title().as_deref()==Some("resumed-next:2:2"));
        eprintln!("PASS hidden after pause: automatic same-document resume");
        let claim=state.borrow_mut().test_claim();
        eprintln!("fixture: requesting third pause");
        page.resume_video(&channel,Some((state.clone(),claim)));
        until(&|| player.title().as_deref()==Some("pause-wait:3:2"));
        eprintln!("fixture: third pause observed");
        win.set_visible(false);
        let done=Rc::new(Cell::new(false)); let done2=done.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(1000),move||done2.set(true));
        until(&|| done.get());
        assert_eq!(player.title().as_deref(),Some("pause-wait:3:2"),"unmap must not play");
        win.present();
        until(&|| page.root.is_mapped());
        eprintln!("fixture: root remapped; waiting for player");
        until(&|| player.is_mapped());
        let visible=Rc::new(Cell::new(None)); let flag=visible.clone();
        player.call_async_javascript_function("return await new Promise(resolve => { if (!document.hidden) return resolve(true); document.addEventListener('visibilitychange', () => resolve(!document.hidden), {once:true}); setTimeout(() => resolve(false), 3000); });",None,None,None,gtk::gio::Cancellable::NONE,move|result| {flag.set(Some(result.is_ok_and(|v|v.is_boolean() && v.to_boolean())));});
        until(&|| visible.get().is_some());
        assert_eq!(visible.get(),Some(true),"WebKit visibility must be confirmed before manual click");
        eprintln!("fixture: WebKit visibility confirmed");
        until(&|| player.title().as_deref()==Some("resumed-next:3:3"));
        assert_eq!(page.media.borrow().as_ref().unwrap().1.chat,chat);
        eprintln!("PASS unmap after pause: automatic same-document resume; chat unchanged");
        let wait_short=|| { let done=Rc::new(Cell::new(false));let flag=done.clone();
            gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(700),move||flag.set(true));until(&||done.get()); };
        player.evaluate_javascript("window.fixtureManualPause()",None,None,gtk::gio::Cancellable::NONE, |_| {});
        until(&|| player.title().as_deref()==Some("manual-paused:3:3"));
        page.set_video_hidden(true); page.set_video_hidden(false); wait_short();
        assert_eq!(player.title().as_deref(),Some("manual-paused:3:3"),"manual pause must not resume");
        page.selection_buttons.borrow()[0].1.emit_clicked(); until(&|| player.title().as_deref()==Some("resumed-next:3:4"));
        let claim=state.borrow_mut().test_claim(); page.resume_video(&channel,Some((state.clone(),claim)));
        until(&|| player.title().as_deref()==Some("pause-wait:4:4")); page.set_video_hidden(true);
        player.evaluate_javascript("window.fixtureEmit('offline')",None,None,gtk::gio::Cancellable::NONE, |_| {});
        wait_short(); page.set_video_hidden(false); wait_short();
        assert_eq!(player.title().as_deref(),Some("pause-wait:4:4"),"offline must veto automatic play");
        player.evaluate_javascript("window.fixtureEmit('online')",None,None,gtk::gio::Cancellable::NONE, |_| {});
        page.selection_buttons.borrow()[0].1.emit_clicked(); until(&|| player.title().as_deref()==Some("resumed-next:4:5"));
        let claim=state.borrow_mut().test_claim(); page.resume_video(&channel,Some((state.clone(),claim)));
        until(&|| player.title().as_deref()==Some("pause-wait:5:5")); page.set_video_hidden(true);
        page.account.set(2); page.set_video_hidden(false);
        assert!(page.pending_automatic_pause.borrow().is_none(), "account mismatch revokes ownership");
        page.account.set(1); wait_short();
        assert_eq!(player.title().as_deref(),Some("pause-wait:5:5"),"account mismatch must veto automatic play");
        page.selection_buttons.borrow()[0].1.emit_clicked();
        until(&|| player.title().as_deref()==Some("resumed-next:5:6"));
        let claim=state.borrow_mut().test_claim(); page.resume_video(&channel,Some((state.clone(),claim)));
        until(&|| player.title().as_deref()==Some("pause-wait:6:6")); page.set_video_hidden(true);
        page.selected.replace(Channel::named(Platform::Twitch,"beta")); page.set_video_hidden(false); wait_short();
        assert_eq!(player.title().as_deref(),Some("pause-wait:6:6"),"channel mismatch must veto automatic play");
        page.selected.replace(Some(channel.clone())); page.selection_buttons.borrow()[0].1.emit_clicked();
        until(&|| player.title().as_deref()==Some("resumed-next:6:7"));
        let claim=state.borrow_mut().test_claim(); page.resume_video(&channel,Some((state.clone(),claim)));
        until(&|| player.title().as_deref()==Some("pause-wait:7:7")); page.set_video_hidden(true);
        page.set_video_hidden(false); page.selection_buttons.borrow()[0].1.emit_clicked();
        until(&|| player.title().as_deref()==Some("resumed-next:7:8")); wait_short();
        assert_eq!(player.title().as_deref(),Some("resumed-next:7:8"),"manual takeover must not duplicate play");
        let claim=state.borrow_mut().test_claim(); page.resume_video(&channel,Some((state.clone(),claim)));
        until(&|| player.title().as_deref()==Some("pause-wait:8:8")); page.set_video_hidden(true);
        let expiry_wait=gtk::glib::MainLoop::new(None, false); let quit=expiry_wait.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(34_300),move||quit.quit()); expiry_wait.run();
        page.set_video_hidden(false); wait_short();
        assert_eq!(player.title().as_deref(),Some("pause-wait:8:8"),"expired ownership must not play");
        assert!(page.pending_automatic_pause.borrow().is_none());
        page.selection_buttons.borrow()[0].1.emit_clicked(); until(&|| player.title().as_deref()==Some("resumed-next:8:9"));
        let claim=state.borrow_mut().test_claim(); page.resume_video(&channel,Some((state.clone(),claim)));
        until(&|| player.title().as_deref()==Some("pause-wait:9:9")); page.set_video_hidden(true);
        let original=page.media.borrow_mut().take().unwrap();
        let replacement=Media::with_session(&webkit6::NetworkSession::new_ephemeral());
        page.media.replace(Some((1,replacement))); page.set_video_hidden(false);
        assert!(page.pending_automatic_pause.borrow().is_none(), "different view revokes ownership");
        page.media.replace(Some(original)); wait_short();
        assert_eq!(player.title().as_deref(),Some("pause-wait:9:9"),"different view must veto play");
        page.selection_buttons.borrow()[0].1.emit_clicked(); until(&|| player.title().as_deref()==Some("resumed-next:9:10"));
        let claim=state.borrow_mut().test_claim(); page.resume_video(&channel,Some((state.clone(),claim)));
        until(&|| player.title().as_deref()==Some("pause-wait:10:10")); page.set_video_hidden(true);
        let navigation=state.borrow().navigation_generation();
        player.evaluate_javascript("document.querySelector('iframe').src='http://127.0.0.1:9/new'",None,None,gtk::gio::Cancellable::NONE, |_| {});
        until(&|| state.borrow().navigation_generation()!=navigation);
        page.set_video_hidden(false); wait_short();
        assert_eq!(player.title().as_deref(),Some("pause-wait:10:10"),"pending navigation must veto play");
        assert!(page.pending_automatic_pause.borrow().is_none());
        assert_eq!(page.media.borrow().as_ref().unwrap().1.chat,chat);
        eprintln!("PASS manual pause, offline, account, channel, view, navigation, takeover and expired ownership");
        eprintln!("cleanup: joining server"); server.join().unwrap();
        eprintln!("cleanup: closing window"); win.close();
        eprintln!("cleanup: done");
    }

    #[cfg(all(feature = "lives-media", feature = "dev-logs"))]
    #[test]
    #[ignore = "requires isolated GTK"]
    fn diagnostic_summary_obeys_current_player_scope() {
        use webkit6::prelude::*;
        gtk::init().unwrap();
        let page=build(Rc::new(Cell::new(1)),Rc::new(|_,_,_|{}),None);
        let win=gtk::Window::builder().default_width(1600).default_height(1000).child(&page.root).build();
        win.present();
        let until=|ready:&dyn Fn()->bool| {
            let end=std::time::Instant::now()+std::time::Duration::from_secs(8);
            while !ready() && std::time::Instant::now()<end {while gtk::glib::MainContext::default().pending(){gtk::glib::MainContext::default().iteration(false);}std::thread::sleep(std::time::Duration::from_millis(10));}
            assert!(ready(),"fixture did not reach expected state");
        };
        until(&||page.root.is_mapped());
        let session=webkit6::NetworkSession::new_ephemeral();
        let proxy=webkit6::NetworkProxySettings::new(Some("http://127.0.0.1:9"),&[]);
        session.set_proxy_settings(webkit6::NetworkProxyMode::Custom,Some(&proxy));
        let media=Media::with_session(&session);
        page.attach_video(&media.player,1);page.chat.root.add_overlay(&media.chat);
        let player=media.player.clone();let chat=media.chat.clone();page.media.replace(Some((1,media)));
        page.set_catalog(&["https://www.twitch.tv/alpha".into()],&[],true);
        page.selection_buttons.borrow()[0].1.emit_clicked();
        let origin=crate::chrome_lives_media::EMBED_ORIGIN;
        let fixture="<title>scope-fixture</title><script>window.pauseTwitchForRecovery=()=>{document.title='unexpected-recovery';return 'blocked'}</script>";
        player.load_html(fixture,Some(origin));chat.load_html("<title>chat-fixture</title>",Some(origin));
        until(&|| !player.is_loading() && !chat.is_loading() && player.title().as_deref()==Some("scope-fixture") && chat.title().as_deref()==Some("chat-fixture"));
        player.set_visible(true);chat.set_visible(true);
        until(&||player.is_mapped());
        let navigations=Rc::new(Cell::new(0));
        for view in [&player,&chat] {view.connect_load_changed({let navigations=navigations.clone();move|_,event|if event==webkit6::LoadEvent::Started{navigations.set(navigations.get()+1);}});}
        let dir=std::env::temp_dir().join(format!("pokehub-summary-scope-{}",std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();page.enable_media(&dir);
        let path=dir.join("atividade/eventos.jsonl");
        let records=|| -> Vec<serde_json::Value> {std::fs::read_to_string(&path).unwrap_or_default().lines().filter_map(|s|serde_json::from_str::<serde_json::Value>(s).ok()).filter(|v|v["event"]=="lives.video.monitor" && v["message"].as_str().is_some_and(|s|s.starts_with("window "))).collect()};
        let generation=|| -> u64 {page.twitch_monitor.borrow().as_ref().unwrap().1.borrow_mut().test_claim().split(':').next().unwrap().parse().unwrap()};
        let manager=player.user_content_manager().unwrap();
        let context=webkit6::javascriptcore::Context::new();
        let signal=|text:&str| {let value=webkit6::javascriptcore::Value::new_string(&context,Some(text));manager.emit_by_name_with_details::<()>("script-message-received",gtk::glib::Quark::from_str("pokehubStall"),&[&value]);};
        let summary=|generation:u64, window:u64, phase:&str| format!("{generation}:summary:{window}:{phase}:0:0:0:0:0:0:0:0:0:{}",if phase=="complete"{30}else{1});
        let current=generation();assert!(current>0);
        signal(&summary(current-1,1,"complete"));
        assert!(records().is_empty(),"stale generation must not log");
        page.account.set(2);signal(&summary(current,1,"complete"));page.account.set(1);
        assert!(records().is_empty(),"stale account must not log");
        let original=page.media.borrow_mut().take().unwrap();
        page.media.replace(Some((1,Media::with_session(&session))));
        signal(&summary(current,1,"complete"));
        page.media.replace(Some(original));
        assert!(records().is_empty(),"stale view must not log");
        let channel=page.selected.borrow().clone();page.selected.replace(Channel::named(Platform::Twitch,"beta"));
        signal(&summary(current,1,"complete"));page.selected.replace(channel);
        assert!(records().is_empty(),"stale generation, account, view and selection must not log");
        signal(&summary(current,1,"complete"));
        assert_eq!(records().len(),1,"current player must log after rejected summaries");
        assert!(records()[0]["account"].is_null());
        page.set_video_hidden(true);
        let hidden_generation=generation();
        signal(&summary(hidden_generation,1,"interrupted"));
        assert_eq!(records().len(),1,"hidden scope cannot claim an interrupted observation");
        page.set_video_hidden(false);
        let shown_generation=generation();assert_ne!(shown_generation,hidden_generation);
        let sent=Rc::new(Cell::new(false));let complete=sent.clone();
        let script=format!("window.webkit.messageHandlers.pokehubStall.postMessage('{}');return true;",summary(shown_generation,1,"complete"));
        player.call_async_javascript_function(&script,None,Some("pokehub-lives-v1"),None,gtk::gio::Cancellable::NONE,move|r|{assert!(r.is_ok());complete.set(true);});
        until(&||sent.get() && records().len()==2);
        let rows=records();
        let first=rows[0]["message"].as_str().unwrap();let second=rows[1]["message"].as_str().unwrap();
        let field=|message:&str, name:&str| message.split_whitespace().find(|s|s.starts_with(name)).unwrap().to_owned();
        assert_eq!(field(first,"run="),field(second,"run="));
        assert_eq!(field(first,"view="),field(second,"view="));
        assert!(second.contains(&format!("generation={shown_generation}")));
        assert!(rows[1]["account"].is_null());
        assert_eq!(page.media.borrow().as_ref().unwrap().1.player,player);
        assert_eq!(page.media.borrow().as_ref().unwrap().1.chat,chat);
        assert_eq!(player.network_session(),Some(session));
        assert_eq!(player.title().as_deref(),Some("scope-fixture"),"diagnostics must not request recovery");
        assert_eq!(chat.title().as_deref(),Some("chat-fixture"));
        assert_eq!(navigations.get(),0,"diagnostics must not navigate player or chat");
        eprintln!("PASS actual handler rejects stale generation/account/view/selection and hidden interruption; valid WebKit message logged after show");
        win.close();std::fs::remove_dir_all(dir).unwrap();
    }

    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires a GTK display"]
    fn twitch_manual_click_preserves_automatic_play_outcome() {
        use webkit6::prelude::*;
        gtk::init().unwrap();
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        let win = gtk::Window::builder().default_width(1600).default_height(1000).child(&page.root).build();
        win.present();
        let until = |ready: &dyn Fn() -> bool| {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(7);
            while !ready() && std::time::Instant::now() < deadline {
                while gtk::glib::MainContext::default().pending() { gtk::glib::MainContext::default().iteration(false); }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            assert!(ready(), "fixture did not reach expected state");
        };
        let wait = |ms| {
            let done = Rc::new(Cell::new(false)); let flag = done.clone();
            gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(ms), move || flag.set(true));
            until(&|| done.get());
        };
        until(&|| page.root.is_mapped());
        let session = webkit6::NetworkSession::new_ephemeral();
        let proxy = webkit6::NetworkProxySettings::new(Some("http://127.0.0.1:9"), &[]);
        session.set_proxy_settings(webkit6::NetworkProxyMode::Custom, Some(&proxy));
        let media = Media::with_session(&session);
        page.attach_video(&media.player, 1); page.chat.root.add_overlay(&media.chat);
        let player = media.player.clone(); let chat = media.chat.clone();
        page.media.replace(Some((1, media)));
        page.set_catalog(&["https://www.twitch.tv/alpha".into()], &[], true);
        let row = page.selection_buttons.borrow()[0].1.clone(); row.emit_clicked();
        let origin = crate::chrome_lives_media::EMBED_ORIGIN;
        chat.load_html("<title>chat-stays</title>", Some(origin));
        until(&|| !chat.is_loading() && chat.title().as_deref() == Some("chat-stays"));
        let starts = Rc::new(Cell::new(0));
        for view in [&player, &chat] {
            view.connect_load_changed({ let starts = starts.clone(); move |_, event| if event == webkit6::LoadEvent::Started { starts.set(starts.get() + 1); } });
        }
        let fixture = crate::chrome_lives_media::twitch_embed("alpha").replace(
            r#"<script src="https://player.twitch.tv/js/embed/v1.js"></script>"#,
            r#"<title>fixture</title><script>
                const listeners=new Map(); let paused=false, plays=0;
                window.fixtureEmit=e=>listeners.get(e)?.();
                class Player {
                    constructor(){setTimeout(()=>{fixtureEmit('ready');fixtureEmit('online');document.title='ready'},0)}
                    getChannel(){return 'alpha'} isPaused(){return paused}
                    addEventListener(e,cb){listeners.set(e,cb)}
                    pause(){paused=true;document.title='pause-sent';setTimeout(()=>fixtureEmit('pause'),300)}
                    play(){paused=false;plays++;document.title='play-sent:'+plays}
                }
                Object.assign(Player,{READY:'ready',ONLINE:'online',OFFLINE:'offline',PAUSE:'pause',PLAYING:'playing',PLAYBACK_BLOCKED:'blocked'});
                window.Twitch={Player};
            </script>"#);
        player.load_html(&fixture, Some(origin));
        until(&|| !player.is_loading() && player.title().as_deref() == Some("ready"));
        starts.set(0);
        let channel = page.selected.borrow().clone().unwrap();
        let monitor = page.twitch_monitor.borrow().as_ref().unwrap().1.clone();
        let claim = monitor.borrow_mut().test_claim();
        page.resume_video(&channel, Some((monitor, claim)));
        until(&|| player.title().as_deref() == Some("pause-sent"));
        page.video_resume.emit_clicked();
        until(&|| player.title().as_deref() == Some("play-sent:1"));
        player.evaluate_javascript("fixtureEmit('playing');document.title='takeover-complete'", None, None, gtk::gio::Cancellable::NONE, |_| {});
        until(&|| player.title().as_deref() == Some("takeover-complete"));
        wait(250);
        assert_eq!(player.title().as_deref(), Some("takeover-complete"), "takeover must not issue a second play");
        assert!(!page.error.root.is_visible());
        assert_eq!(starts.get(), 0, "manual takeover must not navigate");
        eprintln!("PASS manual takeover of automatic pause sends one play");
        #[cfg(feature = "dev-logs")]
        {
            let log_dir = std::env::temp_dir().join(format!("pokehub-pause-takeover-{}", std::process::id()));
            std::fs::create_dir_all(&log_dir).unwrap();
            page.media_dir.replace(Some(log_dir.clone()));
            let stalled = fixture.replace("setTimeout(()=>fixtureEmit('pause'),300)", "void 0");
            assert_ne!(stalled, fixture);
            player.load_html(&stalled, Some(origin));
            until(&|| !player.is_loading() && player.title().as_deref() == Some("ready"));
            starts.set(0);
            let monitor = page.twitch_monitor.borrow().as_ref().unwrap().1.clone();
            let claim = monitor.borrow_mut().test_claim();
            page.resume_video(&channel, Some((monitor, claim)));
            until(&|| player.title().as_deref() == Some("pause-sent"));
            page.video_resume.emit_clicked();
            until(&|| page.error.root.is_visible());
            wait(300);
            let log = std::fs::read_to_string(log_dir.join("atividade/eventos.jsonl")).unwrap();
            assert_eq!(log.lines().filter(|line| line.contains("Pausa sem confirmação.")).count(), 1,
                "only the owner of the pause must report its timeout");
            assert_eq!(player.title().as_deref(), Some("pause-sent"));
            assert_eq!(starts.get(), 0);
            assert_eq!(page.media.borrow().as_ref().unwrap().1.player, player);
            assert_eq!(page.media.borrow().as_ref().unwrap().1.chat, chat);
            assert_eq!(player.network_session(), Some(session.clone()));
            page.error.hide();
            player.load_html(&stalled, Some(origin));
            until(&|| !player.is_loading() && player.title().as_deref() == Some("ready"));
            starts.set(0);
            let monitor = page.twitch_monitor.borrow().as_ref().unwrap().1.clone();
            let claim = monitor.borrow_mut().test_claim();
            page.resume_video(&channel, Some((monitor, claim)));
            until(&|| page.error.root.is_visible());
            wait(300);
            let log = std::fs::read_to_string(log_dir.join("atividade/eventos.jsonl")).unwrap();
            assert_eq!(log.lines().filter(|line| line.contains("Pausa sem confirmação.")).count(), 2,
                "an unclaimed automatic pause must still report its own timeout");
            assert_eq!(starts.get(), 0);
            page.error.hide(); page.media_dir.borrow_mut().take();
            std::fs::remove_dir_all(log_dir).unwrap();
            eprintln!("PASS automatic pause takeover timeout reported once");
        }
        for (index, outcome) in ["success", "blocked", "timeout", "account", "document", "hidden"].iter().enumerate() {
            player.load_html(&fixture, Some(origin));
            until(&|| !player.is_loading() && player.title().as_deref() == Some("ready"));
            player.set_visible(true); chat.set_visible(true);
            player.evaluate_javascript("const original=window.playTwitchAfterRecoveryPause; window.playTwitchAfterRecoveryPause=async(...args)=>{const r=await original(...args);document.title='settled:'+r;return r}; document.title='wrapped'", None, None, gtk::gio::Cancellable::NONE, |_| {});
            until(&|| player.title().as_deref() == Some("wrapped"));
            starts.set(0);
            let channel = page.selected.borrow().clone().unwrap();
            let monitor = page.twitch_monitor.borrow().as_ref().unwrap().1.clone();
            let claim = monitor.borrow_mut().test_claim();
            page.resume_video(&channel, Some((monitor.clone(), claim.clone())));
            until(&|| player.title().as_deref() == Some("play-sent:1"));
            let revision = page.video_recovery_revision.get();
            if index % 2 == 0 { page.video_resume.emit_clicked(); } else { row.emit_clicked(); }
            wait(200);
            assert_eq!(page.video_recovery_revision.get(), revision, "{outcome}: busy click must preserve revision");
            assert!(monitor.borrow().is_current_attempt(&claim), "{outcome}: automatic ownership must remain current");
            assert!(!page.error.root.is_visible(), "{outcome}: busy is not a failure");
            match *outcome {
                "account" => page.account.set(2),
                "document" => { player.load_html("<title>new-document</title>", Some(origin)); },
                "hidden" => page.video_toggle.emit_clicked(),
                _ => {},
            }
            if *outcome != "timeout" && *outcome != "document" {
                let event = if *outcome == "success" { "playing" } else { "blocked" };
                player.evaluate_javascript(&format!("fixtureEmit('{event}')"), None, None, gtk::gio::Cancellable::NONE, |_| {});
                until(&|| player.title().as_deref().is_some_and(|title| title.starts_with("settled:")));
            } else if *outcome == "timeout" {
                until(&|| player.title().as_deref() == Some("settled:blocked"));
            } else { until(&|| player.title().as_deref() == Some("new-document")); }
            wait(250);
            match *outcome {
                "success" => { assert_eq!(player.title().as_deref(), Some("settled:requested")); assert!(!page.error.root.is_visible()); },
                "blocked" | "timeout" => { assert_eq!(player.title().as_deref(), Some("settled:blocked")); assert!(page.error.root.is_visible()); },
                _ => assert!(!page.error.root.is_visible(), "{outcome}: stale result must not display"),
            }
            if !matches!(*outcome, "account" | "document") { assert_eq!(starts.get(), 0, "{outcome}: no video or chat navigation"); }
            assert_eq!(page.media.borrow().as_ref().unwrap().1.player, player);
            assert_eq!(page.media.borrow().as_ref().unwrap().1.chat, chat);
            assert_eq!(player.network_session(), Some(session.clone()));
            page.error.hide(); page.account.set(1);
            if *outcome == "account" {
                page.loaded_channel.replace(Some(channel));
                chat.load_html("<title>chat-stays</title>", Some(origin));
                until(&|| !chat.is_loading() && chat.title().as_deref() == Some("chat-stays"));
            }
            if *outcome == "hidden" { page.video_toggle.emit_clicked(); }
            eprintln!("PASS automatic outcome after busy manual click: {outcome}");
        }
        win.close();
    }

    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires a GTK display"]
    fn twitch_recovery_resumes_only_the_current_video() {
        use webkit6::prelude::*;

        gtk::init().unwrap();
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        let win = gtk::Window::builder().default_width(1600).default_height(1000)
            .child(&page.root).build();
        win.present();
        let until = |ready: &dyn Fn() -> bool| {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(5);
            while !ready() && std::time::Instant::now() < deadline {
                let ctx = gtk::glib::MainContext::default();
                while ctx.pending() { ctx.iteration(false); }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            assert!(ready());
        };
        until(&|| page.root.is_mapped());
        let session = webkit6::NetworkSession::new_ephemeral();
        let proxy = webkit6::NetworkProxySettings::new(Some("http://127.0.0.1:9"), &[]);
        session.set_proxy_settings(webkit6::NetworkProxyMode::Custom, Some(&proxy));
        let media = Media::with_session(&session);
        page.attach_video(&media.player, 1);
        page.chat.root.add_overlay(&media.chat);
        let player = media.player.clone();
        let chat = media.chat.clone();
        page.media.replace(Some((1, media)));
        page.set_catalog(&["https://www.twitch.tv/alpha".into()], &[], true);
        let row = page.selection_buttons.borrow()[0].1.clone();
        let selected_at = std::time::Instant::now();
        row.emit_clicked();
        chat.load_html("<title>local chat</title>", Some(crate::chrome_lives_media::EMBED_ORIGIN));
        until(&|| !chat.is_loading() && chat.title().as_deref() == Some("local chat"));
        let chat_starts = Rc::new(Cell::new(0));
        chat.connect_load_changed({
            let starts = chat_starts.clone();
            move |_, event| if event == webkit6::LoadEvent::Started { starts.set(starts.get() + 1); }
        });
        let video_starts = Rc::new(Cell::new(0));
        player.connect_load_changed({
            let starts = video_starts.clone();
            move |_, event| if event == webkit6::LoadEvent::Started { starts.set(starts.get() + 1); }
        });
        let fixture = crate::chrome_lives_media::twitch_embed("alpha").replace(
            r#"<script src="https://player.twitch.tv/js/embed/v1.js"></script>"#,
            r#"<title>ready</title><script>
                const listeners = new Map();
                const state = { paused: false, pauses: 0, plays: 0 };
                function emit(event) { listeners.get(event)?.(); }
                class Player {
                    constructor() { setTimeout(() => emit("ready"), 0); }
                    getChannel() { return "alpha"; }
                    isPaused() { return state.paused; }
                    addEventListener(event, callback) { listeners.set(event, callback); }
                    pause() {
                        state.pauses += 1;
                        setTimeout(() => emit("pause"), 150);
                        setTimeout(() => { state.paused = true; }, 520);
                    }
                    play() {
                        state.paused = false;
                        state.plays += 1;
                        document.title = state.pauses + ":" + state.plays;
                        emit("playing");
                    }
                }
                Object.assign(Player, {
                    READY: "ready", PAUSE: "pause", PLAYING: "playing", PLAYBACK_BLOCKED: "blocked",
                });
                window.Twitch = {Player};
            </script>"#,
        );
        let origin = crate::chrome_lives_media::EMBED_ORIGIN;
        player.load_html(&fixture, Some(origin));
        until(&|| !player.is_loading() && player.title().as_deref() == Some("ready"));
        assert!(page.video_resume.is_visible() && page.video_resume.is_mapped());
        assert_eq!(page.video_resume.tooltip_text().as_deref(), Some("Tentar retomar vídeo"));
        let done = Rc::new(Cell::new(false));
        let complete = done.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(700), move || complete.set(true));
        until(&|| done.get());
        assert_eq!(player.title().as_deref(), Some("ready"), "recovery must wait for the timer");
        let fired = Rc::new(RefCell::new(Vec::new()));
        page.video_resume.connect_clicked({
            let fired = fired.clone();
            move |_| fired.borrow_mut().push(selected_at.elapsed())
        });
        let loop_ = gtk::glib::MainLoop::new(None, false);
        let quit = loop_.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_secs(62), move || quit.quit());
        loop_.run();
        let times = fired.borrow();
        assert_eq!(times.len(), 2, "selection must activate the resume button twice");
        assert!(times[0] >= std::time::Duration::from_secs(30));
        assert!(times[0] < std::time::Duration::from_secs(32));
        assert!(times[1] - times[0] >= std::time::Duration::from_millis(29_900));
        until(&|| player.title().as_deref() == Some("2:2"));
        page.cancel_selection_resume();
        assert!(page.selection_resume_timer.borrow().is_none());
        assert_eq!(page.media.borrow().as_ref().unwrap().1.chat, chat);
        assert_eq!(chat_starts.get(), 0);
        eprintln!("selection timer: recovered at {times:?}, chat preserved");
        drop(times);
        player.load_html(&fixture, Some(origin));
        until(&|| !player.is_loading() && player.title().as_deref() == Some("ready"));
        player.evaluate_javascript("document.title = state.pauses + ':' + state.plays", None, None, gtk::gio::Cancellable::NONE, |_| {});
        until(&|| player.title().as_deref() == Some("0:0"));
        page.video_resume.emit_clicked();
        until(&|| player.title().as_deref() == Some("1:1"));
        assert_eq!(page.media.borrow().as_ref().unwrap().1.player, player);
        assert_eq!(page.media.borrow().as_ref().unwrap().1.chat, chat);
        eprintln!("manual control: playing recovery passed");

        player.load_html(&fixture, Some(origin));
        until(&|| !player.is_loading() && player.title().as_deref() == Some("ready"));
        player.evaluate_javascript("state.paused = true; document.title = 'paused-ready'", None, None, gtk::gio::Cancellable::NONE, |_| {});
        until(&|| player.title().as_deref() == Some("paused-ready"));
        page.video_resume.emit_clicked();
        until(&|| player.title().as_deref() == Some("0:1"));
        eprintln!("manual control: paused recovery passed");

        let delayed_block = fixture.replace(
            "document.title = state.pauses + \":\" + state.plays;\n                        emit(\"playing\");",
            "document.title = 'play-sent'; setTimeout(() => { emit('blocked'); document.title = 'blocked-once'; }, 600);");
        assert_ne!(delayed_block, fixture);
        player.load_html(&delayed_block, Some(origin));
        until(&|| !player.is_loading() && player.title().as_deref() == Some("ready"));
        video_starts.set(0);
        let notices = Rc::new(Cell::new(0));
        page.error.root.connect_visible_notify({
            let notices = notices.clone();
            move |widget| if widget.is_visible() { notices.set(notices.get() + 1); }
        });
        page.video_resume.emit_clicked();
        until(&|| player.title().as_deref() == Some("play-sent"));
        row.emit_clicked();
        until(&|| player.title().as_deref() == Some("blocked-once"));
        until(&|| page.error.root.is_visible());
        assert_eq!(notices.get(), 1, "one refusal must produce one notice");
        assert_eq!(video_starts.get(), 0);
        player.evaluate_javascript("document.title = state.plays", None, None, gtk::gio::Cancellable::NONE, |_| {});
        until(&|| player.title().as_deref() == Some("1"));
        assert_eq!(page.media.borrow().as_ref().unwrap().1.player, player, "a late refusal must not reload");
        assert_eq!(page.media.borrow().as_ref().unwrap().1.chat, chat);
        page.error.hide();
        eprintln!("manual control: shared in-flight refusal reported");

        let rejected = fixture.replace("emit(\"playing\");", "emit(\"blocked\");");
        player.load_html(&rejected, Some(origin));
        until(&|| !player.is_loading() && player.title().as_deref() == Some("ready"));
        page.video_resume.emit_clicked();
        until(&|| player.title().as_deref() == Some("1:1"));
        until(&|| page.error.root.is_visible());
        let done = Rc::new(Cell::new(false));
        let complete = done.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(900), move || complete.set(true));
        until(&|| done.get());
        assert_eq!(page.media.borrow().as_ref().unwrap().1.player, player, "a refusal must not recreate the video");
        assert_eq!(page.media.borrow().as_ref().unwrap().1.chat, chat);
        page.error.hide();
        eprintln!("manual control: refusal passed");

        for scope in ["channel", "document"] {
            eprintln!("manual control: checking {scope}");
            player.load_html(&fixture, Some(origin));
            until(&|| !player.is_loading() && player.title().as_deref() == Some("ready"));
            eprintln!("manual control: {scope} fixture ready");
            page.video_resume.emit_clicked();
            match scope {
                "channel" => { page.selected.replace(Channel::named(Platform::Twitch, "other")); },
                _ => player.load_html("<title>new-document</title>", Some(origin)),
            }
            let done = Rc::new(Cell::new(false));
            let complete = done.clone();
            gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(900), move || complete.set(true));
            until(&|| done.get());
            eprintln!("manual control: {scope} callback elapsed, title {:?}, uri {:?}, loading {}, visible {}, parent {}", player.title(), player.uri(), player.is_loading(), player.is_visible(), player.parent().is_some());
            if scope == "document" {
                assert_eq!(player.title().as_deref(), Some("new-document"), "old request must not play a new document");
            } else {
                player.evaluate_javascript("document.title = state.pauses + ':' + state.plays", None, None, gtk::gio::Cancellable::NONE, |_| {});
                until(&|| player.title().as_deref().is_some_and(|title| title.ends_with(":0")));
            }
            assert_eq!(page.media.borrow().as_ref().unwrap().1.player, player);
            assert_eq!(page.media.borrow().as_ref().unwrap().1.chat, chat);
            page.account.set(1);
            page.selected.replace(Channel::named(Platform::Twitch, "alpha"));
        }

        player.load_html(&fixture, Some(origin));
        until(&|| !player.is_loading() && player.title().as_deref() == Some("ready"));
        page.video_resume.emit_clicked();
        page.video_toggle.emit_clicked();
        assert!(!page.video_resume.is_sensitive());
        assert!(!page.video_resume.grab_focus(), "hidden action must not accept focus");
        page.video_toggle.emit_clicked();
        assert!(page.video_resume.is_sensitive());
        assert!(page.video_resume.grab_focus(), "current shown action must accept focus");
        let done = Rc::new(Cell::new(false));
        let callback = done.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(900), move || callback.set(true));
        until(&|| done.get());
        assert_eq!(player.title().as_deref(), Some("ready"), "hiding cancels the pending play");
        // The interrupted in-page pause expires before the next explicit request.
        let cleanup = Rc::new(Cell::new(false));
        let done = cleanup.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(3900), move || done.set(true));
        until(&|| cleanup.get());
        page.video_resume.emit_clicked();
        until(&|| player.title().as_deref() == Some("1:1"));
        assert_eq!(page.media.borrow().as_ref().unwrap().1.chat, chat);

        let previous_revision = page.video_recovery_revision.get();
        let missing = crate::chrome_lives_media::twitch_embed("alpha").replace(
            r#"<script src="https://player.twitch.tv/js/embed/v1.js"></script>"#,
            "<title>unavailable</title>");
        player.load_html(&missing, Some(origin));
        until(&|| !player.is_loading() && player.title().as_deref() == Some("unavailable"));
        player.evaluate_javascript("document.title = document.querySelector('iframe') ? 'fallback-iframe' : 'missing-iframe'", None, None, gtk::gio::Cancellable::NONE, |_| {});
        until(&|| player.title().as_deref() == Some("fallback-iframe"));
        video_starts.set(0);
        assert_ne!(page.video_recovery_revision.get(), previous_revision,
            "a new document in the same WebView must invalidate stale recovery callbacks");
        page.video_resume.emit_clicked();
        until(&|| page.error.root.is_visible());
        assert_eq!(page.media.borrow().as_ref().unwrap().1.chat, chat);
        let replacement = page.media.borrow().as_ref().unwrap().1.player.clone();
        assert_eq!(replacement, player, "missing SDK must preserve the video");
        assert_eq!(replacement.network_session(), Some(session.clone()));
        let done = Rc::new(Cell::new(false));
        let complete = done.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(500), move || complete.set(true));
        until(&|| done.get());
        assert_eq!(page.media.borrow().as_ref().unwrap().1.player, replacement, "missing SDK must not reload");
        assert_eq!(video_starts.get(), 0);
        assert_eq!(chat_starts.get(), 0, "manual recovery must not navigate the chat");
        eprintln!("manual control: unavailable preserved player, session and chat");
        page.error.hide();

        let slow = fixture.replace("setTimeout(() => emit(\"ready\"), 0);", "");
        assert_ne!(slow, fixture);
        player.load_html(&slow, Some(origin));
        until(&|| !player.is_loading() && player.title().as_deref() == Some("ready"));
        let elapsed = Rc::new(Cell::new(false));
        let complete = elapsed.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(15_300), move || complete.set(true));
        while !elapsed.get() {
            let ctx = gtk::glib::MainContext::default();
            while ctx.pending() { ctx.iteration(false); }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        video_starts.set(0);
        page.video_resume.emit_clicked();
        until(&|| page.error.root.is_visible());
        assert_eq!(page.media.borrow().as_ref().unwrap().1.player, player, "slow readiness must not reload");
        assert_eq!(page.media.borrow().as_ref().unwrap().1.chat, chat);
        assert_eq!(player.network_session(), Some(session));
        assert_eq!(video_starts.get(), 0);
        assert_eq!(chat_starts.get(), 0);
        page.error.hide();
        eprintln!("manual control: SDK not ready after 15 seconds preserved player, session and chat");

        let account_fixture = fixture.replace("state.pauses += 1;", "state.pauses += 1; document.title = 'pause-sent';");
        replacement.load_html(&account_fixture, Some(origin));
        until(&|| !replacement.is_loading() && replacement.title().as_deref() == Some("ready"));
        let late_play = Rc::new(Cell::new(false));
        replacement.connect_title_notify({
            let late_play = late_play.clone();
            move |view| if view.title().as_deref() == Some("1:1") { late_play.set(true); }
        });
        page.video_resume.emit_clicked();
        until(&|| replacement.title().as_deref() == Some("pause-sent"));
        assert!(page.select_account(2));
        let done = Rc::new(Cell::new(false));
        let complete = done.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(900), move || complete.set(true));
        until(&|| done.get());
        assert!(!late_play.get(), "the prior account must not receive a late play");
        assert!(replacement.parent().is_none(), "account switch must detach its prior video");
        assert!(page.media.borrow().is_none());
        eprintln!("manual control: account switch cancelled late play");
        win.close();
    }

    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires a GTK display"]
    fn selection_resume_timer_is_cancelled_by_channel_and_account_changes() {
        gtk::init().unwrap();
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        page.set_catalog(
            &["https://www.twitch.tv/alpha".into(), "https://www.twitch.tv/beta".into()],
            &["https://kick.com/gamma".into()],
            true,
        );
        let select = |name: &str| {
            let button = page.selection_buttons.borrow().iter()
                .find(|(channel, _)| channel.name == name).unwrap().1.clone();
            button.emit_clicked();
        };
        select("alpha");
        let first = gtk::glib::MainContext::default()
            .find_source_by_id(page.selection_resume_timer.borrow().as_ref().unwrap())
            .unwrap();
        select("beta");
        assert!(first.is_destroyed());
        assert!(page.selection_resume_timer.borrow().is_some());
        page.tabs[Platform::Kick.index() + 1].emit_clicked();
        select("gamma");
        assert!(page.selection_resume_timer.borrow().is_none());
        page.tabs[Platform::Twitch.index() + 1].emit_clicked();
        select("alpha");
        assert!(page.selection_resume_timer.borrow().is_some());
        assert!(page.select_account(2));
        assert!(page.selection_resume_timer.borrow().is_none());
    }

    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires a GTK display"]
    fn changing_live_channel_discards_stale_views_and_keeps_the_account_session() {
        gtk::init().unwrap();
        let temp = std::env::temp_dir().join(format!("pokehub-lives-switch-{}", std::process::id()));
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        page.enable_media(&temp.join("automacao"));
        let window = gtk::Window::builder().default_width(1920).default_height(1080)
            .child(&page.root).build();
        window.present();
        let loop_ = gtk::glib::MainLoop::new(None, false);
        let quit = loop_.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(350), move || quit.quit());
        loop_.run();
        assert!(page.root.is_mapped());

        page.set_catalog(&["https://www.twitch.tv/alpha".into()], &["https://kick.com/beta".into()], true);
        page.selection_buttons.borrow()[0].1.emit_clicked();
        let (first_player, first_chat, session) = {
            let slot = page.media.borrow();
            let (_, media) = slot.as_ref().unwrap();
            (media.player.clone(), media.chat.clone(), media.player.network_session().unwrap())
        };
        page.selected.replace(Some(Channel::named(Platform::Kick, "beta").unwrap()));
        page.show_selection(true);
        let (player, chat) = {
            let media = page.media.borrow();
            let (_, media) = media.as_ref().unwrap();
            (media.player.clone(), media.chat.clone())
        };
        assert_ne!(player, first_player);
        assert_ne!(chat, first_chat);
        assert!(first_player.parent().is_none() && first_chat.parent().is_none());
        assert_eq!(player.network_session().unwrap(), session);
        assert_eq!(chat.network_session().unwrap(), session);
        assert!(player.is_muted() && chat.is_muted());

        page.show_selection(true);
        assert_eq!(page.media.borrow().as_ref().unwrap().1.player, player);
        page.set_video_hidden(true);
        page.tabs[2].emit_clicked();
        let current_channel_row = page.selection_buttons.borrow()[0].1.clone();
        current_channel_row.emit_clicked();
        let retried_player = page.media.borrow().as_ref().unwrap().1.player.clone();
        assert_ne!(retried_player, player);
        assert!(player.parent().is_none());
        assert_eq!(page.media.borrow().as_ref().unwrap().1.chat, chat);
        assert_eq!(retried_player.network_session().unwrap(), session);
        assert!(retried_player.is_muted());
        assert!(page.video_cover.is_visible() && !retried_player.can_target());

        page.selected.replace(Some(Channel::named(Platform::Twitch, "gamma").unwrap()));
        page.show_selection(true);
        let media = page.media.borrow();
        let (_, media) = media.as_ref().unwrap();
        assert_ne!(media.player, retried_player);
        assert_ne!(media.chat, chat);
        assert!(retried_player.parent().is_none() && chat.parent().is_none());
        assert_eq!(media.player.network_session().unwrap(), session);
        assert_eq!(page.loaded_channel.borrow().as_ref().unwrap().name, "gamma");
        window.close();
        std::fs::remove_dir_all(temp).unwrap();
    }

    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires a GTK display"]
    fn cancelled_media_loads_keep_the_current_view_available() {
        gtk::init().unwrap();
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        let view = Media::new_view(&webkit6::NetworkSession::new_ephemeral());
        page.attach_video(&view, 1);
        view.load_html("<title>fixture video</title>", Some("http://localhost/"));
        let loop_ = gtk::glib::MainLoop::new(None, false);
        let quit = loop_.clone();
        gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(400), move || quit.quit());
        loop_.run();
        let uri = view.uri().unwrap();
        assert_eq!(uri.as_str(), "http://localhost/");
        let cancelled = gtk::glib::Error::new(webkit6::NetworkError::Cancelled, "fixture cancellation");
        assert!(view.emit_by_name::<bool>("load-failed", &[&webkit6::LoadEvent::Started, &uri, &cancelled]));
        assert!(view.is_visible(), "a cancelled navigation must leave the view available");
        assert!(!page.error.root.is_visible());

        let failed = gtk::glib::Error::new(webkit6::NetworkError::Transport, "fixture transport failure");
        assert!(view.emit_by_name::<bool>("load-failed", &[&webkit6::LoadEvent::Committed, &uri, &failed]));
        assert!(!view.is_visible(), "a genuine load failure must mark the view unavailable");
    }

    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires a GTK display"]
    fn lives_video_can_recover_after_an_off_page_process_termination() {
        gtk::init().unwrap();
        let temp = std::env::temp_dir().join(format!("pokehub-lives-recover-{}", std::process::id()));
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        page.enable_media(&temp.join("automacao"));
        let stack = gtk::Stack::new();
        stack.add_named(&page.root, Some("lives"));
        stack.add_named(&gtk::Box::new(gtk::Orientation::Vertical, 0), Some("jogo"));
        let window = gtk::Window::builder().default_width(1920).default_height(1080)
            .child(&stack).build();
        window.present();
        let paint = || {
            let loop_ = gtk::glib::MainLoop::new(None, false);
            let quit = loop_.clone();
            gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(200), move || quit.quit());
            loop_.run();
        };
        paint();
        page.set_catalog(&["https://www.twitch.tv/alpha".into()], &[], true);
        page.selection_buttons.borrow()[0].1.emit_clicked();
        let slot = page.media.borrow();
        let (_, media) = slot.as_ref().unwrap();
        let player = media.player.clone();
        let chat = media.chat.clone();
        player.load_html("<title>fixture video</title>", Some("http://localhost/"));
        chat.load_html("<title>fixture chat</title>", Some("http://localhost/"));
        drop(slot);
        for _ in 0..12 {
            paint();
            if player.title().as_deref() == Some("fixture video") {
                break;
            }
        }
        assert_eq!(player.title().as_deref(), Some("fixture video"));
        stack.set_visible_child_name("jogo");
        paint();
        assert!(!player.is_mapped());
        let stopped = Rc::new(Cell::new(false));
        player.connect_web_process_terminated({
            let stopped = stopped.clone();
            move |_, _| stopped.set(true)
        });
        player.terminate_web_process();
        for _ in 0..12 {
            paint();
            if stopped.get() {
                break;
            }
        }
        assert!(stopped.get());
        assert!(!player.is_visible(), "a failed background view must be marked as unavailable");
        assert!(!page.error.root.is_visible());
        let restarting = Rc::new(Cell::new(false));
        player.connect_load_changed({
            let restarting = restarting.clone();
            move |_, event| {
                if event == webkit6::LoadEvent::Started {
                    restarting.set(true);
                }
            }
        });
        stack.set_visible_child_name("lives");
        for _ in 0..12 {
            paint();
            if restarting.get() {
                break;
            }
        }
        assert!(restarting.get(), "return to Lives must replace the failed document");
        assert!(player.is_visible());
        assert_eq!(chat.title().as_deref(), Some("fixture chat"));
        window.close();
        drop(player);
        drop(chat);
        drop(page);
        std::fs::remove_dir_all(temp).unwrap();
    }

    #[test]
    #[ignore = "requires a GTK display"]
    #[cfg(feature = "lives-media")]
    fn visible_video_retries_one_crash_without_reloading_chat() {
        gtk::init().unwrap();
        let temp = std::env::temp_dir().join(format!("pokehub-visible-crash-{}", std::process::id()));
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        page.enable_media(&temp.join("automacao"));
        let window = gtk::Window::builder().default_width(1920).default_height(1080)
            .child(&page.root).build();
        let wait = |ms| {
            let loop_ = gtk::glib::MainLoop::new(None, false);
            let quit = loop_.clone();
            gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(ms), move || quit.quit());
            loop_.run();
        };
        window.present();
        wait(200);
        page.set_catalog(&["https://www.twitch.tv/alpha".into()], &[], true);
        page.selection_buttons.borrow()[0].1.emit_clicked();
        let current_media = || {
            let media = page.media.borrow();
            let (_, media) = media.as_ref().unwrap();
            (media.player.clone(), media.chat.clone())
        };
        let (first, chat) = current_media();
        first.load_html("<title>fixture video</title>", Some("http://localhost/"));
        chat.load_html("<title>fixture chat</title>", Some("http://localhost/"));
        for _ in 0..12 {
            wait(200);
            if first.title().as_deref() == Some("fixture video")
                && chat.title().as_deref() == Some("fixture chat")
            {
                break;
            }
        }
        assert!(first.is_mapped());
        assert_eq!(first.title().as_deref(), Some("fixture video"));
        let crash = webkit6::WebProcessTerminationReason::Crashed;
        first.emit_by_name::<()>("web-process-terminated", &[&crash]);
        for _ in 0..12 {
            wait(200);
            if current_media().0 != first {
                break;
            }
        }
        let (replacement, same_chat) = current_media();
        assert_ne!(replacement, first, "the visible player must be replaced automatically");
        assert_eq!(same_chat, chat);
        assert_eq!(chat.title().as_deref(), Some("fixture chat"));
        assert_eq!(replacement.network_session(), first.network_session());
        assert!(replacement.is_muted());
        assert!(first.parent().is_none());
        replacement.load_html("<title>replacement</title>", Some("http://localhost/"));
        for _ in 0..12 {
            wait(200);
            if replacement.title().as_deref() == Some("replacement") {
                break;
            }
        }
        assert!(replacement.is_mapped());
        replacement.emit_by_name::<()>("web-process-terminated", &[&webkit6::WebProcessTerminationReason::TerminatedByApi]);
        assert!(!page.error.action_button().is_visible(), "an intentional API termination must not expose retry");
        replacement.set_visible(true);
        wait(200);
        replacement.emit_by_name::<()>("web-process-terminated", &[&crash]);
        wait(850);
        assert_eq!(current_media().0, replacement, "no retry loop after a second crash");
        assert!(!replacement.is_visible());
        assert!(page.error.root.is_visible());
        let retry = page.error.action_button();
        assert!(retry.is_visible());
        retry.emit_clicked();
        let (manual, same_chat) = current_media();
        assert_ne!(manual, replacement, "the user can retry after the capped crash attempt");
        assert_eq!(same_chat, chat);
        assert_eq!(manual.network_session(), replacement.network_session());
        window.close();
        std::fs::remove_dir_all(temp).unwrap();
    }

    #[test]
    #[ignore = "requires a GTK display"]
    #[cfg(feature = "lives-media")]
    fn kick_video_failed_load_can_be_retried_without_reloading_chat() {
        gtk::init().unwrap();
        let temp = std::env::temp_dir().join(format!("pokehub-kick-failure-{}", std::process::id()));
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        page.enable_media(&temp.join("automacao"));
        let window = gtk::Window::builder().default_width(1024).default_height(900).child(&page.root).build();
        let wait = |name: &str, condition: &dyn Fn() -> bool| {
            let deadline = std::time::Instant::now() + std::time::Duration::from_secs(8);
            while !condition() && std::time::Instant::now() < deadline {
                while gtk::glib::MainContext::default().pending() { gtk::glib::MainContext::default().iteration(false); }
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            assert!(condition(), "fixture condition timed out: {name}");
            eprintln!("fixture gate: {name}");
        };
        window.present();
        wait("page mapped", &|| page.root.is_mapped());
        page.set_catalog(&[], &["https://kick.com/beta".into()], true);
        page.tabs[2].emit_clicked();
        let channel = Channel::named(Platform::Kick, "beta").unwrap();
        page.selected.replace(Some(channel.clone()));
        page.loaded_channel.replace(Some(channel));
        let session = webkit6::NetworkSession::new_ephemeral();
        let media = Media::with_session(&session);
        let player = media.player.clone();
        let chat = media.chat.clone();
        player.connect_load_changed(|view, event| {
            eprintln!("fixture load {event:?} target={} local_fixture={}", view.uri().as_deref() == Some("http://127.0.0.1:9/kick-video"), view.uri().as_deref() == Some("http://localhost/"));
        });
        let failures = Rc::new(Cell::new(0));
        player.connect_load_failed({ let failures = failures.clone(); move |view, _, uri, error| {
            eprintln!("fixture failure current_present={} matches={} cancelled={}", view.uri().is_some(), view.uri().as_deref() == Some(uri), error.matches(webkit6::NetworkError::Cancelled));
            if uri.starts_with("http://127.0.0.1:9/kick-video") && !error.matches(webkit6::NetworkError::Cancelled) { failures.set(failures.get() + 1); }
            false
        }});
        page.attach_video(&player, 1);
        page.chat.root.add_overlay(&chat);
        page.observe_media_errors(&chat, 1, "chat", "Não foi possível carregar o chat.");
        page.media.replace(Some((1, media)));
        page.show_selection(false);
        player.load_html("<title>fixture video</title><iframe src='http://127.0.0.1:9/subframe'></iframe>", Some("http://localhost/"));
        wait("video local ready", &|| player.title().as_deref() == Some("fixture video") && !player.is_loading());
        assert!(player.is_visible(), "a failed subframe must not hide the main video");
        assert!(!page.error.action_button().is_visible(), "a failed subframe must not expose retry");
        chat.stop_loading();
        chat.load_html("<title>fixture chat</title>", Some("http://localhost/"));
        wait("chat local ready", &|| chat.title().as_deref() == Some("fixture chat"));
        let chat_starts = Rc::new(Cell::new(0));
        chat.connect_load_changed({ let starts = chat_starts.clone(); move |_, event| {
            if event == webkit6::LoadEvent::Started { starts.set(starts.get() + 1); }
        }});
        let stale_error = gtk::glib::Error::new(webkit6::NetworkError::Transport, "fixture old failure");
        player.emit_by_name::<bool>("load-failed", &[&webkit6::LoadEvent::Started, &"http://localhost/old", &stale_error]);
        assert!(player.is_visible(), "old navigation failure must not hide the current video");
        assert!(!page.error.root.is_visible());
        assert!(!page.error.action_button().is_visible(), "stale failures must not expose retry");
        player.emit_by_name::<bool>("load-failed", &[&webkit6::LoadEvent::Started, &"about:blank", &stale_error]);
        assert!(player.is_visible(), "about:blank failures must not hide the current video");
        assert!(!page.error.action_button().is_visible(), "about:blank must not expose retry");
        let cancelled = gtk::glib::Error::new(webkit6::NetworkError::Cancelled, "fixture cancellation");
        player.emit_by_name::<bool>("load-failed", &[&webkit6::LoadEvent::Started, &"http://localhost/", &cancelled]);
        assert!(player.is_visible());
        assert!(!page.error.action_button().is_visible(), "cancelled navigation must not expose retry");
        let stale_denied = Rc::new(Cell::new(false));
        player.connect_load_changed({ let page = page.clone(); let stale_denied = stale_denied.clone(); move |view, event| {
            if event == webkit6::LoadEvent::Started && view.uri().as_deref() == Some("http://127.0.0.1:9/kick-video") {
                let old = gtk::glib::Error::new(webkit6::NetworkError::Transport, "old request");
                view.emit_by_name::<bool>("load-failed", &[&webkit6::LoadEvent::Started, &"http://localhost/old", &old]);
                stale_denied.set(view.is_visible() && !page.error.root.is_visible());
            }
        }});
        player.load_uri("http://127.0.0.1:9/kick-video");
        wait("network load failure", &|| failures.get() == 1 && !player.is_loading());
        assert!(stale_denied.get(), "late A failure during B must not hide B");
        assert!(!player.is_visible(), "actual failed navigation must make the video unavailable");
        assert!(page.error.root.is_visible(), "actual failed navigation must show the native error");
        let obsolete_action = page.error.action_button();
        assert!(obsolete_action.is_visible());
        assert!(page.video_toggle.is_visible());
        assert!(page.video_toggle.is_mapped(), "the hide control must be on the displayed page");
        page.video_toggle.emit_clicked();
        assert!(page.video_cover.is_visible());
        assert!(!obsolete_action.is_visible(), "hiding must remove the invalidated retry");
        page.video_toggle.emit_clicked();
        assert!(!page.video_cover.is_visible());
        assert!(!page.error.root.is_visible());
        obsolete_action.emit_clicked();
        assert_eq!(page.media.borrow().as_ref().unwrap().1.player, player);
        assert_eq!(page.media.borrow().as_ref().unwrap().1.chat, chat);
        assert_eq!(chat_starts.get(), 0);

        player.set_visible(true);
        player.load_uri("http://127.0.0.1:9/kick-video?channel-stale");
        wait("channel failure", &|| failures.get() == 2 && !player.is_loading());
        let stale_channel_action = page.error.action_button();
        assert!(stale_channel_action.is_visible());
        assert_eq!(stale_channel_action.label().as_deref(), Some("Tentar novamente o vídeo"));
        page.selected.replace(Some(Channel::named(Platform::Kick, "gamma").unwrap()));
        stale_channel_action.emit_clicked();
        assert_eq!(page.media.borrow().as_ref().unwrap().1.player, player,
            "a retry captured for beta must not run after selection changes");
        assert!(!page.error.root.is_visible());
        page.selected.replace(Some(Channel::named(Platform::Kick, "beta").unwrap()));

        player.set_visible(true);
        player.load_uri("http://127.0.0.1:9/kick-video?account-stale");
        wait("account network load failure", &|| failures.get() == 3 && !player.is_loading());
        let stale_account_action = page.error.action_button();
        assert!(stale_account_action.is_visible());
        page.account.set(2);
        stale_account_action.emit_clicked();
        assert_eq!(page.media.borrow().as_ref().unwrap().1.player, player,
            "a retry captured for account 1 must not run after account changes");
        assert!(!page.error.root.is_visible());
        page.account.set(1);

        player.set_visible(true);
        player.load_uri("http://127.0.0.1:9/kick-video?revision-stale");
        wait("revision network load failure", &|| failures.get() == 4 && !player.is_loading());
        let stale_revision_action = page.error.action_button();
        assert!(stale_revision_action.is_visible());
        page.invalidate_video_recovery();
        stale_revision_action.emit_clicked();
        assert_eq!(page.media.borrow().as_ref().unwrap().1.player, player,
            "a retry from an earlier revision must not replace the player");

        player.set_visible(true);
        player.load_uri("http://127.0.0.1:9/kick-video?navigation-stale");
        wait("navigation network load failure", &|| failures.get() == 5 && !player.is_loading());
        let stale_navigation_action = page.error.action_button();
        assert!(stale_navigation_action.is_visible());
        player.load_html("<title>new document</title>", Some("http://localhost/new"));
        wait("new document", &|| player.title().as_deref() == Some("new document"));
        assert!(!stale_navigation_action.is_visible());
        stale_navigation_action.emit_clicked();
        assert_eq!(page.media.borrow().as_ref().unwrap().1.player, player,
            "an old action must not replace a new document");

        player.set_visible(true);
        player.load_uri("http://127.0.0.1:9/kick-video?confirmed-retry");
        wait("retry network load failure", &|| failures.get() == 6 && !player.is_loading());
        let retry = page.error.action_button();
        assert!(retry.is_visible());
        assert_eq!(page.selected.borrow().as_ref().unwrap().name, "beta");
        assert_eq!(page.loaded_channel.borrow().as_ref().unwrap().name, "beta");
        retry.emit_clicked();
        let slot = page.media.borrow();
        let (owner, current) = slot.as_ref().unwrap();
        assert_eq!(*owner, 1);
        assert_ne!(current.player, player, "retry replaces only the video");
        assert_eq!(current.chat, chat);
        assert_eq!(chat_starts.get(), 0, "retry must not initiate a chat load");
        assert_eq!(current.player.network_session(), player.network_session());
        assert_eq!(page.selected.borrow().as_ref().unwrap().name, "beta");
        assert_eq!(page.loaded_channel.borrow().as_ref().unwrap().name, "beta");
        let replacement = current.player.clone();
        drop(slot);
        retry.emit_clicked();
        assert_eq!(page.media.borrow().as_ref().unwrap().1.player, replacement,
            "the same action cannot start a second retry");
        window.close();
        drop(page);
        let _ = std::fs::remove_dir_all(temp);
    }

    #[test]
    #[ignore = "requires a GTK display"]
    #[cfg(feature = "lives-media")]
    fn crash_retry_does_not_replace_a_new_document() {
        gtk::init().unwrap();
        let temp = std::env::temp_dir().join(format!("pokehub-crash-document-{}", std::process::id()));
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        page.enable_media(&temp.join("automacao"));
        let window = gtk::Window::builder().default_width(1600).default_height(1000)
            .child(&page.root).build();
        let wait = |ms| {
            let loop_ = gtk::glib::MainLoop::new(None, false);
            let quit = loop_.clone();
            gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(ms), move || quit.quit());
            loop_.run();
        };
        window.present();
        wait(200);
        page.set_catalog(&["https://www.twitch.tv/alpha".into()], &[], true);
        page.selection_buttons.borrow()[0].1.emit_clicked();
        let (player, chat) = {
            let slot = page.media.borrow();
            let (_, media) = slot.as_ref().unwrap();
            (media.player.clone(), media.chat.clone())
        };
        player.load_html("<title>original</title>", Some("http://localhost/"));
        for _ in 0..12 {
            wait(100);
            if player.title().as_deref() == Some("original") { break; }
        }
        assert_eq!(player.title().as_deref(), Some("original"));
        player.emit_by_name::<()>("web-process-terminated", &[&webkit6::WebProcessTerminationReason::Crashed]);
        player.load_html("<title>new document</title>", Some("http://localhost/"));
        wait(900);
        let slot = page.media.borrow();
        let (_, current) = slot.as_ref().unwrap();
        assert_eq!(current.player, player, "stale crash retry must not replace the new document");
        assert_eq!(current.chat, chat);
        assert_eq!(player.title().as_deref(), Some("new document"));
        drop(slot);

        player.set_visible(true);
        wait(100);
        assert!(player.is_mapped());
        page.set_catalog(&["https://www.twitch.tv/alpha".into(), "https://www.twitch.tv/gamma".into()], &[], true);
        player.emit_by_name::<()>("web-process-terminated", &[&webkit6::WebProcessTerminationReason::Crashed]);
        let row = page.selection_buttons.borrow().iter()
            .find(|(channel, _)| channel.name == "gamma").unwrap().1.clone();
        row.emit_clicked();
        let (selected_player, selected_chat) = {
            let slot = page.media.borrow();
            let (_, media) = slot.as_ref().unwrap();
            (media.player.clone(), media.chat.clone())
        };
        assert_ne!(selected_player, player);
        wait(900);
        let slot = page.media.borrow();
        let (_, current) = slot.as_ref().unwrap();
        assert_eq!(current.player, selected_player, "old retry must not replace a later selection");
        assert_eq!(current.chat, selected_chat);
        drop(slot);
        window.close();
        std::fs::remove_dir_all(temp).unwrap();
    }

    #[test]
    #[ignore = "requires a GTK display"]
    fn detached_channel_rows_cannot_select_or_open() {
        gtk::init().unwrap();
        let opened = Rc::new(RefCell::new(Vec::new()));
        let page = build(
            Rc::new(Cell::new(1)),
            Rc::new({
                let opened = opened.clone();
                move |account, url, _| opened.borrow_mut().push((account, url))
            }),
            None,
        );
        let controls = || {
            let select = page.selection_buttons.borrow()[0].1.clone();
            let official = select
                .parent()
                .unwrap()
                .last_child()
                .unwrap()
                .last_child()
                .unwrap()
                .downcast::<gtk::Button>()
                .unwrap();
            (select, official)
        };
        let twitch = ["https://www.twitch.tv/alpha".to_owned()];
        page.set_catalog(&twitch, &[], true);
        let (original_select, original_official) = controls();

        page.refresh();
        let (previous_select, previous_official) = controls();
        original_select.emit_clicked();
        original_official.emit_clicked();
        assert!(page.selected.borrow().is_none(), "a refreshed row was detached");
        assert!(opened.borrow().is_empty());

        assert!(page.select_account(2));
        page.set_catalog(&twitch, &[], true);
        previous_select.emit_clicked();
        previous_official.emit_clicked();
        assert!(
            page.selected.borrow().is_none(),
            "the previous account's row was detached"
        );
        assert!(opened.borrow().is_empty());

        let (current_select, current_official) = controls();
        current_select.emit_clicked();
        current_official.emit_clicked();
        assert_eq!(page.selected.borrow().as_ref().unwrap().name, "alpha");
        assert_eq!(*opened.borrow(), [(2, twitch[0].clone())]);
    }

    #[test]
    #[ignore = "requires a GTK display"]
    fn lives_layout_uses_the_selected_catalog_and_keeps_actions_independent() {
        gtk::init().unwrap();
        let css = gtk::CssProvider::new();
        css.load_from_data(&format!("{STYLE}\n{}", crate::chrome_pages::TOAST_STYLE));
        gtk::style_context_add_provider_for_display(
            &gtk::gdk::Display::default().unwrap(),
            &css,
            gtk::STYLE_PROVIDER_PRIORITY_APPLICATION,
        );
        let account = Rc::new(Cell::new(1));
        let click = Rc::new(RefCell::new(None));
        let page = build(
            account.clone(),
            Rc::new({
                let click = click.clone();
                move |account, url, _| {
                    click.replace(Some((account, url)));
                }
            }),
            None,
        );
        let window = gtk::Window::builder()
            .default_width(1024)
            .default_height(675)
            .child(&page.root)
            .build();
        window.present();
        let paint = || {
            let loop_ = gtk::glib::MainLoop::new(None, false);
            let quit = loop_.clone();
            gtk::glib::timeout_add_local_once(std::time::Duration::from_millis(130), move || {
                quit.quit()
            });
            loop_.run();
        };
        let twitch = (1..=8)
            .map(|i| format!("https://www.twitch.tv/twitch{i}"))
            .collect::<Vec<_>>();
        let kick = (1..=6)
            .map(|i| format!("https://kick.com/kick-{i}"))
            .collect::<Vec<_>>();
        let viewer_counts = BTreeMap::from([
            (kick[0].clone(), 1_205),
            (kick[1].clone(), 84),
            (kick[2].clone(), 863),
        ]);
        page.update_catalog(&twitch, &kick, &viewer_counts, true);
        paint();
        assert_eq!(page.counts[0].text(), "14");
        assert_eq!(page.counts[1].text(), "8");
        assert_eq!(page.counts[2].text(), "6");
        page.update_catalog(&twitch, &kick, &viewer_counts, false);
        assert_eq!(page.counts[0].text(), "14", "an aggregated partial refresh preserves still-fresh channels");
        assert_eq!(page.selection_buttons.borrow().len(), 8);
        page.tabs[2].emit_clicked();
        assert_eq!(page.selection_buttons.borrow().len(), 6);
        let first = page.selection_buttons.borrow()[0].1.clone();
        first.emit_clicked();
        assert_eq!(page.selected.borrow().as_ref().unwrap().name, "kick-1");
        paint();
        let icon = page.player.title.prev_sibling().unwrap();
        assert_eq!((icon.width(), icon.height()), (56, 56), "full-size player placeholder");
        let kick_player = page.player.root.compute_bounds(&page.root).unwrap();
        let kick_chat = page.chat.root.compute_bounds(&page.root).unwrap();
        assert!(kick_player.x() + kick_player.width() < kick_chat.x()
            && kick_player.width() > kick_chat.width() * 1.65,
            "Kick must keep the large center player and right chat: {kick_player:?} {kick_chat:?}");
        assert!(click.borrow().is_none());
        assert!(page.video_toggle.is_visible());
        assert!(!page.chest.is_visible());
        #[cfg(feature = "lives-media")]
        assert!(!page.video_resume.is_visible(), "the manual Twitch action must not appear for Kick");
        let item = page.list.first_child().unwrap();
        let strip = item.last_child().unwrap();
        let reading = |strip: gtk::Widget| {
            strip.last_child().unwrap().last_child().unwrap().last_child().unwrap()
                .downcast::<gtk::Label>().unwrap().text()
        };
        assert_eq!(reading(strip.clone()), "—");
        assert_eq!(reading(balance_strip(Some(0)).upcast()), "0 pts");
        assert_eq!(reading(balance_strip(Some(1240)).upcast()), "1.240 pts");
        let row = item.first_child().unwrap();
        let official = row.last_child().unwrap().last_child().unwrap().downcast::<gtk::Button>().unwrap();
        assert!(official.has_css_class("lives-official"));
        let metric = official.prev_sibling().unwrap();
        let audience = metric.last_child().unwrap()
            .downcast::<gtk::Label>().unwrap();
        assert_eq!(audience.text(), "1.205");
        paint();
        let frame = official.compute_bounds(&row).unwrap();
        assert_eq!((frame.width(), frame.height()), (24.0, 24.0));
        assert_eq!(strip.height(), 17);
        let gap = |item: gtk::Widget| {
            let row = item.first_child().unwrap();
            let arrow = row.last_child().unwrap().last_child().unwrap();
            let viewers = arrow.prev_sibling().unwrap().last_child().unwrap();
            let arrow = arrow.compute_bounds(&row).unwrap();
            let viewers = viewers.compute_bounds(&row).unwrap();
            arrow.x() - viewers.x() - viewers.width()
        };
        let two_digits = item.next_sibling().unwrap();
        let three_digits = two_digits.next_sibling().unwrap();
        assert_eq!(gap(two_digits), gap(three_digits));
        assert_eq!(gap(item), 4.0);
        official.emit_clicked();
        assert_eq!(*click.borrow(), Some((1, "https://kick.com/kick-1".into())));
        assert_eq!(page.selected.borrow().as_ref().unwrap().name, "kick-1");
        page.tabs[1].emit_clicked();
        let twitch_button = page.selection_buttons.borrow()[0].1.clone();
        twitch_button.emit_clicked();
        paint();
        assert!(page.chest.is_visible());
        #[cfg(feature = "lives-media")]
        {
            assert!(page.video_resume.is_visible() && page.video_resume.is_mapped());
            if idleterino::enabled() {
                let slot = &page.previews[0];
                assert!(slot.mode.is_mapped() && !slot.mode.is_active());
                assert!(slot.official.is_mapped());
                slot.official.emit_clicked();
                assert_eq!(click.take(), Some((1, twitch[0].clone())));
                account.set(2);
                slot.official.emit_clicked();
                assert!(click.borrow().is_none());
                account.set(1);
                assert!(!page.video_toggle.is_visible());
                let icon = page.player.title.prev_sibling().unwrap();
                assert_eq!((icon.width(), icon.height()), (28, 28));
                slot.mode.emit_clicked();
                paint();
                assert!(page.video_toggle.is_mapped());
                page.fixture_existing_stream_button("twitch", "twitch2").emit_clicked();
                assert!(!slot.mode.is_active());
                slot.official.emit_clicked();
                assert_eq!(click.take(), Some((1, twitch[1].clone())));
                twitch_button.emit_clicked();
                paint();
                assert!(slot.mode.is_active());
                slot.official.emit_clicked();
                assert_eq!(click.take(), Some((1, twitch[0].clone())));
            }
        }
        for action in [&page.video_toggle, &page.chest] {
            let rect = action.compute_bounds(&page.root).unwrap();
            assert_eq!((rect.width(), rect.height()), (32.0, 32.0));
        }
        let chat_before = page.chat.title.text();
        page.video_toggle.emit_clicked();
        assert!(page.video_cover.is_visible());
        assert_eq!(page.video_toggle.tooltip_text().as_deref(), Some("Mostrar vídeo"));
        assert_eq!(page.chat.title.text(), chat_before);
        page.video_toggle.emit_clicked();
        assert!(!page.video_cover.is_visible());
        click.replace(None);
        page.chest.emit_clicked();
        assert!(click.borrow().is_none(), "the chest must not open an external browser");
        assert!(page.error.root.is_visible());
        assert_eq!(page.selected.borrow().as_ref().unwrap().name, "twitch1");
        page.error.hide();

        page.input
            .set_text("https://kick.com/added, https://www.twitch.tv/manual");
        page.input.emit_activate();
        assert_eq!(page.manual.borrow()[0].len(), 2);
        assert_eq!(page.counts[0].text(), "14");
        assert_eq!(page.counts[1].text(), "8");
        assert!(page.error.root.has_css_class("neutral"));
        page.error.hide();
        account.set(2);
        first.emit_clicked();
        page.chest.emit_clicked();
        assert!(click.borrow().is_none());
        assert!(!page.error.root.is_visible());
        page.reset(2);
        assert!(!page.video_cover.is_visible());
        assert!(!page.video_toggle.is_visible());
        assert!(!page.chest.is_visible());
        #[cfg(feature = "lives-media")]
        assert!(!page.video_resume.is_visible());
        assert!(!page.counts[0].is_visible());
        assert!(page.manual.borrow()[1].is_empty());
        assert!(page.selected.borrow().is_none());
        assert_eq!(page.player.title.text(), "Nenhuma live selecionada");
        assert_eq!(page.chat.title.text(), "Chat em espera");
        assert!(!page.empty.root.is_visible());
        account.set(1);
        page.reset(1);
        assert_eq!(page.selection_buttons.borrow().len(), 2);
        page.set_catalog(&[], &[], true);
        assert_eq!(page.counts[0].text(), "0");
        account.set(2);
        page.reset(2);
        page.set_catalog(&[], &[], true);
        assert!(page.empty.root.is_visible());
        page.catalog_waiting();
        assert!(!page.empty.root.is_visible());
        page.set_catalog(&[], &[], true);
        assert!(page.empty.root.is_visible());
        page.set_catalog(&twitch, &kick, true);
        assert!(!page.empty.root.is_visible());
        page.input.set_text("https://invalid.example/channel");
        page.input.emit_activate();
        assert!(page.error.root.is_visible());
        paint();
        let plate = page.error.root.first_child().unwrap();
        let toast = plate.compute_bounds(&page.root).unwrap();
        assert_eq!(toast.x(), 12.0, "{toast:?}");
        assert_eq!(page.root.height() as f32 - toast.y() - toast.height(), 12.0, "{toast:?}");
        let close = page.error.root.last_child().unwrap().last_child().unwrap();
        close.downcast::<gtk::Button>().unwrap().emit_clicked();
        assert!(!page.error.root.is_visible());
        let compact = gtk::Overlay::new();
        compact.set_child(Some(&gtk::Box::new(gtk::Orientation::Vertical, 0)));
        let compact_toast = ErrorToast::new();
        compact.add_overlay(&compact_toast.root);
        let compact_window = gtk::Window::builder()
            .default_width(320)
            .default_height(240)
            .child(&compact)
            .build();
        compact_window.present();
        paint();
        compact_toast.show_action("Não foi possível carregar o vídeo.", "Tentar novamente o vídeo", || {});
        paint();
        let title = compact_toast.root.last_child().unwrap().first_child().unwrap()
            .next_sibling().unwrap().first_child().unwrap().downcast::<gtk::Label>().unwrap();
        let action = compact_toast.action_button();
        assert_eq!(compact.width(), 320);
        assert_eq!(title.layout().line_count(), 1);
        assert!(!title.layout().is_ellipsized());
        assert!(action.is_visible());
        assert_eq!(action.label().as_deref(), Some("Tentar novamente o vídeo"));
        let action_label = action.child().unwrap().downcast::<gtk::Label>().unwrap();
        for (name, state) in [("normal", gtk::StateFlags::NORMAL), ("hover", gtk::StateFlags::PRELIGHT),
            ("focus", gtk::StateFlags::FOCUSED | gtk::StateFlags::FOCUS_VISIBLE)] {
            action.set_state_flags(state, true);
            paint();
            let color = action_label.color();
            eprintln!("retry label {name}: {color:?}");
            assert!(color.red() > 0.98 && color.green() > 0.98 && color.blue() > 0.98 && color.alpha() > 0.98,
                "retry label must be white in {name}: {color:?}");
        }
        action.unset_state_flags(gtk::StateFlags::PRELIGHT | gtk::StateFlags::FOCUSED | gtk::StateFlags::FOCUS_VISIBLE);
        assert!(compact_toast.root.width() < 300);
        let toast_bounds = compact_toast.root.compute_bounds(&compact).unwrap();
        let action_bounds = action.compute_bounds(&compact).unwrap();
        assert!(action_bounds.x() >= toast_bounds.x());
        assert!(action_bounds.x() + action_bounds.width() <= toast_bounds.x() + toast_bounds.width());
        compact_toast.hide();
        compact_window.close();
        page.tabs[1].emit_clicked();
        page.selection_buttons.borrow()[0].1.emit_clicked();
        let content = page
            .root
            .first_child()
            .unwrap()
            .first_child()
            .unwrap()
            .first_child()
            .unwrap();
        let checklist = content.last_child().unwrap();
        window.set_child(gtk::Widget::NONE);
        window.close();
        let mut previous_toast_width = 0;
        for width in [1024, 1440, 1920] {
            let window = gtk::Window::builder()
                .default_width(width)
                .default_height(760)
                .child(&page.root)
                .build();
            window.present();
            paint();
            assert_eq!(page.root.width(), width);
            #[cfg(feature = "lives-media")]
            {
                let check_actions = |video: bool| {
                    assert!(page.video_resume.is_mapped() && page.chest.is_mapped());
                    assert_eq!(page.video_toggle.is_mapped(), video);
                    let resume = page.video_resume.compute_bounds(&page.root).unwrap();
                    let chest = page.chest.compute_bounds(&page.root).unwrap();
                    if video {
                        let hide = page.video_toggle.compute_bounds(&page.root).unwrap();
                        assert!(resume.x() + resume.width() <= hide.x(), "{width}: {resume:?} {hide:?}");
                        assert!(hide.x() + hide.width() <= chest.x(), "{width}: {hide:?} {chest:?}");
                    } else {
                        assert!(resume.x() + resume.width() <= chest.x(), "{width}: {resume:?} {chest:?}");
                    }
                };
                if idleterino::enabled() {
                    let mode = &page.previews[0].mode;
                    assert!(mode.is_mapped() && !mode.is_active());
                    check_actions(false);
                    mode.emit_clicked();
                    paint();
                    check_actions(true);
                    mode.emit_clicked();
                    paint();
                    check_actions(false);
                } else {
                    check_actions(true);
                }
            }
            if width == 1024 {
                page.error.show_action("Não foi possível carregar o vídeo.", "Tentar novamente o vídeo", || {});
            } else {
                page.error.show("Não foi possível ler os canais.", "Vamos tentar de novo.");
            }
            paint();
            let title = page.error.root.last_child().unwrap().first_child().unwrap()
                .next_sibling().unwrap().first_child().unwrap().downcast::<gtk::Label>().unwrap();
            assert_eq!(title.layout().line_count(), 1);
            assert!(!title.layout().is_ellipsized(), "{width}: {}", title.text());
            assert!(page.error.root.width() <= width - 24);
            assert!(page.error.root.width() >= previous_toast_width);
            if width == 1024 {
                let action = page.error.action_button();
                assert!(action.is_visible());
                let toast = page.error.root.compute_bounds(&page.root).unwrap();
                let bounds = action.compute_bounds(&page.root).unwrap();
                assert!(bounds.x() >= toast.x());
                assert!(bounds.x() + bounds.width() <= toast.x() + toast.width());
            }
            previous_toast_width = page.error.root.width();
            page.error.hide();
            let content_bounds = content.compute_bounds(&page.root).unwrap();
            let inset = crate::chrome_pages::content_inset(width).max(width / 20);
            assert_eq!(content_bounds.x(), inset as f32);
            assert_eq!(content_bounds.width(), width as f32 - 2.0 * content_bounds.x());
            let video = page.player.root.compute_bounds(&page.root).unwrap();
            #[cfg(feature = "lives-media")]
            if idleterino::enabled() {
                let chat = page.chat.root.compute_bounds(&page.root).unwrap();
                let right = page.player.root.parent().unwrap().compute_bounds(&page.root).unwrap();
                assert!(chat.width() >= right.width() * 1.75, "{width}: {chat:?} {right:?}");
                assert!(chat.x() + chat.width() < right.x());
                assert!(right.width() <= content_bounds.width() * 0.25);
                eprintln!("LIVES_COLUMNS width={width} chat={chat:?} player={video:?}");
            }
            assert!((video.height() - video.width() * 9.0 / 16.0).abs() <= 1.0, "{video:?}");
            #[cfg(feature = "lives-media")]
            page.composer.set_visible(false);
            paint();
            let chat_body = page.chat.root.parent().unwrap();
            let chat = page.chat.root.compute_bounds(&chat_body).unwrap();
            assert_eq!((chat.x(), chat.y()), (0.0, 0.0), "{chat:?}");
            assert_eq!(
                (chat.width(), chat.height()),
                (chat_body.width() as f32, chat_body.height() as f32),
                "{chat:?}"
            );
            #[cfg(feature = "lives-media")]
            page.composer.set_visible(true);
            let mut cards = Vec::new();
            let mut baselines = Vec::new();
            let mut child = checklist.first_child();
            while let Some(card) = child {
                cards.push(card.compute_bounds(&page.root).unwrap());
                let mut part = card.first_child();
                while let Some(widget) = part {
                    if widget.has_css_class("lives-caption") {
                        let label = widget.downcast::<gtk::Label>().unwrap();
                        let y = label.compute_bounds(&page.root).unwrap().y();
                        baselines.push(y + label.layout().baseline() as f32 / gtk::pango::SCALE as f32);
                        break;
                    }
                    part = widget.next_sibling();
                }
                child = card.next_sibling();
            }
            assert_eq!(cards.len(), 4);
            assert_eq!(baselines.len(), 4);
            assert!(baselines.iter().all(|y| (*y - baselines[0]).abs() <= 1.0), "{baselines:?}");
            for pair in cards.windows(2) {
                assert!((pair[0].width() - pair[1].width()).abs() <= 1.0);
                assert_eq!(pair[1].x() - pair[0].x() - pair[0].width(), 5.0);
            }
            eprintln!("Lives GTK {width}: checklist {cards:?}");
            if width <= 1440 && let Some(dir) = std::env::var_os("POKEAFK_LIVES_CAPTURE_DIR") {
                paint();
                let snapshot = gtk::Snapshot::new();
                window.snapshot_child(&page.root, &snapshot);
                let node = snapshot.to_node().unwrap();
                window.renderer().unwrap().render_texture(&node, None)
                    .save_to_png(std::path::Path::new(&dir).join(format!("lives-{width}.png")))
                    .unwrap();
            }
            window.set_child(gtk::Widget::NONE);
            window.close();
        }
    }

    #[test]
    fn manual_batch_is_atomic_canonical_and_bounded_per_platform() {
        let batch = manual_batch(
            "https://www.twitch.tv/One, twitch.tv/two, kick.com/ONE, kick.com/kick-two",
            None,
            &[],
            &[],
        )
        .unwrap();
        assert_eq!(batch.len(), 4);
        assert_eq!(batch[0].url(), "https://www.twitch.tv/one");
        assert_eq!(batch[2].url(), "https://kick.com/one");
        assert!(manual_batch("one, @ONE", Some(Platform::Twitch), &[], &[]).is_err());
        assert!(manual_batch("one,two,three", Some(Platform::Twitch), &[], &[]).is_err());
        assert!(
            manual_batch(
                "https://twitch.tv/one, kick.com/new",
                None,
                &batch[..1],
                &[]
            )
            .is_err()
        );
        for invalid in [
            "https://kick.com@foreign.test/faked",
            "https://kick.com/one?target=2",
            "unscoped",
            "kick.com/one/new",
        ] {
            assert!(manual_batch(invalid, None, &[], &[]).is_err());
        }
    }
}

#[cfg(test)]
mod guard_phase_comparison {
    use super::*;
    #[cfg(feature = "lives-media")]
    #[test]
    #[ignore = "requires a GTK display"]
    fn synthetic_phase_full_decision() {
        use webkit6::prelude::*;
        let phase=std::env::var("PK_SYNTHETIC_PHASE").unwrap();
        assert!(matches!(phase.as_str(), "program" | "commercial"));
        eprintln!("SYNTHETIC_PHASE {phase}");
        gtk::init().unwrap();
        let page = build(Rc::new(Cell::new(1)), Rc::new(|_, _, _| {}), None);
        #[cfg(feature = "dev-logs")]
        let diagnostic_dir = std::env::temp_dir().join(format!("pokehub-stage-test-{}",std::process::id()));
        #[cfg(feature = "dev-logs")]
        page.enable_media(&diagnostic_dir);
        let win = gtk::Window::builder().default_width(1600).default_height(1000).child(&page.root).build();
        win.present();
        let until = |ready: &dyn Fn() -> bool| {
            let deadline=std::time::Instant::now()+std::time::Duration::from_secs(30);
            while !ready() && std::time::Instant::now()<deadline {
                let ctx=gtk::glib::MainContext::default();
                while ctx.pending() {ctx.iteration(false);}
                std::thread::sleep(std::time::Duration::from_millis(10));
            }
            assert!(ready(), "fixture did not reach expected state");
        };
        until(&|| page.root.is_mapped());
        let listener=std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let child_origin=format!("http://{}",listener.local_addr().unwrap());
        let server=std::thread::spawn(move || {
            use std::io::{Read, Write};
            let (mut stream, _)=listener.accept().unwrap();
            let mut bytes=[0u8;4096]; let _=stream.read(&mut bytes);
            let body=r#"<video></video><script>addEventListener('message',e=>{if(e.data==='resume')setTimeout(()=>parent.postMessage('resumed-next','*'),100)})</script>"#;
            write!(stream,"HTTP/1.1 200 OK\r\nContent-Type: text/html\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{}",body.len(),body).unwrap();
        });
        let session=webkit6::NetworkSession::new_ephemeral();
        let media=Media::with_session(&session);
        page.attach_video(&media.player,1);page.chat.root.add_overlay(&media.chat);
        let player=media.player.clone();let chat=media.chat.clone();page.media.replace(Some((1,media)));
        page.set_catalog(&["https://www.twitch.tv/alpha".into()],&[],true);
        page.selection_buttons.borrow()[0].1.emit_clicked();
        let original=crate::chrome_lives_media::TWITCH_MONITOR;
        // Supply synthetic media values inside the existing isolated world; all production guards remain.
        let inject=r#"      const v=document.querySelector('video');
      const n=window.__sample=(window.__sample||0)+1;
      if(v) {
        Object.defineProperties(v, {
          paused: {configurable:true,get:()=>false}, ended:{configurable:true,get:()=>false},
          seeking:{configurable:true,get:()=>false}, readyState:{configurable:true,get:()=>4},
          currentTime:{configurable:true,get:()=>Math.min(n,2)},
          buffered:{configurable:true,get:()=>({length:1,end:()=>n})}
        });
        v.getVideoPlaybackQuality=()=>({totalVideoFrames:Math.min(n,2)*10});
      }
      let metrics=[0,0,0,0];"#;
        assert!(original.contains("      let metrics=[0,0,0,0];"));
        let script=original.replace("      let metrics=[0,0,0,0];",inject)
            .replace("https://player.twitch.tv",&child_origin);
        page.twitch_monitor.borrow().as_ref().unwrap().1.borrow_mut().set_test_script(script);
        let fixture=crate::chrome_lives_media::twitch_embed("alpha").replace(
            r#"<script src="https://player.twitch.tv/js/embed/v1.js"></script>"#,
            r#"<title>ready</title><script>
                const listeners = new Map(); let paused=false, pauses=0, plays=0;
                function emit(e) { listeners.get(e)?.(); }
                class Player {
                  constructor() {
                    const f=document.createElement('iframe');
                    f.src='__CHILD_URL__/child';
                    addEventListener('message',e=>{if(e.source===f.contentWindow && e.data==='resumed-next')document.title=`resumed-next:${pauses}:${plays}`});
                    document.getElementById('player').appendChild(f);
                    setTimeout(()=>{emit('ready');emit('playing')},0);
                  }
                  getChannel(){return 'alpha'} isPaused(){return paused}
                  addEventListener(e,cb){listeners.set(e,cb)}
                  pause(){pauses++;paused=true;document.title=`pause-wait:${pauses}:${plays}`;setTimeout(()=>emit('pause'),300)}
                  play(){plays++;paused=false;document.title=`pause:${pauses}:play:${plays}`;emit('playing');document.querySelector('iframe').contentWindow.postMessage('resume','*')}
                }
                Object.assign(Player,{READY:'ready',ONLINE:'online',OFFLINE:'offline',PAUSE:'pause',PLAYING:'playing',PLAYBACK_BLOCKED:'blocked'});
                window.Twitch={Player};
            </script>"#,
        );
        let fixture=fixture.replace("__CHILD_URL__",&child_origin);
        let origin=crate::chrome_lives_media::EMBED_ORIGIN;
        chat.load_html("<title>chat-stays</title>",Some(origin));
        player.load_html(&fixture,Some(origin));
        let elapsed = std::time::Instant::now();
        while elapsed.elapsed() < std::time::Duration::from_secs(33) {
            let ctx = gtk::glib::MainContext::default();
            while ctx.pending() { ctx.iteration(false); }
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert_eq!(player.title().as_deref(), Some("ready"), "unknown phase must not pause or play");
        #[cfg(feature = "dev-logs")]
        {
            let contents = std::fs::read_to_string(diagnostic_dir.join("atividade/eventos.jsonl")).unwrap();
            assert!(contents.contains("stall_confirmed"), "must exercise the authentic stall");
            assert!(contents.contains("program_phase_unknown"), "must reach the native eligibility decision");
            assert!(contents.contains("status=complete"), "monitor must deliver its next summary");
            assert!(!contents.contains("pause_sent"), "the monitor must not send pause");
        }
        assert!(page.pending_automatic_pause.borrow().is_none());
        page.video_resume.emit_clicked();
        until(&|| player.title().as_deref() == Some("resumed-next:1:1"));
        eprintln!("RESULT phase={phase} monitor_detected=true automatic_pause=0 manual_pause=1 manual_play=1");
        assert_eq!(page.media.borrow().as_ref().unwrap().1.player,player);
        assert_eq!(page.media.borrow().as_ref().unwrap().1.chat,chat);
        assert_eq!(chat.title().as_deref(),Some("chat-stays"));
        assert_eq!(player.uri().as_deref(),Some(origin));
        server.join().unwrap();
        assert_eq!(player.uri().as_deref(),Some(origin));
        // Private test process; earlier fixtures can stall while tearing WebKit down.
        std::process::exit(0);
    }
}

#[cfg(all(test, feature = "lives-media"))]
mod vertical_native_baseline_test {
    use super::*;
    #[test]
    #[ignore = "requires private GTK compositor"]
    fn native_page_resize_without_webview() {
        gtk::init().unwrap();
        let css=gtk::CssProvider::new();
        css.load_from_data(&format!("{STYLE}\n{}",crate::chrome_pages::TOAST_STYLE));
        gtk::style_context_add_provider_for_display(&gtk::gdk::Display::default().unwrap(),&css,gtk::STYLE_PROVIDER_PRIORITY_APPLICATION);
        let page=build(Rc::new(Cell::new(1)),Rc::new(|_,_,_|{}),None);
        let window=gtk::Window::builder().default_width(700).default_height(900).child(&page.root).build();
        window.fullscreen();window.present();
        let paint=||{let t=std::time::Instant::now()+std::time::Duration::from_millis(650);while std::time::Instant::now()<t {
            while gtk::glib::MainContext::default().pending(){gtk::glib::MainContext::default().iteration(false);}
            std::thread::sleep(std::time::Duration::from_millis(5));
        }};
        let mut observed=Vec::new();
        for (width,height) in [(700,900),(1024,760),(700,900)] {
            let out=std::process::Command::new(std::env::var("FIXTURE_SWAYMSG").unwrap())
                .args(["output","HEADLESS-1","resolution",&format!("{width}x{height}")]).output().unwrap();
            assert!(out.status.success());paint();
            let actual=page.root.width();
            observed.push(actual);
            let scroll = page.root.child().unwrap().downcast::<gtk::ScrolledWindow>().unwrap();
            let (min, page_width) = (scroll.hadjustment().upper(), scroll.hadjustment().page_size());
            eprintln!("SCROLL_HORIZONTAL width={actual} upper={min} page={page_width} value={}", scroll.hadjustment().value());
            assert!((min - page_width).abs() <= 1.0, "content should fit without horizontal scrolling");
            eprintln!("NATIVE_RESIZE requested={width} root={}x{} window={}x{} measure={:?} webviews=0",actual,page.root.height(),window.width(),window.height(),page.root.measure(gtk::Orientation::Horizontal,-1));
        }
        let path=format!("{}/native-back-700.png",std::env::var("FIXTURE_CAPTURE_DIR").unwrap());
        assert!(std::process::Command::new("/usr/bin/grim").arg(path).status().unwrap().success());
        eprintln!("NATIVE_RESULTS {observed:?}");
        assert_eq!(observed,[700,1024,700],"native page did not return to requested width");
        window.close();
    }
}



#[cfg(all(test, feature = "lives-media", feature = "dev-logs"))]
#[path = "kick_visible_dynamic_fixture.rs"]
mod kick_visible_dynamic_fixture;
