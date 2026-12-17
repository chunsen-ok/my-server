use crate::apps::pushup::domain::RecordView;
use crate::apps::pushup::domain::rules::DEFAULT_GOAL;
use deadpool_sqlite::rusqlite::{self, Connection, OptionalExtension, params};
use std::collections::BTreeMap;

#[derive(Debug, Clone)]
pub struct CheckinRow {
    pub reps: u32,
    pub version: i64,
    pub updated_at: i64,
}

impl From<CheckinRow> for RecordView {
    fn from(row: CheckinRow) -> Self {
        Self {
            reps: row.reps,
            version: row.version,
            updated_at: row.updated_at,
        }
    }
}

#[derive(Debug)]
#[allow(dead_code)]
pub enum PutOutcome {
    Updated { version: i64 },
    Unchanged { version: i64 },
    Conflict { current: Option<CheckinRow> },
}

#[derive(Debug)]
pub enum DeleteOutcome {
    Deleted,
    AlreadyAbsent,
    Conflict { current: Option<CheckinRow> },
}

pub fn get_goal(conn: &Connection, user_id: i64) -> rusqlite::Result<u32> {
    let goal: Option<u32> = conn
        .query_row(
            "SELECT daily_goal FROM pushup_settings WHERE user_id = ?1",
            params![user_id],
            |row| row.get(0),
        )
        .optional()?;
    Ok(goal.unwrap_or(DEFAULT_GOAL))
}

pub fn set_goal(conn: &Connection, user_id: i64, goal: u32, now: i64) -> rusqlite::Result<()> {
    conn.execute(
        "INSERT INTO pushup_settings (user_id, daily_goal, updated_at) VALUES (?1, ?2, ?3)
         ON CONFLICT(user_id) DO UPDATE SET daily_goal = excluded.daily_goal, updated_at = excluded.updated_at",
        params![user_id, goal, now],
    )?;
    Ok(())
}

pub fn list_checkins(
    conn: &Connection,
    user_id: i64,
) -> rusqlite::Result<BTreeMap<String, RecordView>> {
    let mut stmt = conn.prepare(
        "SELECT day, reps, version, updated_at FROM pushup_checkins WHERE user_id = ?1 ORDER BY day",
    )?;
    let rows = stmt.query_map(params![user_id], |row| {
        Ok((
            row.get::<_, String>(0)?,
            RecordView {
                reps: row.get(1)?,
                version: row.get(2)?,
                updated_at: row.get(3)?,
            },
        ))
    })?;
    let mut out = BTreeMap::new();
    for row in rows {
        let (day, view) = row?;
        out.insert(day, view);
    }
    Ok(out)
}

pub fn get_checkin(
    conn: &Connection,
    user_id: i64,
    day: &str,
) -> rusqlite::Result<Option<CheckinRow>> {
    conn.query_row(
        "SELECT reps, version, updated_at FROM pushup_checkins WHERE user_id = ?1 AND day = ?2",
        params![user_id, day],
        |row| {
            Ok(CheckinRow {
                reps: row.get(0)?,
                version: row.get(1)?,
                updated_at: row.get(2)?,
            })
        },
    )
    .optional()
}

pub fn put_checkin(
    conn: &Connection,
    user_id: i64,
    day: &str,
    reps: u32,
    expected_version: Option<i64>,
    now: i64,
) -> rusqlite::Result<PutOutcome> {
    let current = get_checkin(conn, user_id, day)?;
    match (expected_version, current) {
        (None, Some(row)) => Ok(PutOutcome::Conflict { current: Some(row) }),
        (None, None) => {
            conn.execute(
                "INSERT INTO pushup_checkins (user_id, day, reps, version, created_at, updated_at)
                 VALUES (?1, ?2, ?3, 1, ?4, ?4)",
                params![user_id, day, reps, now],
            )?;
            Ok(PutOutcome::Updated { version: 1 })
        }
        (Some(expected), Some(row)) if row.version != expected => {
            Ok(PutOutcome::Conflict { current: Some(row) })
        }
        (Some(_), None) => Ok(PutOutcome::Conflict { current: None }),
        (Some(_), Some(row)) => {
            if row.reps == reps {
                return Ok(PutOutcome::Unchanged {
                    version: row.version,
                });
            }
            let next_version = row.version + 1;
            conn.execute(
                "UPDATE pushup_checkins SET reps = ?3, version = ?4, updated_at = ?5
                 WHERE user_id = ?1 AND day = ?2",
                params![user_id, day, reps, next_version, now],
            )?;
            Ok(PutOutcome::Updated {
                version: next_version,
            })
        }
    }
}

pub fn delete_checkin(
    conn: &Connection,
    user_id: i64,
    day: &str,
    expected_version: Option<i64>,
) -> rusqlite::Result<DeleteOutcome> {
    let Some(row) = get_checkin(conn, user_id, day)? else {
        return Ok(DeleteOutcome::AlreadyAbsent);
    };
    if let Some(expected) = expected_version
        && expected != row.version
    {
        return Ok(DeleteOutcome::Conflict { current: Some(row) });
    }
    conn.execute(
        "DELETE FROM pushup_checkins WHERE user_id = ?1 AND day = ?2",
        params![user_id, day],
    )?;
    Ok(DeleteOutcome::Deleted)
}
