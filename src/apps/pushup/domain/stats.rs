use super::RecordView;
use super::rules::{day_key, parse_day};
use chrono::{Datelike, Days, NaiveDate};
use serde::Serialize;
use std::collections::BTreeMap;

pub const MILESTONES: [u32; 9] = [3, 7, 14, 21, 30, 60, 100, 200, 365];
const WEEK_LABELS: [&str; 7] = ["一", "二", "三", "四", "五", "六", "日"];

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Totals {
    pub days: u32,
    pub total_reps: i64,
    pub max_reps: u32,
    pub avg: i64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct TodayInfo {
    pub done: bool,
    pub reps: u32,
    pub version: Option<i64>,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WeekDay {
    pub day: String,
    pub label: String,
    pub done: bool,
    pub is_today: bool,
    pub is_future: bool,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct MonthStats {
    pub year: i32,
    /// 1..=12
    pub month: u32,
    pub done_days: u32,
    pub reps: i64,
    pub elapsed: u32,
    pub total_days: u32,
    pub rate: u32,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct NextMilestone {
    pub next: Option<u32>,
    pub progress: f64,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Badge {
    pub id: &'static str,
    pub name: &'static str,
    pub desc: &'static str,
    pub icon: &'static str,
    pub tone: &'static str,
    pub unlocked: bool,
    pub progress: f64,
    pub progress_text: String,
}

#[derive(Debug, Clone, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct Derived {
    pub current_streak: u32,
    pub best_streak: u32,
    pub totals: Totals,
    pub today: TodayInfo,
    pub week: Vec<WeekDay>,
    pub month: MonthStats,
    pub next_milestone: NextMilestone,
    pub badges: Vec<Badge>,
}

pub fn current_streak(records: &BTreeMap<String, RecordView>, today: NaiveDate) -> u32 {
    let today_rec = records.contains_key(&day_key(today));
    let mut cursor = if today_rec {
        today
    } else {
        match today.pred_opt() {
            Some(d) => d,
            None => return 0,
        }
    };
    let mut streak = 0;
    while records.contains_key(&day_key(cursor)) {
        streak += 1;
        match cursor.pred_opt() {
            Some(d) => cursor = d,
            None => break,
        }
    }
    streak
}

pub fn best_streak(records: &BTreeMap<String, RecordView>) -> u32 {
    let mut best = 0;
    let mut run = 0;
    let mut previous: Option<NaiveDate> = None;

    for key in records.keys() {
        let Ok(date) = parse_day(key) else {
            continue;
        };
        let contiguous = previous
            .and_then(|p| p.succ_opt())
            .map(|next| next == date)
            .unwrap_or(false);
        if contiguous {
            run += 1;
        } else {
            run = 1;
        }
        if run > best {
            best = run;
        }
        previous = Some(date);
    }
    best
}

pub fn totals(records: &BTreeMap<String, RecordView>) -> Totals {
    let mut total_reps: i64 = 0;
    let mut max_reps: u32 = 0;
    for record in records.values() {
        total_reps += i64::from(record.reps);
        if record.reps > max_reps {
            max_reps = record.reps;
        }
    }
    let days = records.len() as u32;
    let avg = if days > 0 {
        ((total_reps as f64) / (days as f64)).round() as i64
    } else {
        0
    };
    Totals {
        days,
        total_reps,
        max_reps,
        avg,
    }
}

pub fn week_data(records: &BTreeMap<String, RecordView>, today: NaiveDate) -> Vec<WeekDay> {
    let weekday_index = today.weekday().num_days_from_monday();
    let monday = today
        .checked_sub_days(Days::new(u64::from(weekday_index)))
        .unwrap_or(today);
    (0..7)
        .map(|index| {
            let date = monday.checked_add_days(Days::new(index)).unwrap_or(monday);
            let key = day_key(date);
            WeekDay {
                done: records.contains_key(&key),
                label: WEEK_LABELS[index as usize].to_string(),
                is_today: date == today,
                is_future: date > today,
                day: key,
            }
        })
        .collect()
}

pub fn days_in_month(year: i32, month: u32) -> u32 {
    let next = if month == 12 {
        NaiveDate::from_ymd_opt(year + 1, 1, 1)
    } else {
        NaiveDate::from_ymd_opt(year, month + 1, 1)
    };
    match next {
        Some(next) => (next - NaiveDate::from_ymd_opt(year, month, 1).unwrap()).num_days() as u32,
        None => 30,
    }
}

pub fn month_stats(
    records: &BTreeMap<String, RecordView>,
    today: NaiveDate,
    year: i32,
    month: u32,
) -> MonthStats {
    let total_days = days_in_month(year, month);
    let is_current = year == today.year() && month == today.month();
    let elapsed = if is_current { today.day() } else { total_days };
    let mut done_days = 0;
    let mut reps: i64 = 0;

    for day in 1..=total_days {
        if let Some(date) = NaiveDate::from_ymd_opt(year, month, day)
            && let Some(rec) = records.get(&day_key(date))
        {
            done_days += 1;
            reps += i64::from(rec.reps);
        }
    }

    let rate = if elapsed > 0 {
        ((f64::from(done_days) / f64::from(elapsed)) * 100.0).round() as u32
    } else {
        0
    };

    MonthStats {
        year,
        month,
        done_days,
        reps,
        elapsed,
        total_days,
        rate,
    }
}

pub fn next_milestone(streak: u32, best: u32) -> NextMilestone {
    let baseline = streak.max(best);
    let next = MILESTONES.iter().copied().find(|value| *value > baseline);
    let progress = match next {
        Some(target) => (f64::from(streak) / f64::from(target)).min(1.0),
        None => 1.0,
    };
    NextMilestone { next, progress }
}

fn format_number(value: i64) -> String {
    let raw = value.abs().to_string();
    let mut out = String::new();
    for (index, ch) in raw.chars().enumerate() {
        if index > 0 && (raw.len() - index).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    if value < 0 { format!("-{out}") } else { out }
}

pub fn badges(totals: &Totals, best_streak: u32) -> Vec<Badge> {
    let streak_badge = |id: &'static str,
                        name: &'static str,
                        icon: &'static str,
                        tone: &'static str,
                        target: u32| Badge {
        id,
        name,
        desc: match id {
            "streak3" => "连续打卡 3 天",
            "streak7" => "连续打卡 7 天",
            _ => "连续打卡 21 天",
        },
        icon,
        tone,
        unlocked: best_streak >= target,
        progress: (f64::from(best_streak) / f64::from(target)).min(1.0),
        progress_text: if best_streak >= target {
            format!("最佳连续 {best_streak} 天")
        } else {
            format!("最佳连续 {best_streak} / {target} 天")
        },
    };

    let total_500 = Badge {
        id: "total500",
        name: "五百次撑起",
        desc: "累计完成 500 个俯卧撑",
        icon: "dumbbell",
        tone: "lime",
        unlocked: totals.total_reps >= 500,
        progress: ((totals.total_reps as f64) / 500.0).min(1.0),
        progress_text: if totals.total_reps >= 500 {
            format!("累计 {} 个", format_number(totals.total_reps))
        } else {
            format!("累计 {} / 500 个", format_number(totals.total_reps))
        },
    };

    let single_50 = Badge {
        id: "single50",
        name: "单日大力士",
        desc: "单日完成 50 个俯卧撑",
        icon: "bolt",
        tone: "orange",
        unlocked: totals.max_reps >= 50,
        progress: (f64::from(totals.max_reps) / 50.0).min(1.0),
        progress_text: if totals.max_reps >= 50 {
            format!("单日最高 {} 个", totals.max_reps)
        } else {
            format!("单日最高 {} / 50 个", totals.max_reps)
        },
    };

    vec![
        Badge {
            id: "first",
            name: "初次撑起",
            desc: "完成第一次俯卧撑打卡",
            icon: "spark",
            tone: "lime",
            unlocked: totals.days >= 1,
            progress: (f64::from(totals.days)).min(1.0),
            progress_text: if totals.days >= 1 {
                format!("累计打卡 {} 天", totals.days)
            } else {
                "累计打卡 0 / 1 天".to_string()
            },
        },
        streak_badge("streak3", "火苗初燃", "flame", "orange", 3),
        streak_badge("streak7", "一周不断", "calendar", "cream", 7),
        total_500,
        single_50,
        streak_badge("streak21", "习惯成形", "crown", "cream", 21),
    ]
}

pub fn derive(records: &BTreeMap<String, RecordView>, today: NaiveDate) -> Derived {
    let current = current_streak(records, today);
    let best = best_streak(records);
    let totals = totals(records);
    let today_key = day_key(today);
    let today_rec = records.get(&today_key);
    let today_info = TodayInfo {
        done: today_rec.is_some(),
        reps: today_rec.map(|r| r.reps).unwrap_or(0),
        version: today_rec.map(|r| r.version),
    };
    let week = week_data(records, today);
    let month = month_stats(records, today, today.year(), today.month());
    let milestone = next_milestone(current, best);
    let badges = badges(&totals, best);

    Derived {
        current_streak: current,
        best_streak: best,
        totals,
        today: today_info,
        week,
        month,
        next_milestone: milestone,
        badges,
    }
}

/// 供月切换接口使用：把任意月份统计计算出来。
pub fn stats_for_month(
    records: &BTreeMap<String, RecordView>,
    today: NaiveDate,
    year: i32,
    month: u32,
) -> Option<MonthStats> {
    if !(1..=12).contains(&month) {
        return None;
    }
    let first = NaiveDate::from_ymd_opt(year, month, 1)?;
    if first > today {
        return None;
    }
    Some(month_stats(records, today, year, month))
}

#[cfg(test)]
mod tests {
    use super::*;
    use chrono::Weekday;

    fn date(s: &str) -> NaiveDate {
        parse_day(s).unwrap()
    }

    fn rec(reps: u32) -> RecordView {
        RecordView {
            reps,
            version: 1,
            updated_at: 0,
        }
    }

    fn records(days: &[&str]) -> BTreeMap<String, RecordView> {
        days.iter().map(|d| (d.to_string(), rec(30))).collect()
    }

    #[test]
    fn streak_counts_today_when_checked() {
        let r = records(&["2025-12-14", "2025-12-15", "2025-12-16"]);
        assert_eq!(current_streak(&r, date("2025-12-16")), 3);
    }

    #[test]
    fn streak_counts_from_yesterday_when_today_unchecked() {
        let r = records(&["2025-12-14", "2025-12-15"]);
        assert_eq!(current_streak(&r, date("2025-12-16")), 2);
    }

    #[test]
    fn streak_breaks_on_gap() {
        let r = records(&["2025-12-13", "2025-12-15"]);
        assert_eq!(current_streak(&r, date("2025-12-16")), 1);
        assert_eq!(best_streak(&r), 1);
    }

    #[test]
    fn best_streak_handles_year_boundary() {
        let r = records(&["2024-12-30", "2024-12-31", "2025-01-01"]);
        assert_eq!(best_streak(&r), 3);
    }

    #[test]
    fn totals_round_avg() {
        let mut r = records(&["2025-12-14", "2025-12-15", "2025-12-16"]);
        r.get_mut("2025-12-14").unwrap().reps = 10;
        r.get_mut("2025-12-15").unwrap().reps = 20;
        r.get_mut("2025-12-16").unwrap().reps = 25;
        let t = totals(&r);
        assert_eq!(t.days, 3);
        assert_eq!(t.total_reps, 55);
        assert_eq!(t.max_reps, 25);
        assert_eq!(t.avg, 18);
    }

    #[test]
    fn month_stats_rate_uses_elapsed_days_for_current_month() {
        let r = records(&["2025-12-01", "2025-12-05", "2025-12-16"]);
        let stats = month_stats(&r, date("2025-12-16"), 2025, 12);
        assert_eq!(stats.done_days, 3);
        assert_eq!(stats.elapsed, 16);
        assert_eq!(stats.total_days, 31);
        assert_eq!(stats.rate, 19);
    }

    #[test]
    fn leap_year_february() {
        let r = records(&["2024-02-29"]);
        let stats = month_stats(&r, date("2024-03-01"), 2024, 2);
        assert_eq!(stats.total_days, 29);
        assert_eq!(stats.done_days, 1);
    }

    #[test]
    fn badges_unlock_thresholds() {
        let t = Totals {
            days: 10,
            total_reps: 500,
            max_reps: 50,
            avg: 50,
        };
        let b = badges(&t, 21);
        assert!(b.iter().all(|badge| badge.unlocked));
        let b_low = badges(&t, 7);
        assert!(
            !b_low
                .iter()
                .find(|badge| badge.id == "streak21")
                .unwrap()
                .unlocked
        );
        let milestone = next_milestone(21, 21);
        assert_eq!(milestone.next, Some(30));
    }

    #[test]
    fn week_starts_monday() {
        // 2025-12-16 是周二
        let week = week_data(&records(&["2025-12-15", "2025-12-16"]), date("2025-12-16"));
        assert_eq!(week.len(), 7);
        assert_eq!(week[0].day, "2025-12-15");
        assert_eq!(week[0].label, "一");
        assert!(week[0].done);
        assert!(week[2].is_future);
        assert!(week[1].is_today);
    }

    #[test]
    fn current_streak_at_min_date() {
        let empty = BTreeMap::new();
        assert_eq!(current_streak(&empty, NaiveDate::MIN), 0);
    }

    #[test]
    fn weekday_helper() {
        assert_eq!(date("2025-12-16").weekday(), Weekday::Tue);
    }
}
