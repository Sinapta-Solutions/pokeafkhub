use super::{atomic_write, lock_control};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::fs;
use std::io::{self, Read};
use std::path::{Path, PathBuf};

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
struct OfflineSettings {
    enabled: [bool; 4],
    away: bool,
    visit: u64,
}

impl Default for OfflineSettings {
    fn default() -> Self {
        Self {
            enabled: [false; 4],
            away: false,
            visit: 0,
        }
    }
}

fn settings_file(dir: &Path) -> PathBuf {
    dir.join("offline-auto.json")
}

const ART_BY_ACCOUNT: [u8; 4] = [7, 4, 9, 10];
const PARK_ATTEMPT_LIMIT: u8 = 3;
const PARK_ACK_WINDOW_MS: u64 = 10_000;

#[derive(Clone, Copy, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "snake_case")]
pub(super) enum Phase {
    Parking,
    Parked,
    WakingAutomatic,
    RunningAutomatic,
    ManualPending,
    WakingManual,
    ManualOnline,
}

#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq)]
#[serde(deny_unknown_fields)]
pub(super) struct AccountState {
    pub(super) visit: u64,
    pub(super) character: String,
    pub(super) ticket: String,
    pub(super) phase: Phase,
    #[serde(default)]
    pub(super) purchase_due: Option<u64>,
    #[serde(default)]
    pub(super) sale_due: Option<u64>,
    #[serde(default)]
    pub(super) park_attempts: u8,
    #[serde(default)]
    pub(super) park_sent_at_ms: Option<u64>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum EventKind {
    Ready,
    Manual,
}

#[derive(Clone, Copy)]
pub(super) struct SettingsSnapshot {
    pub(super) enabled: [bool; 4],
    pub(super) away: bool,
    pub(super) visit: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Event {
    pub(super) kind: EventKind,
    pub(super) ticket: String,
    pub(super) art: u8,
}

pub(super) fn art(account: u8) -> Option<u8> {
    ART_BY_ACCOUNT.get(usize::from(account.checked_sub(1)?)).copied()
}

fn state_file(dir: &Path, account: u8) -> PathBuf {
    dir.join(format!("conta-{account}-offline.json"))
}

pub(super) fn read_account_state(dir: &Path, account: u8) -> io::Result<Option<AccountState>> {
    if art(account).is_none() {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let bytes = match fs::read(state_file(dir, account)) {
        Ok(bytes) if bytes.len() <= 1024 => bytes,
        Ok(_) => return Err(io::ErrorKind::InvalidData.into()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(error),
    };
    let state: AccountState = serde_json::from_slice(&bytes)
        .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))?;
    if state.character.is_empty()
        || state.character.chars().count() > 80
        || state.character.chars().any(char::is_control)
        || !valid_ticket(&state.ticket)
        || state.park_attempts > PARK_ATTEMPT_LIMIT
    {
        return Err(io::ErrorKind::InvalidData.into());
    }
    Ok(Some(state))
}

pub(super) fn write_account_state(
    dir: &Path,
    account: u8,
    state: &AccountState,
) -> io::Result<()> {
    if art(account).is_none()
        || state.character.is_empty()
        || state.character.chars().count() > 80
        || state.character.chars().any(char::is_control)
        || !valid_ticket(&state.ticket)
        || state.park_attempts > PARK_ATTEMPT_LIMIT
    {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    atomic_write(&state_file(dir, account), state)
}

pub(super) fn park_ack_elapsed(state: &AccountState, now_ms: u64) -> bool {
    state
        .park_sent_at_ms
        .is_none_or(|sent_at| now_ms.saturating_sub(sent_at) >= PARK_ACK_WINDOW_MS)
}

pub(super) fn should_retry_park(state: &AccountState, now_ms: u64) -> bool {
    state.phase == Phase::Parking
        && state.park_attempts < PARK_ATTEMPT_LIMIT
        && park_ack_elapsed(state, now_ms)
}

pub(super) fn should_release_park(
    state: &AccountState,
    now_ms: u64,
    same_character: bool,
    ready: bool,
    cancelled: bool,
    due: bool,
) -> bool {
    state.phase == Phase::Parking
        && same_character
        && !ready
        && park_ack_elapsed(state, now_ms)
        && (state.park_attempts >= PARK_ATTEMPT_LIMIT || cancelled || due)
}

pub(super) fn parse_event(frame: &Value, account: u8) -> Option<Event> {
    let expected_art = art(account)?;
    let fields = frame.as_object()?;
    if fields.len() != 4
        || fields.get("type")?.as_str()? != "pokeafk.hub.offline"
        || fields.get("art")?.as_u64()? != u64::from(expected_art)
    {
        return None;
    }
    let ticket = fields.get("ticket")?.as_str()?;
    if !valid_ticket(ticket) {
        return None;
    }
    let kind = match fields.get("action")?.as_str()? {
        "ready" => EventKind::Ready,
        "manual" => EventKind::Manual,
        _ => return None,
    };
    Some(Event {
        kind,
        ticket: ticket.to_owned(),
        art: expected_art,
    })
}

fn valid_ticket(ticket: &str) -> bool {
    ticket.len() == 32
        && ticket
            .bytes()
            .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
}

pub(super) fn new_ticket() -> io::Result<String> {
    let mut bytes = [0_u8; 16];
    fs::File::open("/dev/urandom")?.read_exact(&mut bytes)?;
    let mut ticket = String::with_capacity(32);
    for byte in bytes {
        ticket.push(char::from(b"0123456789abcdef"[(byte >> 4) as usize]));
        ticket.push(char::from(b"0123456789abcdef"[(byte & 0x0f) as usize]));
    }
    Ok(ticket)
}

fn read_settings(dir: &Path) -> io::Result<OfflineSettings> {
    match fs::read(settings_file(dir)) {
        Ok(bytes) if bytes.len() <= 1024 => serde_json::from_slice(&bytes)
            .map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error)),
        Ok(_) => Err(io::ErrorKind::InvalidData.into()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(OfflineSettings::default()),
        Err(error) => Err(error),
    }
}

pub(super) fn snapshot(dir: &Path) -> io::Result<SettingsSnapshot> {
    read_settings(dir).map(|settings| SettingsSnapshot {
        enabled: settings.enabled,
        away: settings.away,
        visit: settings.visit,
    })
}

pub(crate) fn offline_enabled(dir: &Path, account: u8) -> bool {
    (1..=4).contains(&account)
        && read_settings(dir).is_ok_and(|settings| settings.enabled[usize::from(account - 1)])
}

pub(crate) fn set_offline_enabled(dir: &Path, account: u8, enabled: bool) -> io::Result<()> {
    if !(1..=4).contains(&account) {
        return Err(io::ErrorKind::InvalidInput.into());
    }
    let _lock = lock_control(dir)?;
    let mut settings = read_settings(dir)?;
    settings.enabled[usize::from(account - 1)] = enabled;
    atomic_write(&settings_file(dir), &settings)
}

pub(crate) fn offline_page(dir: &Path, away: bool) -> io::Result<()> {
    let _lock = lock_control(dir)?;
    let mut settings = read_settings(dir)?;
    if away && !settings.away {
        settings.visit = settings.visit.checked_add(1).ok_or_else(|| {
            io::Error::new(io::ErrorKind::InvalidData, "Contador de visitas esgotado.")
        })?;
    }
    settings.away = away;
    atomic_write(&settings_file(dir), &settings)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::time::{SystemTime, UNIX_EPOCH};

    struct TestDir(PathBuf);

    impl TestDir {
        fn new() -> Self {
            let stamp = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos();
            let path = std::env::temp_dir().join(format!(
                "pokehub-offline-{}-{stamp}",
                std::process::id()
            ));
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }
    }

    impl Drop for TestDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn offline_art_is_unique_and_stable_per_slot() {
        for _ in 0..2 {
            assert_eq!([1, 2, 3, 4].map(art), [Some(7), Some(4), Some(9), Some(10)]);
        }
        assert_eq!(art(0), None);
        assert_eq!(art(5), None);
    }

    #[test]
    fn offline_preference_defaults_off_and_is_scoped_to_each_slot() {
        let dir = TestDir::new();
        assert!(!offline_enabled(&dir.0, 1));
        set_offline_enabled(&dir.0, 2, true).unwrap();
        assert!(!offline_enabled(&dir.0, 1));
        assert!(offline_enabled(&dir.0, 2));
        assert!(!offline_enabled(&dir.0, 5));
    }

    #[test]
    fn offline_visit_increments_only_when_leaving_the_game_page() {
        let dir = TestDir::new();
        offline_page(&dir.0, true).unwrap();
        offline_page(&dir.0, true).unwrap();
        assert_eq!(read_settings(&dir.0).unwrap().visit, 1);
        offline_page(&dir.0, false).unwrap();
        assert_eq!(read_settings(&dir.0).unwrap().visit, 1);
        offline_page(&dir.0, true).unwrap();
        assert_eq!(read_settings(&dir.0).unwrap().visit, 2);
    }

    #[test]
    fn account_state_keeps_ticket_and_rejects_mismatched_worker_frames() {
        let dir = TestDir::new();
        let state = AccountState {
            visit: 4,
            character: "Fixture".into(),
            ticket: "0123456789abcdef0123456789abcdef".into(),
            phase: Phase::Parking,
            purchase_due: None,
            sale_due: None,
            park_attempts: PARK_ATTEMPT_LIMIT,
            park_sent_at_ms: Some(10_000),
        };
        write_account_state(&dir.0, 1, &state).unwrap();
        let restored = read_account_state(&dir.0, 1).unwrap().unwrap();
        assert_eq!(restored, state);
        assert!(!should_release_park(&restored, 19_999, true, false, false, false));
        assert!(should_release_park(&restored, 20_000, true, false, false, false));
        let ready = serde_json::json!({
            "type": "pokeafk.hub.offline",
            "action": "ready",
            "ticket": restored.ticket.clone(),
            "art": 7
        });
        assert_eq!(parse_event(&ready, 1).unwrap().kind, EventKind::Ready);
        let wrong_art = serde_json::json!({
            "type": "pokeafk.hub.offline",
            "action": "ready",
            "ticket": restored.ticket.clone(),
            "art": 4
        });
        assert!(parse_event(&wrong_art, 1).is_none());
        assert_ne!(art(1), art(2));
    }

    #[test]
    fn park_retry_and_final_release_wait_for_the_full_ack_window() {
        let mut state = AccountState {
            visit: 1,
            character: "Fixture".into(),
            ticket: "0123456789abcdef0123456789abcdef".into(),
            phase: Phase::Parking,
            purchase_due: None,
            sale_due: None,
            park_attempts: 2,
            park_sent_at_ms: Some(10_000),
        };
        assert!(!should_retry_park(&state, 19_999));
        assert!(should_retry_park(&state, 20_000));

        state.park_attempts = PARK_ATTEMPT_LIMIT;
        state.park_sent_at_ms = Some(20_000);
        assert!(!should_release_park(&state, 29_999, true, false, false, false));
        assert!(should_release_park(&state, 30_000, true, false, false, false));
        assert!(!should_release_park(&state, 30_000, false, false, true, true));
        assert!(!should_release_park(&state, 30_000, true, true, true, true));
    }

    #[test]
    fn cancelled_or_due_park_releases_after_ack_without_waiting_for_all_retries() {
        let state = AccountState {
            visit: 1,
            character: "Fixture".into(),
            ticket: "0123456789abcdef0123456789abcdef".into(),
            phase: Phase::Parking,
            purchase_due: None,
            sale_due: None,
            park_attempts: 1,
            park_sent_at_ms: Some(10_000),
        };
        assert!(!should_release_park(&state, 19_999, true, false, true, false));
        assert!(should_release_park(&state, 20_000, true, false, true, false));
        assert!(should_release_park(&state, 20_000, true, false, false, true));
    }
}
