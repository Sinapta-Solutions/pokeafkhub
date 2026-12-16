use std::path::Path;

pub(crate) const HUB_VERSION: &str = match option_env!("POKEAFK_HUB_RELEASE") {
    Some(version) => version,
    None => env!("CARGO_PKG_VERSION"),
};

pub(crate) fn emit(dir: &Path, account: Option<u8>, level: &str, event: &str, message: &str) {
    emit_with(dir, account, level, event, message, Context::default());
}

#[derive(Default)]
pub(crate) struct Context<'a> {
    pub character: Option<&'a str>,
    pub previous_character: Option<&'a str>,
    pub run_id: Option<&'a str>,
}

pub(crate) fn emit_with(
    dir: &Path,
    account: Option<u8>,
    level: &str,
    event: &str,
    message: &str,
    context: Context<'_>,
) {
    #[cfg(feature = "dev-logs")]
    infrastructure(
        "gravação",
        local::store(dir, account, level, event, message, context)
            .err()
            .as_ref(),
    );
    #[cfg(not(feature = "dev-logs"))]
    let _ = (
        dir,
        account,
        level,
        event,
        message,
        context.character,
        context.previous_character,
        context.run_id,
    );
}

pub(crate) fn shown_error<'a>(
    dir: &Path,
    account: Option<u8>,
    code: &str,
    message: &'a str,
) -> &'a str {
    emit(dir, account, "erro", code, message);
    message
}

pub(crate) fn error_episode<T: Eq>(last: &mut Option<T>, current: Option<T>) -> bool {
    let started = current.is_some() && *last != current;
    *last = current;
    started
}

#[cfg(test)]
#[test]
fn repeated_renders_do_not_hide_a_later_recurrence() {
    let mut previous = None;
    assert_eq!(
        [Some("a"), Some("a"), Some("b"), None, Some("a")]
            .map(|current| error_episode(&mut previous, current)),
        [true, false, true, false, true]
    );
}

#[cfg(feature = "dev-logs")]
pub(crate) use local::*;

#[cfg(feature = "dev-logs")]
mod local {
    use super::{Context, Path};
    use serde::{Deserialize, Serialize};
    use std::{
        collections::VecDeque,
        fs::{DirBuilder, File, OpenOptions},
        io::{self, BufRead, BufReader, Write},
        os::unix::fs::{DirBuilderExt, OpenOptionsExt},
        sync::atomic::{AtomicBool, AtomicU64, Ordering},
        time::{SystemTime, UNIX_EPOCH},
    };

    pub(crate) fn drawer_diagnostic(dir: &Path, account: u8, frame: &serde_json::Value) {
        let Some(fields) = frame.as_object().filter(|fields| fields.len() == 3) else {
            return;
        };
        let Some(version) = fields
            .get("version")
            .and_then(serde_json::Value::as_str)
            .filter(|version| {
                version.len() <= 23
                    && (1..=4).contains(&version.split('.').count())
                    && version.split('.').all(|part| {
                        part.parse::<u16>()
                            .is_ok_and(|_| part.bytes().all(|byte| byte.is_ascii_digit()))
                    })
            })
        else {
            return;
        };
        let Some(code) = fields.get("code").and_then(serde_json::Value::as_str) else {
            return;
        };
        let (level, message) = match code {
            "drawer_unauthorized" => ("erro", "Pedido da gaveta não autorizado."),
            "drawer_document_changed" => ("erro", "A página do PokéAFK mudou."),
            "drawer_identity_changed" => ("erro", "A conta mudou ou está desconectada."),
            "drawer_tabs_multiple" => ("erro", "Mantenha apenas uma aba do PokéAFK aberta."),
            "drawer_tab_missing" => ("erro", "Abra o PokéAFK em uma aba antes de usar a loja."),
            "drawer_tab_loading" => ("erro", "A aba do PokéAFK ainda está carregando."),
            "drawer_bridge_unavailable" => ("erro", "O Hub está desconectado."),
            "drawer_timeout" => (
                "erro",
                "O Hub não respondeu. Confira o estado antes de repetir.",
            ),
            "drawer_invalid_reply" => ("erro", "O Hub retornou uma resposta inválida."),
            "drawer_send_failed" => ("erro", "Não foi possível enviar o pedido ao Hub."),
            "drawer_request_failed" => ("erro", "Falha no pedido da gaveta."),
            "drawer_sent" => ("info", "Pedido da gaveta enviado."),
            "drawer_completed" => ("sucesso", "Pedido da gaveta concluído."),
            "drawer_local_error" => ("erro", "Falha ao comunicar com a gaveta."),
            "summary_effects_not_ready" => ("info", "Resumo · Bônus · Aguardando a página do jogo."),
            "summary_effects_hidden" => ("info", "Resumo · Bônus · A página do jogo está oculta."),
            "summary_effects_launcher_unavailable" => ("info", "Resumo · Bônus · Botão Mecânicas indisponível."),
            "summary_effects_panel" => ("info", "Resumo · Bônus · Janela do jogo aberta."),
            "summary_effects_overlay" => ("info", "Resumo · Bônus · Aviso ou painel sobre o jogo."),
            "summary_effects_activity" => ("info", "Resumo · Bônus · Troca de área ou retorno em andamento."),
            "summary_effects_settings" => ("info", "Resumo · Bônus · Auto ou Ajustes do jogo aberto."),
            "summary_effects_game_busy" => ("info", "Resumo · Bônus · Outro controle do jogo em uso."),
            "summary_effects_identity_changed" => ("info", "Resumo · Bônus · A conta mudou durante a leitura."),
            "summary_effects_mechanics_unavailable" => ("info", "Resumo · Bônus · O painel Mecânicas não abriu."),
            "summary_effects_boosts_unavailable" => ("info", "Resumo · Bônus · Aba Boosts indisponível."),
            "summary_effects_values_unavailable" => ("info", "Resumo · Bônus · Leitura incompleta dos cinco bônus."),
            "summary_collection_pc_button" => ("info", "Resumo · Coleção · Botão do PC indisponível."),
            "summary_collection_pc_open" => ("info", "Resumo · Coleção · O PC não abriu."),
            "summary_collection_pc_box" => ("info", "Resumo · Coleção · Contagem do PC indisponível ou com filtro."),
            "summary_collection_pc_page" => ("info", "Resumo · Coleção · Página do PC incompleta."),
            "summary_collection_menu" => ("info", "Resumo · Coleção · Menu de captura indisponível."),
            "summary_collection_manager" => ("info", "Resumo · Coleção · O painel de capturas não abriu."),
            "summary_collection_list" => ("info", "Resumo · Coleção · Lista de capturas indisponível."),
            "summary_collection_species" => ("info", "Resumo · Coleção · Espécie não localizada na lista Shiny."),
            "summary_collection_history" => ("info", "Resumo · Coleção · Histórico Shiny incompleto."),
            _ => return,
        };
        super::emit(
            dir,
            Some(account),
            level,
            code,
            &format!(
                "{message} Extensão {version} · diagnóstico v1 · Hub {}.",
                super::HUB_VERSION
            ),
        );
    }

    pub(crate) fn drawer_bridge_error(dir: &Path, account: u8, error: &str) {
        let public = match error {
            "Pedido da gaveta inválido."
            | "O valor informado está fora do intervalo permitido."
            | "Estado de Auto inválido."
            | "Lado da gaveta inválido."
            | "O IV mínimo deve estar entre 0 e 100."
            | "Escolha um IV mínimo para T1 ou T2."
            | "Recurso visual indisponível." => error,
            _ => "O Hub não concluiu o pedido da gaveta.",
        };
        let manifest =
            serde_json::from_str::<serde_json::Value>(include_str!("../extension/manifest.json"))
                .ok();
        let version = manifest
            .as_ref()
            .and_then(|item| item["version"].as_str())
            .unwrap_or("indisponível");
        super::shown_error(
            dir,
            Some(account),
            "gaveta.bridge",
            &format!(
                "{public} Extensão empacotada {version} · diagnóstico v1 · Hub {}.",
                super::HUB_VERSION
            ),
        );
    }

    #[derive(Clone)]
    pub(crate) struct AutomationRun {
        id: String,
        character: Option<String>,
    }

    impl AutomationRun {
        pub(crate) fn new(character: Option<&str>) -> Self {
            static NEXT: AtomicU64 = AtomicU64::new(1);
            let sequence = NEXT.fetch_add(1, Ordering::Relaxed);
            let time = SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap_or_default();
            Self {
                id: format!(
                    "{:x}-{:x}-{sequence:x}",
                    time.as_nanos(),
                    std::process::id()
                ),
                character: character.and_then(self::character),
            }
        }

        pub(crate) fn id(&self) -> &str {
            &self.id
        }

        pub(crate) fn emit(&self, dir: &Path, account: u8, level: &str, code: &str, message: &str) {
            super::emit_with(
                dir,
                Some(account),
                level,
                code,
                message,
                Context {
                    character: self.character.as_deref(),
                    run_id: Some(&self.id),
                    ..Context::default()
                },
            );
        }
    }

    const LOG_DIRECTORY: &str = "atividade";
    const LOG_FILE: &str = "eventos.jsonl";
    const LOCK_FILE: &str = "eventos.lock";
    const MAX_RECENT_EVENTS: usize = 300;
    const MAX_FIELD_CHARS: usize = 240;
    const MAX_MESSAGE_CHARS: usize = 500;

    #[derive(Clone, Deserialize, PartialEq, Serialize)]
    pub(crate) struct Activity {
        pub(crate) at_ms: u64,
        pub(crate) account: Option<u8>,
        pub(crate) level: String,
        pub(crate) event: String,
        pub(crate) message: String,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub(crate) character: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub(crate) previous_character: Option<String>,
        #[serde(default, skip_serializing_if = "Option::is_none")]
        pub(crate) run_id: Option<String>,
    }

    pub(crate) fn infrastructure(operation: &str, failure: Option<&io::Error>) {
        static WRITE_FAILED: AtomicBool = AtomicBool::new(false);
        static READ_FAILED: AtomicBool = AtomicBool::new(false);
        let failed = if operation == "gravação" {
            &WRITE_FAILED
        } else {
            &READ_FAILED
        };
        let already_failed = failed.swap(failure.is_some(), Ordering::Relaxed);
        if let Some(error) = failure.filter(|_| !already_failed) {
            eprintln!("Log dev · falha de {operation} ({:?}).", error.kind());
        }
    }

    pub(crate) fn log_revision(dir: &Path) -> Option<(u64, SystemTime)> {
        let metadata = dir.join(LOG_DIRECTORY).join(LOG_FILE).metadata().ok()?;
        Some((metadata.len(), metadata.modified().ok()?))
    }

    pub(super) fn store(
        dir: &Path,
        account: Option<u8>,
        level: &str,
        event: &str,
        message: &str,
        context: Context<'_>,
    ) -> io::Result<()> {
        if account.is_some_and(|account| !(1..=4).contains(&account)) {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "conta de atividade fora do intervalo 1–4",
            ));
        }

        let at_ms = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .map_err(io::Error::other)?
            .as_millis()
            .try_into()
            .map_err(|_| io::Error::other("horário fora do intervalo suportado"))?;
        let activity = Activity {
            at_ms,
            account,
            level: bounded(level, MAX_FIELD_CHARS),
            event: bounded(event, MAX_FIELD_CHARS),
            message: bounded(message, MAX_MESSAGE_CHARS),
            character: context.character.and_then(character),
            previous_character: context.previous_character.and_then(character),
            run_id: context.run_id.map(|id| bounded(id, 48)),
        };
        let mut line = serde_json::to_vec(&activity)?;
        line.push(b'\n');

        let log_dir = dir.join(LOG_DIRECTORY);
        DirBuilder::new()
            .mode(0o700)
            .recursive(true)
            .create(&log_dir)?;
        let lock = OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(false)
            .mode(0o600)
            .open(log_dir.join(LOCK_FILE))?;
        lock.lock()?;
        let mut log = OpenOptions::new()
            .create(true)
            .append(true)
            .mode(0o600)
            .open(log_dir.join(LOG_FILE))?;
        log.write_all(&line)?;
        log.sync_data()
    }

    fn character(name: &str) -> Option<String> {
        let safe = bounded(name, 80);
        (!safe.is_empty()
            && !safe.contains('@')
            && !safe.contains("[redigido]")
            && !safe.contains("://"))
        .then_some(safe)
    }

    pub(crate) fn recent(dir: &Path) -> io::Result<Vec<Activity>> {
        let result = read_recent(dir, MAX_RECENT_EVENTS, |_| true);
        infrastructure("leitura", result.as_ref().err());
        result.map(|mut rows| {
            for row in &mut rows {
                if let Some(name) = &row.character {
                    match &row.previous_character {
                        Some(previous) => row.message.push_str(&format!(" · {previous} → {name}")),
                        None => row.message.push_str(&format!(" · {name}")),
                    }
                }
                if let Some(run_id) = &row.run_id {
                    row.message.push_str(&format!(" · Execução {run_id}"));
                }
            }
            rows
        })
    }

    fn read_recent(
        dir: &Path,
        limit: usize,
        include: impl Fn(&Activity) -> bool,
    ) -> io::Result<Vec<Activity>> {
        let log_dir = dir.join(LOG_DIRECTORY);
        let lock = match File::open(log_dir.join(LOCK_FILE)) {
            Ok(lock) => lock,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error),
        };
        lock.lock_shared()?;
        let file = match File::open(log_dir.join(LOG_FILE)) {
            Ok(file) => file,
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Vec::new()),
            Err(error) => return Err(error),
        };
        let mut recent = VecDeque::with_capacity(limit);
        for line in BufReader::new(file).lines() {
            let line = line?;
            if let Ok(activity) = serde_json::from_str(&line)
                && include(&activity)
            {
                if recent.len() == limit {
                    recent.pop_front();
                }
                recent.push_back(activity);
            }
        }
        Ok(recent.into())
    }

    pub(crate) struct CharacterSession {
        seen: bool,
        current: Option<String>,
    }

    impl CharacterSession {
        pub(crate) fn new(dir: &Path, account: u8) -> Self {
            let history = read_recent(dir, 1, |row| {
                row.account == Some(account)
                    && (row.event.starts_with("sessao.") || row.event == "Sessão do jogo")
            });
            infrastructure("leitura", history.as_ref().err());
            Self {
                seen: history.is_ok_and(|rows| !rows.is_empty()),
                current: None,
            }
        }

        pub(crate) fn observe(
            &mut self,
            dir: &Path,
            account: u8,
            next: Option<&str>,
            disconnected: bool,
        ) {
            let next = next.and_then(character);
            if next == self.current {
                return;
            }
            let (code, message) = match (&self.current, &next) {
                (None, Some(_)) if self.seen => {
                    ("sessao.retorno", "Personagem detectado novamente.")
                }
                (None, Some(_)) => ("sessao.detectado", "Personagem detectado no jogo."),
                (Some(_), Some(_)) => ("sessao.troca", "Personagem trocado na mesma janela."),
                (Some(_), None) if disconnected => ("sessao.desconexao", "A extensão desconectou."),
                (Some(_), None) => ("sessao.perda", "A identidade deixou de ser detectada."),
                (None, None) => return,
            };
            super::emit_with(
                dir,
                Some(account),
                "info",
                code,
                message,
                Context {
                    character: next.as_deref().or(self.current.as_deref()),
                    previous_character: self.current.as_deref().filter(|_| next.is_some()),
                    ..Context::default()
                },
            );
            self.seen |= next.is_some();
            self.current = next;
        }
    }

    fn bounded(value: &str, max_chars: usize) -> String {
        let text = value
            .chars()
            .filter(|character| !character.is_control())
            .take(max_chars)
            .collect::<String>();
        let mut output = String::new();
        let mut redact_next = false;
        for word in text.split_whitespace() {
            let lower = word.to_ascii_lowercase();
            if redact_next {
                append_bounded(&mut output, "[redigido]", max_chars);
                redact_next = matches!(lower.as_str(), "bearer" | "basic");
                continue;
            }
            let (key, value) = word
                .find(|character| matches!(character, '=' | ':'))
                .map_or((word, None), |separator| {
                    (&word[..separator], Some(&word[separator + 1..]))
                });
            let key = key
                .trim_matches(|character: char| {
                    !character.is_ascii_alphanumeric() && character != '_'
                })
                .to_ascii_lowercase();
            let credential = matches!(
                key.as_str(),
                "token"
                    | "access_token"
                    | "refresh_token"
                    | "api_key"
                    | "password"
                    | "passwd"
                    | "senha"
                    | "secret"
                    | "credential"
                    | "authorization"
                    | "bearer"
                    | "cookie"
            );
            let identity = matches!(
                key.as_str(),
                "email"
                    | "identity"
                    | "username"
                    | "user_id"
                    | "account_id"
                    | "player_id"
                    | "character"
                    | "character_name"
            );
            let email = word.contains('@')
                && word.split_once('@').is_some_and(|(_, domain)| {
                    domain
                        .trim_matches(|c: char| !c.is_ascii_alphanumeric() && c != '.')
                        .contains('.')
                });
            let url = word
                .trim_start_matches(|character: char| !character.is_ascii_alphanumeric())
                .to_ascii_lowercase()
                .starts_with("http://")
                || word
                    .trim_start_matches(|character: char| !character.is_ascii_alphanumeric())
                    .to_ascii_lowercase()
                    .starts_with("https://");
            let token = word.len() >= 40
                && word.chars().all(|character| {
                    character.is_ascii_alphanumeric() || matches!(character, '_' | '-' | '.')
                })
                && word.chars().any(|character| character.is_ascii_digit())
                && word
                    .chars()
                    .any(|character| character.is_ascii_alphabetic());
            if credential || identity && value.is_some() || email || url || token {
                append_bounded(&mut output, "[redigido]", max_chars);
                redact_next =
                    (credential || identity) && value.is_none_or(|value| value.is_empty());
            } else {
                append_bounded(&mut output, word, max_chars);
            }
        }
        output
    }

    fn append_bounded(output: &mut String, word: &str, max_chars: usize) {
        let separator = usize::from(!output.is_empty());
        if output.chars().count() + separator + word.chars().count() <= max_chars {
            if separator != 0 {
                output.push(' ');
            }
            output.push_str(word);
        }
    }

    #[cfg(test)]
    mod tests {
        use super::{Activity, CharacterSession, recent};
        use crate::chrome_activity::{emit, shown_error};
        use std::{fs, time::SystemTime};

        #[test]
        fn records_and_reads_activity() {
            let dir = std::env::temp_dir().join(format!(
                "pokeafk-activity-{}-{:?}",
                std::process::id(),
                SystemTime::now()
            ));
            let log = dir.join("atividade");
            fs::create_dir_all(&log).unwrap();
            fs::write(log.join("eventos.lock"), "").unwrap();
            fs::write(log.join("eventos.jsonl"), "{\"at_ms\":1,\"account\":2,\"level\":\"info\",\"event\":\"antigo\",\"message\":\"Legado\"}\n").unwrap();
            emit(&dir, Some(2), "sucesso", "reposicao", "poção reposta");
            for _ in 0..2 {
                assert_eq!(
                    shown_error(&dir, None, "teste.erro", "Falha. token=falso"),
                    "Falha. token=falso"
                );
            }
            let entries: Vec<Activity> = recent(&dir).unwrap();
            assert_eq!(entries.len(), 4);
            assert!(entries[0].character.is_none());
            assert_eq!(entries[1].account, Some(2));
            assert_eq!(entries[1].level, "sucesso");
            assert_eq!(entries[1].event, "reposicao");
            assert_eq!(entries[1].message, "poção reposta");
            assert_eq!(entries[2].message, "Falha. [redigido]");
            assert_eq!(entries[3].event, "teste.erro");
            fs::remove_dir_all(dir).unwrap();
        }

        #[test]
        fn records_only_character_transitions_and_remembers_across_bridge_connections() {
            let dir = std::env::temp_dir().join(format!(
                "pokehub-sessao-{}-{:?}",
                std::process::id(),
                SystemTime::now()
            ));
            let mut session = CharacterSession::new(&dir, 2);
            for name in [
                None,
                Some("Atlas"),
                Some("Atlas"),
                Some("Vega"),
                None,
                None,
                Some("Vega"),
            ] {
                session.observe(&dir, 2, name, false);
            }
            session.observe(&dir, 2, None, true);
            CharacterSession::new(&dir, 2).observe(&dir, 2, Some("Vega"), false);
            let rows = recent(&dir).unwrap();
            assert_eq!(
                rows.iter()
                    .map(|row| row.event.as_str())
                    .collect::<Vec<_>>(),
                [
                    "sessao.detectado",
                    "sessao.troca",
                    "sessao.perda",
                    "sessao.retorno",
                    "sessao.desconexao",
                    "sessao.retorno"
                ]
            );
            assert_eq!(rows[1].previous_character.as_deref(), Some("Atlas"));
            assert_eq!(rows[1].character.as_deref(), Some("Vega"));
            fs::remove_dir_all(dir).unwrap();
        }

        #[test]
        fn redacts_private_tokens_but_keeps_operation_details() {
            let token = "a1".repeat(24);
            let message = super::bounded(
                &format!(
                    "Reposto 2 poções para player@example.com em https://game.invalid/request access_token=abc123 Authorization: Bearer shorttoken {token} Control 12 ₽45"
                ),
                super::MAX_MESSAGE_CHARS,
            );
            assert!(!message.contains("player@example.com"));
            assert!(!message.contains("https://"));
            assert!(!message.contains("abc123"));
            assert!(!message.contains("shorttoken"));
            assert!(!message.contains(&token));
            assert!(message.contains("Reposto 2 poções"));
            assert!(message.contains("Control 12 ₽45"));
        }
    }
}

#[cfg(all(test, not(feature = "dev-logs")))]
#[test]
fn public_errors_keep_the_message_without_creating_a_log() {
    let dir = std::env::temp_dir().join(format!("pokehub-public-log-{}", std::process::id()));
    assert_eq!(shown_error(&dir, None, "teste.erro", "Falha."), "Falha.");
    assert!(!dir.join("atividade").exists());
}
