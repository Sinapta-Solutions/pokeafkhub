use super::{Diagnostic, enabled, endpoint};
use serde::{Deserialize, Serialize};
use std::fs::{self, File, OpenOptions, Permissions};
use std::io::{self, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Mutex, OnceLock, mpsc};
use std::thread;
use std::time::{Duration, SystemTime, UNIX_EPOCH};

const FILE: &str = "telemetria-pendente.json";
const LOCK: &str = "telemetria-pendente.lock";
const TEMP: &str = "telemetria-pendente.tmp";
const MAX_EVENTS: usize = 32;
const MAX_BYTES: u64 = 16 * 1024;
const RETENTION: u64 = 7 * 24 * 60 * 60;
const MAX_BACKOFF: u64 = 6 * 60 * 60;
const POLL_INTERVAL: Duration = Duration::from_secs(60);

static NEXT_ID: AtomicU64 = AtomicU64::new(0);
static WAKE: OnceLock<mpsc::Sender<()>> = OnceLock::new();
static START: Mutex<()> = Mutex::new(());

#[derive(Clone, Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct PendingEvent {
    id: String,
    diagnostic: Diagnostic,
    build: String,
    created_at: u64,
    attempts: u8,
    next_attempt: u64,
}

pub(super) fn lock(state: &Path) -> io::Result<File> {
    match super::super::private_dir(state) {
        Ok(()) => {}
        Err(error)
            if error.kind() == io::ErrorKind::AlreadyExists
                && fs::symlink_metadata(state).is_ok_and(|meta| meta.file_type().is_dir()) => {}
        Err(error) => return Err(error),
    }
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(state.join(LOCK))?;
    file.set_permissions(Permissions::from_mode(0o600))?;
    file.lock()?;
    Ok(file)
}

pub(super) fn with_active_consent_lock<T>(
    state: &Path,
    action: impl FnOnce() -> io::Result<T>,
) -> io::Result<Option<T>> {
    let _lock = lock(state)?;
    if !enabled(state) {
        purge_locked(state)?;
        return Ok(None);
    }
    action().map(Some)
}

pub(super) fn purge_locked(state: &Path) -> io::Result<()> {
    remove_if_present(&state.join(FILE))?;
    remove_if_present(&state.join(TEMP))
}

pub(super) fn enqueue(state: &Path, build: &str, diagnostic: Diagnostic) -> io::Result<bool> {
    if !valid_build(build) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "Identificador da build inválido.",
        ));
    }
    let _lock = lock(state)?;
    if !enabled(state) {
        return Ok(false);
    }
    let now = now();
    let mut events = read_queue(state, now)?;
    expire(&mut events, now);
    while events.len() >= MAX_EVENTS {
        let oldest = events
            .iter()
            .enumerate()
            .min_by_key(|(_, event)| event.created_at)
            .map(|(index, _)| index)
            .expect("non-empty bounded queue");
        events.remove(oldest);
    }
    events.push(PendingEvent {
        id: format!(
            "{:x}-{:x}-{:x}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default()
                .as_nanos(),
            NEXT_ID.fetch_add(1, Ordering::Relaxed)
        ),
        diagnostic,
        build: build.to_owned(),
        created_at: now,
        attempts: 0,
        next_attempt: now,
    });
    save_queue(state, &events)?;
    Ok(true)
}

pub(super) fn notify() {
    if let Some(wake) = WAKE.get() {
        let _ = wake.send(());
    }
}

pub(super) fn start_worker(state: &Path) -> io::Result<()> {
    let _start = START
        .lock()
        .map_err(|_| io::Error::other("Falha ao iniciar o reenvio da telemetria."))?;
    if let Some(wake) = WAKE.get() {
        return wake
            .send(())
            .map_err(|_| io::Error::other("O reenvio da telemetria foi encerrado."));
    }
    if endpoint().is_none() {
        if state.exists() {
            let _lock = lock(state)?;
            purge_locked(state)?;
        }
        return Ok(());
    }
    let _lock = lock(state)?;
    if !enabled(state) {
        purge_locked(state)?;
    } else {
        remove_if_present(&state.join(TEMP))?;
    }
    drop(_lock);
    let (wake, receive) = mpsc::channel();
    let state = state.to_path_buf();
    thread::Builder::new()
        .name("pokehub-telemetria-fila".into())
        .spawn(move || worker_loop(state, receive))?;
    WAKE.set(wake)
        .map_err(|_| io::Error::other("O reenvio da telemetria já foi iniciado."))
}

fn worker_loop(state: PathBuf, receive: mpsc::Receiver<()>) {
    loop {
        loop {
            match dispatch_one(&state, now(), super::send) {
                Ok(true) => continue,
                Ok(false) | Err(_) => break,
            }
        }
        let wait = next_wait(&state)
            .unwrap_or(POLL_INTERVAL)
            .min(POLL_INTERVAL);
        if receive.recv_timeout(wait).is_err() {
            continue;
        }
    }
}

fn dispatch_one(
    state: &Path,
    now: u64,
    send: impl FnOnce(&Path, &str) -> io::Result<u16>,
) -> io::Result<bool> {
    let Some(event) = claim_due(state, now)? else {
        return Ok(false);
    };
    let status = send(state, &payload(&event));
    if matches!(status, Ok(202)) {
        acknowledge(state, &event.id)?;
    }
    Ok(true)
}

fn claim_due(state: &Path, now: u64) -> io::Result<Option<PendingEvent>> {
    let _lock = lock(state)?;
    if !enabled(state) {
        purge_locked(state)?;
        return Ok(None);
    }
    let mut events = read_queue(state, now)?;
    let count = events.len();
    expire(&mut events, now);
    let changed = events.len() != count;
    let Some(index) = events
        .iter()
        .enumerate()
        .filter(|(_, event)| event.next_attempt <= now)
        .min_by_key(|(_, event)| event.created_at)
        .map(|(index, _)| index)
    else {
        if changed {
            save_queue(state, &events)?;
        }
        return Ok(None);
    };
    let event = &mut events[index];
    event.attempts = event.attempts.saturating_add(1);
    event.next_attempt = now
        .saturating_add(backoff(event.attempts))
        .min(event.created_at.saturating_add(RETENTION));
    let claimed = event.clone();
    save_queue(state, &events)?;
    Ok(Some(claimed))
}

fn acknowledge(state: &Path, id: &str) -> io::Result<()> {
    let _lock = lock(state)?;
    if !enabled(state) {
        return purge_locked(state);
    }
    let mut events = read_queue(state, now())?;
    events.retain(|event| event.id != id);
    save_queue(state, &events)
}

fn next_wait(state: &Path) -> io::Result<Duration> {
    let _lock = lock(state)?;
    if !enabled(state) {
        purge_locked(state)?;
        return Ok(POLL_INTERVAL);
    }
    let now = now();
    let mut events = read_queue(state, now)?;
    let count = events.len();
    expire(&mut events, now);
    if events.len() != count {
        save_queue(state, &events)?;
    }
    Ok(events
        .iter()
        .map(|event| event.next_attempt.saturating_sub(now))
        .min()
        .map(Duration::from_secs)
        .unwrap_or(POLL_INTERVAL))
}

fn payload(event: &PendingEvent) -> String {
    let (code, component, stage) = event.diagnostic.fields();
    serde_json::json!({
        "schema": 1,
        "code": code,
        "component": component,
        "stage": stage,
        "build": event.build,
        "platform": "linux-x86_64",
    })
    .to_string()
}

fn read_queue(state: &Path, now: u64) -> io::Result<Vec<PendingEvent>> {
    let path = state.join(FILE);
    let metadata = match fs::symlink_metadata(&path) {
        Ok(metadata) => metadata,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
        Err(error) => return Err(error),
    };
    if !metadata.file_type().is_file() || metadata.len() > MAX_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Fila de telemetria inválida.",
        ));
    }
    let bytes = fs::read(path)?;
    let events: Vec<PendingEvent> = serde_json::from_slice(&bytes)?;
    if events.len() > MAX_EVENTS || events.iter().any(|event| !valid_event(event, now)) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Registro de telemetria inválido.",
        ));
    }
    Ok(events)
}

fn save_queue(state: &Path, events: &[PendingEvent]) -> io::Result<()> {
    if events.is_empty() {
        return purge_locked(state);
    }
    let bytes = serde_json::to_vec(events)?;
    if bytes.len() as u64 > MAX_BYTES {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Fila de telemetria excedeu o limite.",
        ));
    }
    let temporary = state.join(TEMP);
    remove_if_present(&temporary)?;
    let mut file = OpenOptions::new()
        .write(true)
        .create_new(true)
        .mode(0o600)
        .open(&temporary)?;
    let result = (|| {
        file.write_all(&bytes)?;
        file.sync_all()?;
        drop(file);
        fs::rename(&temporary, state.join(FILE))?;
        File::open(state)?.sync_all()
    })();
    if result.is_err() {
        let _ = fs::remove_file(temporary);
    }
    result
}

fn remove_if_present(path: &Path) -> io::Result<()> {
    match fs::remove_file(path) {
        Ok(()) => Ok(()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        Err(error) => Err(error),
    }
}

fn expire(events: &mut Vec<PendingEvent>, now: u64) {
    events.retain(|event| now < event.created_at.saturating_add(RETENTION));
}

fn valid_event(event: &PendingEvent, now: u64) -> bool {
    !event.id.is_empty()
        && event.id.len() <= 64
        && event
            .id
            .bytes()
            .all(|byte| byte.is_ascii_hexdigit() || byte == b'-')
        && valid_build(&event.build)
        && event.created_at <= now.saturating_add(5 * 60)
        && event.next_attempt <= event.created_at.saturating_add(RETENTION)
}

fn valid_build(build: &str) -> bool {
    if let Some(version) = build.strip_prefix("dev-") {
        let Some((sequence, digest)) = version.split_once('-') else {
            return false;
        };
        return !sequence.starts_with('0')
            && !sequence.is_empty()
            && sequence.bytes().all(|byte| byte.is_ascii_digit())
            && sequence.parse::<u64>().is_ok_and(|number| number > 0)
            && digest.len() == 12
            && digest
                .bytes()
                .all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte));
    }
    let Some(version) = build.strip_prefix('v') else {
        return false;
    };
    let parts: Vec<_> = version.split('.').collect();
    parts.len() == 3
        && parts.iter().all(|part| {
            !part.is_empty()
                && (part.len() == 1 || !part.starts_with('0'))
                && part.bytes().all(|byte| byte.is_ascii_digit())
                && part.parse::<u64>().is_ok()
        })
}

fn backoff(attempts: u8) -> u64 {
    30u64
        .saturating_mul(1u64 << attempts.saturating_sub(1).min(10))
        .min(MAX_BACKOFF)
}

fn now() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap_or_default()
        .as_secs()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    static NEXT_STATE: AtomicU64 = AtomicU64::new(0);

    struct TestState(PathBuf);

    impl TestState {
        fn new() -> io::Result<Self> {
            let path = std::env::temp_dir().join(format!(
                "pokehub-telemetry-{}-{:x}-{}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap_or_default()
                    .as_nanos(),
                NEXT_STATE.fetch_add(1, Ordering::Relaxed)
            ));
            fs::create_dir(&path)?;
            assert!(enabled(&path));
            Ok(Self(path))
        }
    }

    impl Drop for TestState {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn failed_retry_uses_backoff_and_only_http_202_acknowledges() -> io::Result<()> {
        let state = TestState::new()?;
        let build = "dev-42-0123456789ab";
        enqueue_at(&state.0, build, Diagnostic::PurchaseReceipt, 1_000)?;

        assert!(dispatch_one_at(&state.0, 1_000, |_, body| {
            let value: serde_json::Value = serde_json::from_str(body)?;
            assert_eq!(value["code"], "purchase_receipt_unconfirmed");
            Err(io::Error::other("receiver unavailable"))
        })?);
        let events = read_queue(&state.0, 1_000)?;
        assert_eq!(events[0].attempts, 1);
        assert_eq!(events[0].next_attempt, 1_030);

        assert!(!dispatch_one_at(&state.0, 1_029, |_, _| {
            panic!("retry ran before backoff elapsed")
        })?);
        assert!(dispatch_one_at(&state.0, 1_030, |_, _| Ok(201))?);
        assert_eq!(read_queue(&state.0, 1_030)?[0].attempts, 2);
        assert!(dispatch_one_at(&state.0, 1_090, |_, _| Ok(202))?);
        assert!(read_queue(&state.0, 1_090)?.is_empty());
        Ok(())
    }

    #[test]
    fn native_failure_survives_process_exit() -> io::Result<()> {
        const KEY: &str = "POKEHUB_TEST_TELEMETRY_CHILD";
        if let Some(dir) = std::env::var_os(KEY) {
            let state = PathBuf::from(dir);
            fs::write(state.join("ready"), b"")?;
            super::super::persist_failure(
                &state,
                "dev-42-0123456789ab",
                Diagnostic::OfflineWriteFailed,
            );
            return Ok(());
        }
        let state = TestState::new()?;
        let guard = lock(&state.0)?;
        let mut child = std::process::Command::new(std::env::current_exe()?)
            .args([
                "--exact",
                "chrome_telemetry::queue::tests::native_failure_survives_process_exit",
            ])
            .env(KEY, &state.0)
            .stdout(std::process::Stdio::null())
            .spawn()?;
        let start = std::time::Instant::now();
        while !state.0.join("ready").exists() && start.elapsed() < Duration::from_secs(5) {
            thread::sleep(Duration::from_millis(10));
        }
        thread::sleep(Duration::from_millis(100));
        drop(guard);
        assert!(child.wait()?.success());
        let events = read_queue(&state.0, now())?;
        assert_eq!(events.len(), 1, "host exited before saving its diagnostic");
        assert!(events[0].diagnostic == Diagnostic::OfflineWriteFailed);
        Ok(())
    }

    #[test]
    fn persisted_event_is_sent_after_worker_recreation() -> io::Result<()> {
        let state = TestState::new()?;
        enqueue_at(&state.0, "dev-42-0123456789ab", Diagnostic::Sale, 2_000)?;
        assert_eq!(read_queue(&state.0, 2_000)?.len(), 1);

        let mut sent = false;
        assert!(dispatch_one_at(&state.0, 2_000, |_, body| {
            sent = true;
            let value: serde_json::Value = serde_json::from_str(body)?;
            assert_eq!(value["code"], "sale_failed");
            Ok(202)
        })?);
        assert!(sent);
        assert!(read_queue(&state.0, 2_000)?.is_empty());
        Ok(())
    }

    #[test]
    fn opting_out_purges_pending_events_and_prevents_delivery() -> io::Result<()> {
        let state = TestState::new()?;
        enqueue_at(
            &state.0,
            "dev-42-0123456789ab",
            Diagnostic::UpdateCheck,
            3_000,
        )?;
        fs::write(state.0.join("telemetria-ativada"), b"")?;
        for _ in 0..2 {
            super::super::set_consent(&state.0, false).map_err(io::Error::other)?;
            assert!(!enabled(&state.0));
            assert!(!state.0.join("telemetria-ativada").exists());
        }
        assert!(!state.0.join(FILE).exists());
        assert!(!dispatch_one_at(&state.0, 3_000, |_, _| {
            panic!("a revoked event was sent")
        })?);
        Ok(())
    }

    #[test]
    fn consent_controls_sending_the_exact_allowed_fields() -> io::Result<()> {
        let state = TestState::new()?;
        let build = "dev-42-0123456789ab";
        let mut sent = Vec::new();
        for kind in [
            Diagnostic::UpdateCheck,
            Diagnostic::PurchaseCheckout,
            Diagnostic::SaleReceipt,
        ] {
            assert!(enqueue(&state.0, build, kind)?);
            assert!(dispatch_one(&state.0, now(), |_, body| {
                sent.push(serde_json::from_str::<serde_json::Value>(body)?);
                Ok(202)
            })?);
        }
        super::super::set_consent(&state.0, false).unwrap();
        assert!(!enqueue(&state.0, build, Diagnostic::SaleReceipt)?);
        assert!(!dispatch_one(&state.0, now(), |_, _| panic!(
            "consent revoked"
        ))?);
        let expected = [
            ("update_check_failed", "updater", "check"),
            ("purchase_checkout_failed", "purchase", "checkout"),
            ("sale_receipt_unconfirmed", "sale", "receipt"),
        ];
        assert_eq!(
            sent,
            expected.map(|(code, component, stage)| serde_json::json!({
                "schema": 1, "code": code, "component": component, "stage": stage,
                "build": build, "platform": "linux-x86_64"
            }))
        );
        Ok(())
    }

    #[test]
    fn last_retry_cannot_invalidate_newer_events() -> io::Result<()> {
        let state = TestState::new()?;
        let build = "dev-42-0123456789ab";
        assert!(!valid_build("dev-042-0123456789ab"));
        assert!(!valid_build("1.2.3"));
        enqueue_at(&state.0, build, Diagnostic::SaleReceipt, 1_000)?;
        let end = 1_000 + RETENTION;
        enqueue_at(&state.0, build, Diagnostic::Sale, end - 5)?;
        assert!(dispatch_one(&state.0, end - 1, |_, _| Ok(503))?);
        assert!(dispatch_one(&state.0, end, |_, body| {
            assert_eq!(
                serde_json::from_str::<serde_json::Value>(body)?["code"],
                "sale_failed"
            );
            Ok(202)
        })?);
        assert!(read_queue(&state.0, end)?.is_empty());
        Ok(())
    }

    #[test]
    fn queue_is_bounded_and_expired_events_are_removed() -> io::Result<()> {
        let state = TestState::new()?;
        for _ in 0..=MAX_EVENTS {
            enqueue(&state.0, "dev-42-0123456789ab", Diagnostic::Sale)?;
        }
        assert_eq!(read_queue(&state.0, now())?.len(), MAX_EVENTS);

        let expired = TestState::new()?;
        enqueue_at(&expired.0, "dev-42-0123456789ab", Diagnostic::Sale, 1_000)?;
        assert!(!dispatch_one_at(&expired.0, 1_000 + RETENTION, |_, _| {
            panic!("an expired event was sent")
        })?);
        assert!(!expired.0.join(FILE).exists());
        Ok(())
    }

    fn enqueue_at(
        state: &Path,
        build: &str,
        diagnostic: Diagnostic,
        created_at: u64,
    ) -> io::Result<()> {
        let _lock = lock(state)?;
        let mut events = read_queue(state, created_at)?;
        events.push(PendingEvent {
            id: format!("{:x}", NEXT_ID.fetch_add(1, Ordering::Relaxed)),
            diagnostic,
            build: build.to_owned(),
            created_at,
            attempts: 0,
            next_attempt: created_at,
        });
        save_queue(state, &events)
    }

    fn dispatch_one_at(
        state: &Path,
        now: u64,
        send: impl FnOnce(&Path, &str) -> io::Result<u16>,
    ) -> io::Result<bool> {
        dispatch_one(state, now, send)
    }
}
