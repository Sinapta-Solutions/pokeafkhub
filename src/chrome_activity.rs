use serde::{Deserialize, Serialize};
use std::{
    collections::VecDeque,
    fs::{DirBuilder, File, OpenOptions},
    io::{self, BufRead, BufReader, Write},
    os::unix::fs::{DirBuilderExt, OpenOptionsExt},
    path::Path,
    time::{SystemTime, UNIX_EPOCH},
};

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
}

pub(crate) fn log_revision(dir: &Path) -> Option<(u64, SystemTime)> {
    let metadata = dir.join(LOG_DIRECTORY).join(LOG_FILE).metadata().ok()?;
    Some((metadata.len(), metadata.modified().ok()?))
}

pub(crate) fn record(
    dir: &Path,
    account: Option<u8>,
    level: &str,
    event: &str,
    message: &str,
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

pub(crate) fn recent(dir: &Path) -> io::Result<Vec<Activity>> {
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
    let mut recent = VecDeque::with_capacity(MAX_RECENT_EVENTS);
    for line in BufReader::new(file).lines() {
        let line = line?;
        if let Ok(activity) = serde_json::from_str(&line) {
            if recent.len() == MAX_RECENT_EVENTS {
                recent.pop_front();
            }
            recent.push_back(activity);
        }
    }
    Ok(recent.into())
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
            .trim_matches(|character: char| !character.is_ascii_alphanumeric() && character != '_')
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
            redact_next = (credential || identity) && value.is_none_or(|value| value.is_empty());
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
    use super::{Activity, recent, record};
    use std::{fs, time::SystemTime};

    #[test]
    fn records_and_reads_activity() {
        let dir = std::env::temp_dir().join(format!(
            "pokeafk-activity-{}-{:?}",
            std::process::id(),
            SystemTime::now()
        ));
        record(&dir, Some(2), "sucesso", "reposicao", "poção reposta").unwrap();
        let entries: Vec<Activity> = recent(&dir).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].account, Some(2));
        assert_eq!(entries[0].level, "sucesso");
        assert_eq!(entries[0].event, "reposicao");
        assert_eq!(entries[0].message, "poção reposta");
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
