use serde::{Deserialize, Serialize};
use std::fs::{self, File, TryLockError};
use std::io;
use std::os::unix::fs::{PermissionsExt, symlink};
use std::path::{Path, PathBuf};
use std::process::Command;

#[path = "chrome_release.rs"]
pub mod release;

pub const OFFER: &str = "update-offer";
pub const REQUEST: &str = "update-request";
pub const RESTARTING: &str = "update-restarting";
pub const ERROR: &str = "update-error";
pub(crate) const DOWNLOAD: &str = "update-download.json";
pub(crate) const MAX_NOTES: usize = 16 * 1024;

#[derive(Deserialize, Serialize)]
pub(crate) struct DownloadProgress {
    pub(crate) received_bytes: u64,
    pub(crate) total_bytes: Option<u64>,
}

#[derive(Deserialize, Serialize)]
pub(crate) struct ReleaseNotes {
    pub(crate) version: String,
    pub(crate) title: String,
    pub(crate) items: Vec<ReleaseNote>,
}

#[derive(Deserialize, Serialize)]
pub(crate) struct ReleaseNote {
    pub(crate) title: String,
    pub(crate) summary: String,
}

pub(crate) fn notes_filename(id: &str) -> String {
    format!("update-notes-{id}.json")
}

const EXECUTABLE: &str = "pokeafk-hub";
const METADATA: &str = "bundle.json";
const CHECKSUMS: &str = "SHA256SUMS";
pub(crate) const SWAY_RUNTIME: &str = "sway-runtime";
const SWAY_RUNTIME_FILES: &[&str] = &[
    "sway",
    "swaymsg",
    "lib-hub-dpi/libwlroots-0.20.so",
    "LICENSE.sway",
    "LICENSE.wlroots",
];
const CHANNEL: &str = if cfg!(feature = "dev-logs") {
    "dev"
} else {
    "public"
};

#[derive(Deserialize, Serialize)]
struct Manifest {
    format: u8,
    version: String,
    platform: String,
    channel: String,
}

fn platform() -> String {
    format!("{}-{}", std::env::consts::OS, std::env::consts::ARCH)
}

pub(crate) fn valid_id(id: &str) -> bool {
    id.len() == 64
        && id
            .bytes()
            .all(|b| b.is_ascii_digit() || (b'a'..=b'f').contains(&b))
}

fn sha256(dir: &Path, files: &[PathBuf]) -> io::Result<Vec<u8>> {
    let output = Command::new("/usr/bin/sha256sum")
        .arg("--")
        .args(files)
        .current_dir(dir)
        .output()?;
    if !output.status.success() {
        return Err(io::Error::other(
            String::from_utf8_lossy(&output.stderr).into_owned(),
        ));
    }
    Ok(output.stdout)
}

fn regular_files(root: &Path, dir: &Path, files: &mut Vec<PathBuf>) -> io::Result<()> {
    for entry in fs::read_dir(root.join(dir))? {
        let entry = entry?;
        let path = dir.join(entry.file_name());
        let kind = entry.file_type()?;
        if kind.is_dir() {
            regular_files(root, &path, files)?;
        } else if kind.is_file() {
            files.push(path);
        } else {
            return Err(io::Error::other(
                "O pacote contém um tipo de arquivo inesperado.",
            ));
        }
    }
    Ok(())
}

fn sway_runtime_files(root: &Path) -> io::Result<Vec<PathBuf>> {
    if !fs::symlink_metadata(root)?.is_dir()
        || !fs::symlink_metadata(root.join("lib-hub-dpi"))?.is_dir()
    {
        return Err(io::Error::other("Diretório do compositor inválido."));
    }
    if fs::read_dir(root)?.count() != SWAY_RUNTIME_FILES.len()
        || fs::read_dir(root.join("lib-hub-dpi"))?.count() != 1
    {
        return Err(io::Error::other("O pacote do compositor contém arquivos inesperados."));
    }
    SWAY_RUNTIME_FILES
        .iter()
        .map(|name| {
            let metadata = fs::symlink_metadata(root.join(name))?;
            if !metadata.is_file()
                || (matches!(*name, "sway" | "swaymsg") && metadata.permissions().mode() & 0o100 == 0)
            {
                return Err(io::Error::other("Arquivo inválido no pacote do compositor."));
            }
            Ok(PathBuf::from(name))
        })
        .collect()
}

pub(super) fn sway_runtime_path(path: &Path, directory: bool) -> bool {
    path.strip_prefix(SWAY_RUNTIME).is_ok_and(|relative| {
        if directory {
            relative.as_os_str().is_empty() || relative == Path::new("lib-hub-dpi")
        } else {
            SWAY_RUNTIME_FILES.iter().any(|name| relative == Path::new(name))
        }
    })
}

pub(super) fn package_executable(path: &Path) -> bool {
    path == Path::new(EXECUTABLE)
        || path == Path::new("sway-runtime/sway")
        || path == Path::new("sway-runtime/swaymsg")
}

fn checksums(dir: &Path) -> io::Result<Vec<u8>> {
    let mut files = vec![EXECUTABLE.into(), METADATA.into()];
    if !fs::symlink_metadata(dir.join("extension"))?.is_dir() {
        return Err(io::Error::other("Diretório da extensão inválido."));
    }
    regular_files(dir, Path::new("extension"), &mut files)?;
    for file in [EXECUTABLE, METADATA] {
        if !fs::symlink_metadata(dir.join(file))?.is_file() {
            return Err(io::Error::other("Arquivo de pacote inválido."));
        }
    }
    let manifest: Manifest = serde_json::from_slice(&fs::read(dir.join(METADATA))?)?;
    let runtime = dir.join(SWAY_RUNTIME);
    match manifest.format {
        1 if matches!(
            fs::symlink_metadata(&runtime),
            Err(error) if error.kind() == io::ErrorKind::NotFound
        ) => {}
        2 => files.extend(
            sway_runtime_files(&runtime)?
                .into_iter()
                .map(|file| Path::new(SWAY_RUNTIME).join(file)),
        ),
        _ => return Err(io::Error::other("Formato do pacote incompatível com o compositor.")),
    }
    let extension: serde_json::Value =
        serde_json::from_slice(&fs::read(dir.join("extension/manifest.json"))?)?;
    let scripts = extension["content_scripts"]
        .as_array()
        .and_then(|scripts| {
            scripts
                .iter()
                .map(|script| script["js"].as_array())
                .collect::<Option<Vec<_>>>()
        })
        .ok_or_else(|| io::Error::other("Manifesto da extensão inválido."))?;
    if extension["manifest_version"] != 3
        || std::iter::once(&extension["background"]["service_worker"])
            .chain(scripts.into_iter().flatten())
            .any(|file| {
                !file
                    .as_str()
                    .is_some_and(|name| files.contains(&Path::new("extension").join(name)))
            })
    {
        return Err(io::Error::other("A extensão do pacote está incompleta."));
    }
    files.sort_unstable();
    sha256(dir, &files)
}

fn copy_extension(source: &Path, dest: &Path) -> io::Result<()> {
    let mut files = Vec::new();
    regular_files(source, Path::new(""), &mut files)?;
    for file in files {
        let path = dest.join(&file);
        fs::create_dir_all(path.parent().unwrap())?;
        fs::copy(source.join(file), path)?;
    }
    Ok(())
}

fn verify_drawer_protocol(extension: &Path) -> io::Result<()> {
    const MARKER: &str = "// pokeafk-drawer-protocol: 2";
    for script in ["content.js", "worker.js"] {
        if !fs::read_to_string(extension.join(script))?
            .lines()
            .any(|line| line == MARKER)
        {
            return Err(io::Error::other(
                "A extensão e o executável usam protocolos diferentes. Compile a partir da mesma cópia.",
            ));
        }
    }
    Ok(())
}

fn verify_profile_paths(profiles: &Path, extension: &Path) -> io::Result<()> {
    let expected = match fs::symlink_metadata(extension) {
        Ok(meta) if meta.is_dir() => extension.canonicalize()?,
        Ok(_) => {
            return Err(io::Error::other(
                "O diretório instalado da extensão é inválido.",
            ));
        }
        Err(error) if error.kind() == io::ErrorKind::NotFound => std::path::absolute(extension)?,
        Err(error) => return Err(error),
    };
    let id = crate::chrome_restock::EXTENSION_ORIGIN
        .trim_start_matches("chrome-extension://")
        .trim_end_matches('/');
    for slot in 1..=4 {
        for name in ["Preferences", "Secure Preferences"] {
            let file = profiles.join(format!("conta-{slot}/Default")).join(name);
            let bytes = match fs::read(&file) {
                Ok(bytes) => bytes,
                Err(error) if error.kind() == io::ErrorKind::NotFound => continue,
                Err(error) => return Err(error),
            };
            let prefs: serde_json::Value = serde_json::from_slice(&bytes)?;
            if let Some(entry) = prefs["extensions"]["settings"].get(id)
                && (entry["location"].as_u64() != Some(4)
                    || entry["path"].as_str().map(Path::new) != Some(expected.as_path()))
            {
                return Err(io::Error::other(format!(
                    "A extensão da Conta {slot} aponta para outro local. Com o Hub fechado, carregue a extensão de {} no Chrome.",
                    expected.display()
                )));
            }
        }
    }
    Ok(())
}

fn extension_digest(dir: &Path) -> io::Result<Vec<u8>> {
    if !fs::symlink_metadata(dir)?.is_dir() {
        return Err(io::Error::other(
            "O diretório instalado da extensão é inválido.",
        ));
    }
    let mut files = Vec::new();
    regular_files(dir, Path::new(""), &mut files)?;
    files.sort_unstable();
    sha256(dir, &files)
}

fn install_extension(root: &Path, id: &str) -> io::Result<()> {
    // Chrome records the canonical path at installation, so this directory must be real.
    let pending = root.join(format!(".extension-{}", std::process::id()));
    let backup = root.join(format!(".old-extension-{}", std::process::id()));
    let stable = root.join("extension");
    let result = (|| {
        copy_extension(&root.join("packages").join(id).join("extension"), &pending)?;
        let had_extension = match fs::rename(&stable, &backup) {
            Ok(()) => true,
            Err(error) if error.kind() == io::ErrorKind::NotFound => false,
            Err(error) => return Err(error),
        };
        if let Err(error) = fs::rename(&pending, &stable) {
            if had_extension {
                fs::rename(&backup, &stable)?;
            }
            return Err(error);
        }
        if had_extension {
            fs::remove_dir_all(backup)?;
        }
        Ok(())
    })();
    if pending.exists() {
        fs::remove_dir_all(pending)?;
    }
    result
}

fn bundle_id(dir: &Path) -> io::Result<String> {
    hash_file(dir, CHECKSUMS)
}

fn hash_file(dir: &Path, file: &str) -> io::Result<String> {
    let hash = sha256(dir, &[file.into()])?;
    let hash = std::str::from_utf8(&hash).map_err(io::Error::other)?;
    hash.split_whitespace()
        .next()
        .filter(|hash| valid_id(hash))
        .map(str::to_owned)
        .ok_or_else(|| io::Error::other("SHA-256 do pacote inválido."))
}

fn validate(dir: &Path, id: &str) -> io::Result<Manifest> {
    if !valid_id(id)
        || !fs::symlink_metadata(dir)?.is_dir()
        || fs::symlink_metadata(dir.join(EXECUTABLE))?
            .permissions()
            .mode()
            & 0o111
            == 0
        || !fs::symlink_metadata(dir.join(CHECKSUMS))?.is_file()
        || bundle_id(dir)? != id
        || checksums(dir)? != fs::read(dir.join(CHECKSUMS))?
    {
        return Err(io::Error::other(
            "A integridade do pacote não pôde ser confirmada.",
        ));
    }
    let manifest: Manifest = serde_json::from_slice(&fs::read(dir.join(METADATA))?)?;
    if manifest.platform != platform() || manifest.channel != CHANNEL {
        return Err(io::Error::other(
            "O pacote não é compatível com esta edição do Hub.",
        ));
    }
    Ok(manifest)
}

fn publication_lock(root: &Path) -> io::Result<File> {
    File::options()
        .write(true)
        .create(true)
        .truncate(false)
        .open(root.join("publish.lock"))
}

fn store_package(root: &Path, temp: &Path, id: &str) -> io::Result<()> {
    let package = root.join("packages").join(id);
    match fs::rename(temp, &package) {
        Ok(()) => Ok(()),
        Err(_) if package.is_dir() => validate(&package, id).map(|_| ()),
        Err(error) => Err(error),
    }
}

fn replace_link(root: &Path, name: &str, id: &str) -> io::Result<()> {
    let temp = root.join(format!(".{name}-{}", std::process::id()));
    symlink(Path::new("packages").join(id), &temp)?;
    let result = fs::rename(&temp, root.join(name));
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

fn link_id(root: &Path, name: &str) -> Option<String> {
    let target = fs::read_link(root.join(name)).ok()?;
    let id = target.strip_prefix("packages").ok()?.to_str()?;
    valid_id(id).then(|| id.to_owned())
}

pub fn stage(state: &Path, extension: &Path, runtime: Option<&Path>) -> Result<(), String> {
    if !cfg!(feature = "toolbar") {
        return Err("O pacote local precisa incluir a interface GTK.".into());
    }
    let result = (|| -> io::Result<String> {
        let root = state.join("hub-update");
        verify_drawer_protocol(extension)?;
        verify_profile_paths(&state.join("chrome-app"), &root.join("extension"))?;
        crate::private_dir(&root.join("packages"))?;
        let _publish = publication_lock(&root)?;
        _publish.lock()?;
        let temp = root.join(format!(".package-{}", std::process::id()));
        fs::create_dir(&temp)?;
        let result = (|| {
            fs::copy(std::env::current_exe()?, temp.join(EXECUTABLE))?;
            copy_extension(extension, &temp.join("extension"))?;
            if let Some(runtime) = runtime {
                for file in sway_runtime_files(runtime)? {
                    let target = temp.join(SWAY_RUNTIME).join(&file);
                    fs::create_dir_all(target.parent().unwrap())?;
                    fs::copy(runtime.join(&file), target)?;
                }
            }
            let manifest = Manifest {
                format: if runtime.is_some() { 2 } else { 1 },
                version: crate::chrome_activity::HUB_VERSION.into(),
                platform: platform(),
                channel: CHANNEL.into(),
            };
            fs::write(temp.join(METADATA), serde_json::to_vec(&manifest)?)?;
            fs::write(temp.join(CHECKSUMS), checksums(&temp)?)?;
            let id = bundle_id(&temp)?;
            validate(&temp, &id)?;
            store_package(&root, &temp, &id)?;
            // The first build creates the installation. Later builds only publish an offer.
            if !root.join("active").is_symlink() {
                install_extension(&root, &id)?;
                symlink(Path::new("packages").join(&id), root.join("active"))?;
            }
            replace_link(&root, &format!("ready-{CHANNEL}"), &id)?;
            Ok(id)
        })();
        if temp.exists() {
            fs::remove_dir_all(temp)?;
        }
        result
    })();
    let id = result.map_err(|error| format!("Falha ao preparar pacote local: {error}"))?;
    println!("Pacote local {CHANNEL} pronto · {}", &id[..12]);
    Ok(())
}

#[derive(Clone)]
pub struct Installation {
    pub root: PathBuf,
    pub id: String,
}

impl Installation {
    pub fn running(profiles: &Path) -> Option<Self> {
        let root = profiles.parent()?.join("hub-update").canonicalize().ok()?;
        let exe = std::env::current_exe().ok()?;
        let id = exe
            .parent()?
            .strip_prefix(root.join("packages"))
            .ok()?
            .to_str()?;
        valid_id(id).then(|| Self {
            root,
            id: id.into(),
        })
    }

    pub fn executable(&self) -> PathBuf {
        self.root.join("active").join(EXECUTABLE)
    }

    pub fn candidate(&self) -> Option<String> {
        let id = link_id(&self.root, &format!("ready-{CHANNEL}"))?;
        (id != self.id && !self.root.join(format!("rejected-{id}")).exists()).then_some(id)
    }

    pub fn verify(&self, id: &str) -> io::Result<()> {
        if !valid_id(id) {
            return Err(io::Error::other("Identificador de pacote inválido."));
        }
        validate(&self.root.join("packages").join(id), id).map(|_| ())
    }

    pub fn try_publication(&self) -> io::Result<Option<File>> {
        let lock = publication_lock(&self.root)?;
        match lock.try_lock() {
            Ok(()) => Ok(Some(lock)),
            Err(TryLockError::WouldBlock) => Ok(None),
            Err(TryLockError::Error(error)) => Err(error),
        }
    }

    pub fn verified_runtime(&self, profiles: &Path) -> io::Result<Option<PathBuf>> {
        let installed = self.root.join("extension");
        let package = self.root.join("packages").join(&self.id);
        let packaged = package.join("extension");
        if link_id(&self.root, "active").as_deref() != Some(self.id.as_str()) {
            return Err(io::Error::other(
                "O executável em uso não pertence ao pacote ativo.",
            ));
        }
        let manifest = validate(&package, &self.id)?;
        verify_drawer_protocol(&packaged)?;
        if extension_digest(&installed)? != extension_digest(&packaged)? {
            return Err(io::Error::other(
                "A extensão instalada não corresponde ao pacote ativo.",
            ));
        }
        verify_profile_paths(profiles, &installed)?;
        Ok((manifest.format == 2).then(|| package.join(SWAY_RUNTIME)))
    }

    pub fn activate(&self, id: &str) -> io::Result<()> {
        let lock = publication_lock(&self.root)?;
        lock.lock()?;
        self.verify(id)?;
        verify_profile_paths(
            &self.root.with_file_name("chrome-app"),
            &self.root.join("extension"),
        )?;
        replace_link(&self.root, "previous", &self.id)?;
        install_extension(&self.root, id)?;
        replace_link(&self.root, "active", id)
    }

    pub fn commit(&self) -> io::Result<()> {
        release::record_active(&self.root)?;
        fs::remove_file(self.root.join("previous"))
    }

    pub fn recover(&self) -> io::Result<Option<String>> {
        let lock = publication_lock(&self.root)?;
        lock.lock()?;
        let Some(previous) = link_id(&self.root, "previous") else {
            return Ok(None);
        };
        // The process can be from the failed edition, but both editions share the same channel.
        self.verify(&previous)?;
        if let Some(failed) = link_id(&self.root, "active").filter(|id| *id != previous) {
            fs::write(self.root.join(format!("rejected-{failed}")), [])?;
        }
        install_extension(&self.root, &previous)?;
        replace_link(&self.root, "active", &previous)?;
        fs::remove_file(self.root.join("previous"))?;
        Ok(Some(previous))
    }
}

pub fn clear(dir: &Path, name: &str) -> io::Result<()> {
    match fs::remove_file(dir.join(name)) {
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(()),
        result => result,
    }
}

pub fn publish(dir: &Path, name: &str, value: &str) -> io::Result<()> {
    let temp = dir.join(format!(".{name}-{}", std::process::id()));
    let result = fs::write(&temp, value).and_then(|_| fs::rename(&temp, dir.join(name)));
    if result.is_err() {
        let _ = fs::remove_file(temp);
    }
    result
}

pub fn request(dir: &Path, id: &str) -> io::Result<()> {
    let temp = dir.join(format!(".request-{}", std::process::id()));
    fs::write(&temp, id)?;
    let result = fs::hard_link(&temp, dir.join(REQUEST));
    fs::remove_file(temp)?;
    match result {
        Err(error) if error.kind() == io::ErrorKind::AlreadyExists => Ok(()),
        result => result,
    }
}

pub fn is_requested(dir: &Path) -> io::Result<bool> {
    dir.join(REQUEST).try_exists()
}

fn work_lock(dir: &Path) -> io::Result<File> {
    File::options()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(dir.join("update-work.lock"))
}

pub fn try_job(dir: &Path) -> io::Result<Option<File>> {
    let lock = work_lock(dir)?;
    match lock.try_lock_shared() {
        Ok(()) if !is_requested(dir)? => Ok(Some(lock)),
        Ok(()) | Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(error)) => Err(error),
    }
}

pub fn admit(dir: &Path) -> io::Result<File> {
    try_job(dir)?.ok_or_else(|| io::Error::other("O Hub está aguardando para atualizar."))
}

pub fn drained(dir: &Path) -> io::Result<Option<File>> {
    let lock = work_lock(dir)?;
    match lock.try_lock() {
        Ok(()) => Ok(Some(lock)),
        Err(TryLockError::WouldBlock) => Ok(None),
        Err(TryLockError::Error(error)) => Err(error),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_unpacked_profiles_bound_to_the_installed_bundle() -> io::Result<()> {
        let dir =
            std::env::temp_dir().join(format!("pokeafk-extension-path-{}", std::process::id()));
        let profiles = dir.join("chrome-app");
        let default = profiles.join("conta-1/Default");
        let target = dir.join("hub-update/extension");
        fs::create_dir_all(&default)?;
        fs::create_dir_all(&target)?;
        assert!(verify_profile_paths(&profiles, &target).is_ok());
        let prefs = default.join("Preferences");
        let write_prefs = |file, location, path: &Path| {
            let id = crate::chrome_restock::EXTENSION_ORIGIN
                .trim_start_matches("chrome-extension://")
                .trim_end_matches('/');
            let data = serde_json::json!({"extensions":{"settings":{
                id:{"location":location,"path":path}
            }}});
            fs::write(file, serde_json::to_vec(&data)?)
        };
        write_prefs(&prefs, 4, &dir.join("checkout/extension"))?;
        assert!(verify_profile_paths(&profiles, &target).is_err());
        write_prefs(&prefs, 4, &target)?;
        assert!(verify_profile_paths(&profiles, &target).is_ok());
        let secure = default.join("Secure Preferences");
        write_prefs(&secure, 4, &dir.join("other/extension"))?;
        assert!(verify_profile_paths(&profiles, &target).is_err());
        fs::remove_file(&secure)?;
        fs::remove_dir(&target)?;
        symlink(&default, &target)?;
        assert!(verify_profile_paths(&profiles, &target).is_err());
        fs::remove_dir_all(dir)
    }

    #[test]
    fn rejects_a_split_drawer_protocol_before_packaging() -> io::Result<()> {
        let dir = std::env::temp_dir().join(format!("pokeafk-protocol-{}", std::process::id()));
        fs::create_dir(&dir)?;
        fs::write(dir.join("content.js"), "// pokeafk-drawer-protocol: 2\n")?;
        fs::write(dir.join("worker.js"), "// old\n")?;
        assert!(verify_drawer_protocol(&dir).is_err());
        let before = extension_digest(&dir)?;
        fs::write(dir.join("worker.js"), "// pokeafk-drawer-protocol: 2\n")?;
        assert!(verify_drawer_protocol(&dir).is_ok());
        assert_ne!(before, extension_digest(&dir)?);
        fs::remove_dir_all(dir)
    }

    #[test]
    fn drains_existing_work_and_rejects_duplicate_requests() -> io::Result<()> {
        let dir = std::env::temp_dir().join(format!("pokeafk-update-lock-{}", std::process::id()));
        fs::create_dir(&dir)?;
        let running = admit(&dir)?;
        request(&dir, "first")?;
        request(&dir, "second")?;
        assert_eq!(fs::read_to_string(dir.join(REQUEST))?, "first");
        assert!(try_job(&dir)?.is_none());
        assert!(drained(&dir)?.is_none());
        running.unlock()?;
        let exclusive = drained(&dir)?.unwrap();
        clear(&dir, REQUEST)?;
        assert!(try_job(&dir)?.is_none());
        exclusive.unlock()?;
        assert!(try_job(&dir)?.is_some());
        fs::remove_dir_all(dir)
    }
}
