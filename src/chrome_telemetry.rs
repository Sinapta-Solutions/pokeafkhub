use serde_json::json;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::Path;
use std::process::{Command, Stdio};

const CONSENT: &str = "telemetria-ativada";
const ENDPOINT: Option<&str> = option_env!("POKEAFK_TELEMETRY_URL");

fn enabled(state: &Path) -> bool {
    fs::symlink_metadata(state.join(CONSENT)).is_ok_and(|info| info.is_file())
}

fn endpoint() -> Option<&'static str> {
    ENDPOINT.filter(|url| url.starts_with("https://") && url.ends_with("/v1/errors"))
}

pub fn configure(state: &Path, choice: &OsStr) -> Result<(), String> {
    match choice.to_str() {
        Some("ativar") if endpoint().is_none() => {
            return Err("O envio de erros está indisponível nesta edição.".into());
        }
        Some("ativar") => {
            crate::private_dir(state)
                .and_then(|()| {
                    match fs::OpenOptions::new()
                        .write(true)
                        .create_new(true)
                        .open(state.join(CONSENT))
                    {
                        Ok(_) => Ok(()),
                        Err(error)
                            if error.kind() == io::ErrorKind::AlreadyExists && enabled(state) =>
                        {
                            Ok(())
                        }
                        Err(error) => Err(error),
                    }
                })
                .map_err(|error| error.to_string())?;
        }
        Some("desativar") => {
            crate::chrome_update::clear(state, CONSENT).map_err(|error| error.to_string())?
        }
        Some("status") => {}
        _ => return Err("Use --telemetria ativar, desativar ou status.".into()),
    }
    println!(
        "Envio opcional de erros: {}.",
        if endpoint().is_none() {
            "indisponível nesta edição"
        } else if enabled(state) {
            "ativado"
        } else {
            "desativado"
        }
    );
    Ok(())
}

pub fn report_update_check(state: &Path, build: &str) -> io::Result<()> {
    if let Some(url) = endpoint()
        && std::env::consts::ARCH == "x86_64"
    {
        report_if_enabled(state, build, |body| {
            let status = Command::new("/usr/bin/curl")
                .args([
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
                    body,
                    "--",
                    url,
                ])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .status()?;
            if !status.success() {
                return Err(io::Error::other("Falha no envio do diagnóstico."));
            }
            Ok(())
        })?;
    }
    Ok(())
}

fn report_if_enabled(
    state: &Path,
    build: &str,
    send: impl FnOnce(&str) -> io::Result<()>,
) -> io::Result<()> {
    if enabled(state) {
        send(
            &json!({
                "schema": 1,
                "code": "update_check_failed",
                "component": "updater",
                "stage": "check",
                "build": build,
                "platform": "linux-x86_64",
            })
            .to_string(),
        )?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn consent_controls_sending_the_exact_allowed_fields() -> io::Result<()> {
        let state =
            std::env::temp_dir().join(format!("pokehub-telemetry-test-{}", std::process::id()));
        fs::create_dir(&state)?;
        let build = "dev-42-0123456789ab";
        let mut sent = vec![];
        let mut capture = |body: &str| {
            sent.push(serde_json::from_str::<serde_json::Value>(body)?);
            Ok(())
        };
        report_if_enabled(&state, build, &mut capture)?;
        fs::write(state.join(CONSENT), "")?;
        report_if_enabled(&state, build, &mut capture)?;
        configure(&state, OsStr::new("desativar")).unwrap();
        report_if_enabled(&state, build, &mut capture)?;
        fs::remove_dir(&state)?;
        assert_eq!(
            sent,
            [json!({
                "schema": 1, "code": "update_check_failed", "component": "updater",
                "stage": "check", "build": build, "platform": "linux-x86_64",
            })]
        );
        Ok(())
    }
}
