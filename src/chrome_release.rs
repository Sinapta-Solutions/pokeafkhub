use super::{
    CHANNEL, CHECKSUMS, DOWNLOAD, DownloadProgress, EXECUTABLE, Installation, MAX_NOTES, METADATA,
    OFFER, REQUEST, ReleaseNotes, bundle_id, clear, hash_file, is_requested, link_id,
    notes_filename, platform, publication_lock, publish, replace_link, store_package, valid_id,
    package_executable, sway_runtime_path, validate, webkit_runtime_path,
};
use flate2::read::MultiGzDecoder;
use serde::{Deserialize, de::DeserializeOwned};
use std::fs::{self, File};
use std::io::{self, Read, Write};
use std::os::unix::fs::OpenOptionsExt;
use std::path::{Component, Path};
use std::process::{Command, Stdio};
use std::sync::Mutex;
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const REPO: &str = "Sinapta-Solutions/pokeafkhub";
const NOTES: &str = "update-notes.json";
const MAX_ARCHIVE: u64 = 64 * 1024 * 1024;
const MAX_EXTRACTED: u64 = 256 * 1024 * 1024;
const MAX_FILES: usize = 512;
const INTERVAL: Duration = Duration::from_secs(15 * 60);
const INSTALLED_RELEASE: &str = "installed-release";
static UPDATE_FAILURE: Mutex<Option<crate::chrome_telemetry::Diagnostic>> = Mutex::new(None);

type Version = [u64; 3];
type Transport<'a> = dyn Fn(&str, bool) -> Command + 'a;

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    prerelease: bool,
    draft: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    browser_download_url: String,
    digest: Option<String>,
    size: Option<u64>,
}

fn number(text: &str) -> Option<u64> {
    if text.is_empty()
        || (text.len() > 1 && text.starts_with('0'))
        || !text.bytes().all(|byte| byte.is_ascii_digit())
    {
        return None;
    }
    text.parse().ok()
}

fn version(tag: &str, dev: bool) -> Option<Version> {
    if dev {
        let (sequence, sha) = tag.strip_prefix("dev-")?.split_once('-')?;
        if sha.len() != 12 || !sha.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f')) {
            return None;
        }
        let sequence = number(sequence)?;
        return (sequence != 0).then_some([sequence, 0, 0]);
    }
    let (major, tail) = tag.strip_prefix('v')?.split_once('.')?;
    let (minor, patch) = tail.split_once('.')?;
    Some([number(major)?, number(minor)?, number(patch)?])
}

fn hub_version_for_log() -> &'static str {
    let tag = crate::chrome_activity::HUB_VERSION;
    if version(tag, true).is_some()
        || version(tag, false).is_some()
        || version(&format!("v{tag}"), false).is_some()
    {
        tag
    } else {
        "desconhecida"
    }
}

fn curl(url: &str, asset: bool) -> Command {
    let mut command = Command::new("/usr/bin/curl");
    command.args([
        "--disable",
        "--globoff",
        "--fail",
        "--silent",
        "--proto",
        "=https",
        "--connect-timeout",
        "8",
    ]);
    if asset {
        // The API proves the asset's digest independently of the GitHub CDN redirect.
        command.args([
            "--location",
            "--max-redirs",
            "3",
            "--proto-redir",
            "=https",
            "--max-time",
            "180",
            "--speed-time",
            "20",
            "--speed-limit",
            "1024",
        ]);
    } else {
        command.args([
            "--max-time",
            "15",
            "--header",
            "Accept: application/vnd.github+json",
        ]);
    }
    command.arg("--").arg(url);
    command
}

fn transfer(
    mut command: Command,
    limit: u64,
    output: &mut impl Write,
    mut progress: impl FnMut(u64) -> io::Result<()>,
) -> io::Result<u64> {
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()?;
    let mut stdout = child.stdout.take().unwrap();
    let result = (|| {
        let mut bytes = 0;
        let mut buffer = [0; 32 * 1024];
        loop {
            let count = stdout.read(&mut buffer)?;
            if count == 0 {
                return Ok(bytes);
            }
            bytes += count as u64;
            if bytes > limit {
                return Err(io::Error::other("O download excedeu o limite de tamanho."));
            }
            output.write_all(&buffer[..count])?;
            progress(bytes)?;
        }
    })();
    if result.is_err() {
        let _ = child.kill();
    }
    let status = child.wait()?;
    let bytes = result?;
    if !status.success() {
        return Err(io::Error::other(format!(
            "Download interrompido ({status})."
        )));
    }
    Ok(bytes)
}

fn api<T: DeserializeOwned>(transport: &Transport<'_>, path: &str) -> io::Result<T> {
    let url = format!("https://api.github.com/repos/{REPO}/releases{path}");
    let mut body = Vec::new();
    transfer(transport(&url, false), 2 * 1024 * 1024, &mut body, |_| {
        Ok(())
    })?;
    Ok(serde_json::from_slice(&body)?)
}

fn candidate(
    transport: &Transport<'_>,
    dev: bool,
    asset: &str,
) -> io::Result<Option<(Version, Release)>> {
    // shortcut: scan three pages of recent dev history, increase if other releases crowd it out.
    let pages = if dev { 3 } else { 1 };
    let mut selected = None;
    for page in 1..=pages {
        let releases: Vec<Release> = api(transport, &format!("?per_page=50&page={page}"))?;
        let count = releases.len();
        let newest = releases
            .into_iter()
            .filter_map(|release| eligible(release, dev, asset))
            .max_by_key(|(order, _)| *order);
        if !dev {
            if newest.is_some() || count < 50 {
                return Ok(newest);
            }
            // A stable release may be older than an entire page of dev builds.
            return Ok(eligible(api(transport, "/latest")?, dev, asset));
        }
        if let Some((order, release)) = newest
            && selected
                .as_ref()
                .is_none_or(|(previous, _)| order > *previous)
        {
            selected = Some((order, release));
        }
        if count < 50 {
            break;
        }
    }
    Ok(selected)
}

fn eligible(release: Release, dev: bool, asset: &str) -> Option<(Version, Release)> {
    if release.draft || release.prerelease != dev || !release.assets.iter().any(|a| a.name == asset)
    {
        return None;
    }
    Some((version(&release.tag_name, dev)?, release))
}

fn download_asset(
    transport: &Transport<'_>,
    release: &Release,
    name: &str,
    dir: &Path,
    limit: u64,
    progress: impl FnMut(u64) -> io::Result<()>,
) -> io::Result<()> {
    let asset = release
        .assets
        .iter()
        .find(|asset| asset.name == name)
        .ok_or_else(|| io::Error::other("Arquivo ausente na release."))?;
    let url = format!(
        "https://github.com/{REPO}/releases/download/{}/{name}",
        release.tag_name
    );
    let digest = asset
        .digest
        .as_deref()
        .and_then(|s| s.strip_prefix("sha256:"));
    if asset.browser_download_url != url
        || !digest.is_some_and(valid_id)
        || asset.size.is_some_and(|size| size == 0 || size > limit)
    {
        return Err(io::Error::other(
            "Origem, tamanho ou SHA-256 da release inválido.",
        ));
    }
    let received = transfer(
        transport(&url, true),
        asset.size.unwrap_or(limit),
        &mut File::create(dir.join(name))?,
        progress,
    )?;
    if received == 0
        || asset.size.is_some_and(|size| size != received)
        || hash_file(dir, name)? != digest.unwrap()
    {
        return Err(io::Error::other(
            "Download incompleto ou SHA-256 incorreto.",
        ));
    }
    Ok(())
}

fn allowed_path(path: &Path, directory: bool) -> bool {
    path.components()
        .all(|part| matches!(part, Component::Normal(_)))
        && path.components().count() <= 12
        && (if path.starts_with("extension") {
            directory || path != Path::new("extension")
        } else {
            sway_runtime_path(path, directory)
                || webkit_runtime_path(path, directory)
                || (!directory
                    && [EXECUTABLE, METADATA, CHECKSUMS]
                        .iter()
                        .any(|name| path == Path::new(name)))
        })
}

fn extract(file: File, dest: &Path) -> io::Result<()> {
    // Include tar headers and padding in the limit on total decompression.
    let decoded = MultiGzDecoder::new(file).take(MAX_EXTRACTED + 1024 * MAX_FILES as u64 + 32768);
    let mut archive = tar::Archive::new(decoded);
    let mut remaining = MAX_EXTRACTED;
    for (index, entry) in archive.entries()?.raw(true).enumerate() {
        let mut entry = entry?;
        let kind = entry.header().entry_type();
        let path = entry.path()?;
        let limit = match path.to_str() {
            Some(METADATA) => 16 * 1024,
            Some(CHECKSUMS | "extension/manifest.json") => 1024 * 1024,
            _ => remaining,
        };
        if index >= MAX_FILES
            || path.as_os_str().len() > 240
            || !(kind.is_file() || kind.is_dir())
            || !allowed_path(&path, kind.is_dir())
            || entry.size() > remaining
            || entry.size() > limit
            || (kind.is_dir() && entry.size() != 0)
        {
            return Err(io::Error::other("Arquivo ou caminho inválido no pacote."));
        }
        remaining -= entry.size();
        let executable = package_executable(&path);
        let output = dest.join(path);
        if kind.is_dir() {
            fs::create_dir_all(output)?;
        } else {
            fs::create_dir_all(output.parent().unwrap())?;
            let mut file = File::options()
                .write(true)
                .create_new(true)
                .mode(if executable { 0o700 } else { 0o600 })
                .open(output)?;
            if io::copy(&mut entry, &mut file)? != entry.size() {
                return Err(io::Error::other("Arquivo incompleto no pacote."));
            }
        }
    }
    let mut decoded = archive.into_inner();
    io::copy(&mut decoded, &mut io::sink())?;
    if decoded.limit() == 0 {
        return Err(io::Error::other("O pacote descompactado excedeu o limite."));
    }
    Ok(())
}

fn package_version(root: &Path, id: &str, dev: bool) -> Option<Version> {
    let manifest: super::Manifest =
        serde_json::from_slice(&fs::read(root.join("packages").join(id).join(METADATA)).ok()?)
            .ok()?;
    let tag = manifest.version.as_str();
    version(tag, dev).or_else(|| (!dev).then(|| version(&format!("v{tag}"), false)).flatten())
}

pub(super) fn record_active(root: &Path) -> io::Result<()> {
    let id =
        link_id(root, "active").ok_or_else(|| io::Error::other("Pacote ativo indisponível."))?;
    let manifest: super::Manifest =
        serde_json::from_slice(&fs::read(root.join("packages").join(id).join(METADATA))?)?;
    let dev = CHANNEL == "dev";
    let marker = format!("{INSTALLED_RELEASE}-{CHANNEL}");
    if let Some(order) = version(&manifest.version, dev)
        && installed_release(root, dev).is_none_or(|previous| order > previous)
    {
        publish(root, &marker, &manifest.version)?;
    }
    Ok(())
}

fn installed_release(root: &Path, dev: bool) -> Option<Version> {
    let tag = fs::read_to_string(root.join(format!("{INSTALLED_RELEASE}-{CHANNEL}"))).ok()?;
    version(&tag, dev)
}

fn newer(installation: &Installation, order: Version, dev: bool) -> bool {
    if link_id(&installation.root, "active").as_ref() != Some(&installation.id)
        || installation.root.join("previous").exists()
    {
        return false;
    }
    std::iter::once(installation.id.clone())
        .chain(link_id(&installation.root, &format!("ready-{CHANNEL}")))
        .filter_map(|id| package_version(&installation.root, &id, dev))
        .chain(installed_release(&installation.root, dev))
        .all(|installed| order > installed)
}

fn compatible_host() -> bool {
    let Ok(output) = Command::new("/usr/bin/getconf")
        .arg("GNU_LIBC_VERSION")
        .output()
    else {
        return false;
    };
    let text = String::from_utf8_lossy(&output.stdout);
    let release = text
        .trim()
        .strip_prefix("glibc ")
        .and_then(|text| text.split_once('.'))
        .and_then(|(major, minor)| Some((number(major)?, number(minor)?)));
    output.status.success() && release.is_some_and(|version| version >= (2, 43))
}

fn notes(
    release: &Release,
    dir: &Path,
    transport: &Transport<'_>,
) -> io::Result<Option<ReleaseNotes>> {
    if !release.assets.iter().any(|asset| asset.name == NOTES) {
        return Ok(None);
    }
    download_asset(transport, release, NOTES, dir, MAX_NOTES as u64, |_| Ok(()))?;
    let notes: ReleaseNotes = serde_json::from_slice(&fs::read(dir.join(NOTES))?)?;
    if notes.version != release.tag_name
        || notes.title.trim().is_empty()
        || notes.title.chars().count() > 100
        || notes.items.len() > 8
        || notes.items.iter().any(|item| {
            item.title.trim().is_empty()
                || item.title.chars().count() > 100
                || item.summary.trim().is_empty()
                || item.summary.chars().count() > 300
        })
    {
        return Err(io::Error::other("Notas da atualização inválidas."));
    }
    Ok(Some(notes))
}

fn prune(installation: &Installation, automation: &Path, dev: bool) -> io::Result<()> {
    let root = &installation.root;
    let mut keep = vec![installation.id.clone()];
    keep.extend(
        ["active", "previous", &format!("ready-{CHANNEL}")]
            .into_iter()
            .filter_map(|link| link_id(root, link)),
    );
    keep.extend(
        [OFFER, REQUEST]
            .into_iter()
            .filter_map(|marker| fs::read_to_string(automation.join(marker)).ok()),
    );
    for entry in fs::read_dir(root.join("packages"))? {
        let entry = entry?;
        let name = entry.file_name();
        let Some(id) = name.to_str().filter(|id| valid_id(id)) else {
            continue;
        };
        if keep.iter().any(|keep| keep == id) || !entry.file_type()?.is_dir() {
            continue;
        }
        let manifest = fs::read(entry.path().join(METADATA))
            .ok()
            .and_then(|data| serde_json::from_slice::<super::Manifest>(&data).ok());
        if manifest.is_some_and(|m| m.channel == CHANNEL && version(&m.version, dev).is_some()) {
            fs::remove_dir_all(entry.path())?;
            if let Err(error) = clear(automation, &notes_filename(id)) {
                log_notes_error(automation, error.kind());
            }
        }
    }
    Ok(())
}

fn log_notes_error(automation: &Path, reason: io::ErrorKind) {
    crate::chrome_activity::emit(
        automation,
        None,
        "aviso",
        "atualizador_remoto_notas_indisponiveis",
        &format!("Falha ao processar as notas opcionais da atualização. Motivo: {reason:?}."),
    );
}

#[derive(Clone, Copy)]
enum UpdateStage {
    Search,
    Download,
    Verify,
    Publish,
}

fn log_failure(
    automation: &Path,
    stage: UpdateStage,
    release: Option<&str>,
    reason: io::ErrorKind,
) {
    let (event, phase) = match stage {
        UpdateStage::Search => ("atualizador_remoto_falha_busca", "busca"),
        UpdateStage::Download => ("atualizador_remoto_falha_download", "download"),
        UpdateStage::Verify => ("atualizador_remoto_falha_verificacao", "verificação"),
        UpdateStage::Publish => ("atualizador_remoto_falha_publicacao", "publicação"),
    };
    let message = release.map_or_else(
        || {
            format!(
                "Falha na etapa {phase} do atualizador remoto (Hub {}). Motivo: {reason:?}.",
                hub_version_for_log()
            )
        },
        |version| {
            format!(
                "Falha na etapa {phase} da release {version} (Hub {}). Motivo: {reason:?}.",
                hub_version_for_log()
            )
        },
    );
    crate::chrome_activity::emit(automation, None, "erro", event, &message);
}

fn report_update_failure_once(state: &Path, diagnostic: crate::chrome_telemetry::Diagnostic) {
    let mut last = UPDATE_FAILURE.lock().unwrap_or_else(|err| err.into_inner());
    if crate::chrome_activity::error_episode(&mut last, Some(diagnostic)) {
        crate::chrome_telemetry::report_failure(state, diagnostic);
    }
}

fn prepare(
    installation: &Installation,
    automation: &Path,
    transport: &Transport<'_>,
) -> io::Result<()> {
    let mut stage = UpdateStage::Search;
    let mut release_tag = None;
    crate::chrome_activity::emit(
        automation,
        None,
        "info",
        "atualizador_remoto_busca",
        &format!(
            "Busca de atualização iniciada (Hub {}).",
            hub_version_for_log()
        ),
    );
    let result = (|| {
        let lock = File::options()
            .write(true)
            .create(true)
            .truncate(false)
            .open(installation.root.join("remote.lock"))?;
        lock.lock()?;
        clear(automation, DOWNLOAD)?;
        let scratch = installation.root.join(".remote-download");
        match fs::remove_dir_all(&scratch) {
            Ok(()) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => {}
            Err(error) => return Err(error),
        }
        if !cfg!(test) && !compatible_host() {
            return Err(io::Error::other(
                "A distribuição Linux exige glibc 2.43 ou superior.",
            ));
        }
        let dev = CHANNEL == "dev";
        {
            let lock = publication_lock(&installation.root)?;
            lock.lock()?;
            prune(installation, automation, dev)?;
        }
        let asset = format!("pokeafk-hub-{}.tar.gz", platform());
        let selection = candidate(transport, dev, &asset).inspect_err(|_| {
            if let Some(state) = installation.root.parent() {
                report_update_failure_once(state, crate::chrome_telemetry::Diagnostic::UpdateCheck);
            }
        });
        let Some((order, release)) = selection? else {
            crate::chrome_activity::emit(
                automation,
                None,
                "info",
                "atualizador_remoto_sem_release",
                "Nenhuma release elegível foi encontrada.",
            );
            return Ok(());
        };
        release_tag = Some(release.tag_name.clone());
        crate::chrome_activity::emit(
            automation,
            None,
            "info",
            "atualizador_remoto_release_encontrada",
            &format!("Release {} encontrada.", release.tag_name),
        );
        if !newer(installation, order, dev) || is_requested(automation)? {
            return Ok(());
        }
        let total = release
            .assets
            .iter()
            .find(|a| a.name == asset)
            .and_then(|a| a.size);
        stage = UpdateStage::Download;
        crate::chrome_activity::emit(
            automation,
            None,
            "info",
            "atualizador_remoto_download_iniciado",
            &format!("Download da release {} iniciado.", release.tag_name),
        );
        crate::private_dir(&scratch)?;
        let on_progress = |received_bytes| {
            publish(
                automation,
                DOWNLOAD,
                &serde_json::to_string(&DownloadProgress {
                    received_bytes,
                    total_bytes: total,
                })?,
            )
        };
        let result = (|| {
            on_progress(0)?;
            let mut last_progress = Instant::now();
            let mut received = 0;
            download_asset(
                transport,
                &release,
                &asset,
                &scratch,
                MAX_ARCHIVE,
                |bytes| {
                    received = bytes;
                    if last_progress.elapsed() >= Duration::from_millis(150) {
                        on_progress(bytes)?;
                        last_progress = Instant::now();
                    }
                    Ok(())
                },
            )?;
            on_progress(received)?;
            crate::chrome_activity::emit(
                automation,
                None,
                "info",
                "atualizador_remoto_download_concluido",
                &format!("Download da release {} concluído.", release.tag_name),
            );
            stage = UpdateStage::Verify;
            crate::chrome_activity::emit(
                automation,
                None,
                "info",
                "atualizador_remoto_verificacao_iniciada",
                &format!("Verificação da release {} iniciada.", release.tag_name),
            );
            let package = scratch.join("package");
            fs::create_dir(&package)?;
            extract(File::open(scratch.join(&asset))?, &package)?;
            let id = bundle_id(&package)?;
            let manifest = validate(&package, &id)?;
            super::check_linux_runtime(&package, &manifest)?;
            if manifest.version != release.tag_name {
                return Err(io::Error::other("A versão do pacote difere da release."));
            }
            crate::chrome_activity::emit(
                automation,
                None,
                "info",
                "atualizador_remoto_verificacao_concluida",
                &format!("Verificação da release {} concluída.", release.tag_name),
            );
            let notes = notes(&release, &scratch, transport)
                .inspect_err(|error| log_notes_error(automation, error.kind()))
                .ok()
                .flatten();
            stage = UpdateStage::Publish;
            let lock = publication_lock(&installation.root)?;
            lock.lock()?;
            if !newer(installation, order, dev)
                || is_requested(automation)?
                || installation.root.join(format!("rejected-{id}")).exists()
            {
                return Ok(());
            }
            store_package(&installation.root, &package, &id)?;
            if let Some(notes) = notes
                && let Err(error) = serde_json::to_string(&notes)
                    .map_err(io::Error::from)
                    .and_then(|text| publish(automation, &notes_filename(&id), &text))
            {
                log_notes_error(automation, error.kind());
            }
            replace_link(&installation.root, &format!("ready-{CHANNEL}"), &id)?;
            crate::chrome_activity::emit(
                automation,
                None,
                "info",
                "atualizador_remoto_pronto",
                &format!("Release {} pronta para aplicar.", release.tag_name),
            );
            Ok(())
        })();
        let progress_cleanup = clear(automation, DOWNLOAD);
        let scratch_cleanup = fs::remove_dir_all(scratch);
        result.and(progress_cleanup).and(scratch_cleanup)
    })();
    if let Err(error) = &result {
        log_failure(automation, stage, release_tag.as_deref(), error.kind());
        let diagnostic = match stage {
            UpdateStage::Search => None,
            UpdateStage::Download => Some(crate::chrome_telemetry::Diagnostic::UpdateDownloadFailed),
            UpdateStage::Verify => Some(crate::chrome_telemetry::Diagnostic::UpdateVerifyFailed),
            UpdateStage::Publish => Some(crate::chrome_telemetry::Diagnostic::UpdatePublishFailed),
        };
        if let (Some(state), Some(diagnostic)) = (installation.root.parent(), diagnostic) {
            report_update_failure_once(state, diagnostic);
        }
    } else {
        *UPDATE_FAILURE.lock().unwrap_or_else(|err| err.into_inner()) = None;
    }
    result
}

pub struct Checker {
    next: Instant,
    worker: Option<JoinHandle<()>>,
}

impl Checker {
    pub fn new() -> Self {
        Self {
            next: Instant::now(),
            worker: None,
        }
    }

    pub fn poll(&mut self, installation: &Installation, automation: &Path) {
        if self.next > Instant::now() || self.worker.as_ref().is_some_and(|job| !job.is_finished())
        {
            return;
        }
        self.next = Instant::now() + INTERVAL;
        let report_state = installation.root.parent().map(Path::to_path_buf);
        let installation = installation.clone();
        let automation = automation.to_owned();
        let spawn_automation = automation.clone();
        self.worker = thread::Builder::new()
            .name("github-updater".into())
            .spawn(move || {
                if let Err(error) = prepare(&installation, &automation, &curl) {
                    eprintln!("Consulta de atualização pelo GitHub: {error}");
                }
            })
            .map_err(|error| {
                crate::chrome_activity::emit(
                    &spawn_automation,
                    None,
                    "erro",
                    "atualizador_remoto_falha_worker",
                    &format!(
                        "Falha ao iniciar a etapa de consulta do atualizador remoto (Hub {}). Motivo: {:?}.",
                        hub_version_for_log(),
                        error.kind()
                    ),
                );
                if let Some(state) = report_state.as_deref() {
                    report_update_failure_once(
                        state,
                        crate::chrome_telemetry::Diagnostic::UpdateWorkerStartFailed,
                    );
                }
                eprintln!("Falha ao iniciar consulta de atualização: {error}");
            })
            .ok();
    }
}

#[cfg(test)]
#[path = "chrome_release_tests.rs"]
mod tests;
