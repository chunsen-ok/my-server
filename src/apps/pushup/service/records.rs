use crate::apps::pushup::domain::rules;
use crate::apps::pushup::domain::stats::MonthStats;
use crate::apps::pushup::repository::{self, CheckinRow, DeleteOutcome, PutOutcome};
use crate::apps::pushup::service::snapshot::{Snapshot, build_snapshot};
use crate::auth::User;
use crate::db::Db;
use crate::error::{AppError, AppResult};
use crate::util::now_unix;
use serde_json::json;

fn checkin_json(row: &Option<CheckinRow>) -> Option<serde_json::Value> {
    row.as_ref().map(|row| {
        json!({
            "reps": row.reps,
            "version": row.version,
            "updatedAt": row.updated_at,
        })
    })
}

fn validate_day(day: &str, timezone: &str) -> AppResult<String> {
    let date = rules::parse_day(day).map_err(|e| AppError::validation("invalid_date", e))?;
    let today = rules::today_in_tz(timezone);
    if date > today {
        return Err(AppError::validation("future_date", "不能为未来的日期打卡"));
    }
    Ok(rules::day_key(date))
}

pub async fn put_record(
    db: &Db,
    user: &User,
    day: &str,
    reps: u32,
    expected_version: Option<i64>,
) -> AppResult<Snapshot> {
    rules::validate_reps(reps)
        .map_err(|e| AppError::validation_with_field("invalid_reps", e, "reps", "范围 5..=200"))?;
    let day = validate_day(day, &user.timezone)?;
    if let Some(v) = expected_version
        && v < 1
    {
        return Err(AppError::validation(
            "invalid_expected_version",
            "expectedVersion 必须为正整数",
        ));
    }

    let user = user.clone();
    db.interact(move |conn| -> anyhow::Result<AppResult<Snapshot>> {
        let tx = conn.transaction()?;
        let outcome =
            repository::put_checkin(&tx, user.id, &day, reps, expected_version, now_unix())?;
        match outcome {
            PutOutcome::Conflict { current } => Ok(Err(AppError::Conflict {
                current: checkin_json(&current),
            })),
            PutOutcome::Updated { .. } | PutOutcome::Unchanged { .. } => {
                tx.commit()?;
                Ok(Ok(build_snapshot(conn, &user)?))
            }
        }
    })
    .await?
}

pub async fn delete_record(
    db: &Db,
    user: &User,
    day: &str,
    expected_version: Option<i64>,
) -> AppResult<Snapshot> {
    let day = validate_day(day, &user.timezone)?;
    if let Some(v) = expected_version
        && v < 1
    {
        return Err(AppError::validation(
            "invalid_expected_version",
            "expectedVersion 必须为正整数",
        ));
    }

    let user = user.clone();
    db.interact(move |conn| -> anyhow::Result<AppResult<Snapshot>> {
        let tx = conn.transaction()?;
        let outcome = repository::delete_checkin(&tx, user.id, &day, expected_version)?;
        match outcome {
            DeleteOutcome::Conflict { current } => Ok(Err(AppError::Conflict {
                current: checkin_json(&current),
            })),
            DeleteOutcome::Deleted | DeleteOutcome::AlreadyAbsent => {
                tx.commit()?;
                Ok(Ok(build_snapshot(conn, &user)?))
            }
        }
    })
    .await?
}

pub async fn update_goal(db: &Db, user: &User, daily_goal: u32) -> AppResult<Snapshot> {
    rules::validate_goal(daily_goal).map_err(|e| {
        AppError::validation_with_field("invalid_goal", e, "dailyGoal", "范围 10..=100")
    })?;

    let user = user.clone();
    db.interact(move |conn| -> anyhow::Result<AppResult<Snapshot>> {
        let tx = conn.transaction()?;
        repository::set_goal(&tx, user.id, daily_goal, now_unix())?;
        tx.commit()?;
        Ok(Ok(build_snapshot(conn, &user)?))
    })
    .await?
}

pub async fn month_stats(db: &Db, user: &User, year: i32, month: u32) -> AppResult<MonthStats> {
    if !(1..=12).contains(&month) {
        return Err(AppError::validation(
            "invalid_month",
            "月份需在 1..=12 之间",
        ));
    }
    let today = rules::today_in_tz(&user.timezone);
    let user_id = user.id;
    let result = db
        .interact(move |conn| -> anyhow::Result<Option<MonthStats>> {
            let records = repository::list_checkins(conn, user_id)?;
            Ok(crate::apps::pushup::domain::stats::stats_for_month(
                &records, today, year, month,
            ))
        })
        .await?;
    result.ok_or_else(|| AppError::NotFound("该月份不可用（未来月份或无此月份）".into()))
}
