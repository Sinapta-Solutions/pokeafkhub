use super::{OrderEntry, Window};
use rusqlite::{
    Connection, OpenFlags, OptionalExtension, Transaction, TransactionBehavior, params,
};
use std::{
    collections::BTreeMap,
    fs::{self, File, OpenOptions},
    io::{self, Read},
    os::unix::fs::{MetadataExt, OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const DATABASE: &str = "historico.sqlite3";
const SCHEMA_VERSION: i64 = 1;

#[derive(Debug)]
pub(super) struct HistoryData {
    pub elapsed: u64,
    pub orders: Vec<OrderEntry>,
}

struct LegacyRow {
    end: usize,
    payload: String,
    entry: OrderEntry,
}

#[derive(Default, PartialEq, Eq)]
struct Totals(BTreeMap<String, (u128, u128)>);

impl Totals {
    fn add(&mut self, entry: &OrderEntry) {
        let total = self.0.entry(entry.kind.clone()).or_default();
        total.0 += u128::from(entry.quantity);
        total.1 += u128::from(entry.amount.unwrap_or_default());
    }
}

struct LegacyFiles {
    history_path: PathBuf,
    window_path: PathBuf,
    history: Option<File>,
    history_signature: Option<Vec<u8>>,
    window_signature: Option<Vec<u8>>,
    history_bytes: Option<Vec<u8>>,
    window_bytes: Option<Vec<u8>>,
}

struct AccountState {
    since: Option<u64>,
    first_sequence: i64,
    history_signature: Option<Vec<u8>>,
    window_signature: Option<Vec<u8>>,
}

fn invalid(message: impl Into<String>) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message.into())
}

fn database_error(error: rusqlite::Error) -> io::Error {
    io::Error::other(error)
}

fn validate_account(account: u8) -> io::Result<()> {
    if (1..=4).contains(&account) {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "a conta do histórico deve estar entre 1 e 4",
        ))
    }
}

fn timestamp_key(timestamp: u64) -> String {
    format!("{timestamp:020}")
}

fn decode_timestamp(value: Option<String>) -> io::Result<Option<u64>> {
    value
        .map(|value| {
            if value.len() != 20 || !value.bytes().all(|byte| byte.is_ascii_digit()) {
                return Err(invalid("timestamp inválido no estado SQLite do histórico"));
            }
            value
                .parse()
                .map_err(|_| invalid("timestamp inválido no estado SQLite do histórico"))
        })
        .transpose()
}

fn signature(metadata: &fs::Metadata) -> io::Result<Vec<u8>> {
    serde_json::to_vec(&(metadata.len(), metadata.mtime(), metadata.mtime_nsec()))
        .map_err(io::Error::other)
}

fn signature_at(path: &Path) -> io::Result<Option<Vec<u8>>> {
    match fs::metadata(path) {
        Ok(metadata) => signature(&metadata).map(Some),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(None),
        Err(error) => Err(error),
    }
}

fn same_signature(left: &Option<Vec<u8>>, right: &Option<Vec<u8>>) -> bool {
    left == right
}

fn read_legacy_file(path: &Path, capture: bool) -> io::Result<(Option<Vec<u8>>, Option<Vec<u8>>)> {
    let mut file = match File::open(path) {
        Ok(file) => file,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok((None, None)),
        Err(error) => return Err(error),
    };
    file.lock_shared()?;
    let before = signature(&file.metadata()?)?;
    let mut bytes = capture.then(Vec::new);
    if let Some(bytes) = &mut bytes {
        file.read_to_end(bytes)?;
    }
    let after = signature(&file.metadata()?)?;
    let at_path = signature_at(path)?;
    if before != after || !same_signature(&Some(after.clone()), &at_path) {
        return Err(invalid(format!(
            "a origem legada mudou durante a leitura: {}",
            path.display()
        )));
    }
    Ok((Some(after), bytes))
}

impl LegacyFiles {
    fn open(dir: &Path, account: u8, capture: bool) -> io::Result<Self> {
        let history_path = dir.join(format!("resumo-{account}-historico.jsonl"));
        let window_path = dir.join(format!("resumo-{account}-inicio.json"));
        let mut history = match File::open(&history_path) {
            Ok(file) => Some(file),
            Err(error) if error.kind() == io::ErrorKind::NotFound => None,
            Err(error) => return Err(error),
        };
        let (history_signature, history_bytes) = if let Some(file) = history.as_mut() {
            file.lock_shared()?;
            let before = signature(&file.metadata()?)?;
            let mut bytes = capture.then(Vec::new);
            if let Some(bytes) = &mut bytes {
                file.read_to_end(bytes)?;
            }
            let after = signature(&file.metadata()?)?;
            let at_path = signature_at(&history_path)?;
            if before != after || !same_signature(&Some(after.clone()), &at_path) {
                return Err(invalid(format!(
                    "a origem legada mudou durante a leitura: {}",
                    history_path.display()
                )));
            }
            (Some(after), bytes)
        } else {
            (None, capture.then(Vec::new))
        };
        let (window_signature, window_bytes) = read_legacy_file(&window_path, capture)?;
        Ok(Self {
            history_path,
            window_path,
            history,
            history_signature,
            window_signature,
            history_bytes,
            window_bytes,
        })
    }

    fn verify_unchanged(&self) -> io::Result<()> {
        if let Some(file) = &self.history
            && !same_signature(
                &Some(signature(&file.metadata()?)?),
                &self.history_signature,
            )
        {
            return Err(invalid(
                "o histórico JSONL mudou durante a transação SQLite",
            ));
        }
        if !same_signature(&signature_at(&self.history_path)?, &self.history_signature)
            || !same_signature(&signature_at(&self.window_path)?, &self.window_signature)
        {
            return Err(invalid(
                "os arquivos legados mudaram após a migração; o banco SQLite foi preservado",
            ));
        }
        Ok(())
    }
}

fn open_connection(dir: &Path) -> io::Result<Connection> {
    let path = dir.join(DATABASE);
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .mode(0o600)
        .open(&path)?;
    drop(file);
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
    let mut connection = Connection::open_with_flags(
        &path,
        OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_FULL_MUTEX,
    )
    .map_err(database_error)?;
    connection
        .busy_timeout(Duration::from_secs(10))
        .map_err(database_error)?;
    connection
        .pragma_update(None, "journal_mode", "DELETE")
        .map_err(database_error)?;
    connection
        .pragma_update(None, "synchronous", "FULL")
        .map_err(database_error)?;

    let transaction = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(database_error)?;
    let version: i64 = transaction
        .pragma_query_value(None, "user_version", |row| row.get(0))
        .map_err(database_error)?;
    match version {
        0 => {
            transaction
                .execute_batch(
                    "CREATE TABLE history (
                        sequence INTEGER PRIMARY KEY AUTOINCREMENT,
                        account INTEGER NOT NULL CHECK(account BETWEEN 1 AND 4),
                        ts_key TEXT NOT NULL CHECK(length(ts_key) = 20),
                        payload_json TEXT NOT NULL
                    );
                    CREATE INDEX history_account_sequence
                        ON history(account, sequence);
                    CREATE INDEX history_account_ts_sequence
                        ON history(account, ts_key, sequence);
                    CREATE TABLE account_state (
                        account INTEGER PRIMARY KEY CHECK(account BETWEEN 1 AND 4),
                        migration_complete INTEGER NOT NULL CHECK(migration_complete = 1),
                        since_key TEXT CHECK(since_key IS NULL OR length(since_key) = 20),
                        first_sequence INTEGER NOT NULL CHECK(first_sequence > 0),
                        legacy_history_signature BLOB,
                        legacy_window_signature BLOB,
                        imported_count INTEGER NOT NULL CHECK(imported_count >= 0)
                    );
                    PRAGMA user_version = 1;",
                )
                .map_err(database_error)?;
        }
        SCHEMA_VERSION => {}
        _ => {
            return Err(invalid(format!(
                "versão SQLite do histórico não compatível: {version}"
            )));
        }
    }
    transaction.commit().map_err(database_error)?;
    Ok(connection)
}

fn parse_rows(bytes: &[u8]) -> io::Result<Vec<LegacyRow>> {
    let mut rows = Vec::new();
    let mut start = 0;
    for (index, byte) in bytes.iter().enumerate() {
        if *byte == b'\n' {
            rows.push(parse_row(&bytes[start..index], index + 1)?);
            start = index + 1;
        }
    }
    if start < bytes.len() {
        rows.push(parse_row(&bytes[start..], bytes.len())?);
    }
    Ok(rows)
}

fn parse_row(bytes: &[u8], end: usize) -> io::Result<LegacyRow> {
    let payload = std::str::from_utf8(bytes)
        .map_err(|error| invalid(format!("linha JSONL não UTF-8: {error}")))?
        .to_owned();
    let entry = serde_json::from_str(&payload)
        .map_err(|error| invalid(format!("linha inválida no histórico JSONL: {error}")))?;
    Ok(LegacyRow {
        end,
        payload,
        entry,
    })
}

fn marker(
    bytes: Option<&[u8]>,
    history_len: usize,
    rows: &[LegacyRow],
) -> io::Result<(Option<u64>, usize)> {
    let Some(bytes) = bytes else {
        return Ok((None, 0));
    };
    let window: Window = serde_json::from_slice(bytes)
        .map_err(|error| invalid(format!("marcador legado inválido: {error}")))?;
    let offset = usize::try_from(window.offset)
        .map_err(|_| invalid("offset do marcador legado fora do intervalo"))?;
    if offset > history_len
        || (offset > 0
            && offset < history_len
            && bytes_at_boundary(offset, rows, history_len).is_err())
    {
        return Err(invalid(
            "offset do marcador legado fora de um limite de linha",
        ));
    }
    let visible_index = rows.partition_point(|row| row.end <= offset);
    Ok((Some(window.since), visible_index))
}

fn bytes_at_boundary(offset: usize, rows: &[LegacyRow], history_len: usize) -> io::Result<()> {
    if offset == history_len || rows.iter().any(|row| row.end == offset) {
        Ok(())
    } else {
        Err(invalid("offset do marcador legado no meio de uma linha"))
    }
}

fn state(transaction: &Transaction<'_>, account: u8) -> io::Result<Option<AccountState>> {
    let result = transaction
        .query_row(
            "SELECT migration_complete, since_key, first_sequence,
                    legacy_history_signature, legacy_window_signature
             FROM account_state WHERE account = ?1",
            [account],
            |row| {
                let complete: i64 = row.get(0)?;
                let since: Option<String> = row.get(1)?;
                let first_sequence: i64 = row.get(2)?;
                let history_signature: Option<Vec<u8>> = row.get(3)?;
                let window_signature: Option<Vec<u8>> = row.get(4)?;
                Ok((
                    complete,
                    since,
                    first_sequence,
                    history_signature,
                    window_signature,
                ))
            },
        )
        .optional()
        .map_err(database_error)?;
    result
        .map(
            |(complete, since, first_sequence, history_signature, window_signature)| {
                if complete != 1 || first_sequence < 1 {
                    return Err(invalid("estado de migração SQLite inconsistente"));
                }
                Ok(AccountState {
                    since: decode_timestamp(since)?,
                    first_sequence,
                    history_signature,
                    window_signature,
                })
            },
        )
        .transpose()
}

fn ensure_account(
    transaction: &Transaction<'_>,
    dir: &Path,
    account: u8,
) -> io::Result<(AccountState, LegacyFiles)> {
    if let Some(state) = state(transaction, account)? {
        let files = LegacyFiles::open(dir, account, false)?;
        if !same_signature(&state.history_signature, &files.history_signature)
            || !same_signature(&state.window_signature, &files.window_signature)
        {
            return Err(invalid(
                "os arquivos legados foram alterados após a migração; mantenha o banco SQLite para recuperação",
            ));
        }
        return Ok((state, files));
    }

    let files = LegacyFiles::open(dir, account, true)?;
    let bytes = files.history_bytes.as_deref().unwrap_or_default();
    let rows = parse_rows(bytes)?;
    let (since, visible_index) = marker(files.window_bytes.as_deref(), bytes.len(), &rows)?;
    let existing: i64 = transaction
        .query_row(
            "SELECT count(*) FROM history WHERE account = ?1",
            [account],
            |row| row.get(0),
        )
        .map_err(database_error)?;
    if existing != 0 {
        return Err(invalid(
            "há linhas SQLite sem estado de migração; importação interrompida com segurança",
        ));
    }

    let mut ids = Vec::with_capacity(rows.len());
    let mut expected_totals = Totals::default();
    for row in &rows {
        transaction
            .execute(
                "INSERT INTO history(account, ts_key, payload_json) VALUES (?1, ?2, ?3)",
                params![account, timestamp_key(row.entry.ts), row.payload],
            )
            .map_err(database_error)?;
        ids.push(transaction.last_insert_rowid());
        expected_totals.add(&row.entry);
    }
    let expected_count = i64::try_from(rows.len())
        .map_err(|_| invalid("histórico legado excede o limite de contagem SQLite"))?;
    let mut actual_count = 0_i64;
    let mut actual_totals = Totals::default();
    {
        let mut statement = transaction
            .prepare("SELECT payload_json FROM history WHERE account = ?1 ORDER BY sequence")
            .map_err(database_error)?;
        let mut cursor = statement.query([account]).map_err(database_error)?;
        while let Some(row) = cursor.next().map_err(database_error)? {
            let payload: String = row.get(0).map_err(database_error)?;
            let entry: OrderEntry = serde_json::from_str(&payload).map_err(|error| {
                invalid(format!("registro SQLite inválido após importação: {error}"))
            })?;
            if rows
                .get(actual_count as usize)
                .map(|legacy| legacy.payload.as_str())
                != Some(payload.as_str())
            {
                return Err(invalid("conteúdo SQLite divergente da origem JSONL"));
            }
            actual_count += 1;
            actual_totals.add(&entry);
        }
    }
    if actual_count != expected_count || actual_totals != expected_totals {
        return Err(invalid(
            "contagem ou totais SQLite divergentes da origem JSONL",
        ));
    }
    let first_sequence = ids
        .get(visible_index)
        .copied()
        .or_else(|| ids.last().and_then(|id| id.checked_add(1)))
        .unwrap_or(1);
    let since_key = since.map(timestamp_key);
    transaction
        .execute(
            "INSERT INTO account_state(
                account, migration_complete, since_key, first_sequence,
                legacy_history_signature, legacy_window_signature, imported_count
             ) VALUES (?1, 1, ?2, ?3, ?4, ?5, ?6)",
            params![
                account,
                since_key,
                first_sequence,
                files.history_signature,
                files.window_signature,
                expected_count
            ],
        )
        .map_err(database_error)?;
    files.verify_unchanged()?;
    Ok((
        AccountState {
            since,
            first_sequence,
            history_signature: files.history_signature.clone(),
            window_signature: files.window_signature.clone(),
        },
        files,
    ))
}

fn with_account<T>(
    dir: &Path,
    account: u8,
    operation: impl FnOnce(&Transaction<'_>, &mut AccountState) -> io::Result<T>,
) -> io::Result<T> {
    validate_account(account)?;
    let mut connection = open_connection(dir)?;
    let transaction = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(database_error)?;
    let (mut state, legacy) = ensure_account(&transaction, dir, account)?;
    let value = operation(&transaction, &mut state)?;
    legacy.verify_unchanged()?;
    transaction.commit().map_err(database_error)?;
    Ok(value)
}

pub(super) fn begin(dir: &Path, account: u8, timestamp: u64) -> io::Result<()> {
    with_account(dir, account, |transaction, state| {
        if state.since.is_none() {
            transaction
                .execute(
                    "UPDATE account_state SET since_key = ?1 WHERE account = ?2",
                    params![timestamp_key(timestamp), account],
                )
                .map_err(database_error)?;
            state.since = Some(timestamp);
        }
        Ok(())
    })
}

pub(super) fn record_orders(
    dir: &Path,
    account: u8,
    mut entries: Vec<OrderEntry>,
    timestamp: u64,
) -> io::Result<()> {
    if entries.is_empty() {
        return Ok(());
    }
    with_account(dir, account, |transaction, _| {
        for entry in &mut entries {
            entry.ts = timestamp;
            let payload = serde_json::to_string(entry)?;
            transaction
                .execute(
                    "INSERT INTO history(account, ts_key, payload_json) VALUES (?1, ?2, ?3)",
                    params![account, timestamp_key(timestamp), payload],
                )
                .map_err(database_error)?;
        }
        Ok(())
    })
}

pub(super) fn reset(dir: &Path, account: u8, timestamp: u64) -> io::Result<()> {
    with_account(dir, account, |transaction, state| {
        let last: Option<i64> = transaction
            .query_row(
                "SELECT max(sequence) FROM history WHERE account = ?1",
                [account],
                |row| row.get(0),
            )
            .map_err(database_error)?;
        state.first_sequence = last
            .unwrap_or_default()
            .checked_add(1)
            .ok_or_else(|| invalid("a sequência do histórico esgotou o intervalo SQLite"))?;
        state.since = Some(timestamp);
        transaction
            .execute(
                "UPDATE account_state
                 SET since_key = ?1, first_sequence = ?2 WHERE account = ?3",
                params![timestamp_key(timestamp), state.first_sequence, account],
            )
            .map_err(database_error)?;
        Ok(())
    })
}

pub(super) fn read(
    dir: &Path,
    account: u8,
    minimum_timestamp: Option<u64>,
) -> io::Result<HistoryData> {
    with_account(dir, account, |transaction, state| {
        let mut result = HistoryData {
            elapsed: state
                .since
                .map(|since| {
                    SystemTime::now()
                        .duration_since(UNIX_EPOCH)
                        .unwrap_or_default()
                        .as_secs()
                        .saturating_sub(since)
                })
                .unwrap_or_default(),
            orders: Vec::new(),
        };
        let mut push_rows = |statement: &mut rusqlite::Statement<'_>,
                             values: &[&dyn rusqlite::ToSql]| {
            let mut cursor = statement.query(values).map_err(database_error)?;
            while let Some(row) = cursor.next().map_err(database_error)? {
                let payload: String = row.get(0).map_err(database_error)?;
                result.orders.push(
                    serde_json::from_str(&payload)
                        .map_err(|error| invalid(format!("registro SQLite inválido: {error}")))?,
                );
            }
            Ok::<(), io::Error>(())
        };
        if let Some(minimum_timestamp) = minimum_timestamp {
            let mut statement = transaction
                .prepare(
                    "SELECT payload_json FROM history INDEXED BY history_account_ts_sequence
                     WHERE account = ?1 AND sequence >= ?2 AND ts_key >= ?3
                     ORDER BY sequence DESC",
                )
                .map_err(database_error)?;
            push_rows(
                &mut statement,
                &[
                    &account,
                    &state.first_sequence,
                    &timestamp_key(minimum_timestamp),
                ],
            )?;
        } else {
            let mut statement = transaction
                .prepare(
                    "SELECT payload_json FROM history
                     WHERE account = ?1 AND sequence >= ?2 ORDER BY sequence DESC",
                )
                .map_err(database_error)?;
            push_rows(&mut statement, &[&account, &state.first_sequence])?;
        }
        Ok(result)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::chrome_dashboard::{PokemonSale, ReceiptDetails, ReceiptLine};
    use std::{io::Write, sync::Barrier, thread, time::Instant};

    fn temp_dir() -> PathBuf {
        let nanos = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir =
            std::env::temp_dir().join(format!("pokeafk-history-{}-{nanos}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        dir
    }

    fn entry(kind: &str, name: &str) -> OrderEntry {
        OrderEntry {
            ts: 0,
            kind: kind.into(),
            name: name.into(),
            quantity: 1,
            amount: Some(25),
            iv: None,
            minimum_iv: None,
            pokemon: None,
            receipt: None,
        }
    }

    fn count(dir: &Path, account: u8) -> i64 {
        let connection = Connection::open(dir.join(DATABASE)).unwrap();
        connection
            .query_row(
                "SELECT count(*) FROM history WHERE account = ?1",
                [account],
                |row| row.get(0),
            )
            .unwrap()
    }

    #[test]
    fn imports_accounts_once_preserves_same_second_order_and_keeps_unknown_data() {
        let dir = temp_dir();
        let first = r#"{"ts":50,"kind":"venda","name":"tier legado","quantity":1,"amount":25,"iv":null,"minimum_iv":null,"pokemon":{"tier":9,"shiny":false,"nature":null,"sprite":null,"price":25,"level":null},"extra":"preservado"}"#;
        let second = r#"{"ts":50,"kind":"compra","name":"compra","quantity":3,"amount":75,"iv":null,"minimum_iv":null,"receipt":{"partial":false,"stock_after":4,"lines":[{"name":"Item","quantity":3,"level":null,"price":25}]}}"#;
        let first_source = format!("{first}\n{second}\n").into_bytes();
        fs::write(dir.join("resumo-1-historico.jsonl"), &first_source).unwrap();
        fs::write(
            dir.join("resumo-2-historico.jsonl"),
            format!(
                "{}\n",
                serde_json::to_string(&entry("venda", "loot")).unwrap()
            ),
        )
        .unwrap();

        let imported = read(&dir, 1, None).unwrap();
        assert_eq!(
            imported
                .orders
                .iter()
                .map(|order| order.name.as_str())
                .collect::<Vec<_>>(),
            ["compra", "tier legado"]
        );
        assert_eq!(imported.orders[0].ts, 50);
        assert_eq!(imported.orders[1].pokemon.as_ref().unwrap().tier, 9);
        assert_eq!(imported.orders[1].sold_tier(), None);
        assert_eq!(read(&dir, 2, None).unwrap().orders[0].name, "loot");
        assert!(read(&dir, 3, None).unwrap().orders.is_empty());
        assert_eq!(read(&dir, 1, None).unwrap().orders.len(), 2);
        assert_eq!(count(&dir, 1), 2);
        assert_eq!(count(&dir, 2), 1);
        assert_eq!(
            fs::read(dir.join("resumo-1-historico.jsonl")).unwrap(),
            first_source
        );
        let connection = Connection::open(dir.join(DATABASE)).unwrap();
        let payload: String = connection
            .query_row(
                "SELECT payload_json FROM history
                 WHERE account = 1 AND payload_json LIKE '%tier legado%'",
                [],
                |row| row.get(0),
            )
            .unwrap();
        assert!(payload.contains(r#""extra":"preservado""#));
        assert!(payload.contains(r#""tier":9"#));
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn invalid_import_and_marker_leave_no_partial_state_then_retry_once() {
        let dir = temp_dir();
        let valid = serde_json::to_string(&entry("compra", "válida")).unwrap();
        let invalid_history = format!("{valid}\n{{\"ts\":\n");
        let history_path = dir.join("resumo-1-historico.jsonl");
        fs::write(&history_path, &invalid_history).unwrap();
        let original = fs::read(&history_path).unwrap();
        assert_eq!(
            read(&dir, 1, None).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        assert_eq!(fs::read(&history_path).unwrap(), original);
        assert_eq!(count(&dir, 1), 0);
        let connection = Connection::open(dir.join(DATABASE)).unwrap();
        let state_count: i64 = connection
            .query_row("SELECT count(*) FROM account_state", [], |row| row.get(0))
            .unwrap();
        assert_eq!(state_count, 0);

        fs::write(
            &history_path,
            format!(
                "{valid}\n{}\n",
                serde_json::to_string(&entry("venda", "segunda")).unwrap()
            ),
        )
        .unwrap();
        fs::write(
            dir.join("resumo-1-inicio.json"),
            serde_json::to_vec(&Window {
                since: 10,
                offset: 4,
            })
            .unwrap(),
        )
        .unwrap();
        assert_eq!(
            read(&dir, 1, None).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        assert_eq!(count(&dir, 1), 0);

        fs::write(
            dir.join("resumo-1-inicio.json"),
            serde_json::to_vec(&Window {
                since: 10,
                offset: 0,
            })
            .unwrap(),
        )
        .unwrap();
        assert_eq!(read(&dir, 1, None).unwrap().orders.len(), 2);
        assert_eq!(read(&dir, 1, None).unwrap().orders.len(), 2);
        assert_eq!(count(&dir, 1), 2);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn changed_legacy_files_block_writes_until_the_backup_is_restored() {
        let dir = temp_dir();
        let history_path = dir.join("resumo-1-historico.jsonl");
        let original_history = format!(
            "{}\n",
            serde_json::to_string(&entry("venda", "original")).unwrap()
        );
        let history_modified;
        fs::write(&history_path, &original_history).unwrap();
        history_modified = fs::metadata(&history_path).unwrap().modified().unwrap();
        let window_path = dir.join("resumo-1-inicio.json");
        let original_window = serde_json::to_vec(&Window {
            since: 10,
            offset: 0,
        })
        .unwrap();
        fs::write(&window_path, &original_window).unwrap();
        let window_modified = fs::metadata(&window_path).unwrap().modified().unwrap();

        assert_eq!(read(&dir, 1, None).unwrap().orders.len(), 1);
        OpenOptions::new()
            .append(true)
            .open(&history_path)
            .unwrap()
            .write_all(
                format!(
                    "{}\n",
                    serde_json::to_string(&entry("venda", "rollback")).unwrap()
                )
                .as_bytes(),
            )
            .unwrap();
        assert_eq!(
            read(&dir, 1, None).unwrap_err().kind(),
            io::ErrorKind::InvalidData
        );
        assert!(record_orders(&dir, 1, vec![entry("venda", "blocked")], 20).is_err());
        assert_eq!(count(&dir, 1), 1);

        fs::write(&history_path, original_history).unwrap();
        OpenOptions::new()
            .write(true)
            .open(&history_path)
            .unwrap()
            .set_times(std::fs::FileTimes::new().set_modified(history_modified))
            .unwrap();
        fs::write(&window_path, original_window).unwrap();
        OpenOptions::new()
            .write(true)
            .open(&window_path)
            .unwrap()
            .set_times(std::fs::FileTimes::new().set_modified(window_modified))
            .unwrap();
        assert_eq!(read(&dir, 1, None).unwrap().orders[0].name, "original");
        assert_eq!(count(&dir, 1), 1);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn batch_failure_rolls_back_receipt_details_and_tier_rows() {
        let dir = temp_dir();
        read(&dir, 1, None).unwrap();
        let connection = Connection::open(dir.join(DATABASE)).unwrap();
        connection
            .execute_batch(
                "CREATE TRIGGER injected_batch_failure BEFORE INSERT ON history
                 WHEN NEW.payload_json LIKE '%\"name\":\"falha\"%'
                 BEGIN SELECT RAISE(ABORT, 'falha injetada'); END;",
            )
            .unwrap();

        let mut pokemon = entry("venda", "Pokémon detalhado");
        pokemon.pokemon = Some(PokemonSale {
            tier: 3,
            shiny: false,
            nature: Some("Firme".into()),
            sprite: None,
            price: Some(100),
            level: Some(12),
        });
        let mut tier_only = entry("venda", "tier-only");
        tier_only.iv = Some(7);
        let mut receipt = entry("venda", "recibo");
        receipt.receipt = Some(ReceiptDetails {
            partial: false,
            stock_after: Some(4),
            lines: vec![ReceiptLine {
                name: "Loot".into(),
                quantity: 1,
                level: Some(12),
                price: Some(25),
            }],
        });
        assert!(
            record_orders(
                &dir,
                1,
                vec![
                    receipt.clone(),
                    pokemon.clone(),
                    tier_only.clone(),
                    entry("venda", "falha")
                ],
                100,
            )
            .is_err()
        );
        assert_eq!(count(&dir, 1), 0);

        connection
            .execute_batch("DROP TRIGGER injected_batch_failure;")
            .unwrap();
        let mut purchase = entry("compra", "Ultra Ball");
        purchase.quantity = 4;
        let loot = entry("venda", "Loot");
        record_orders(
            &dir,
            1,
            vec![purchase, receipt, pokemon, tier_only, loot],
            100,
        )
        .unwrap();
        let orders = read(&dir, 1, None).unwrap().orders;
        assert_eq!(orders.len(), 5);
        assert_eq!(orders[0].ts, 100);
        assert_eq!(
            orders
                .iter()
                .filter(|order| order.receipt.is_some())
                .count(),
            1
        );
        assert_eq!(
            orders
                .iter()
                .filter(|order| order.pokemon.is_some())
                .count(),
            1
        );
        assert_eq!(orders.iter().filter(|order| order.iv.is_some()).count(), 1);
        assert_eq!(
            orders.iter().filter(|order| order.kind == "compra").count(),
            1
        );
        assert_eq!(
            orders.iter().filter(|order| order.name == "Loot").count(),
            1
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn concurrent_batches_are_account_isolated_and_reset_uses_sequence_at_same_second() {
        let dir = temp_dir();
        record_orders(&dir, 1, vec![entry("compra", "antes")], 100).unwrap();
        record_orders(&dir, 2, vec![entry("venda", "outra conta")], 100).unwrap();
        reset(&dir, 1, 100).unwrap();
        record_orders(&dir, 1, vec![entry("venda", "depois")], 100).unwrap();
        assert_eq!(
            read(&dir, 1, Some(100))
                .unwrap()
                .orders
                .iter()
                .map(|order| order.name.as_str())
                .collect::<Vec<_>>(),
            ["depois"]
        );
        assert_eq!(read(&dir, 2, None).unwrap().orders[0].name, "outra conta");
        assert_eq!(count(&dir, 1), 2);

        let barrier = std::sync::Arc::new(Barrier::new(5));
        let mut workers = Vec::new();
        for worker in 0..4 {
            let dir = dir.clone();
            let barrier = barrier.clone();
            workers.push(thread::spawn(move || {
                barrier.wait();
                let entries = (0..5)
                    .map(|index| entry("compra", &format!("{worker}-{index}")))
                    .collect();
                record_orders(&dir, 3, entries, 200).unwrap();
            }));
        }
        barrier.wait();
        for worker in workers {
            worker.join().unwrap();
        }
        let concurrent = read(&dir, 3, None).unwrap().orders;
        assert_eq!(concurrent.len(), 20);
        assert_eq!(
            concurrent
                .iter()
                .map(|order| order.name.as_str())
                .collect::<std::collections::HashSet<_>>()
                .len(),
            20
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn period_query_uses_the_time_index_for_a_large_history() {
        let dir = temp_dir();
        read(&dir, 1, None).unwrap();
        let connection = open_connection(&dir).unwrap();
        let transaction = connection.unchecked_transaction().unwrap();
        {
            let mut statement = transaction
                .prepare(
                    "INSERT INTO history(account, ts_key, payload_json)
                     VALUES (1, ?1, ?2)",
                )
                .unwrap();
            let mut old = entry("venda", "antiga");
            for _ in 0..100_000 {
                old.ts = 1;
                statement
                    .execute(params![
                        timestamp_key(1),
                        serde_json::to_string(&old).unwrap()
                    ])
                    .unwrap();
            }
            for index in 0..100 {
                let mut recent = entry("venda", &format!("recente-{index}"));
                recent.ts = 10_000;
                statement
                    .execute(params![
                        timestamp_key(10_000),
                        serde_json::to_string(&recent).unwrap()
                    ])
                    .unwrap();
            }
        }
        transaction.commit().unwrap();

        let mut plan = Vec::new();
        let mut statement = connection
            .prepare(
                "EXPLAIN QUERY PLAN SELECT payload_json FROM history
                 INDEXED BY history_account_ts_sequence
                 WHERE account = 1 AND sequence >= 1 AND ts_key >= '00000000000000010000'
                 ORDER BY sequence DESC",
            )
            .unwrap();
        let rows = statement
            .query_map([], |row| row.get::<_, String>(3))
            .unwrap();
        for row in rows {
            plan.push(row.unwrap());
        }
        assert!(
            plan.join(" ").contains("history_account_ts_sequence"),
            "{plan:?}"
        );

        let started = Instant::now();
        let visible = read(&dir, 1, Some(10_000)).unwrap().orders;
        let elapsed = started.elapsed();
        assert_eq!(visible.len(), 100);
        eprintln!("período de 100/100100 eventos: {elapsed:?}; plano={plan:?}");
        fs::remove_dir_all(dir).unwrap();
    }
}
