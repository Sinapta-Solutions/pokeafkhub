// Idleterino d98ba6bb renderer/app.js:311–323 and platforms/twitch.js:573–576,948–955.
// The ring is an estimate. Only the existing verified balance readers report a gain.
use super::*;
use std::time::{Duration, Instant};
use webkit6::{WebView, prelude::*};

const CYCLE: u64 = 5 * 60;
const IDLE: u64 = 13 * 60;

#[derive(Clone, Copy, Default)]
struct Progress {
    state: &'static str,
    last: Option<Instant>,
    played: Duration,
    amount: Option<u64>,
    gain: Option<Instant>,
}

impl Progress {
    fn sample(&mut self, state: &'static str, now: Instant) {
        if state == "advancing"
            && self.state == "advancing"
            && let Some(last) = self.last
        {
            let gap = now.saturating_duration_since(last);
            // A sleeping compositor or an unanswered probe is not observed playback.
            if gap <= Duration::from_secs(3) {
                self.played += gap;
            }
        }
        self.last = Some(now);
        self.state = state;
    }

    fn balance(&mut self, value: u64, now: Instant) {
        if self.amount.replace(value).is_some_and(|old| value > old) {
            self.gain = Some(now);
            self.played = Duration::ZERO;
            self.last = Some(now);
        }
    }

    fn status(self, now: Instant) -> (String, &'static str) {
        let seconds = self.played.as_secs();
        match self.state {
            "paused" => ("Pausado".into(), "waiting"),
            "notice" => ("Intervalo".into(), "waiting"),
            "error" => ("Falha no vídeo".into(), "late"),
            "advancing" if self.amount.is_none() => ("Lendo saldo".into(), "waiting"),
            "advancing" if seconds >= IDLE => ("Sem ganho".into(), "late"),
            "advancing" => match self.gain {
                Some(at) => {
                    let minutes = now.saturating_duration_since(at).as_secs() / 60;
                    (
                        if minutes == 0 {
                            "Ganho agora".into()
                        } else {
                            format!("Ganho há {minutes} min")
                        },
                        "earned",
                    )
                }
                None => (
                    format!("Vídeo · {}/5 min", seconds.min(CYCLE) / 60),
                    "warming",
                ),
            },
            _ => ("Iniciando".into(), "waiting"),
        }
    }
}

// Idleterino renderer/app.js:299–307. The CDN request never uses the login session.
#[derive(Default)]
struct Thumbnail {
    bucket: Cell<Option<u64>>,
    texture: RefCell<Option<gtk::gdk::Texture>>,
}

impl Thumbnail {
    fn display(self: &Rc<Self>, picture: &gtk::Picture, url: &str) {
        let bucket = std::time::UNIX_EPOCH
            .elapsed()
            .unwrap_or_default()
            .as_secs()
            / CYCLE;
        if self.bucket.get() != Some(bucket) {
            self.bucket.set(Some(bucket));
            let target = Rc::downgrade(self);
            let Some(channel) = Channel::link(url).filter(|c| c.platform == Platform::Twitch)
            else {
                picture.set_paintable(gtk::gdk::Paintable::NONE);
                return;
            };
            let name = channel.name;
            gtk::glib::MainContext::default().spawn_local(async move {
                let image = Self::get(&name, bucket).await;
                if let Some(target) = target.upgrade().filter(|t| t.bucket.get() == Some(bucket)) {
                    target.texture.replace(image);
                }
            });
        }
        let paintable = self.texture.borrow();
        if picture.paintable().as_ref() != paintable.as_ref().map(|p| p.upcast_ref()) {
            picture.set_paintable(paintable.as_ref());
        }
    }

    async fn get(channel: &str, bucket: u64) -> Option<gtk::gdk::Texture> {
        #[cfg(test)]
        if std::env::var_os("FIXTURE_LOCAL_LOADS").is_some() {
            let color = if channel == "alpha" {
                [26, 74, 102]
            } else {
                [105, 53, 100]
            };
            return Some(
                gtk::gdk::MemoryTexture::new(
                    1,
                    1,
                    gtk::gdk::MemoryFormat::R8g8b8,
                    &gtk::glib::Bytes::from_owned(color),
                    3,
                )
                .upcast(),
            );
        }
        let url = format!(
            "https://static-cdn.jtvnw.net/previews-ttv/live_user_{channel}-320x180.jpg?t={bucket}"
        );
        let bytes = gtk::gio::spawn_blocking(move || {
            let result = std::process::Command::new("/usr/bin/curl")
                .args([
                    "--disable",
                    "--silent",
                    "--fail",
                    "--max-time",
                    "7",
                    "--max-filesize",
                    "262144",
                    "--",
                    &url,
                ])
                .output()
                .ok()?;
            (result.status.success() && result.stdout.starts_with(&[0xff, 0xd8, 0xff]))
                .then_some(result.stdout)
        })
        .await
        .ok()??;
        let image = gtk::gdk::Texture::from_bytes(&gtk::glib::Bytes::from_owned(bytes)).ok()?;
        (image.width() == 320 && image.height() == 180).then_some(image)
    }
}

pub(super) struct Watch {
    player: gtk::glib::WeakRef<WebView>,
    account: u8,
    url: String,
    progress: Progress,
    opened: Instant,
    photo: Rc<Thumbnail>,
}

impl LivesPage {
    // Idleterino d98ba6bb twitch.js:850,862,1358–1369. Keep the same view and
    // use Atauan live-media-controls.js:6–16 for per-player sound.
    pub(super) fn silence_twitch(&self) {
        for view in self
            .watches
            .borrow()
            .iter()
            .filter_map(|w| w.player.upgrade())
        {
            if !view.is_muted() {
                view.set_is_muted(true);
            }
        }
    }

    fn control_target(&self, button: &gtk::Button) -> Option<(WebView, String)> {
        let slot = self
            .previews
            .iter()
            .find(|s| &s.footer.sound == button || &s.footer.pause == button)?;
        let view = slot.footer.player.upgrade()?;
        let account = self.shown_account.get();
        if self.account.get() != account
            || !self.root.is_mapped()
            || !self.twitch_pair.get()
            || !button.is_mapped()
            || !view.is_mapped()
            || view.is_loading()
            || self.video_cover.is_visible()
            || self
                .media_sessions
                .borrow()
                .get(usize::from(account.checked_sub(1)?))?
                .as_ref()
                != Some(&view.network_session()?)
        {
            return None;
        }
        let watches = self.watches.borrow();
        let watch = watches
            .iter()
            .find(|w| w.account == account && w.player.upgrade().as_ref() == Some(&view))?;
        let channel = Channel::link(&watch.url).filter(|c| c.platform == Platform::Twitch)?;
        let expected = channel.direct_routes().player;
        let manual = self.direct_focused(account, &view)
            && self.loaded_channel.borrow().as_ref() == Some(&channel);
        if (!manual && !self.direct_registered(account, &watch.url, &view))
            || view.uri().as_deref() != Some(&expected)
        {
            return None;
        }
        Some((view, expected))
    }

    pub(super) fn player_control(self: &Rc<Self>, button: &gtk::Button, sound: bool) {
        let Some((view, url)) = self.control_target(button) else {
            return;
        };
        if sound && !view.is_muted() {
            view.set_is_muted(true);
            return;
        }
        let play = self
            .previews
            .iter()
            .any(|slot| slot.footer.pause == *button && slot.footer.paused.get());
        let action = if sound {
            "video.muted=false; if (video.volume===0) video.volume=0.3; return !video.muted;"
        } else if play {
            "if(video.paused) await video.play(); return !video.paused;"
        } else {
            "video.pause(); return video.paused;"
        };
        let script = format!(
            r#"
            if (window!==top || location.href!=={} ||
                [...document.querySelectorAll('[aria-modal="true"],[role="alertdialog"],dialog[open],[data-a-target="player-overlay-content-gate"],[data-a-target="video-ad-label"]')].some(n=>n.getClientRects().length)) return false;
            const videos=document.querySelectorAll('video');
            if (videos.length!==1 || videos[0].error) return false;
            const video=videos[0];
            {action}
        "#,
            serde_json::to_string(&url).expect("player route")
        );
        let weak = Rc::downgrade(self);
        let owner = view.downgrade();
        let control = button.downgrade();
        let revision = self.video_recovery_revision.get();
        view.call_async_javascript_function(
            &script,
            None,
            Some("pokehub-direct-player"),
            None,
            gtk::gio::Cancellable::NONE,
            move |result| {
                let (Some(page), Some(button), Some(view)) =
                    (weak.upgrade(), control.upgrade(), owner.upgrade())
                else {
                    return;
                };
                if page.video_recovery_revision.get() != revision
                    || page.control_target(&button) != Some((view.clone(), url))
                {
                    return;
                }
                if result.is_ok_and(|v| v.is_boolean() && v.to_boolean()) {
                    if sound {
                        page.silence_twitch();
                        view.set_is_muted(false);
                    } else {
                        page.sample_video(&view, if play { "waiting" } else { "paused" });
                    }
                } else {
                    page.error
                        .show("Controle indisponível.", "Confira o vídeo do canal.");
                }
            },
        );
    }

    pub(super) fn track_video(&self, view: &WebView, account: u8, url: &str) {
        let mut watches = self.watches.borrow_mut();
        watches.retain(|w| {
            !(w.account == account && w.url == url)
                && w.player.upgrade().is_some_and(|v| v.parent().is_some())
        });
        if url.starts_with("https://www.twitch.tv/") {
            watches.push(Watch {
                player: view.downgrade(),
                account,
                url: url.into(),
                progress: Progress::default(),
                opened: Instant::now(),
                photo: Rc::default(),
            });
        }
    }

    pub(super) fn refresh_thumbnail(&self, slot: &idleterino::Preview, view: &WebView) {
        if let Some(watch) = self.watches.borrow().iter().find(|watch| {
            watch.player.upgrade().as_ref() == Some(view)
                && watch.account == self.shown_account.get()
        }) {
            watch.photo.display(&slot.image, &watch.url);
        } else {
            slot.image.set_paintable(gtk::gdk::Paintable::NONE);
        }
    }

    pub(super) fn sample_video(&self, view: &WebView, state: &'static str) {
        let mut watches = self.watches.borrow_mut();
        let Some(watch) = watches
            .iter_mut()
            .find(|w| w.player.upgrade().as_ref() == Some(view))
        else {
            return;
        };
        if state == "reset" {
            watch.progress = Progress::default();
        } else {
            watch.progress.sample(state, Instant::now());
        }
        if watch.account == self.shown_account.get() && watch.account == self.account.get() {
            for slot in &self.previews {
                slot.footer.update(view, watch.progress);
                if slot.photo.is_visible() && slot.footer.player.upgrade().as_ref() == Some(view) {
                    watch.photo.display(&slot.image, &watch.url);
                }
            }
        }
    }

    pub(super) fn watch_balance(&self, account: u8, channel: &Channel, value: u64) {
        if channel.platform != Platform::Twitch || !idleterino::enabled() {
            return;
        }
        #[cfg(feature = "dev-logs")]
        self.track_points(account, &channel.name, value);
        let url = channel.url();
        if let Some(watch) = self
            .watches
            .borrow_mut()
            .iter_mut()
            .find(|w| w.account == account && w.url == url)
            && let Some(view) = watch.player.upgrade()
            && view.parent().is_some()
            && view.uri().as_deref() == Some(channel.direct_routes().player.as_str())
            && self
                .media_sessions
                .borrow()
                .get(usize::from(account.saturating_sub(1)))
                .and_then(Option::as_ref)
                .is_some_and(|s| view.network_session().as_ref() == Some(s))
        {
            watch.progress.balance(value, Instant::now());
        }
    }

    #[cfg(feature = "dev-logs")]
    pub(super) fn recycle_twitch(&self, account: u8, url: &str, now: Instant) -> bool {
        self.watches.borrow().iter().any(|watch| {
            watch.account == account
                && watch.url == url
                && watch.progress.state == "advancing"
                && now.saturating_duration_since(watch.opened) >= Duration::from_secs(3 * 3600)
                && watch
                    .player
                    .upgrade()
                    .is_some_and(|v| v.parent().is_some() && !self.direct_focused(account, &v))
        })
    }
    #[cfg(feature = "dev-logs")]
    pub(super) fn stalled_twitch(&self, account: u8, url: &str) -> bool {
        self.watches.borrow().iter().any(|w| {
            w.account == account
                && w.url == url
                && w.player
                    .upgrade()
                    .is_some_and(|view| view.parent().is_some())
                && w.progress.amount.is_some()
                && w.progress.state == "advancing"
                && w.progress.played.as_secs() >= IDLE
        })
    }
    pub(super) fn reset_watch_balances(&self, account: u8) {
        for watch in self
            .watches
            .borrow_mut()
            .iter_mut()
            .filter(|w| w.account == account)
        {
            watch.progress = Progress::default();
            if let Some(view) = watch.player.upgrade() {
                for slot in &self.previews {
                    slot.footer.update(&view, watch.progress);
                }
            }
        }
    }
}

pub(super) struct Footer {
    pub(super) root: gtk::Box,
    pub(super) caption: gtk::Label,
    pub(super) status: gtk::Label,
    player: gtk::glib::WeakRef<WebView>,
    pub(super) sound: gtk::Button,
    pub(super) pause: gtk::Button,
    paused: Cell<bool>,
    ring: gtk::DrawingArea,
    seconds: Rc<Cell<u64>>,
}

impl Footer {
    pub(super) fn new() -> Self {
        let root = gtk::Box::new(gtk::Orientation::Horizontal, 9);
        root.add_css_class("lives-watch-info");
        root.set_visible(false);
        let dial = gtk::Overlay::new();
        let ring = gtk::DrawingArea::new();
        ring.set_content_width(38);
        ring.set_content_height(38);
        let seconds = Rc::new(Cell::new(0));
        let progress = seconds.clone();
        ring.set_draw_func(move |_, cr, width, height| {
            use std::f64::consts::{FRAC_PI_2, TAU};
            let r = f64::from(width.min(height)) / 2.0 - 2.0;
            cr.translate(f64::from(width) / 2., f64::from(height) / 2.);
            cr.set_line_width(3.0);
            cr.set_source_rgb(0.31, 0.34, 0.38);
            cr.arc(0., 0., r, 0., TAU);
            let _ = cr.stroke();
            cr.set_source_rgb(0.79, 1., 0.28);
            cr.arc(
                0.,
                0.,
                r,
                -FRAC_PI_2,
                -FRAC_PI_2 + TAU * progress.get() as f64 / CYCLE as f64,
            );
            let _ = cr.stroke();
        });
        dial.set_child(Some(&ring));
        let goal = label("+10", "lives-watch-goal");
        goal.set_halign(gtk::Align::Center);
        dial.add_overlay(&goal);
        let hint = "Estimativa de 10 pontos a cada 5 minutos de vídeo. Só o aumento do saldo confirma o ganho.";
        dial.set_tooltip_text(Some(hint));
        goal.update_property(&[gtk::accessible::Property::Label(hint)]);
        root.append(&dial);
        let info = gtk::Box::new(gtk::Orientation::Vertical, 0);
        info.set_valign(gtk::Align::Center);
        info.set_hexpand(true);
        let caption = label("", "lives-stream");
        let status = label("", "lives-watch-state");
        for line in [&caption, &status] {
            line.set_ellipsize(gtk::pango::EllipsizeMode::End);
            info.append(line);
        }
        root.append(&info);
        let controls = gtk::Box::new(gtk::Orientation::Horizontal, 2);
        controls.set_valign(gtk::Align::Center);
        let pause = gtk::Button::new();
        let sound = gtk::Button::new();
        for b in [&pause, &sound] {
            b.add_css_class("lives-stream-control");
            b.set_cursor_from_name(Some("pointer"));
            controls.append(b);
        }
        root.append(&controls);
        Self {
            root,
            sound,
            pause,
            paused: Cell::new(false),
            caption,
            status,
            player: gtk::glib::WeakRef::new(),
            ring,
            seconds,
        }
    }

    pub(super) fn bind(&self, page: &LivesPage, name: &str, view: Option<&WebView>) {
        self.root.set_visible(view.is_some());
        self.player.set(view);
        let Some(view) = view else { return };
        self.caption.set_label(name);
        self.caption.set_tooltip_text(Some(name));
        let progress = page
            .watches
            .borrow()
            .iter()
            .find(|w| {
                w.player.upgrade().as_ref() == Some(view) && w.account == page.shown_account.get()
            })
            .map(|w| w.progress)
            .unwrap_or_default();
        self.update(view, progress);
    }

    #[cfg(test)]
    pub(super) fn elapsed(&self) -> u64 {
        self.seconds.get()
    }

    fn update(&self, view: &WebView, progress: Progress) {
        if !self.root.is_visible() || self.player.upgrade().as_ref() != Some(view) {
            return;
        }
        let seconds = if progress.amount.is_some() {
            progress.played.as_secs().min(CYCLE)
        } else {
            0
        };
        if self.seconds.replace(seconds) != seconds {
            self.ring.queue_draw();
        }
        let paused = progress.state == "paused";
        self.paused.set(paused);
        self.pause
            .set_sensitive(matches!(progress.state, "paused" | "advancing" | "waiting"));
        let muted = view.is_muted();
        for (button, action, icon) in [
            if paused {
                (&self.pause, "Reproduzir", "media-playback-start-symbolic")
            } else {
                (&self.pause, "Pausar", "media-playback-pause-symbolic")
            },
            if muted {
                (&self.sound, "Ativar som", "audio-volume-muted-symbolic")
            } else {
                (&self.sound, "Silenciar", "audio-volume-high-symbolic")
            },
        ] {
            let title = format!("{action} · {}", self.caption.text());
            if button.tooltip_text().as_deref() != Some(title.as_str()) {
                button.set_icon_name(icon);
                button.set_tooltip_text(Some(&title));
                button.update_property(&[gtk::accessible::Property::Label(&title)]);
            }
        }
        let (text, class) = progress.status(Instant::now());
        if self.status.text() != text {
            self.status.set_label(&text);
            self.status.set_css_classes(&["lives-watch-state", class]);
        }
    }
}

#[test]
fn watch_progress_requires_frames_and_a_real_increase() {
    let mut p = Progress::default();
    let start = Instant::now();
    let at = |s| start + Duration::from_secs(s);
    p.sample("advancing", start);
    assert_eq!(p.status(start).0, "Lendo saldo");
    p.balance(0, start);
    for s in 1..=300 {
        p.sample("advancing", at(s));
    }
    assert_eq!(p.status(at(300)).0, "Vídeo · 5/5 min");
    assert_eq!(p.amount, Some(0));
    p.sample("paused", at(301));
    p.sample("advancing", at(500));
    p.sample("advancing", at(700));
    assert_eq!(p.played.as_secs(), 300);
    p.balance(0, at(700));
    assert_eq!(p.gain, None);
    p.balance(50, at(700));
    assert_eq!(p.played, Duration::ZERO);
    assert_eq!(p.status(at(700)).0, "Ganho agora");
    p.balance(20, at(700));
    for s in 701..=1480 {
        p.sample("advancing", at(s));
    }
    assert_eq!(p.gain, Some(at(700)));
    assert_eq!(p.status(at(1480)).0, "Sem ganho");
    p.balance(30, at(1480));
    assert_eq!(p.status(at(1480)).0, "Ganho agora");
}
