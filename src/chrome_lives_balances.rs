use rusqlite::{Connection, OpenFlags, TransactionBehavior, params};
use std::{
    collections::BTreeMap,
    fs::{self, OpenOptions},
    io,
    os::unix::fs::{OpenOptionsExt, PermissionsExt},
    path::{Path, PathBuf},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

const DATABASE: &str = "balances.sqlite3";

#[derive(Debug, PartialEq, Eq)]
pub(super) enum Observation {
    Stored,
    Unchanged,
    Stale,
}

fn database_error(error: rusqlite::Error) -> io::Error {
    io::Error::other(error)
}

fn invalid(message: &'static str) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, message)
}

fn validate_owner(slot: u8, viewer: &str) -> io::Result<()> {
    if (1..=4).contains(&slot) && super::valid_slug(viewer) {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "perfil Twitch inválido para persistência do saldo",
        ))
    }
}

fn validate_key(slot: u8, viewer: &str, slug: &str) -> io::Result<()> {
    validate_owner(slot, viewer)?;
    if super::valid_slug(slug) {
        Ok(())
    } else {
        Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "canal Twitch inválido para persistência do saldo",
        ))
    }
}

fn path(dir: &Path) -> PathBuf {
    dir.join(DATABASE)
}

fn open_read(dir: &Path) -> io::Result<Connection> {
    let connection = Connection::open_with_flags(
        path(dir),
        OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_FULL_MUTEX,
    )
    .map_err(database_error)?;
    connection
        .busy_timeout(Duration::from_millis(50))
        .map_err(database_error)?;
    Ok(connection)
}

fn open_write(dir: &Path) -> io::Result<Connection> {
    let path = path(dir);
    let file = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .mode(0o600)
        .open(&path)?;
    drop(file);
    fs::set_permissions(&path, fs::Permissions::from_mode(0o600))?;
    let connection = Connection::open_with_flags(
        path,
        OpenFlags::SQLITE_OPEN_READ_WRITE
            | OpenFlags::SQLITE_OPEN_CREATE
            | OpenFlags::SQLITE_OPEN_FULL_MUTEX,
    )
    .map_err(database_error)?;
    connection
        .busy_timeout(Duration::from_millis(50))
        .map_err(database_error)?;
    Ok(connection)
}

fn has_table(connection: &Connection) -> io::Result<bool> {
    connection
        .query_row(
            "SELECT EXISTS(
                SELECT 1 FROM sqlite_master
                WHERE type = 'table' AND name = 'channel_balance'
            )",
            [],
            |row| row.get(0),
        )
        .map_err(database_error)
}

#[cfg(test)]
fn stored_row(
    connection: &Connection,
    slot: u8,
    viewer: &str,
    slug: &str,
) -> io::Result<Option<(i64, i64)>> {
    use rusqlite::OptionalExtension;
    let row = connection
        .query_row(
            "SELECT points, updated_at_ms FROM channel_balance
             WHERE slot = ?1 AND viewer = ?2 AND slug = ?3",
            params![slot, viewer, slug],
            |row| Ok((row.get::<_, i64>(0)?, row.get::<_, i64>(1)?)),
        )
        .optional()
        .map_err(database_error)?;
    if let Some((points, updated_at_ms)) = row
        && (points < 0 || points as u64 > super::rewards::MAX_POINTS || updated_at_ms < 0)
    {
        return Err(invalid("saldo inválido no SQLite privado da Twitch"));
    }
    Ok(row)
}

fn now_ms() -> io::Result<i64> {
    let elapsed = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_err(io::Error::other)?;
    i64::try_from(elapsed.as_millis())
        .map_err(|_| io::Error::other("timestamp do saldo fora do limite"))
}

pub(super) fn load(dir: &Path, slot: u8, viewer: &str) -> io::Result<BTreeMap<String, u64>> {
    validate_owner(slot, viewer)?;
    if !path(dir).try_exists()? {
        return Ok(BTreeMap::new());
    }
    let connection = open_read(dir)?;
    if !has_table(&connection)? {
        return Ok(BTreeMap::new());
    }
    let mut statement = connection
        .prepare(
            "SELECT slug, points, updated_at_ms FROM channel_balance
             WHERE slot = ?1 AND viewer = ?2",
        )
        .map_err(database_error)?;
    let mut rows = statement
        .query(params![slot, viewer])
        .map_err(database_error)?;
    let mut balances = BTreeMap::new();
    while let Some(row) = rows.next().map_err(database_error)? {
        let slug = row.get::<_, String>(0).map_err(database_error)?;
        let points = row.get::<_, i64>(1).map_err(database_error)?;
        let updated_at_ms = row.get::<_, i64>(2).map_err(database_error)?;
        if !super::valid_slug(&slug)
            || points < 0
            || points as u64 > super::rewards::MAX_POINTS
            || updated_at_ms < 0
        {
            return Err(invalid("saldo inválido no SQLite privado da Twitch"));
        }
        balances.insert(slug, points as u64);
    }
    Ok(balances)
}

pub(super) fn restore(account: &mut super::Account, slot: u8, viewer: &str) -> io::Result<()> {
    if account.generation == 0
        || account.slot != slot
        || account.viewer != viewer
        || account.file.is_none()
    {
        return Ok(());
    }
    let Some(dir) = account.file.as_deref().and_then(Path::parent) else {
        return Ok(());
    };
    for (slug, points) in load(dir, slot, viewer)? {
        let live = account.channels.entry(slug).or_default();
        if live.balance_at.is_some() && !live.restored_balance {
            continue;
        }
        live.balance = Some(points);
        live.balance_at = None;
        live.restored_balance = true;
    }
    Ok(())
}

pub(super) fn record(
    dir: &Path,
    slot: u8,
    viewer: &str,
    slug: &str,
    points: u64,
) -> io::Result<Observation> {
    record_at(dir, slot, viewer, slug, points, now_ms()?)
}

fn record_at(
    dir: &Path,
    slot: u8,
    viewer: &str,
    slug: &str,
    points: u64,
    updated_at_ms: i64,
) -> io::Result<Observation> {
    validate_key(slot, viewer, slug)?;
    if points > super::rewards::MAX_POINTS || updated_at_ms < 0 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidInput,
            "saldo ou timestamp fora do limite",
        ));
    }
    let points = i64::try_from(points)
        .map_err(|_| io::Error::new(io::ErrorKind::InvalidInput, "saldo fora do limite SQLite"))?;
    let mut connection = open_write(dir)?;
    let transaction = connection
        .transaction_with_behavior(TransactionBehavior::Immediate)
        .map_err(database_error)?;
    transaction
        .execute_batch(
            "CREATE TABLE IF NOT EXISTS channel_balance (
                slot INTEGER NOT NULL CHECK(slot BETWEEN 1 AND 4),
                viewer TEXT NOT NULL,
                slug TEXT NOT NULL,
                points INTEGER NOT NULL CHECK(points >= 0),
                updated_at_ms INTEGER NOT NULL CHECK(updated_at_ms >= 0),
                PRIMARY KEY(slot, viewer, slug)
             ) WITHOUT ROWID;",
        )
        .map_err(database_error)?;
    // A receipt can arrive in the same millisecond as the balance before it.
    let changed = transaction
        .execute(
            "INSERT INTO channel_balance(slot, viewer, slug, points, updated_at_ms)
         VALUES (?1, ?2, ?3, ?4, ?5)
         ON CONFLICT(slot, viewer, slug) DO UPDATE SET
           points = excluded.points, updated_at_ms = excluded.updated_at_ms
         WHERE excluded.updated_at_ms >= channel_balance.updated_at_ms
           AND channel_balance.points != excluded.points",
            params![slot, viewer, slug, points, updated_at_ms],
        )
        .map_err(database_error)?;
    let result = if changed == 1 {
        Observation::Stored
    } else if transaction.query_row(
        "SELECT updated_at_ms > ?4 FROM channel_balance WHERE slot=?1 AND viewer=?2 AND slug=?3",
        params![slot,viewer,slug,updated_at_ms], |row| row.get::<_,bool>(0)
    ).map_err(database_error)? {
        Observation::Stale
    } else {
        Observation::Unchanged
    };
    transaction.commit().map_err(database_error)?;
    Ok(result)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::env;
    use std::time::Instant;

    fn test_dir() -> PathBuf {
        let stamp = SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap()
            .as_nanos();
        let dir = env::temp_dir().join(format!("pokehub-balances-{}-{stamp}", std::process::id()));
        fs::create_dir(&dir).unwrap();
        dir
    }

    #[test]
    fn persists_zero_by_slot_viewer_and_channel_across_reopen() {
        let dir = test_dir();
        assert_eq!(
            record_at(&dir, 1, "viewer_a", "alpha", 0, 10).unwrap(),
            Observation::Stored
        );
        record_at(&dir, 1, "viewer_a", "beta", 20, 11).unwrap();
        record_at(&dir, 2, "viewer_a", "alpha", 30, 12).unwrap();
        record_at(&dir, 1, "viewer_b", "alpha", 40, 13).unwrap();

        assert_eq!(
            load(&dir, 1, "viewer_a").unwrap(),
            BTreeMap::from([("alpha".into(), 0), ("beta".into(), 20)])
        );
        assert_eq!(
            load(&dir, 2, "viewer_a").unwrap(),
            BTreeMap::from([("alpha".into(), 30)])
        );
        assert_eq!(
            load(&dir, 1, "viewer_b").unwrap(),
            BTreeMap::from([("alpha".into(), 40)])
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn same_value_skips_write_and_stale_value_cannot_replace_it() {
        let dir = test_dir();
        assert_eq!(
            record_at(&dir, 1, "viewer_a", "alpha", 100, 10).unwrap(),
            Observation::Stored
        );
        assert_eq!(
            record_at(&dir, 1, "viewer_a", "alpha", 100, 20).unwrap(),
            Observation::Unchanged
        );
        assert_eq!(
            stored_row(&open_read(&dir).unwrap(), 1, "viewer_a", "alpha").unwrap(),
            Some((100, 10))
        );
        assert_eq!(
            record_at(&dir, 1, "viewer_a", "alpha", 100, 9).unwrap(),
            Observation::Stale
        );
        assert_eq!(
            record_at(&dir, 1, "viewer_a", "alpha", 120, 30).unwrap(),
            Observation::Stored
        );
        assert_eq!(
            record_at(&dir, 1, "viewer_a", "alpha", 90, 25).unwrap(),
            Observation::Stale
        );
        let connection = open_read(&dir).unwrap();
        assert_eq!(
            stored_row(&connection, 1, "viewer_a", "alpha").unwrap(),
            Some((120, 30))
        );
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn rehydrated_balance_is_display_only_until_a_confirmed_read() {
        let dir = test_dir();
        let stored_at = now_ms().unwrap().saturating_sub(1000);
        record_at(&dir, 1, "viewer_a", "alpha", 500, stored_at).unwrap();
        let mut account = super::super::Account {
            file: Some(dir.join("c1-profile.json")),
            slot: 1,
            viewer: "viewer_a".into(),
            generation: 1,
            ..Default::default()
        };
        restore(&mut account, 1, "viewer_a").unwrap();
        let live = &account.channels["alpha"];
        assert_eq!(live.balance, Some(500));
        assert!(live.restored_balance);
        assert!(live.recent_balance(Instant::now()).is_none());

        let observed_at = Instant::now();
        assert!(!account.record("alpha", 700, observed_at));
        let live = &account.channels["alpha"];
        assert_eq!(live.balance, Some(700));
        assert_eq!(live.gained, 0);
        assert_eq!(live.gain_shown, 0);
        assert!(account.saved.daily.is_empty());
        assert!(!live.restored_balance);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn receipt_and_repeated_reads_only_write_changed_balances() {
        let dir = test_dir();
        let mut account = super::super::Account {
            file: Some(dir.join("c1-profile.json")),
            slot: 1,
            viewer: "viewer_a".into(),
            generation: 1,
            ..Default::default()
        };
        let seen = Instant::now();
        account.record("alpha", 500, seen);
        let db = open_read(&dir).unwrap();
        let (_, t) = stored_row(&db, 1, "viewer_a", "alpha").unwrap().unwrap();
        for i in 1..=10 {
            account.record("alpha", 500, seen + Duration::from_millis(i));
        }
        assert_eq!(
            stored_row(&db, 1, "viewer_a", "alpha").unwrap(),
            Some((500, t))
        );
        assert_eq!(
            record_at(&dir, 1, "viewer_a", "alpha", 0, t).unwrap(),
            Observation::Stored
        );
        assert_eq!(load(&dir, 1, "viewer_a").unwrap()["alpha"], 0);
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn invalid_key_or_balance_fails_without_creating_a_database() {
        let dir = test_dir();
        assert!(record_at(&dir, 5, "viewer_a", "alpha", 10, 1).is_err());
        assert!(record_at(&dir, 1, "viewer_a", "../alpha", 10, 1).is_err());
        assert!(record_at(&dir, 1, "viewer_a", "alpha", u64::MAX, 1).is_err());
        assert!(!path(&dir).exists());
        fs::remove_dir_all(dir).unwrap();
    }

    #[test]
    fn unavailable_database_does_not_drop_a_confirmed_live_balance() {
        let dir = test_dir();
        let mut account = super::super::Account {
            file: Some(dir.join("missing/c1-profile.json")),
            slot: 1,
            viewer: "viewer_a".into(),
            generation: 1,
            ..Default::default()
        };
        assert!(!account.record("alpha", 42, Instant::now()));
        assert_eq!(account.channels["alpha"].balance, Some(42));
        assert!(!dir.join("missing").exists());
        fs::create_dir(dir.join("missing")).unwrap();
        account.record("alpha", 42, Instant::now());
        assert_eq!(
            load(&dir.join("missing"), 1, "viewer_a").unwrap()["alpha"],
            42
        );
        fs::remove_dir_all(dir).unwrap();
    }
}
