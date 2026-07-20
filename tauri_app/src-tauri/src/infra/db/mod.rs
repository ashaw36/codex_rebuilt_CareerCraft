mod migration;

use crate::error::AppError;
use fs2::FileExt;
use migration::MIGRATIONS;
use rusqlite::Connection;
use serde::Serialize;
use std::fs::{self, File, OpenOptions};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

static RUNTIME_DB_PATH: OnceLock<PathBuf> = OnceLock::new();
const BACKUP_RETENTION: usize = 5;

pub const LEGACY_TABLES: [&str; 9] = [
    "experiences",
    "personas",
    "role_experience_weights",
    "skill_nodes",
    "job_descs",
    "job_matches",
    "job_match_experience_reframes",
    "learning_paths",
    "uploaded_files",
];

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SchemaProbe {
    pub existing_tables: Vec<String>,
    pub missing_legacy_tables: Vec<String>,
    pub is_empty: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct DatabaseStatus {
    pub path: String,
    pub schema_version: i64,
    pub backup_path: Option<String>,
    pub legacy_table_count: usize,
}

pub struct Database {
    connection: Connection,
    _lock: File,
    status: DatabaseStatus,
}

impl Database {
    pub fn open_and_migrate(path: impl AsRef<Path>) -> Result<Self, AppError> {
        let path = path.as_ref();
        if let Some(parent) = path.parent() {
            fs::create_dir_all(parent)?;
        }
        let lock = OpenOptions::new()
            .create(true)
            .read(true)
            .write(true)
            .open(path.with_extension("db.lock"))?;
        lock.try_lock_exclusive()
            .map_err(|_| AppError::DatabaseLocked)?;
        let existed = path.exists() && fs::metadata(path)?.len() > 0;
        let mut connection = configured_connection(path)?;
        integrity_check(&connection)?;
        let before = probe_schema(&connection)?;
        if existed && !before.is_empty && !before.missing_legacy_tables.is_empty() {
            return Err(AppError::IncompatibleSchema(before.missing_legacy_tables));
        }
        let needs_migration = needs_migration(&connection)?;
        let backup_path = if existed && needs_migration {
            Some(create_backup(&connection, path)?)
        } else {
            None
        };
        if let Err(error) = apply_migrations(&mut connection) {
            drop(connection);
            if let Some(backup) = backup_path.as_ref() {
                fs::copy(backup, path)?;
                integrity_check(&configured_connection(path)?)?;
            }
            return Err(AppError::Unavailable(format!(
                "database migration failed; the pre-migration backup was restored: {error}"
            )));
        }
        integrity_check(&connection)?;
        let after = probe_schema(&connection)?;
        if !after.missing_legacy_tables.is_empty() {
            return Err(AppError::IncompatibleSchema(after.missing_legacy_tables));
        }
        let version = current_version(&connection)?;
        let legacy_table_count = after
            .existing_tables
            .iter()
            .filter(|t| LEGACY_TABLES.contains(&t.as_str()))
            .count();
        Ok(Self {
            connection,
            _lock: lock,
            status: DatabaseStatus {
                path: path.to_string_lossy().into_owned(),
                schema_version: version,
                backup_path: backup_path.map(|p| p.to_string_lossy().into_owned()),
                legacy_table_count,
            },
        })
    }
    pub fn status(&self) -> &DatabaseStatus {
        &self.status
    }
    pub fn connection(&self) -> &Connection {
        &self.connection
    }
}

fn configured_connection(path: &Path) -> Result<Connection, AppError> {
    let connection = Connection::open(path)?;
    connection.pragma_update(None, "foreign_keys", "ON")?;
    connection.pragma_update(None, "journal_mode", "WAL")?;
    connection.busy_timeout(std::time::Duration::from_secs(5))?;
    Ok(connection)
}

/// Pins the database selected and validated during bootstrap. Commands must use
/// `open_runtime_connection` rather than deriving paths independently.
pub fn configure_runtime_path(path: impl AsRef<Path>) -> Result<(), AppError> {
    let path = path.as_ref().to_path_buf();
    if let Some(existing) = RUNTIME_DB_PATH.get() {
        return if existing == &path {
            Ok(())
        } else {
            Err(AppError::Conflict(
                "runtime database path is already configured".into(),
            ))
        };
    }
    RUNTIME_DB_PATH
        .set(path)
        .map_err(|_| AppError::Conflict("runtime database path is already configured".into()))
}

pub fn open_runtime_connection() -> Result<Connection, AppError> {
    #[cfg(test)]
    if let Some(path) = std::env::var_os("CAREERCRAFT_DB_PATH") {
        return configured_connection(Path::new(&path));
    }
    let path = RUNTIME_DB_PATH
        .get()
        .ok_or_else(|| AppError::Unavailable("database runtime is not initialized".into()))?;
    configured_connection(path)
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct BackupInfo {
    pub name: String,
    pub path: String,
    pub size: u64,
}

fn runtime_path() -> Result<&'static Path, AppError> {
    RUNTIME_DB_PATH
        .get()
        .map(PathBuf::as_path)
        .ok_or_else(|| AppError::Unavailable("database runtime is not initialized".into()))
}

pub fn list_backups() -> Result<Vec<BackupInfo>, AppError> {
    let dir = runtime_path()?
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("backups");
    if !dir.exists() {
        return Ok(Vec::new());
    }
    let mut values = fs::read_dir(dir)?
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let path = entry.path();
            let name = path.file_name()?.to_str()?.to_owned();
            if !name.starts_with("career-") || !name.ends_with(".db") {
                return None;
            }
            Some(BackupInfo {
                size: entry.metadata().ok()?.len(),
                name,
                path: path.to_string_lossy().into_owned(),
            })
        })
        .collect::<Vec<_>>();
    values.sort_by(|a, b| b.name.cmp(&a.name));
    Ok(values)
}

pub fn create_runtime_backup() -> Result<BackupInfo, AppError> {
    let path = create_backup(&open_runtime_connection()?, runtime_path()?)?;
    Ok(BackupInfo {
        size: fs::metadata(&path)?.len(),
        name: path
            .file_name()
            .and_then(|x| x.to_str())
            .unwrap_or_default()
            .to_owned(),
        path: path.to_string_lossy().into_owned(),
    })
}

pub fn stage_restore_backup(name: &str) -> Result<PathBuf, AppError> {
    if name.contains(['/', '\\']) || !name.starts_with("career-") || !name.ends_with(".db") {
        return Err(AppError::Validation("invalid backup name".into()));
    }
    let db = runtime_path()?;
    let source = db
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("backups")
        .join(name);
    integrity_check(&configured_connection(&source)?)?;
    let pending = db.with_extension("restore-pending.db");
    fs::copy(source, &pending)?;
    integrity_check(&configured_connection(&pending)?)?;
    Ok(pending)
}

pub fn apply_pending_restore(path: &Path) -> Result<bool, AppError> {
    let pending = path.with_extension("restore-pending.db");
    if !pending.exists() {
        return Ok(false);
    }
    integrity_check(&configured_connection(&pending)?)?;
    if path.exists() {
        fs::copy(path, path.with_extension("pre-restore.db"))?;
    }
    if fs::rename(&pending, path).is_err() {
        fs::copy(&pending, path)?;
        fs::remove_file(&pending)?;
    }
    integrity_check(&configured_connection(path)?)?;
    Ok(true)
}

pub fn probe_schema(connection: &Connection) -> Result<SchemaProbe, AppError> {
    let mut stmt = connection.prepare("SELECT name FROM sqlite_master WHERE type='table' AND name NOT LIKE 'sqlite_%' ORDER BY name")?;
    let existing_tables: Vec<String> = stmt
        .query_map([], |row| row.get(0))?
        .collect::<Result<_, _>>()?;
    let missing_legacy_tables = LEGACY_TABLES
        .iter()
        .filter(|name| !existing_tables.iter().any(|table| table == **name))
        .map(|s| s.to_string())
        .collect();
    Ok(SchemaProbe {
        is_empty: existing_tables.is_empty(),
        existing_tables,
        missing_legacy_tables,
    })
}

pub fn integrity_check(connection: &Connection) -> Result<(), AppError> {
    let integrity: String = connection.query_row("PRAGMA integrity_check", [], |row| row.get(0))?;
    if integrity != "ok" {
        return Err(AppError::Integrity(integrity));
    }
    let fk_errors: i64 =
        connection.query_row("SELECT count(*) FROM pragma_foreign_key_check", [], |row| {
            row.get(0)
        })?;
    if fk_errors != 0 {
        return Err(AppError::Integrity(format!(
            "{fk_errors} foreign key violation(s)"
        )));
    }
    Ok(())
}

fn create_backup(connection: &Connection, original: &Path) -> Result<PathBuf, AppError> {
    let backup_dir = original
        .parent()
        .unwrap_or_else(|| Path::new("."))
        .join("backups");
    fs::create_dir_all(&backup_dir)?;
    let timestamp = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap_or_default()
        .as_nanos();
    let backup = backup_dir.join(format!("career-{timestamp}.db"));
    connection.execute("VACUUM INTO ?1", [backup.to_string_lossy().as_ref()])?;
    integrity_check(&Connection::open(&backup)?)?;
    prune_backups(&backup_dir, BACKUP_RETENTION)?;
    Ok(backup)
}

fn prune_backups(dir: &Path, retain: usize) -> Result<(), AppError> {
    let mut backups = fs::read_dir(dir)?
        .filter_map(Result::ok)
        .map(|entry| entry.path())
        .filter(|path| {
            path.file_name()
                .and_then(|name| name.to_str())
                .is_some_and(|name| name.starts_with("career-") && name.ends_with(".db"))
        })
        .collect::<Vec<_>>();
    backups.sort();
    let remove_count = backups.len().saturating_sub(retain);
    for path in backups.into_iter().take(remove_count) {
        fs::remove_file(path)?;
    }
    Ok(())
}

fn needs_migration(connection: &Connection) -> Result<bool, AppError> {
    let has_table: bool = connection.query_row(
        "SELECT EXISTS(SELECT 1 FROM sqlite_master WHERE type='table' AND name='schema_migrations')",
        [],
        |row| row.get(0),
    )?;
    if !has_table {
        return Ok(true);
    }
    Ok(current_version(connection)? < MIGRATIONS.last().map_or(0, |m| m.version))
}

fn apply_migrations(connection: &mut Connection) -> Result<(), AppError> {
    let transaction = connection.transaction()?;
    transaction.execute_batch("CREATE TABLE IF NOT EXISTS schema_migrations (version INTEGER PRIMARY KEY, name TEXT NOT NULL, applied_at TEXT NOT NULL)")?;
    for migration in MIGRATIONS {
        let applied: bool = transaction.query_row(
            "SELECT EXISTS(SELECT 1 FROM schema_migrations WHERE version=?1)",
            [migration.version],
            |row| row.get(0),
        )?;
        if applied {
            continue;
        }
        transaction.execute_batch(migration.sql)?;
        let applied_at = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs()
            .to_string();
        transaction.execute(
            "INSERT INTO schema_migrations(version,name,applied_at) VALUES(?1,?2,?3)",
            rusqlite::params![migration.version, migration.name, applied_at],
        )?;
    }
    transaction.commit()?;
    Ok(())
}

fn current_version(connection: &Connection) -> Result<i64, AppError> {
    Ok(connection.query_row(
        "SELECT COALESCE(MAX(version),0) FROM schema_migrations",
        [],
        |row| row.get(0),
    )?)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn creates_all_legacy_tables_and_records_migration() {
        let dir = tempfile::tempdir().unwrap();
        let db = Database::open_and_migrate(dir.path().join("career.db")).unwrap();
        assert_eq!(db.status().schema_version, 4);
        assert_eq!(db.status().legacy_table_count, 9);
        assert!(probe_schema(db.connection())
            .unwrap()
            .missing_legacy_tables
            .is_empty());
    }
    #[test]
    fn current_database_does_not_create_redundant_backup() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("career.db");
        {
            let db = Database::open_and_migrate(&path).unwrap();
            db.connection().execute("INSERT INTO experiences(id,user_id,type,title,raw_description,status,version) VALUES('e','default','work','title','raw','draft',1)", []).unwrap();
        }
        let db = Database::open_and_migrate(&path).unwrap();
        assert!(db.status().backup_path.is_none());
        let count: i64 = db
            .connection()
            .query_row("SELECT count(*) FROM experiences", [], |r| r.get(0))
            .unwrap();
        assert_eq!(count, 1);
    }
    #[test]
    fn rejects_partial_schema_without_mutating_it() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("career.db");
        Connection::open(&path)
            .unwrap()
            .execute("CREATE TABLE experiences(id TEXT PRIMARY KEY)", [])
            .unwrap();
        let error = match Database::open_and_migrate(&path) {
            Ok(_) => panic!("partial schema accepted"),
            Err(e) => e,
        };
        assert!(matches!(error, AppError::IncompatibleSchema(_)));
        assert!(!probe_schema(&Connection::open(path).unwrap())
            .unwrap()
            .existing_tables
            .contains(&"schema_migrations".to_string()));
    }
    #[test]
    fn backup_retention_keeps_newest_five() {
        let dir = tempfile::tempdir().unwrap();
        for index in 0..7 {
            fs::write(dir.path().join(format!("career-{index:02}.db")), b"x").unwrap();
        }
        prune_backups(dir.path(), 5).unwrap();
        let names = fs::read_dir(dir.path())
            .unwrap()
            .filter_map(Result::ok)
            .map(|e| e.file_name().to_string_lossy().into_owned())
            .collect::<Vec<_>>();
        assert_eq!(names.len(), 5);
        assert!(!names.contains(&"career-00.db".to_string()));
        assert!(!names.contains(&"career-01.db".to_string()));
    }
    #[test]
    fn pending_restore_is_validated_and_applied_before_open() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("career.db");
        {
            let db = Database::open_and_migrate(&path).unwrap();
            db.connection().execute("INSERT INTO experiences(id,user_id,type,title,raw_description,status,version) VALUES('old','default','work','old','old','draft',1)",[]).unwrap();
        }
        let pending = path.with_extension("restore-pending.db");
        {
            let db = Database::open_and_migrate(&pending).unwrap();
            db.connection().execute("INSERT INTO experiences(id,user_id,type,title,raw_description,status,version) VALUES('restored','default','work','new','new','draft',1)",[]).unwrap();
        }
        assert!(apply_pending_restore(&path).unwrap());
        let c = configured_connection(&path).unwrap();
        let restored: bool = c
            .query_row(
                "SELECT EXISTS(SELECT 1 FROM experiences WHERE id='restored')",
                [],
                |r| r.get(0),
            )
            .unwrap();
        assert!(restored);
        assert!(path.with_extension("pre-restore.db").exists());
    }
    #[test]
    fn no_pending_restore_is_a_noop() {
        let dir = tempfile::tempdir().unwrap();
        assert!(!apply_pending_restore(&dir.path().join("career.db")).unwrap());
    }
    #[test]
    fn integrity_check_reports_foreign_key_damage() {
        let c = Connection::open_in_memory().unwrap();
        c.execute_batch(include_str!(
            "../../../../contracts/db/legacy_schema_v1.sql"
        ))
        .unwrap();
        c.pragma_update(None, "foreign_keys", "OFF").unwrap();
        c.execute("INSERT INTO role_experience_weights(id,persona_id,experience_id,relevance_score,user_overridden) VALUES('w','missing-p','missing-e',0,0)",[]).unwrap();
        assert!(
            matches!(integrity_check(&c),Err(AppError::Integrity(message)) if message.contains("foreign key"))
        );
    }
    #[test]
    fn failed_migration_restores_pre_migration_database() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("career.db");
        {
            let c = Connection::open(&path).unwrap();
            c.execute_batch(include_str!(
                "../../../../contracts/db/legacy_schema_v1.sql"
            ))
            .unwrap();
            c.execute_batch("CREATE TABLE schema_migrations(version INTEGER PRIMARY KEY,name TEXT NOT NULL,applied_at TEXT NOT NULL);INSERT INTO schema_migrations VALUES(1,'legacy','now');INSERT INTO schema_migrations VALUES(2,'providers','now');CREATE TABLE resume_versions(bad TEXT);").unwrap();
        }
        let error = Database::open_and_migrate(&path)
            .err()
            .expect("migration must fail");
        assert!(matches!(error, AppError::Unavailable(_)));
        let c = Connection::open(&path).unwrap();
        let bad_exists:bool=c.query_row("SELECT EXISTS(SELECT 1 FROM pragma_table_info('resume_versions') WHERE name='bad')",[],|r|r.get(0)).unwrap();
        assert!(bad_exists);
        let version: i64 = c
            .query_row("SELECT max(version) FROM schema_migrations", [], |r| {
                r.get(0)
            })
            .unwrap();
        assert_eq!(version, 2);
    }
    #[test]
    fn golden_legacy_rows_migrate_1_through_4_without_loss_and_restore() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("career.db");
        let fixture: serde_json::Value =
            serde_json::from_str(include_str!("../../../../fixtures/golden/legacy_rows.json"))
                .unwrap();
        {
            let c = Connection::open(&path).unwrap();
            c.execute_batch(include_str!(
                "../../../../contracts/db/legacy_schema_v1.sql"
            ))
            .unwrap();
            let e = &fixture["experiences"][0];
            c.execute("INSERT INTO experiences(id,user_id,type,title,organization,start_date,end_date,raw_description,structured_achievements,skills_demonstrated,metrics,status,version,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13,?14,?15)",rusqlite::params![e["id"].as_str(),e["user_id"].as_str(),e["type"].as_str(),e["title"].as_str(),e["organization"].as_str(),e["start_date"].as_str(),e["end_date"].as_str(),e["raw_description"].as_str(),e["structured_achievements"].to_string(),e["skills_demonstrated"].to_string(),e["metrics"].to_string(),e["status"].as_str(),e["version"].as_i64(),e["created_at"].as_str(),e["updated_at"].as_str()]).unwrap();
            let p = &fixture["personas"][0];
            c.execute("INSERT INTO personas(id,user_id,name,is_default,identity_statement,career_narrative,tone_style,capability_weights,target_job_profiles,max_experiences,preferred_model,created_at,updated_at) VALUES(?1,?2,?3,?4,?5,?6,?7,?8,?9,?10,?11,?12,?13)",rusqlite::params![p["id"].as_str(),p["user_id"].as_str(),p["name"].as_str(),p["is_default"].as_bool(),p["identity_statement"].as_str(),p["career_narrative"].as_str(),p["tone_style"].as_str(),p["capability_weights"].to_string(),p["target_job_profiles"].to_string(),p["max_experiences"].as_i64(),p["preferred_model"].as_str(),p["created_at"].as_str(),p["updated_at"].as_str()]).unwrap();
        }
        let backup = {
            let db = Database::open_and_migrate(&path).unwrap();
            assert_eq!(db.status().schema_version, 4);
            integrity_check(db.connection()).unwrap();
            assert_eq!(
                db.connection()
                    .query_row("SELECT raw_description FROM experiences", [], |r| r
                        .get::<_, String>(0))
                    .unwrap(),
                fixture["experiences"][0]["raw_description"]
                    .as_str()
                    .unwrap()
            );
            db.status().backup_path.clone().unwrap()
        };
        fs::copy(&backup, &path).unwrap();
        let restored = Database::open_and_migrate(&path).unwrap();
        integrity_check(restored.connection()).unwrap();
        assert_eq!(
            restored
                .connection()
                .query_row("SELECT count(*) FROM experiences", [], |r| r
                    .get::<_, i64>(0))
                .unwrap(),
            1
        );
    }
}
