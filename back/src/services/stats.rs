//! Computation of `GET /users/:user_id/stats` from the completed workouts.
//!
//! Pure functions (no database), so they are tested on a known dataset. The
//! definitions match the client's (`client/app/lib/core/utils/workout_stats.dart`):
//! only completed workouts count; the sets of an exercise are its `setsData` when
//! present, else `sets` times (`reps`, `weight`); volume is reps × weight in kg.

use std::collections::{BTreeMap, HashMap, HashSet};

use chrono::{Datelike, Duration, NaiveDate};
use rust_decimal::prelude::ToPrimitive;
use uuid::Uuid;

use crate::models::stats::{PersonalRecord, StatsRow, UserStats, WeekVolume};

/// 1 lb in kg.
const KG_PER_LB: f64 = 0.45359237;

/// Rounds to 2 decimals (lbs conversions give long decimals).
fn round2(value: f64) -> f64 {
    (value * 100.0).round() / 100.0
}

/// Monday of the week of `date`.
fn week_start(date: NaiveDate) -> NaiveDate {
    date - Duration::days(i64::from(date.weekday().num_days_from_monday()))
}

/// The sets of one exercise as `(reps, weight in kg)`; empty for a row without exercise.
///
/// `sets_data` wins when it is an array (even empty), like in the client; its
/// malformed items (written before the validation of #101) are skipped.
fn performed_sets(row: &StatsRow) -> Vec<(i32, f64)> {
    let to_kg = |weight: f64| {
        if row.weight_unit.as_deref() == Some("lbs") {
            weight * KG_PER_LB
        } else {
            weight
        }
    };

    if let Some(serde_json::Value::Array(items)) = &row.sets_data {
        return items
            .iter()
            .filter_map(|item| {
                let reps = i32::try_from(item.get("reps")?.as_i64()?).ok()?;
                let weight = item.get("weight").and_then(serde_json::Value::as_f64).unwrap_or(0.0);
                Some((reps, to_kg(weight)))
            })
            .collect();
    }

    match (row.sets, row.reps) {
        (Some(sets), Some(reps)) => {
            let weight = row.weight.and_then(|w| w.to_f64()).unwrap_or(0.0);
            vec![(reps, to_kg(weight)); usize::try_from(sets).unwrap_or(0)]
        }
        _ => Vec::new(),
    }
}

/// Consecutive days with a completed workout, ending `today`, or yesterday when
/// there is none today yet.
fn streak(days: &HashSet<NaiveDate>, today: NaiveDate) -> i64 {
    let mut day = if days.contains(&today) { today } else { today - Duration::days(1) };
    let mut count = 0;
    while days.contains(&day) {
        count += 1;
        day -= Duration::days(1);
    }
    count
}

/// Computes the statistics. `rows` must be sorted oldest workout first (the
/// earliest set wins a tie for a record); `weeks` is the length of `weekly_volume`.
pub fn compute_stats(rows: &[StatsRow], today: NaiveDate, weeks: u32) -> UserStats {
    let current_week = week_start(today);
    let first_week = current_week - Duration::weeks(i64::from(weeks.saturating_sub(1)));
    let mut volume: BTreeMap<NaiveDate, (f64, HashSet<Uuid>)> = (0..weeks)
        .map(|i| (first_week + Duration::weeks(i64::from(i)), (0.0, HashSet::new())))
        .collect();

    let mut workouts = HashSet::new();
    let mut days = HashSet::new();
    // Key: the catalog id, else the normalized name (so "Squat" == "squat ").
    let mut records: HashMap<String, PersonalRecord> = HashMap::new();

    for row in rows {
        workouts.insert(row.workout_id);
        days.insert(row.workout_date);
        let sets = performed_sets(row);

        if let Some((week_volume, week_workouts)) = volume.get_mut(&week_start(row.workout_date)) {
            week_workouts.insert(row.workout_id);
            *week_volume += sets.iter().map(|(reps, kg)| f64::from(*reps) * kg).sum::<f64>();
        }

        let Some(name) = &row.exercise_name else { continue };
        // Heaviest set; the first one on a tie. Bodyweight exercises have no record.
        let Some(&(reps, top_kg)) = sets.iter().fold(None, |best: Option<&(i32, f64)>, set| match best {
            Some(b) if b.1 >= set.1 => Some(b),
            _ => Some(set),
        }) else {
            continue;
        };
        if top_kg <= 0.0 {
            continue;
        }

        let key = match row.catalog_id {
            Some(id) => format!("catalog:{id}"),
            None => format!("name:{}", name.trim().to_lowercase()),
        };
        let beats = records.get(&key).map_or(true, |best| top_kg > best.max_weight_kg);
        if beats {
            records.insert(
                key,
                PersonalRecord {
                    exercise_name: row.catalog_name.clone().unwrap_or_else(|| name.trim().to_string()),
                    catalog_id: row.catalog_id,
                    max_weight_kg: top_kg,
                    reps,
                    achieved_on: row.workout_date,
                    workout_id: row.workout_id,
                },
            );
        }
    }

    let mut personal_records: Vec<PersonalRecord> = records
        .into_values()
        .map(|record| PersonalRecord { max_weight_kg: round2(record.max_weight_kg), ..record })
        .collect();
    personal_records.sort_by(|a, b| a.exercise_name.to_lowercase().cmp(&b.exercise_name.to_lowercase()));

    UserStats {
        today,
        workout_count: workouts.len() as i64,
        streak_days: streak(&days, today),
        weekly_volume: volume
            .into_iter()
            .map(|(week_start, (volume_kg, workouts))| WeekVolume {
                week_start,
                volume_kg: round2(volume_kg),
                workout_count: workouts.len() as i64,
            })
            .collect(),
        personal_records,
    }
}

#[cfg(test)]
mod tests {
    use rust_decimal::Decimal;
    use serde_json::json;

    use super::*;

    fn date(s: &str) -> NaiveDate {
        s.parse().unwrap()
    }

    /// A row of `sets` × `reps` at `weight` kg, without sets_data.
    fn row(workout: u128, day: &str, name: &str, sets: i32, reps: i32, weight: Option<i64>) -> StatsRow {
        StatsRow {
            workout_id: Uuid::from_u128(workout),
            workout_date: date(day),
            exercise_name: Some(name.to_string()),
            catalog_id: None,
            catalog_name: None,
            sets: Some(sets),
            reps: Some(reps),
            weight: weight.map(Decimal::from),
            weight_unit: Some("kg".to_string()),
            sets_data: None,
        }
    }

    /// Known dataset (today = Wednesday 2026-12-16, current week starts Monday 14th):
    /// - Mon 12-14, workout 1: squat 3×5 @100, bench 3×8 @60
    /// - Tue 12-15, workout 2: "Squat " with sets_data 5@110 and 3@120
    /// - Wed 12-09 (previous week), workout 3: bench 5×5 @70, pull-ups 3×8 bodyweight
    fn dataset() -> Vec<StatsRow> {
        let mut squat_with_sets = row(2, "2026-12-15", "Squat ", 2, 5, None);
        squat_with_sets.sets_data = Some(json!([
            { "setNumber": 1, "reps": 5, "weight": 110.0, "isCompleted": true },
            { "setNumber": 2, "reps": 3, "weight": 120.0, "isCompleted": true },
        ]));
        vec![
            row(3, "2026-12-09", "Bench press", 5, 5, Some(70)),
            row(3, "2026-12-09", "Tractions", 3, 8, None),
            row(1, "2026-12-14", "squat", 3, 5, Some(100)),
            row(1, "2026-12-14", "Bench press", 3, 8, Some(60)),
            squat_with_sets,
        ]
    }

    #[test]
    fn counts_workouts_and_streak() {
        let stats = compute_stats(&dataset(), date("2026-12-16"), 4);

        assert_eq!(stats.workout_count, 3);
        // No workout today (16th): the streak counts the 15th and the 14th.
        assert_eq!(stats.streak_days, 2);
        // With a workout today, it would include today.
        let mut with_today = dataset();
        with_today.push(row(4, "2026-12-16", "Squat", 1, 1, Some(20)));
        assert_eq!(compute_stats(&with_today, date("2026-12-16"), 4).streak_days, 3);
        // Two days without workout break it.
        assert_eq!(compute_stats(&dataset(), date("2026-12-18"), 4).streak_days, 0);
    }

    #[test]
    fn computes_weekly_volume_with_empty_weeks() {
        let stats = compute_stats(&dataset(), date("2026-12-16"), 4);

        assert_eq!(
            stats.weekly_volume,
            vec![
                WeekVolume { week_start: date("2026-11-23"), volume_kg: 0.0, workout_count: 0 },
                WeekVolume { week_start: date("2026-11-30"), volume_kg: 0.0, workout_count: 0 },
                // bench 5×5×70 = 1750; bodyweight pull-ups add nothing.
                WeekVolume { week_start: date("2026-12-07"), volume_kg: 1750.0, workout_count: 1 },
                // squat 3×5×100 = 1500, bench 3×8×60 = 1440, sets_data 5×110 + 3×120 = 910.
                WeekVolume { week_start: date("2026-12-14"), volume_kg: 3850.0, workout_count: 2 },
            ]
        );
    }

    #[test]
    fn finds_personal_records_grouped_by_normalized_name() {
        let stats = compute_stats(&dataset(), date("2026-12-16"), 4);

        let records: Vec<(&str, f64, i32, NaiveDate)> = stats
            .personal_records
            .iter()
            .map(|r| (r.exercise_name.as_str(), r.max_weight_kg, r.reps, r.achieved_on))
            .collect();
        assert_eq!(
            records,
            vec![
                // 70 kg in the older workout beats the later 60 kg.
                ("Bench press", 70.0, 5, date("2026-12-09")),
                // "squat" and "Squat " are the same exercise; the 120 kg set of sets_data wins.
                ("Squat", 120.0, 3, date("2026-12-15")),
            ]
        );
    }

    #[test]
    fn groups_records_by_catalog_and_converts_lbs() {
        let catalog = Uuid::from_u128(99);
        let mut kg = row(1, "2026-12-14", "Squat", 1, 5, Some(100));
        kg.catalog_id = Some(catalog);
        kg.catalog_name = Some("Squat".to_string());
        // Another name, same catalog exercise, in lbs: 225 lbs = 102.06 kg.
        let mut lbs = row(2, "2026-12-15", "Back squat", 1, 3, Some(225));
        lbs.catalog_id = Some(catalog);
        lbs.catalog_name = Some("Squat".to_string());
        lbs.weight_unit = Some("lbs".to_string());

        let stats = compute_stats(&[kg, lbs], date("2026-12-16"), 1);

        assert_eq!(stats.personal_records.len(), 1);
        let record = &stats.personal_records[0];
        assert_eq!(record.exercise_name, "Squat");
        assert_eq!(record.catalog_id, Some(catalog));
        assert_eq!(record.max_weight_kg, 102.06);
        assert_eq!(record.reps, 3);
    }

    #[test]
    fn empty_history_gives_zeros() {
        let stats = compute_stats(&[], date("2026-12-16"), 2);

        assert_eq!(stats.workout_count, 0);
        assert_eq!(stats.streak_days, 0);
        assert!(stats.personal_records.is_empty());
        assert_eq!(stats.weekly_volume.len(), 2);
        assert!(stats.weekly_volume.iter().all(|w| w.volume_kg == 0.0 && w.workout_count == 0));
    }

    #[test]
    fn workout_without_exercises_counts_for_streak() {
        let empty = StatsRow {
            exercise_name: None,
            sets: None,
            reps: None,
            weight: None,
            weight_unit: None,
            ..row(1, "2026-12-16", "unused", 0, 0, None)
        };

        let stats = compute_stats(&[empty], date("2026-12-16"), 1);

        assert_eq!(stats.workout_count, 1);
        assert_eq!(stats.streak_days, 1);
        assert_eq!(stats.weekly_volume[0].workout_count, 1);
    }
}
