// Idleterino renderer/app.js:242–247. The first chat is a display choice only.
// Atauan live-tile-view.js:27–34,72–94. Reuse the account's existing document.
use super::*;
use webkit6::{NetworkSession, WebView};

pub(super) type DefaultChat = RefCell<Option<Mounted>>;

pub(super) struct Mounted {
    account: u8,
    channel: Channel,
    view: WebView,
    auto_player: Option<WebView>,
}

impl LivesPage {
    pub(super) fn refresh_profile_chats(&self, account: u8) {
        if account == self.shown_account.get() {
            self.clear_default_chat();
        }
        let Some(session) = self.media_sessions.borrow().get(usize::from(account.saturating_sub(1))).cloned().flatten() else { return };
        let chats: Vec<_> = self.direct_players.borrow().iter()
            .filter(|((slot, _), _)| *slot == account)
            .filter_map(|((_, url), owner)| {
                let channel = Channel::link(url)?;
                let chat = owner.chat.as_ref()?;
                (channel.platform == Platform::Twitch
                    && chat.network_session().as_ref() == Some(&session))
                    .then(|| (chat.clone(), channel.direct_routes().chat))
            }).collect();
        for (chat, uri) in chats {
            chat.load_uri(&uri);
        }
    }

    pub(super) fn clear_default_chat(&self) {
        let Some(chat) = self.default_chat.take() else {
            return;
        };
        if chat.view.parent().as_ref() != Some(self.chat.root.upcast_ref()) {
            return;
        }
        self.chat.root.remove_overlay(&chat.view);
        self.composer.set_visible(true);
        if chat.auto_player.is_some() {
            if let Some(stage) = self.auto_video_parking.borrow().as_ref() {
                idleterino::park(&chat.view, stage, 360, 400);
            }
        } else {
            chat.view.stop_loading();
            chat.view.load_uri("about:blank");
        }
    }

    pub(super) fn release_preview_chat(&self, player: &WebView) {
        if self.default_chat.borrow().as_ref().and_then(|c| c.auto_player.as_ref()) == Some(player) {
            self.clear_default_chat();
        }
    }

    // A borrowed chat keeps its original Auto observers and all their scope checks.
    pub(super) fn borrowed_auto_chat(&self, view: &WebView) -> bool {
        self.default_chat.borrow().as_ref().is_some_and(|chat| {
            chat.view == *view
                && chat.auto_player.is_some()
                && chat.account == self.account.get()
                && chat.account == self.shown_account.get()
                && view.parent().as_ref() == Some(self.chat.root.upcast_ref())
                && self.direct_players.borrow().get(&(chat.account, chat.channel.url())).is_some_and(
                    |owner| {
                        Some(&owner.player) == chat.auto_player.as_ref()
                            && owner.chat.as_ref() == Some(view)
                    },
                )
        })
    }

    pub(super) fn take_standalone_chat(
        &self,
        account: u8,
        session: &NetworkSession,
        uri: &str,
    ) -> Option<WebView> {
        let mut current = self.default_chat.borrow_mut();
        let chat = current.as_ref()?;
        if chat.account != account
            || self.account.get() != account
            || self.shown_account.get() != account
            || chat.auto_player.is_some()
            || chat.channel.direct_routes().chat != uri
            || chat.view.uri().as_deref() != Some(uri)
            || chat.view.network_session().as_ref() != Some(session)
            || chat.view.parent().as_ref() != Some(self.chat.root.upcast_ref())
            || !chat.view.is_visible()
        {
            return None;
        }
        let chat = current.take()?;
        drop(current);
        self.chat.root.remove_overlay(&chat.view);
        Some(chat.view)
    }

    pub(super) fn sync_default_chat(self: &Rc<Self>, preview: Option<&Channel>) {
        let account = self.shown_account.get();
        let available = self.root.is_mapped()
            && self.twitch_pair.get()
            && self.selected.borrow().is_none()
            && self.account.get() == account
            && self.twitch_disconnecting.get() != Some(account)
            && (1..=4).contains(&account)
            && !self.twitch_logged_out.get()[self.account_index()]
            && self.login_owner.get() != Some((account, Platform::Twitch));
        if !available {
            self.clear_default_chat();
            return;
        }
        let catalog = self.catalog.borrow();
        let rows = self.selection_buttons.borrow();
        let Some(channel) = preview.or_else(|| {
            rows.iter()
                .map(|(channel, _)| channel)
                .find(|c| c.platform == Platform::Twitch && catalog.contains(c))
        }) else {
            self.clear_default_chat();
            return;
        };
        let Some(session) = self.media_session(account) else {
            self.clear_default_chat();
            return;
        };
        let uri = channel.direct_routes().chat;
        let owners = self.direct_players.borrow();
        let owner = owners.get(&(account, channel.url()));
        let auto = owner.and_then(|owner| {
            let chat = owner.chat.as_ref()?;
            (owner.player.network_session().as_ref() == Some(&session)
                && chat.network_session().as_ref() == Some(&session)
                && chat.uri().as_deref() == Some(uri.as_str())
                && chat.is_visible()
                && self.direct_chat_parked(chat))
            .then_some((&owner.player, chat))
        });
        if self.default_chat.borrow().as_ref().is_some_and(|chat| {
            chat.account == account
                && chat.channel == *channel
                && chat.view.network_session().as_ref() == Some(&session)
                && chat.view.parent().as_ref() == Some(self.chat.root.upcast_ref())
                && chat.auto_player.as_ref() == auto.map(|(player, _)| player)
                && auto.is_none_or(|(_, view)| chat.view == *view)
        }) {
            self.composer.set_visible(false);
            return;
        }
        self.clear_default_chat();
        let view = if let Some((_, chat)) = auto {
            if !self.unpark_selected_chat(chat) {
                return;
            }
            chat.set_can_target(true);
            chat.set_can_focus(true);
            chat.clone()
        } else {
            // Never race a registered chat with a second popout while it starts.
            if owner.is_some_and(|owner| owner.chat.is_some()) {
                return;
            }
            #[cfg(test)]
            if std::env::var_os("FIXTURE_LOCAL_LOADS").is_none() {
                return;
            }
            self.new_direct_chat(account, &session)
        };
        self.chat.root.add_overlay(&view);
        self.composer.set_visible(false);
        self.default_chat.replace(Some(Mounted {
            account,
            channel: channel.clone(),
            view: view.clone(),
            auto_player: auto.map(|(player, _)| player.clone()),
        }));
        if auto.is_none() {
            view.load_uri(&uri);
        }
    }
}
