//! Validation shared by the Android saved-device migration and explicit CLI import.
//! Check the exact catalog schema and control-read every record without rewriting
//! keys or dropping unknown model codes and settings from older installations.

use macaddr::MacAddr6;
use rusqlite::Connection;
use thiserror::Error;

use super::migration;

#[derive(Debug, Error)]
pub(super) enum InvalidSnapshot {
    #[error("unexpected schema")]
    Schema,
    #[error("invalid {0}")]
    Data(&'static str),
    #[error("SQLite validation failed")]
    Sqlite(#[from] rusqlite::Error),
}

// Equivalent historical schema SQL can differ in casing, comments and spacing.
fn normalize_schema(sql: &str) -> String {
    let mut result = String::new();
    let mut quoted = false;
    let mut chars = sql.chars().peekable();
    while let Some(c) = chars.next() {
        if c == '\'' {
            quoted = !quoted;
            result.push(c);
        } else if quoted {
            result.push(c);
        } else if c == '-' && chars.peek() == Some(&'-') {
            for next in chars.by_ref() {
                if next == '\n' {
                    break;
                }
            }
        } else if !c.is_whitespace() {
            result.push(c.to_ascii_lowercase());
        }
    }
    result
}

type SchemaEntry = (String, String, String, Option<String>);

fn schema(connection: &Connection, marker: Option<&str>) -> rusqlite::Result<Vec<SchemaEntry>> {
    let mut query = connection.prepare(
        "SELECT type, name, tbl_name, sql FROM sqlite_schema
         WHERE substr(name, 1, 7) != 'sqlite_'
           AND (?1 IS NULL OR type != 'table' OR name != ?1)
         ORDER BY type, name",
    )?;
    query
        .query_map([marker], |row| {
            Ok((
                row.get(0)?,
                row.get(1)?,
                row.get(2)?,
                row.get::<_, Option<String>>(3)?
                    .map(|sql| normalize_schema(&sql)),
            ))
        })?
        .collect()
}

/// Return the counts of checked devices, quick presets and equalizer profiles.
/// Only Android allows its own publication marker and validates it separately.
pub(super) fn checked_counts(
    connection: &Connection,
    marker: Option<&str>,
) -> Result<[i64; 3], InvalidSnapshot> {
    let mut expected = Connection::open_in_memory()?;
    migration::initialize(&mut expected)?;
    if schema(connection, marker)? != schema(&expected, None)? {
        return Err(InvalidSnapshot::Schema);
    }
    let integrity: String = connection.query_row("PRAGMA integrity_check", [], |row| row.get(0))?;
    if integrity != "ok" {
        return Err(InvalidSnapshot::Data("SQLite integrity"));
    }
    Ok([
        check_devices(connection)?,
        check_presets(connection)?,
        check_profiles(connection)?,
    ])
}

fn check_devices(connection: &Connection) -> Result<i64, InvalidSnapshot> {
    let mut query =
        connection.prepare("SELECT mac_address, model, is_demo, created_at FROM paired_device")?;
    let mut rows = query.query([])?;
    let mut count = 0;
    while let Some(row) = rows.next()? {
        // Lookup and UPSERT compare the exact text produced by SqliteMacAddr6.
        // Another spelling parses but is unreachable and can bypass the UNIQUE key.
        let key: String = row.get(0)?;
        if !key
            .parse::<MacAddr6>()
            .is_ok_and(|address| address.to_string() == key)
            || row.get::<_, String>(1)?.is_empty()
            || !matches!(row.get::<_, i64>(2)?, 0 | 1)
        {
            return Err(InvalidSnapshot::Data("saved device record"));
        }
        let _: i64 = row.get(3)?;
        count += 1;
    }
    Ok(count)
}

fn check_presets(connection: &Connection) -> Result<i64, InvalidSnapshot> {
    let mut query = connection
        .prepare("SELECT device_model, name, json(fields), created_at FROM quick_preset")?;
    let mut rows = query.query([])?;
    let mut count = 0;
    while let Some(row) = rows.next()? {
        let fields = serde_json::from_str::<Vec<openscl4_profiles::QuickPresetField>>(
            &row.get::<_, String>(2)?,
        )
        .map_err(|_| InvalidSnapshot::Data("quick preset"))?;
        let snapshot = openscl4_profiles::ProfileSnapshot {
            quick_presets: vec![openscl4_profiles::QuickPreset {
                key: openscl4_profiles::ProfileKey {
                    model: row.get(0)?,
                    name: row.get(1)?,
                },
                fields,
            }],
            ..Default::default()
        };
        snapshot
            .validate()
            .map_err(|_| InvalidSnapshot::Data("quick preset"))?;
        let _: i64 = row.get(3)?;
        count += 1;
    }
    Ok(count)
}

fn check_profiles(connection: &Connection) -> Result<i64, InvalidSnapshot> {
    let mut query = connection.prepare(
        "SELECT device_model, name, volume_adjustments, created_at FROM equalizer_profile",
    )?;
    let mut rows = query.query([])?;
    let mut count = 0;
    while let Some(row) = rows.next()? {
        // Even a STRICT TEXT column may contain bytes the profile reader cannot decode.
        if row.get::<_, String>(0)?.is_empty()
            || row.get_ref(1)?.as_str().is_err()
            || serde_json::from_str::<Vec<i16>>(&row.get::<_, String>(2)?).is_err()
        {
            return Err(InvalidSnapshot::Data("equalizer profile"));
        }
        let _: i64 = row.get(3)?;
        count += 1;
    }
    Ok(count)
}
