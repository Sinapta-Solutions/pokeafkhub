use std::ffi::OsStr;
use std::fs::{self, OpenOptions};
use std::io::{self, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::Path;
use std::process::{Command, Stdio};

#[path = "chrome_telemetry_queue.rs"]
mod queue;

const DISABLED: &str = "telemetria-desativada";
const ENDPOINT: Option<&str> = option_env!("POKEAFK_TELEMETRY_URL");

#[derive(Clone, Copy, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "snake_case")]
pub(crate) enum Diagnostic {
    UpdateCheck,
    Purchase,
    PurchaseCheckout,
    PurchaseReceipt,
    Sale,
    SaleReceipt,
    SummaryReadFailed,
    SummaryResetFailed,
    OfflineReadFailed,
    OfflineWriteFailed,
    LiveAccountLaunchFailed,
    LivePlaybackLoadFailed,
    LiveProfilePersistFailed,
    LiveRewardTimeout,
    UpdateDownloadFailed,
    UpdateVerifyFailed,
    UpdatePublishFailed,
    UpdateWorkerStartFailed,
}

impl Diagnostic {
    fn fields(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::UpdateCheck => ("update_check_failed", "updater", "check"),
            Self::Purchase => ("purchase_failed", "purchase", "run"),
            Self::PurchaseCheckout => ("purchase_checkout_failed", "purchase", "checkout"),
            Self::PurchaseReceipt => ("purchase_receipt_unconfirmed", "purchase", "receipt"),
            Self::Sale => ("sale_failed", "sale", "run"),
            Self::SaleReceipt => ("sale_receipt_unconfirmed", "sale", "receipt"),
            Self::SummaryReadFailed => ("summary_read_failed", "summary", "read"),
            Self::SummaryResetFailed => ("summary_reset_failed", "summary", "reset"),
            Self::OfflineReadFailed => ("offline_read_failed", "automation", "offline_read"),
            Self::OfflineWriteFailed => ("offline_write_failed", "automation", "offline_write"),
            Self::LiveAccountLaunchFailed => {
                ("live_account_launch_failed", "lives", "account_launch")
            }
            Self::LivePlaybackLoadFailed => ("live_playback_load_failed", "lives", "playback_load"),
            Self::LiveProfilePersistFailed => {
                ("live_profile_persist_failed", "lives", "profile_persist")
            }
            Self::LiveRewardTimeout => ("live_reward_timeout", "lives", "reward_check"),
            Self::UpdateDownloadFailed => ("update_download_failed", "updater", "download"),
            Self::UpdateVerifyFailed => ("update_verify_failed", "updater", "verify"),
            Self::UpdatePublishFailed => ("update_publish_failed", "updater", "publish"),
            Self::UpdateWorkerStartFailed => {
                ("update_worker_start_failed", "updater", "worker_start")
            }
        }
    }
}

fn enabled(state: &Path) -> bool {
    // Only a missing opt-out is the default. Unreadable state never enables sending.
    matches!(fs::symlink_metadata(state.join(DISABLED)), Err(error) if error.kind() == io::ErrorKind::NotFound)
}

fn endpoint() -> Option<&'static str> {
    let url = ENDPOINT?;
    let authority = url.strip_prefix("https://")?.strip_suffix("/v1/errors")?;
    (!authority.is_empty()
        && authority.bytes().all(|byte| {
            byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b':' | b'[' | b']')
        }))
    .then_some(url)
}

pub(crate) fn consent_status(state: &Path) -> Option<bool> {
    endpoint().map(|_| enabled(state))
}

pub(crate) fn set_consent(state: &Path, choice: bool) -> Result<(), String> {
    if choice && endpoint().is_none() {
        return Err("O envio de erros está indisponível nesta edição.".into());
    }
    let _lock = queue::lock(state).map_err(|error| error.to_string())?;
    if choice {
        if !enabled(state) {
            queue::purge_locked(state).map_err(|error| error.to_string())?;
            crate::chrome_update::clear(state, DISABLED).map_err(|error| error.to_string())?;
        }
        queue::notify();
    } else {
        match OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(state.join(DISABLED))
        {
            Ok(file) => file.sync_all().map_err(|error| error.to_string())?,
            Err(error)
                if error.kind() == io::ErrorKind::AlreadyExists
                    && fs::symlink_metadata(state.join(DISABLED))
                        .is_ok_and(|info| info.is_file()) => {}
            Err(error) => return Err(error.to_string()),
        }
        queue::purge_locked(state).map_err(|error| error.to_string())?;
        // A rollback to an opt-in build must not restore the previous authorization.
        crate::chrome_update::clear(state, "telemetria-ativada")
            .map_err(|error| error.to_string())?;
    }
    Ok(())
}

pub fn configure(state: &Path, choice: &OsStr) -> Result<(), String> {
    match choice.to_str() {
        Some("ativar") => set_consent(state, true)?,
        Some("desativar") => set_consent(state, false)?,
        Some("status") => {}
        _ => return Err("Use --telemetria ativar, desativar ou status.".into()),
    }
    println!(
        "Envio opcional de erros: {}.",
        match consent_status(state) {
            None => "indisponível nesta edição",
            Some(true) => "ativado",
            Some(false) => "desativado",
        }
    );
    Ok(())
}

pub(crate) fn resume(state: &Path) -> io::Result<()> {
    queue::start_worker(state)
}

pub(crate) fn report_failure(state: &Path, diagnostic: Diagnostic) {
    let Some(build) = option_env!("POKEAFK_HUB_RELEASE") else {
        return;
    };
    if endpoint().is_none()
        || consent_status(state) != Some(true)
        || std::env::consts::ARCH != "x86_64"
    {
        return;
    }
    persist_failure(state, build, diagnostic);
}

// The native host can exit as soon as this returns. Only network delivery can wait.
fn persist_failure(state: &Path, build: &str, diagnostic: Diagnostic) {
    match queue::enqueue(state, build, diagnostic) {
        Ok(true) => queue::notify(),
        Ok(false) => {}
        Err(_) => eprintln!("O Hub não conseguiu preparar o diagnóstico opcional."),
    }
}

fn send(state: &Path, body: &str) -> io::Result<u16> {
    let url = endpoint().ok_or_else(|| io::Error::other("Destino de telemetria inválido."))?;
    let child = queue::with_active_consent_lock(state, || {
        let mut command = Command::new("/usr/bin/curl");
        command.args([
            "--disable",
            "--fail",
            "--silent",
            "--proto",
            "=https",
            "--connect-timeout",
            "3",
            "--max-time",
            "6",
            "--header",
            "Content-Type: application/json",
            "--data-binary",
            "@-",
            "--output",
            "/dev/null",
            "--write-out",
            "%{http_code}",
            "--",
            url,
        ]);
        let mut child = command
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null())
            .spawn()?;
        let Some(mut stdin) = child.stdin.take() else {
            let _ = child.kill();
            let _ = child.wait();
            return Err(io::Error::other("Não foi possível abrir o envio."));
        };
        let write = stdin.write_all(body.as_bytes());
        drop(stdin);
        if let Err(error) = write {
            let _ = child.kill();
            let _ = child.wait();
            return Err(error);
        }
        Ok(child)
    })?;
    let child = child.ok_or_else(|| {
        io::Error::new(io::ErrorKind::Interrupted, "O consentimento foi revogado.")
    })?;
    let output = child.wait_with_output()?;
    if !output.status.success() {
        return Err(io::Error::other("Falha no envio do diagnóstico."));
    }
    std::str::from_utf8(&output.stdout)
        .ok()
        .and_then(|status| status.trim().parse().ok())
        .ok_or_else(|| io::Error::other("Resposta inválida do receptor."))
}
