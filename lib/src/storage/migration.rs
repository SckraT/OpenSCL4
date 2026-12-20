use rusqlite::{Connection, TransactionBehavior};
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

#[instrument(skip(connection, migrations))]
pub fn migrate(
    connection: &mut Connection,
    migrations: &[Migration],
) -> Result<(), rusqlite::Error> {
    let tx = connection.transaction_with_behavior(TransactionBehavior::Exclusive)?;
    let version = current_version(&tx)?;
    debug!("on migration version {version}");

    if version < migrations.len() {
        for (i, migration) in migrations[version..].iter().enumerate() {
            debug!("starting migration {}", version + i);
            match migration {
                Migration::Sql(sql) => {
                    tx.execute_batch(sql)?;
                }
            }
        }
        tx.pragma_update(
            None,
            "user_version",
            u32::try_from(migrations.len()).expect("number of migrations should fit in u32"),
        )?;
        debug!("migrated to {}", migrations.len());
    }
    tx.commit()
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

/// Reports whether the connection already sees the latest schema, without writing or starting a transaction.
pub fn is_current_schema(connection: &Connection) -> Result<bool, rusqlite::Error> {
    Ok(current_version(connection)? >= MIGRATIONS.len())
}

fn current_version(connection: &Connection) -> Result<usize, rusqlite::Error> {
    let version =
        connection.query_row("SELECT user_version FROM pragma_user_version", [], |row| {
            row.get::<_, u32>(0)
        })?;
    Ok(usize::try_from(version).expect("current migration number should fit within usize"))
}
