use serde_json::json;
use std::ffi::OsStr;
use std::fs;
use std::io;
use std::path::Path;
use std::process::{Command, Stdio};

const CONSENT: &str = "telemetria-ativada";
const ENDPOINT: Option<&str> = option_env!("POKEAFK_TELEMETRY_URL");

#[derive(Clone, Copy)]
pub(crate) enum Diagnostic {
    UpdateCheck,
    Purchase,
    PurchaseCheckout,
    PurchaseReceipt,
    Sale,
    SaleReceipt,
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
        }
    }
}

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
    report(state, build, Diagnostic::UpdateCheck)
}

pub(crate) fn report_automation_failure(state: &Path, diagnostic: Diagnostic) {
    let Some(build) = option_env!("POKEAFK_HUB_RELEASE") else {
        return;
    };
    if endpoint().is_none() || !enabled(state) || std::env::consts::ARCH != "x86_64" {
        return;
    }
    let state = state.to_path_buf();
    let _ = std::thread::Builder::new()
        .name("pokehub-telemetria".into())
        .spawn(move || {
            let _ = report(&state, build, diagnostic);
        });
}

fn report(state: &Path, build: &str, diagnostic: Diagnostic) -> io::Result<()> {
    if let Some(url) = endpoint()
        && std::env::consts::ARCH == "x86_64"
    {
        report_if_enabled(state, build, diagnostic, |body| {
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
    diagnostic: Diagnostic,
    send: impl FnOnce(&str) -> io::Result<()>,
) -> io::Result<()> {
    if enabled(state) {
        let (code, component, stage) = diagnostic.fields();
        send(
            &json!({
                "schema": 1,
                "code": code,
                "component": component,
                "stage": stage,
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
        report_if_enabled(&state, build, Diagnostic::PurchaseReceipt, &mut capture)?;
        fs::write(state.join(CONSENT), "")?;
        report_if_enabled(&state, build, Diagnostic::UpdateCheck, &mut capture)?;
        report_if_enabled(&state, build, Diagnostic::PurchaseCheckout, &mut capture)?;
        report_if_enabled(&state, build, Diagnostic::SaleReceipt, &mut capture)?;
        configure(&state, OsStr::new("desativar")).unwrap();
        report_if_enabled(&state, build, Diagnostic::SaleReceipt, &mut capture)?;
        fs::remove_dir(&state)?;
        assert_eq!(sent.len(), 3);
        assert_eq!(
            sent[1],
            json!({
                "schema": 1, "code": "purchase_checkout_failed", "component": "purchase", "stage": "checkout",
                "build": build, "platform": "linux-x86_64",
            })
        );
        assert_eq!(
            sent[2],
            json!({
                "schema": 1, "code": "sale_receipt_unconfirmed", "component": "sale", "stage": "receipt",
                "build": build, "platform": "linux-x86_64",
            })
        );
        assert_eq!(
            &sent[..1],
            [json!({
                "schema": 1, "code": "update_check_failed", "component": "updater",
                "stage": "check", "build": build, "platform": "linux-x86_64",
            })]
        );
        Ok(())
    }
}
