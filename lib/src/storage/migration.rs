use rusqlite::{Connection, Transaction, TransactionBehavior};
use tracing::{debug, instrument, warn};

pub enum Migration {
    Sql(&'static str),
}

macro_rules! migration_file {
    ($name:literal) => {
        Migration::Sql(include_str!(concat!("migrations/", $name)))
    };
}

pub const MIGRATIONS: &[Migration] = &[migration_file!("0.sql")];

/// Result of migrating an existing database while refusing schemas newer than this build.
#[derive(Debug, PartialEq, Eq)]
pub enum ExistingMigration {
    /// The database already has the exact current schema.
    Current,
    /// The database had an older schema and was migrated to the current one.
    Migrated,
    /// The database has a schema newer than this build and was left untouched.
    Newer,
}

#[instrument(skip(connection, migrations))]
pub fn migrate(
    connection: &mut Connection,
    migrations: &[Migration],
) -> Result<(), rusqlite::Error> {
    let tx = connection.transaction_with_behavior(TransactionBehavior::Exclusive)?;
    let version = schema_version(&tx)?;
    debug!("on migration version {version}");
    apply_migrations(&tx, version, migrations)?;
    tx.commit()
}

/// Migrates an existing connection to the exact current schema in one exclusive transaction.
///
/// An older schema is migrated, the current schema is left as is, and a newer schema is reported as
/// `ExistingMigration::Newer` without changing the database.
pub fn migrate_existing(connection: &mut Connection) -> Result<ExistingMigration, rusqlite::Error> {
    let tx = connection.transaction_with_behavior(TransactionBehavior::Exclusive)?;
    match migrate_existing_in(&tx)? {
        ExistingMigration::Newer => {
            tx.rollback()?;
            Ok(ExistingMigration::Newer)
        }
        ExistingMigration::Current => {
            tx.rollback()?;
            Ok(ExistingMigration::Current)
        }
        ExistingMigration::Migrated => {
            tx.commit()?;
            Ok(ExistingMigration::Migrated)
        }
    }
}

/// Checks the schema version and applies migrations inside a caller-owned transaction.
///
/// An older schema is migrated, the current schema is left as is, and a newer schema is reported as
/// `ExistingMigration::Newer` without writing. The caller owns the transaction boundary, so the schema check
/// and its outcome stay atomic with whatever else the caller writes in the same transaction.
pub fn migrate_existing_in(tx: &Transaction<'_>) -> Result<ExistingMigration, rusqlite::Error> {
    let version = schema_version(tx)?;
    debug!("on migration version {version}");
    let current = current_schema_version();
    if version > current {
        return Ok(ExistingMigration::Newer);
    }
    if version == current {
        return Ok(ExistingMigration::Current);
    }
    apply_migrations(tx, version, MIGRATIONS)?;
    Ok(ExistingMigration::Migrated)
}

fn apply_migrations(
    tx: &Transaction<'_>,
    version: u32,
    migrations: &[Migration],
) -> Result<(), rusqlite::Error> {
    let start = usize::try_from(version).unwrap_or(usize::MAX);
    if start >= migrations.len() {
        return Ok(());
    }
    for (i, migration) in migrations[start..].iter().enumerate() {
        debug!("starting migration {}", start + i);
        match migration {
            Migration::Sql(sql) => {
                tx.execute_batch(sql)?;
            }
        }
    }
    tx.pragma_update(
        None,
        "user_version",
        u32::try_from(migrations.len()).unwrap_or(u32::MAX),
    )?;
    debug!("migrated to {}", migrations.len());
    Ok(())
}

/// Enables foreign-key checks on the connection and applies every pending migration.
pub fn initialize(connection: &mut Connection) -> Result<(), rusqlite::Error> {
    enable_foreign_keys(connection);
    migrate(connection, MIGRATIONS)
}

/// Enables SQLite foreign-key enforcement for this connection, warning if it is refused.
pub fn enable_foreign_keys(connection: &Connection) {
    if let Err(err) = connection.pragma_update(None, "foreign_keys", "ON") {
        warn!("failed to enable sqlite foreign key support: {err:?}");
    }
}

/// Reads the schema version stored in the database without writing or starting a transaction.
pub fn schema_version(connection: &Connection) -> Result<u32, rusqlite::Error> {
    connection.query_row("SELECT user_version FROM pragma_user_version", [], |row| {
        row.get::<_, u32>(0)
    })
}

/// The schema version this build creates and expects.
pub fn current_schema_version() -> u32 {
    u32::try_from(MIGRATIONS.len()).unwrap_or(u32::MAX)
}

/// Reports whether the connection already sees exactly the current schema, without writing or starting a
/// transaction.
pub fn is_current_schema(connection: &Connection) -> Result<bool, rusqlite::Error> {
    Ok(schema_version(connection)? == current_schema_version())
}
