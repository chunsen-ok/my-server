use chrono::{NaiveDate, Utc};
use chrono_tz::Tz;

pub const MIN_REPS: u32 = 5;
pub const MAX_REPS: u32 = 200;
pub const MIN_GOAL: u32 = 10;
pub const MAX_GOAL: u32 = 100;
pub const DEFAULT_GOAL: u32 = 30;

pub fn validate_reps(reps: u32) -> Result<(), &'static str> {
    if !(MIN_REPS..=MAX_REPS).contains(&reps) {
        return Err("完成个数需在 5 到 200 之间");
    }
    Ok(())
}

pub fn validate_goal(goal: u32) -> Result<(), &'static str> {
    if !(MIN_GOAL..=MAX_GOAL).contains(&goal) {
        return Err("每日目标需在 10 到 100 之间");
    }
    Ok(())
}

/// 严格解析 `YYYY-MM-DD`。
pub fn parse_day(day: &str) -> Result<NaiveDate, &'static str> {
    let date = NaiveDate::parse_from_str(day, "%Y-%m-%d").map_err(|_| "日期格式应为 YYYY-MM-DD")?;
    if date.format("%Y-%m-%d").to_string() != day {
        return Err("日期格式应为 YYYY-MM-DD");
    }
    Ok(date)
}

pub fn day_key(date: NaiveDate) -> String {
    date.format("%Y-%m-%d").to_string()
}

pub fn today_in_tz(tz_name: &str) -> NaiveDate {
    let tz = tz_name.parse::<Tz>().unwrap_or(Tz::UTC);
    Utc::now().with_timezone(&tz).date_naive()
}
