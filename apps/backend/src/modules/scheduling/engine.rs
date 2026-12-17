//! Time rules. Weekly hours and exceptions are local wall-clock intervals (minutes
//! from midnight) in the business timezone; everything else is half-open UTC.

use std::collections::{HashMap, HashSet};

use chrono::{DateTime, Datelike, Days, Duration, NaiveDate, TimeZone, Utc};
use chrono_tz::Tz;
use serde::Serialize;
use sqlx::PgConnection;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    http::error::ApiError,
    modules::businesses::{Policy, BUFFER_MINUTES},
};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Window {
    pub from: DateTime<Utc>,
    pub to: DateTime<Utc>,
}

#[derive(Debug, Clone, Serialize, ToSchema, PartialEq, Eq)]
#[serde(rename_all = "camelCase")]
pub struct Slot {
    pub start_at: DateTime<Utc>,
    pub service_end_at: DateTime<Utc>,
    pub blocked_until_at: DateTime<Utc>,
    /// Local offset at `startAt`; tells repeated DST times apart.
    pub utc_offset_minutes: i32,
}

/// The zero, one or two instants of a local wall-clock minute (1440 = next midnight).
pub fn instants(tz: Tz, date: NaiveDate, minute: i32) -> Vec<DateTime<Utc>> {
    let Some(local) = date
        .and_hms_opt(0, 0, 0)
        .and_then(|midnight| midnight.checked_add_signed(Duration::minutes(minute.into())))
    else {
        return Vec::new();
    };
    let mapped = tz.from_local_datetime(&local);
    let first = mapped.earliest().map(|t| t.with_timezone(&Utc));
    let second = mapped.latest().map(|t| t.with_timezone(&Utc));
    match (first, second) {
        (Some(a), Some(b)) if a != b => vec![a.min(b), a.max(b)],
        (Some(a), _) => vec![a],
        _ => Vec::new(),
    }
}

/// A boundary inside a DST gap moves forward to the first existing minute.
fn boundary(tz: Tz, date: NaiveDate, minute: i32, latest: bool) -> Option<DateTime<Utc>> {
    (minute..=minute + 24 * 60).find_map(|m| {
        let found = instants(tz, date, m);
        if latest {
            found.last().copied()
        } else {
            found.first().copied()
        }
    })
}

pub fn window(tz: Tz, date: NaiveDate, from_minute: i32, to_minute: i32) -> Option<Window> {
    let from = boundary(tz, date, from_minute, false)?;
    let to = boundary(tz, date, to_minute, true)?;
    (from < to).then_some(Window { from, to })
}

/// Joins touching windows, so overnight hours split at midnight become one.
pub fn merge(mut windows: Vec<Window>) -> Vec<Window> {
    windows.sort_by_key(|w| w.from);
    let mut merged: Vec<Window> = Vec::with_capacity(windows.len());
    for next in windows {
        match merged.last_mut() {
            Some(last) if next.from <= last.to => last.to = last.to.max(next.to),
            _ => merged.push(next),
        }
    }
    merged
}

fn days(first: NaiveDate, last: NaiveDate) -> impl Iterator<Item = NaiveDate> {
    first.iter_days().take_while(move |d| *d <= last)
}

/// Starts on the local grid whose service plus buffer fits one window and hits no
/// occupied range.
pub fn candidates(
    policy: &Policy,
    (first, last): (NaiveDate, NaiveDate),
    windows: &[Window],
    occupied: &[Window],
    total_minutes: i64,
    now: DateTime<Utc>,
) -> Vec<Slot> {
    let tz = policy.timezone;
    let earliest = now + Duration::minutes(policy.lead_minutes.into());
    let today = now.with_timezone(&tz).date_naive();
    let horizon = today
        .checked_add_days(Days::new(policy.horizon_days.max(0) as u64))
        .unwrap_or(today);
    let step = policy.slot_step_minutes.max(1) as usize;
    let mut slots = Vec::new();
    for date in days(first.max(today), last.min(horizon)) {
        for minute in (0..24 * 60).step_by(step) {
            for start in instants(tz, date, minute) {
                let service_end = start + Duration::minutes(total_minutes);
                let blocked_until = service_end + Duration::minutes(BUFFER_MINUTES);
                if start < earliest
                    || !windows
                        .iter()
                        .any(|w| w.from <= start && blocked_until <= w.to)
                    || occupied
                        .iter()
                        .any(|o| start < o.to && o.from < blocked_until)
                {
                    continue;
                }
                let offset = start.with_timezone(&tz).naive_local() - start.naive_utc();
                slots.push(Slot {
                    start_at: start,
                    service_end_at: service_end,
                    blocked_until_at: blocked_until,
                    utc_offset_minutes: offset.num_minutes() as i32,
                });
            }
        }
    }
    slots.sort_by_key(|s| s.start_at);
    slots
}

/// Effective opening windows of a professional for the local dates `first..=last`:
/// a closure empties the day, an override replaces the weekly hours.
pub async fn windows(
    conn: &mut PgConnection,
    policy: &Policy,
    professional_id: Uuid,
    first: NaiveDate,
    last: NaiveDate,
) -> Result<Vec<Window>, ApiError> {
    let weekly: Vec<(i16, i32, i32)> = sqlx::query_as(
        "SELECT weekday, opens_minute, closes_minute FROM weekly_hours
         WHERE business_id = $1 AND professional_id = $2",
    )
    .bind(policy.id)
    .bind(professional_id)
    .fetch_all(&mut *conn)
    .await?;
    let rows: Vec<(NaiveDate, Option<i32>, Option<i32>)> = sqlx::query_as(
        "SELECT o.local_date, i.from_minute, i.to_minute FROM schedule_overrides o
         LEFT JOIN override_intervals i ON i.business_id = o.business_id AND i.override_id = o.id
         WHERE o.business_id = $1 AND o.professional_id = $2 AND o.local_date BETWEEN $3 AND $4",
    )
    .bind(policy.id)
    .bind(professional_id)
    .bind(first)
    .bind(last)
    .fetch_all(&mut *conn)
    .await?;
    let closures: HashSet<NaiveDate> = sqlx::query_scalar(
        "SELECT local_date FROM business_closures
         WHERE business_id = $1 AND local_date BETWEEN $2 AND $3",
    )
    .bind(policy.id)
    .bind(first)
    .bind(last)
    .fetch_all(conn)
    .await?
    .into_iter()
    .collect();
    let mut overrides: HashMap<NaiveDate, Vec<(i32, i32)>> = HashMap::new();
    for (date, from, to) in rows {
        let intervals = overrides.entry(date).or_default();
        if let (Some(from), Some(to)) = (from, to) {
            intervals.push((from, to));
        }
    }
    let mut found = Vec::new();
    for date in days(first, last).filter(|d| !closures.contains(d)) {
        let intervals: Vec<(i32, i32)> = match overrides.get(&date) {
            Some(intervals) => intervals.clone(),
            None => {
                let weekday = date.weekday().number_from_monday() as i16;
                weekly
                    .iter()
                    .filter(|(day, _, _)| *day == weekday)
                    .map(|(_, from, to)| (*from, *to))
                    .collect()
            }
        };
        found.extend(
            intervals
                .into_iter()
                .filter_map(|(from, to)| window(policy.timezone, date, from, to)),
        );
    }
    Ok(merge(found))
}

/// The status list and `&&` range match the exclusion constraint, so its GiST index
/// serves this query (`$1` business, `$2` professional, `[$3, $4)`, `$5` excluded ID).
pub const OCCUPIED_SQL: &str = "SELECT blocked_start_at, blocked_end_at FROM appointments
    WHERE business_id = $1 AND professional_id = $2
      AND status IN ('confirmed', 'completed', 'no_show')
      AND tstzrange(blocked_start_at, blocked_end_at, '[)') && tstzrange($3, $4, '[)')
      AND ($5::uuid IS NULL OR id <> $5)";

/// Blocked ranges that still occupy the professional; cancelled ones do not.
async fn occupied(
    conn: &mut PgConnection,
    business_id: Uuid,
    professional_id: Uuid,
    range: Window,
    exclude: Option<Uuid>,
) -> sqlx::Result<Vec<Window>> {
    let rows: Vec<(DateTime<Utc>, DateTime<Utc>)> = sqlx::query_as(OCCUPIED_SQL)
        .bind(business_id)
        .bind(professional_id)
        .bind(range.from)
        .bind(range.to)
        .bind(exclude)
        .fetch_all(conn)
        .await?;
    Ok(rows
        .into_iter()
        .map(|(from, to)| Window { from, to })
        .collect())
}

/// How many extra local days a block starting on the last queried day can reach.
fn span_days(total_minutes: i64) -> u64 {
    ((total_minutes + BUFFER_MINUTES) / (24 * 60) + 2) as u64
}

/// Bookable starts for the local dates `first..=last`. The same function serves the
/// preview and, under lock, the validation of a requested start.
pub async fn slots(
    conn: &mut PgConnection,
    policy: &Policy,
    professional_id: Uuid,
    (first, last): (NaiveDate, NaiveDate),
    total_minutes: i64,
    now: DateTime<Utc>,
    exclude: Option<Uuid>,
) -> Result<Vec<Slot>, ApiError> {
    let from = first.checked_sub_days(Days::new(1)).unwrap_or(first);
    let to = last
        .checked_add_days(Days::new(span_days(total_minutes)))
        .unwrap_or(last);
    let windows = windows(conn, policy, professional_id, from, to).await?;
    let Some(range) = windows.first().zip(windows.last()).map(|(a, b)| Window {
        from: a.from,
        to: b.to,
    }) else {
        return Ok(Vec::new());
    };
    let occupied = occupied(conn, policy.id, professional_id, range, exclude).await?;
    Ok(candidates(
        policy,
        (first, last),
        &windows,
        &occupied,
        total_minutes,
        now,
    ))
}

/// Still-occupied future appointments that no longer fit the effective hours.
/// Call after applying a schedule change, inside the same transaction.
pub async fn stranded(
    conn: &mut PgConnection,
    policy: &Policy,
    professional_id: Option<Uuid>,
    on: Option<NaiveDate>,
) -> Result<Vec<Uuid>, ApiError> {
    // A date change can only affect blocks that touch that local day.
    let day = on.and_then(|date| window(policy.timezone, date, 0, 24 * 60));
    let rows: Vec<(Uuid, Uuid, DateTime<Utc>, DateTime<Utc>)> = sqlx::query_as(
        "SELECT id, professional_id, blocked_start_at, blocked_end_at FROM appointments
         WHERE business_id = $1 AND ($2::uuid IS NULL OR professional_id = $2)
           AND status IN ('confirmed', 'completed', 'no_show') AND blocked_end_at > now()
           AND ($3::timestamptz IS NULL OR (blocked_end_at > $3 AND blocked_start_at < $4))
         ORDER BY blocked_start_at, id",
    )
    .bind(policy.id)
    .bind(professional_id)
    .bind(day.map(|d| d.from))
    .bind(day.map(|d| d.to))
    .fetch_all(&mut *conn)
    .await?;
    let mut ids = Vec::new();
    for (id, professional, start, end) in rows {
        let local = |t: DateTime<Utc>| t.with_timezone(&policy.timezone).date_naive();
        let first = local(start);
        let first = first.checked_sub_days(Days::new(1)).unwrap_or(first);
        let last = local(end);
        let last = last.checked_add_days(Days::new(1)).unwrap_or(last);
        let open = windows(conn, policy, professional, first, last).await?;
        if !open.iter().any(|w| w.from <= start && end <= w.to) {
            ids.push(id);
        }
    }
    Ok(ids)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn date(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    fn policy(timezone: Tz) -> Policy {
        Policy {
            id: Uuid::nil(),
            display_name: String::new(),
            timezone,
            currency: "CRC".to_owned(),
            lead_minutes: 0,
            horizon_days: 60,
            cancellation_cutoff_minutes: 0,
            slot_step_minutes: 30,
            reminder_offset_minutes: 60,
        }
    }

    fn at(s: &str) -> DateTime<Utc> {
        s.parse().unwrap()
    }

    fn starts(tz: Tz, day: &str, hours: (i32, i32), total: i64) -> Vec<Slot> {
        let day = date(day);
        let windows = merge(window(tz, day, hours.0, hours.1).into_iter().collect());
        let now = at("2027-03-01T00:00:00Z");
        let mut policy = policy(tz);
        policy.horizon_days = 400;
        candidates(&policy, (day, day), &windows, &[], total, now)
    }

    #[test]
    fn dst_gap_is_skipped() {
        // America/New_York jumps 02:00 -> 03:00 on 2027-03-14.
        let tz = chrono_tz::America::New_York;
        assert!(instants(tz, date("2027-03-14"), 150).is_empty());
        let slots = starts(tz, "2027-03-14", (60, 300), 30);
        let found: Vec<_> = slots.iter().map(|s| s.start_at).collect();
        // 01:00, 01:30, 03:00, 03:30, 04:00 local: three real hours of opening.
        assert_eq!(found.len(), 5);
        assert_eq!(found[2], at("2027-03-14T07:00:00Z"));
        assert_eq!(slots[1].utc_offset_minutes, -300);
        assert_eq!(slots[2].utc_offset_minutes, -240);
    }

    #[test]
    fn dst_repeated_hour_yields_two_distinct_starts() {
        // 01:00-02:00 happens twice on 2027-11-07.
        let tz = chrono_tz::America::New_York;
        let both = instants(tz, date("2027-11-07"), 90);
        assert_eq!(both.len(), 2);
        assert_eq!(both[1] - both[0], Duration::hours(1));
        let slots = starts(tz, "2027-11-07", (60, 180), 30);
        let repeated: Vec<_> = slots
            .iter()
            .filter(|s| s.start_at == both[0] || s.start_at == both[1])
            .map(|s| s.utc_offset_minutes)
            .collect();
        assert_eq!(repeated, vec![-240, -300]);
    }

    #[test]
    fn overnight_rows_merge_into_one_window() {
        let tz = chrono_tz::America::Costa_Rica;
        let merged = merge(vec![
            window(tz, date("2027-03-02"), 0, 120).unwrap(),
            window(tz, date("2027-03-01"), 1320, 1440).unwrap(),
        ]);
        assert_eq!(merged.len(), 1);
        assert_eq!(merged[0].to - merged[0].from, Duration::hours(4));
    }
}
