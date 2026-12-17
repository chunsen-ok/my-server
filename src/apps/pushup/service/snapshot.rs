use crate::apps::pushup::domain::stats::{Derived, derive};
use crate::apps::pushup::domain::{RecordView, rules};
use crate::apps::pushup::repository;
use crate::auth::User;
use anyhow::Context;
use deadpool_sqlite::rusqlite::Connection;
use serde::Serialize;
use std::collections::BTreeMap;

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UserDto {
    pub id: i64,
    pub username: String,
    pub timezone: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SettingsDto {
    pub daily_goal: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Snapshot {
    pub today: String,
    pub user: UserDto,
    pub settings: SettingsDto,
    pub records: BTreeMap<String, RecordView>,
    pub derived: Derived,
}

pub fn build_snapshot(conn: &Connection, user: &User) -> anyhow::Result<Snapshot> {
    let goal = repository::get_goal(conn, user.id).context("读取每日目标失败")?;
    let records = repository::list_checkins(conn, user.id).context("读取打卡记录失败")?;
    let today = rules::today_in_tz(&user.timezone);
    let derived = derive(&records, today);

    Ok(Snapshot {
        today: rules::day_key(today),
        user: UserDto {
            id: user.id,
            username: user.username.clone(),
            timezone: user.timezone.clone(),
        },
        settings: SettingsDto { daily_goal: goal },
        records,
        derived,
    })
}

pub async fn get_snapshot(db: &crate::db::Db, user: &User) -> crate::error::AppResult<Snapshot> {
    let user = user.clone();
    let snapshot = db.interact(move |conn| build_snapshot(conn, &user)).await?;
    Ok(snapshot)
}
