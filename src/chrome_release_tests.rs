use super::*;
use serde_json::{Value, json};
use std::sync::atomic::{AtomicUsize, Ordering};

const ASSET: &str = "pokeafk-hub-linux-x86_64.tar.gz";
const DEV: bool = CHANNEL.as_bytes()[0] == b'd';

struct Fixture {
    root: std::path::PathBuf,
    automation: std::path::PathBuf,
    installation: Installation,
}

impl Fixture {
    fn new() -> io::Result<Self> {
        static NEXT: AtomicUsize = AtomicUsize::new(0);
        let root = std::env::temp_dir().join(format!(
            "pokeafk-release-test-{}-{}",
            std::process::id(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        let automation = root.join("automacao");
        crate::private_dir(&automation)?;
        let update = root.join("hub-update");
        fs::create_dir_all(update.join("packages"))?;
        let package = root.join("initial");
        make_package(&package, "0.1.0", CHANNEL, &platform())?;
        let id = bundle_id(&package)?;
        store_package(&update, &package, &id)?;
        replace_link(&update, "active", &id)?;
        Ok(Self {
            automation,
            root,
            installation: Installation { root: update, id },
        })
    }

    fn release(&self, tag: &str, channel: &str, platform: &str, known: bool) -> io::Result<Value> {
        let package = self.root.join("fixture");
        if package.exists() {
            fs::remove_dir_all(&package)?;
        }
        make_package(&package, tag, channel, platform)?;
        let encoder = flate2::write::GzEncoder::new(
            File::create(self.root.join(ASSET))?,
            flate2::Compression::fast(),
        );
        let mut tar = tar::Builder::new(encoder);
        for name in [EXECUTABLE, METADATA, CHECKSUMS] {
            tar.append_path_with_name(package.join(name), name)?;
        }
        tar.append_dir_all("extension", package.join("extension"))?;
        tar.into_inner()?.finish()?;
        fs::write(
            self.root.join(NOTES),
            serde_json::to_vec(&json!({
                "version":tag,
                "title":"Atualização do Hub",
                "items":[{"title":"Progresso", "summary":"Acompanhe o download na barra."}]
            }))?,
        )?;
        let asset = |name| -> io::Result<Value> {
            Ok(json!({
                "name": name,
                "browser_download_url": format!("https://github.com/{REPO}/releases/download/{tag}/{name}"),
                "digest": format!("sha256:{}", hash_file(&self.root, name)?),
                "size": known.then_some(self.root.join(name).metadata()?.len())
            }))
        };
        Ok(json!({
            "tag_name":tag, "draft":false, "prerelease":channel == "dev",
            "assets":[asset(ASSET)?, asset(NOTES)?]
        }))
    }

    fn run(&self, releases: Value, interrupted: bool) -> io::Result<()> {
        fs::write(self.root.join("api"), serde_json::to_vec(&releases)?)?;
        let previous_offer = fs::read_to_string(self.automation.join(OFFER)).ok();
        let transport = |url: &str, asset: bool| {
            let file = if asset {
                url.rsplit_once('/').unwrap().1
            } else {
                "api"
            };
            if file == NOTES {
                let state: Value =
                    serde_json::from_slice(&fs::read(self.automation.join(DOWNLOAD)).unwrap())
                        .unwrap();
                let expected = &releases[0]["assets"][0]["size"];
                assert_eq!(&state["total_bytes"], expected);
                assert_eq!(
                    state["received_bytes"],
                    self.root.join(ASSET).metadata().unwrap().len()
                );
                assert_eq!(
                    fs::read_to_string(self.automation.join(OFFER)).ok(),
                    previous_offer
                );
            }
            if file == ASSET && interrupted {
                let mut command = Command::new("/bin/sh");
                command.args(["-c", "printf 'parte do pacote'; exit 18"]);
                return command;
            }
            let mut command = Command::new("/usr/bin/cat");
            command.arg(self.root.join(file));
            command
        };
        let result = prepare(&self.installation, &self.automation, &transport);
        assert!(!self.automation.join(DOWNLOAD).exists());
        assert!(!self.installation.root.join(".remote-download").exists());
        result
    }
}

impl Drop for Fixture {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.root);
    }
}

fn make_package(dir: &Path, tag: &str, channel: &str, platform: &str) -> io::Result<()> {
    fs::create_dir_all(dir.join("extension"))?;
    for name in ["content.js", "worker.js"] {
        fs::write(dir.join("extension").join(name), "// pokeafk-drawer-protocol: 2\n")?;
    }
    fs::write(
        dir.join("extension/manifest.json"),
        br#"{"manifest_version":3,"background":{"service_worker":"worker.js"},"content_scripts":[]}"#,
    )?;
    fs::write(dir.join(EXECUTABLE), "#!/bin/sh\nexit 1\n")?;
    use std::os::unix::fs::PermissionsExt;
    fs::set_permissions(dir.join(EXECUTABLE), fs::Permissions::from_mode(0o700))?;
    fs::write(
        dir.join(METADATA),
        serde_json::to_vec(&json!({
            "format": 1, "version": tag, "channel": channel, "platform": platform
        }))?,
    )?;
    fs::write(dir.join(CHECKSUMS), super::super::checksums(dir)?)
}

fn tag(sequence: u64) -> String {
    if DEV {
        format!("dev-{sequence}-0123456789ab")
    } else {
        format!("v0.{sequence}.0")
    }
}

#[test]
fn prepares_notes_and_keeps_the_active_package_until_apply() -> io::Result<()> {
    for known in [true, false] {
        let fixture = Fixture::new()?;
        let tag = tag(20);
        let release = fixture.release(&tag, CHANNEL, &platform(), known)?;
        fs::write(fixture.automation.join(DOWNLOAD), "interrompido")?;
        fixture.run(json!([release]), false)?;
        let installation = &fixture.installation;
        assert_eq!(
            link_id(&installation.root, "active"),
            Some(installation.id.clone())
        );
        let id = installation.candidate().expect("pacote pronto");
        let notes: ReleaseNotes = serde_json::from_slice(&fs::read(
            fixture.automation.join(format!("update-notes-{id}.json")),
        )?)?;
        assert_eq!(notes.version, tag);
        let profiles = fixture.root.join("chrome-app/conta-1");
        fs::create_dir_all(&profiles)?;
        fs::write(profiles.join("Preferences"), "perfil descartável")?;
        fs::write(profiles.join("History"), "histórico descartável")?;
        installation.activate(&id)?;
        assert_eq!(
            Command::new(installation.executable()).status()?.code(),
            Some(1)
        );
        assert_eq!(installation.recover()?, Some(installation.id.clone()));
        assert!(installation.candidate().is_none());
        assert_eq!(
            fs::read_to_string(profiles.join("Preferences"))?,
            "perfil descartável"
        );
        assert_eq!(
            fs::read_to_string(profiles.join("History"))?,
            "histórico descartável"
        );
    }
    Ok(())
}


#[test]
fn sway_runtime_is_verified_with_the_release_and_rolled_back_with_it() -> io::Result<()> {
    let fixture = Fixture::new()?;
    let release_tag = tag(20);
    let mut release = fixture.release(&release_tag, CHANNEL, &platform(), true)?;
    let packaged = fixture.root.join("fixture");
    let versioned_runtime = packaged.join("sway-runtime");
    fs::create_dir(&versioned_runtime)?;
    fs::create_dir(versioned_runtime.join("lib-hub-dpi"))?;
    for file in [
        "sway",
        "swaymsg",
        "lib-hub-dpi/libwlroots-0.20.so",
        "LICENSE.sway",
        "LICENSE.wlroots",
    ] {
        fs::write(versioned_runtime.join(file), format!("test runtime: {file}"))?;
    }
    let initial = &fixture.installation;
    let profiles = fixture.root.join("chrome-app");
    super::super::install_extension(&initial.root, &initial.id)?;
    assert_eq!(initial.verified_runtime(&profiles)?, (None, None));
    use std::os::unix::fs::PermissionsExt;
    for name in ["sway", "swaymsg"] {
        fs::set_permissions(versioned_runtime.join(name), fs::Permissions::from_mode(0o700))?;
    }

    let marker = packaged.join(METADATA);
    let mut manifest: Value = serde_json::from_slice(&fs::read(&marker)?)?;
    manifest["format"] = json!(2);
    fs::write(&marker, serde_json::to_vec(&manifest)?)?;
    fs::write(packaged.join(CHECKSUMS), super::super::checksums(&packaged)?)?;

    let encoder = flate2::write::GzEncoder::new(
        File::create(fixture.root.join(ASSET))?,
        flate2::Compression::fast(),
    );
    let mut tar = tar::Builder::new(encoder);
    for name in [EXECUTABLE, METADATA, CHECKSUMS] {
        tar.append_path_with_name(packaged.join(name), name)?;
    }
    for name in ["extension", "sway-runtime"] {
        tar.append_dir_all(name, packaged.join(name))?;
    }
    tar.into_inner()?.finish()?;
    release["assets"][0]["digest"] = json!(format!("sha256:{}", hash_file(&fixture.root, ASSET)?));
    release["assets"][0]["size"] = json!(fixture.root.join(ASSET).metadata()?.len());

    fixture.run(json!([release]), false)?;
    assert_eq!(link_id(&initial.root, "active").as_deref(), Some(initial.id.as_str()));
    let id = initial.candidate().expect("package with compositor ready");
    initial.verify(&id)?;
    let sidecar = initial.root.join("packages").join(&id).join("sway-runtime");
    assert!(!allowed_path(Path::new("sway-runtime/unlisted"), false));
    assert!(!allowed_path(Path::new("sway-runtime/lib-hub-dpi/other.so"), false));
    assert_ne!(sidecar.join("sway").metadata()?.permissions().mode() & 0o100, 0);
    let lib = sidecar.join("lib-hub-dpi/libwlroots-0.20.so");
    fs::write(&lib, "modification")?;
    assert!(initial.activate(&id).is_err());
    assert_eq!(link_id(&initial.root, "active").as_deref(), Some(initial.id.as_str()));
    let original_lib = versioned_runtime.join("lib-hub-dpi/libwlroots-0.20.so");
    fs::remove_file(&lib)?;
    std::os::unix::fs::symlink(&original_lib, &lib)?;
    assert!(initial.verify(&id).is_err(), "a symlink is not a packaged library");
    fs::remove_file(&lib)?;
    fs::copy(&original_lib, &lib)?;
    fs::create_dir(sidecar.join("unlisted"))?;
    assert!(initial.verify(&id).is_err());
    fs::remove_dir(sidecar.join("unlisted"))?;
    initial.activate(&id)?;
    let active = Installation { root: initial.root.clone(), id };
    assert_eq!(active.verified_runtime(&profiles)?, (Some(sidecar), None));
    assert_eq!(initial.recover()?.as_deref(), Some(initial.id.as_str()));
    assert_eq!(initial.verified_runtime(&profiles)?, (None, None));
    assert!(!initial.root.join("active/sway-runtime").exists());
    assert!(initial.candidate().is_none());
    Ok(())
}

#[test]
fn extracts_only_known_webkit_files_and_marks_helpers_executable() -> io::Result<()> {
    let fixture = Fixture::new()?;
    let dest = fixture.root.join("extract-webkit");
    fs::create_dir(&dest)?;
    let path = Path::new("webkit-runtime/libexec/webkitgtk-6.0/WebKitWebProcess");
    assert!(!allowed_path(&path.with_file_name("UnexpectedProcess"), false));
    assert!(!allowed_path(Path::new("webkit-runtime/libexec/unexpected"), true));
    assert!(!allowed_path(path, true));
    let archive = fixture.root.join("webkit.tar.gz");
    let write_archive = |kind: tar::EntryType| -> io::Result<()> {
        let encoder = flate2::write::GzEncoder::new(File::create(&archive)?, flate2::Compression::fast());
        let mut tar = tar::Builder::new(encoder);
        let mut header = tar::Header::new_ustar();
        header.set_mode(0o600);
        header.set_entry_type(kind);
        header.set_size(0);
        if kind.is_symlink() {
            header.set_link_name("/dev/null")?;
        }
        tar.append_data(&mut header, path, io::empty())?;
        tar.into_inner()?.finish()?;
        Ok(())
    };
    write_archive(tar::EntryType::Symlink)?;
    assert!(extract(File::open(&archive)?, &dest).is_err());
    assert!(!dest.join(path).exists());
    write_archive(tar::EntryType::Regular)?;
    extract(File::open(&archive)?, &dest)?;
    use std::os::unix::fs::PermissionsExt;
    assert_ne!(dest.join(path).metadata()?.permissions().mode() & 0o100, 0);
    Ok(())
}

#[cfg(feature = "dev-logs")]
#[test]
fn logs_each_remote_update_attempt_with_safe_stage_codes() -> io::Result<()> {
    let fixture = Fixture::new()?;
    let tag = tag(20);
    let release = fixture.release(&tag, CHANNEL, &platform(), true)?;
    assert!(fixture.run(json!([release.clone()]), true).is_err());
    fixture.run(json!([release]), false)?;

    let events: Vec<_> = crate::chrome_activity::recent(&fixture.automation)?
        .into_iter()
        .filter(|activity| activity.event.starts_with("atualizador_remoto_"))
        .collect();
    let codes: Vec<_> = events
        .iter()
        .map(|activity| activity.event.as_str())
        .collect();
    assert_eq!(
        codes,
        [
            "atualizador_remoto_busca",
            "atualizador_remoto_release_encontrada",
            "atualizador_remoto_download_iniciado",
            "atualizador_remoto_falha_download",
            "atualizador_remoto_busca",
            "atualizador_remoto_release_encontrada",
            "atualizador_remoto_download_iniciado",
            "atualizador_remoto_download_concluido",
            "atualizador_remoto_verificacao_iniciada",
            "atualizador_remoto_verificacao_concluida",
            "atualizador_remoto_pronto",
        ]
    );
    let fixture_path = fixture.root.to_string_lossy();
    assert!(events[3].message.contains(&tag));
    assert!(events[3].message.contains("Motivo: Other"));
    assert_eq!(events[3].level, "erro");
    assert!(events.iter().all(|activity| {
        !activity.message.contains("https://")
            && !activity.message.contains(ASSET)
            && !activity.message.contains("parte do pacote")
            && !activity.message.contains("exit status")
            && !activity.message.contains(fixture_path.as_ref())
    }));
    assert!(events[0].message.contains("Hub "));
    assert!(events.iter().all(|activity| {
        (activity.event == "atualizador_remoto_busca" || activity.message.contains(&tag))
            && (activity.event == "atualizador_remoto_busca"
                || !activity.event.contains("_falha_")
                || activity.message.contains("Hub "))
    }));
    Ok(())
}

#[test]
fn rejects_incomplete_tampered_or_incompatible_releases_and_preserves_offer() -> io::Result<()> {
    let fixture = Fixture::new()?;
    let initial = fixture.release(&tag(10), CHANNEL, &platform(), true)?;
    fixture.run(json!([initial]), false)?;
    let offered = fixture.installation.candidate().expect("oferta anterior");
    let good = fixture.release(&tag(20), CHANNEL, &platform(), true)?;
    assert!(fixture.run(json!([good.clone()]), true).is_err());

    let mut bad_origin = good.clone();
    bad_origin["assets"][0]["browser_download_url"] = json!("https://example.invalid/package");
    assert!(fixture.run(json!([bad_origin]), false).is_err());
    let mut bad_size = good.clone();
    bad_size["assets"][0]["size"] = json!(good["assets"][0]["size"].as_u64().unwrap() + 1);
    assert!(fixture.run(json!([bad_size]), false).is_err());
    let mut bad_digest = good;
    bad_digest["assets"][0]["digest"] = json!(format!("sha256:{}", "0".repeat(64)));
    assert!(fixture.run(json!([bad_digest]), false).is_err());

    let incompatible = fixture.release(&tag(20), CHANNEL, "linux-aarch64", true)?;
    assert!(fixture.run(json!([incompatible]), false).is_err());
    let incompatible = fixture.release(&tag(20), "outro-canal", &platform(), true)?;
    let mut incompatible = incompatible;
    incompatible["prerelease"] = json!(DEV);
    assert!(fixture.run(json!([incompatible]), false).is_err());

    let old = fixture.release(&tag(9), CHANNEL, &platform(), true)?;
    fixture.run(json!([old]), true)?;
    assert_eq!(fixture.installation.candidate(), Some(offered));
    Ok(())
}

#[test]
fn filters_other_channels_and_sorts_version_numbers() -> io::Result<()> {
    let fixture = Fixture::new()?;
    let own = fixture.release(&tag(10), CHANNEL, &platform(), true)?;
    let mut other = own.clone();
    other["tag_name"] = if DEV {
        json!("v99.0.0")
    } else {
        json!("dev-999-0123456789ab")
    };
    other["prerelease"] = json!(!DEV);
    let mut draft = own.clone();
    draft["tag_name"] = json!(tag(900));
    draft["draft"] = json!(true);
    fixture.run(json!([other, draft]), true)?;
    assert!(fixture.installation.candidate().is_none());
    fixture.run(json!([own]), false)?;
    let id = fixture.installation.candidate().unwrap();
    fixture.installation.activate(&id)?;
    fixture.installation.commit()?;
    assert_eq!(
        installed_release(&fixture.installation.root, DEV),
        version(&tag(10), DEV)
    );
    assert!(version(&tag(10), DEV) > version(&tag(9), DEV));
    assert!(!allowed_path(Path::new("extra"), false));
    assert!(!allowed_path(Path::new("extension/../bundle.json"), false));
    assert!(allowed_path(Path::new("extension/plugin/script.js"), false));
    Ok(())
}

#[cfg(feature = "dev-logs")]
#[test]
fn downloads_higher_dev_version_from_later_page() -> io::Result<()> {
    let fixture = Fixture::new()?;
    let current_page = fixture.release(&tag(10), "dev", &platform(), true)?;
    let newer = fixture.release(&tag(20), "dev", &platform(), true)?;
    let mut earlier_page = vec![current_page];
    earlier_page.extend((0..49).map(|patch| {
        json!({"tag_name":format!("v1.0.{patch}"),"draft":false,"prerelease":false,"assets":[]})
    }));
    fs::write(
        fixture.root.join("page1"),
        serde_json::to_vec(&earlier_page)?,
    )?;
    fs::write(fixture.root.join("page2"), serde_json::to_vec(&[newer])?)?;
    let transport = |url: &str, asset: bool| {
        let name = if asset {
            url.rsplit_once('/').unwrap().1
        } else if url.ends_with("&page=1") {
            "page1"
        } else {
            "page2"
        };
        let mut command = Command::new("/usr/bin/cat");
        command.arg(fixture.root.join(name));
        command
    };
    let (_, selected) = candidate(&transport, true, ASSET)?.expect("release dev disponível");
    assert_eq!(selected.tag_name, tag(20));
    prepare(&fixture.installation, &fixture.automation, &transport)?;
    let ready = fixture
        .installation
        .candidate()
        .expect("pacote validado e disponível");
    assert_eq!(
        package_version(&fixture.installation.root, &ready, true),
        version(&tag(20), true)
    );
    assert_eq!(
        link_id(&fixture.installation.root, "active"),
        Some(fixture.installation.id.clone())
    );
    assert!(!fixture.automation.join(REQUEST).exists());
    Ok(())
}

#[test]
fn optional_notes_failures_do_not_block_a_verified_release() -> io::Result<()> {
    let mut blocked = Vec::new();
    for case in [
        "ausente",
        "indisponível",
        "adulterada",
        "inválida",
        "resíduo antigo",
    ] {
        let fixture = Fixture::new()?;
        if case == "resíduo antigo" {
            fixture.release(&tag(10), CHANNEL, &platform(), true)?;
            let package = fixture.root.join("fixture");
            let id = bundle_id(&package)?;
            store_package(&fixture.installation.root, &package, &id)?;
            fs::create_dir(fixture.automation.join(format!("update-notes-{id}.json")))?;
        }

        let mut release = fixture.release(&tag(20), CHANNEL, &platform(), true)?;
        let notes_path = fixture.root.join(NOTES);
        match case {
            "ausente" => {
                release["assets"].as_array_mut().unwrap().pop();
            }
            "indisponível" => fs::remove_file(notes_path)?,
            "adulterada" => {
                release["assets"][1]["digest"] = json!(format!("sha256:{}", "0".repeat(64)));
            }
            "inválida" => {
                fs::write(&notes_path, b"JSON invalido")?;
                release["assets"][1]["size"] = json!(notes_path.metadata()?.len());
                release["assets"][1]["digest"] =
                    json!(format!("sha256:{}", hash_file(&fixture.root, NOTES)?));
            }
            _ => {}
        }
        let installation = &fixture.installation;
        let result = fixture.run(json!([release]), false);
        assert_eq!(
            link_id(&installation.root, "active"),
            Some(installation.id.clone())
        );
        assert!(!fixture.automation.join(REQUEST).exists());
        if let Err(error) = result {
            blocked.push(format!("{case}: {error}"));
            continue;
        }
        let id = installation
            .candidate()
            .expect("pacote verificado disponível");
        installation.verify(&id)?;
        assert_eq!(
            fixture
                .automation
                .join(format!("update-notes-{id}.json"))
                .is_file(),
            case == "resíduo antigo",
            "{case}"
        );
    }
    assert!(
        blocked.is_empty(),
        "ofertas bloqueadas por notas: {blocked:?}"
    );
    Ok(())
}

#[test]
fn cached_package_remains_strict_when_a_notes_sidecar_cannot_be_written() -> io::Result<()> {
    for tampered in [true, false] {
        let fixture = Fixture::new()?;
        let release = fixture.release(&tag(20), CHANNEL, &platform(), true)?;
        let installation = &fixture.installation;
        let package = fixture.root.join("fixture");
        let id = bundle_id(&package)?;
        store_package(&installation.root, &package, &id)?;
        let cached = installation.root.join("packages").join(&id);
        use std::os::unix::fs::MetadataExt;
        let inode = cached.metadata()?.ino();
        if tampered {
            fs::write(cached.join(EXECUTABLE), "executável alterado")?;
        }
        publish(&fixture.automation, OFFER, &id)?;
        let name = format!("update-notes-{id}.json");
        fs::create_dir(fixture.automation.join(&name))?;
        let result = fixture.run(json!([release]), false);
        assert_eq!(
            link_id(&installation.root, "active"),
            Some(installation.id.clone())
        );
        assert!(!fixture.automation.join(REQUEST).exists());

        if tampered {
            assert!(result.is_err());
            assert!(installation.candidate().is_none());
        } else {
            result?;
            assert_eq!(installation.candidate(), Some(id.clone()));
            installation.verify(&id)?;
            assert_eq!(cached.metadata()?.ino(), inode);
            assert!(
                !fixture
                    .automation
                    .join(format!(".{name}-{}", std::process::id()))
                    .exists()
            );
            #[cfg(feature = "dev-logs")]
            {
                let events = crate::chrome_activity::recent(&fixture.automation)?;
                assert!(
                    events
                        .iter()
                        .any(|entry| entry.event == "atualizador_remoto_pronto")
                );
                let diagnostic = events
                    .iter()
                    .find(|entry| entry.event == "atualizador_remoto_notas_indisponiveis")
                    .expect("diagnóstico das notas");
                assert!(!diagnostic.message.contains("https://"));
                assert!(!diagnostic.message.contains(fixture.root.to_str().unwrap()));
                assert!(
                    events
                        .iter()
                        .all(|entry| !entry.event.starts_with("atualizador_remoto_falha_"))
                );
            }
        }
    }
    Ok(())
}

#[test]
#[ignore = "requires the Linux release archive produced by package-release"]
fn linux_archive_installs_and_rolls_back() -> io::Result<()> {
    let fixture = Fixture::new()?;
    let tag = std::env::var("POKEAFK_HUB_RELEASE").unwrap();
    let mut release = fixture.release(&tag, CHANNEL, &platform(), true)?;
    let archive = fixture.root.join(ASSET);
    let size = fs::copy(std::env::var("POKEHUB_ARCHIVE").unwrap(), &archive)?;
    release["assets"][0]["size"] = json!(size);
    release["assets"][0]["digest"] = json!(format!("sha256:{}", hash_file(&fixture.root, ASSET)?));
    fixture.run(json!([release]), false)?;
    let old = &fixture.installation;
    let id = old.candidate().expect("pacote Linux pronto");
    assert_eq!(link_id(&old.root, "active").as_ref(), Some(&old.id));
    old.activate(&id)?;
    let current = Installation { root: old.root.clone(), id };
    let (sway, webkit) = current.verified_runtime(&fixture.root.join("chrome-app"))?;
    assert!(sway.is_none() && webkit.is_some());
    let status = Command::new(current.executable())
        .env_clear()
        .env("HOME", &fixture.root)
        .args(["--telemetria", "status"])
        .status()?;
    assert!(status.success());
    assert_eq!(current.recover()?.as_ref(), Some(&old.id));
    assert_eq!(link_id(&old.root, "active").as_ref(), Some(&old.id));
    assert!(old.candidate().is_none());
    Ok(())
}
