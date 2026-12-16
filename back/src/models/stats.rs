//! DTOs of `GET /users/:user_id/stats` and the rows the statistics are computed from.

use chrono::NaiveDate;
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use uuid::Uuid;
use validator::Validate;

/// Default number of weeks in `weeklyVolume`.
pub const DEFAULT_WEEKS: u32 = 12;

/// Query parameters of `GET /users/:user_id/stats`.
#[derive(Debug, Deserialize, Validate)]
pub struct StatsQuery {
    /// The user's local date (`YYYY-MM-DD`), for the streak and the current week.
    /// Defaults to the server's date (UTC).
    pub today: Option<NaiveDate>,
    /// Number of weeks in `weeklyVolume`, current week included (1 to 104, default 12).
    #[validate(range(min = 1, max = 104, message = "weeks must be between 1 and 104"))]
    pub weeks: Option<u32>,
}

/// One exercise of one completed workout (or a completed workout without
/// exercises, every exercise field then being `None`). Oldest workout first.
#[derive(Debug, Clone, FromRow)]
pub struct StatsRow {
    pub workout_id: Uuid,
    pub workout_date: NaiveDate,
    pub exercise_name: Option<String>,
    pub catalog_id: Option<Uuid>,
    /// Display name of the catalog exercise, if linked.
    pub catalog_name: Option<String>,
    pub sets: Option<i32>,
    pub reps: Option<i32>,
    pub weight: Option<rust_decimal::Decimal>,
    pub weight_unit: Option<String>,
    pub sets_data: Option<serde_json::Value>,
}

/// Statistics of a user, computed from their completed workouts.
#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct UserStats {
    /// The date used as "today".
    pub today: NaiveDate,
    /// Number of completed workouts, all time.
    pub workout_count: i64,
    /// Consecutive days with a completed workout, ending today, or yesterday while
    /// today's workout is still to come.
    pub streak_days: i64,
    /// Volume of the last weeks (Monday to Sunday), oldest first, current week last;
    /// weeks without workouts are included with `0`.
    pub weekly_volume: Vec<WeekVolume>,
    /// Best weight lifted on each exercise, sorted by exercise name.
    pub personal_records: Vec<PersonalRecord>,
}

/// Volume of one week.
#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct WeekVolume {
    /// Monday of the week.
    pub week_start: NaiveDate,
    /// Sum of reps × weight of every set, in kg.
    pub volume_kg: f64,
    /// Completed workouts in the week.
    pub workout_count: i64,
}

/// Best weight lifted on one exercise.
#[derive(Debug, Serialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct PersonalRecord {
    /// Catalog name if the exercise is linked to the catalog, else the typed name.
    pub exercise_name: String,
    /// Catalog exercise; `null` for a free-text exercise (grouped by its name).
    pub catalog_id: Option<Uuid>,
    /// Heaviest set, in kg.
    pub max_weight_kg: f64,
    /// Reps of that set.
    pub reps: i32,
    /// Date of the workout where it was first lifted.
    pub achieved_on: NaiveDate,
    pub workout_id: Uuid,
}
