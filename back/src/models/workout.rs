use chrono::{DateTime, NaiveDate, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use uuid::Uuid;
use validator::Validate;

/// Weight unit enum
#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, sqlx::Type)]
#[sqlx(type_name = "varchar", rename_all = "lowercase")]
#[serde(rename_all = "lowercase")]
pub enum WeightUnit {
    Kg,
    Lbs,
}

impl Default for WeightUnit {
    fn default() -> Self {
        WeightUnit::Kg
    }
}

/// Workout entity from database
#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct Workout {
    pub id: Uuid,
    pub user_id: Uuid,
    pub name: String,
    pub workout_date: NaiveDate,
    pub duration_minutes: Option<i32>,
    pub notes: Option<String>,
    pub is_completed: bool,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    /// `generatedAt` of the program this workout was started from; `None` for a manual workout.
    pub program_generated_at: Option<DateTime<Utc>>,
    /// 0-based index of the program day this workout was started from; `None` for a manual workout.
    pub program_day_index: Option<i32>,
}

/// Exercise entity from database
#[derive(Debug, Clone, Serialize, Deserialize, FromRow)]
pub struct Exercise {
    pub id: Uuid,
    pub workout_id: Uuid,
    pub exercise_name: String,
    pub sets: i32,
    pub reps: i32,
    pub weight: Option<rust_decimal::Decimal>,
    pub weight_unit: String,
    pub order_index: i32,
    pub notes: Option<String>,
    pub is_completed: bool,
    pub sets_data: Option<serde_json::Value>,
    pub created_at: DateTime<Utc>,
}

// ==================== DTOs ====================

/// DTO for creating a new workout
#[derive(Debug, Deserialize, Validate)]
#[serde(rename_all = "camelCase")]
pub struct CreateWorkoutRequest {
    #[validate(length(min = 1, max = 255, message = "Workout name must be between 1 and 255 characters"))]
    pub name: String,
    
    pub workout_date: Option<NaiveDate>,
    
    #[validate(range(min = 1, max = 600, message = "Duration must be between 1 and 600 minutes"))]
    pub duration_minutes: Option<i32>,
    
    pub notes: Option<String>,
}

/// DTO for updating a workout. Every field is optional; a given field has the
/// same bounds as in [`CreateWorkoutRequest`].
#[derive(Debug, Deserialize, Validate)]
#[serde(rename_all = "camelCase")]
pub struct UpdateWorkoutRequest {
    #[validate(length(min = 1, max = 255, message = "Workout name must be between 1 and 255 characters"))]
    pub name: Option<String>,
    pub workout_date: Option<NaiveDate>,
    #[validate(range(min = 1, max = 600, message = "Duration must be between 1 and 600 minutes"))]
    pub duration_minutes: Option<i32>,
    pub notes: Option<String>,
    pub is_completed: Option<bool>,
}

/// DTO for creating an exercise
#[derive(Debug, Deserialize, Validate)]
#[serde(rename_all = "camelCase")]
pub struct CreateExerciseRequest {
    #[validate(length(min = 1, max = 255, message = "Exercise name must be between 1 and 255 characters"))]
    pub exercise_name: String,
    
    #[validate(range(min = 1, max = 100, message = "Sets must be between 1 and 100"))]
    pub sets: i32,
    
    #[validate(range(min = 1, max = 1000, message = "Reps must be between 1 and 1000"))]
    pub reps: i32,

    /// Bounded by the `NUMERIC(6, 2)` column (at most 9999.99).
    #[validate(range(min = 0.0, max = 9999.99, message = "Weight must be between 0 and 9999.99"))]
    pub weight: Option<f64>,

    pub weight_unit: Option<WeightUnit>,

    pub order_index: Option<i32>,

    pub notes: Option<String>,
}

/// DTO for updating an exercise. Every field is optional; a given field has the
/// same bounds as in [`CreateExerciseRequest`].
#[derive(Debug, Deserialize, Validate)]
#[serde(rename_all = "camelCase")]
pub struct UpdateExerciseRequest {
    #[validate(length(min = 1, max = 255, message = "Exercise name must be between 1 and 255 characters"))]
    pub exercise_name: Option<String>,
    #[validate(range(min = 1, max = 100, message = "Sets must be between 1 and 100"))]
    pub sets: Option<i32>,
    #[validate(range(min = 1, max = 1000, message = "Reps must be between 1 and 1000"))]
    pub reps: Option<i32>,
    #[validate(range(min = 0.0, max = 9999.99, message = "Weight must be between 0 and 9999.99"))]
    pub weight: Option<f64>,
    pub weight_unit: Option<WeightUnit>,
    pub order_index: Option<i32>,
    pub notes: Option<String>,
    pub is_completed: Option<bool>,
    /// Per-set details. Its schema is checked twice: by serde (a wrong shape, type or
    /// unknown field is rejected with `422` by the `Json` extractor) and by `validate`
    /// (bounds of each set, at most 100 sets).
    #[validate(length(max = 100, message = "At most 100 sets"), nested)]
    pub sets_data: Option<Vec<SetData>>,
}

/// One set of an exercise, as stored in `exercises.sets_data` (camelCase JSON):
/// `{"setNumber": 1, "reps": 10, "weight": 50.0, "isCompleted": true}`.
#[derive(Debug, Clone, Serialize, Deserialize, Validate)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct SetData {
    #[validate(range(min = 1, max = 100, message = "setNumber must be between 1 and 100"))]
    pub set_number: i32,
    /// `0` is allowed: a set that is not done yet (or failed).
    #[validate(range(min = 0, max = 1000, message = "Set reps must be between 0 and 1000"))]
    pub reps: i32,
    /// `null` for a bodyweight set.
    #[validate(range(min = 0.0, max = 9999.99, message = "Set weight must be between 0 and 9999.99"))]
    pub weight: Option<f64>,
    #[serde(default)]
    pub is_completed: bool,
}

/// Response for workout with exercises
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct WorkoutResponse {
    pub id: Uuid,
    pub user_id: Uuid,
    pub name: String,
    pub workout_date: String,
    pub duration_minutes: Option<i32>,
    pub notes: Option<String>,
    pub is_completed: bool,
    pub exercises: Vec<ExerciseResponse>,
    pub created_at: DateTime<Utc>,
    pub updated_at: DateTime<Utc>,
    /// `generatedAt` of the program this workout was started from (`null` for a manual workout).
    pub program_generated_at: Option<DateTime<Utc>>,
    /// 0-based index of the program day this workout was started from (`null` for a manual workout).
    pub program_day_index: Option<i32>,
}

impl WorkoutResponse {
    /// Builds the response of a workout and its exercises.
    pub fn new(workout: Workout, exercises: Vec<Exercise>) -> Self {
        Self {
            id: workout.id,
            user_id: workout.user_id,
            name: workout.name,
            workout_date: workout.workout_date.to_string(),
            duration_minutes: workout.duration_minutes,
            notes: workout.notes,
            is_completed: workout.is_completed,
            exercises: exercises.into_iter().map(ExerciseResponse::from).collect(),
            created_at: workout.created_at,
            updated_at: workout.updated_at,
            program_generated_at: workout.program_generated_at,
            program_day_index: workout.program_day_index,
        }
    }
}

/// Response for a single exercise
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct ExerciseResponse {
    pub id: Uuid,
    pub workout_id: Uuid,
    pub exercise_name: String,
    pub sets: i32,
    pub reps: i32,
    pub weight: Option<f64>,
    pub weight_unit: String,
    pub order_index: i32,
    pub notes: Option<String>,
    pub is_completed: bool,
    pub sets_data: Option<serde_json::Value>,
    pub created_at: DateTime<Utc>,
}

impl From<Exercise> for ExerciseResponse {
    fn from(e: Exercise) -> Self {
        Self {
            id: e.id,
            workout_id: e.workout_id,
            exercise_name: e.exercise_name,
            sets: e.sets,
            reps: e.reps,
            weight: crate::models::decimal_to_f64(e.weight, "weight"),
            weight_unit: e.weight_unit,
            order_index: e.order_index,
            notes: e.notes,
            is_completed: e.is_completed,
            sets_data: e.sets_data,
            created_at: e.created_at,
        }
    }
}

#[cfg(test)]
mod tests {
    use serde_json::{json, Value};
    use validator::Validate;

    use super::*;

    /// Deserializes then validates an update DTO; `Err` for either failure.
    fn parse_exercise_update(body: Value) -> Result<UpdateExerciseRequest, String> {
        let req: UpdateExerciseRequest = serde_json::from_value(body).map_err(|e| e.to_string())?;
        req.validate().map_err(|e| e.to_string())?;
        Ok(req)
    }

    /// Given out-of-range fields, when an exercise update is validated, then each is rejected,
    /// with the same bounds as at creation.
    #[test]
    fn exercise_update_rejects_out_of_range_fields() {
        for body in [
            json!({ "sets": -5 }),
            json!({ "sets": 101 }),
            json!({ "reps": 0 }),
            json!({ "exerciseName": "" }),
            json!({ "weight": -1.0 }),
            json!({ "weight": 10000.0 }),
        ] {
            assert!(parse_exercise_update(body.clone()).is_err(), "accepted {body}");
        }
    }

    /// Given an empty update or valid fields, when validated, then it is accepted.
    #[test]
    fn exercise_update_accepts_valid_fields() {
        assert!(parse_exercise_update(json!({})).is_ok());
        assert!(parse_exercise_update(json!({ "sets": 4, "reps": 8, "weight": 9999.99 })).is_ok());
    }

    /// Given a sets_data with the client's shape, when validated, then it is accepted.
    #[test]
    fn sets_data_with_expected_schema_is_accepted() {
        let req = parse_exercise_update(json!({ "setsData": [
            { "setNumber": 1, "reps": 10, "weight": 50.0, "isCompleted": true },
            { "setNumber": 2, "reps": 0, "weight": null, "isCompleted": false },
        ]}))
        .unwrap();
        assert_eq!(req.sets_data.unwrap().len(), 2);
    }

    /// Given a sets_data with a wrong shape, type, unknown field or bound, then it is rejected.
    #[test]
    fn sets_data_with_wrong_schema_is_rejected() {
        let too_many: Vec<Value> =
            (1..=101).map(|n| json!({ "setNumber": n.min(100), "reps": 5 })).collect();
        for sets_data in [
            json!({ "not": "an array" }),
            json!([42]),
            json!([{ "reps": 10 }]),
            json!([{ "setNumber": 1, "reps": "ten" }]),
            json!([{ "setNumber": 1, "reps": 10, "hacked": true }]),
            json!([{ "setNumber": 0, "reps": 10 }]),
            json!([{ "setNumber": 1, "reps": -1 }]),
            json!([{ "setNumber": 1, "reps": 10, "weight": -5.0 }]),
            Value::Array(too_many),
        ] {
            let body = json!({ "setsData": sets_data });
            assert!(parse_exercise_update(body.clone()).is_err(), "accepted {body}");
        }
    }

    /// Given an empty name or an out-of-range duration, when a workout update is validated,
    /// then it is rejected.
    #[test]
    fn workout_update_rejects_out_of_range_fields() {
        for body in [json!({ "name": "" }), json!({ "durationMinutes": 0 }), json!({ "durationMinutes": 601 })] {
            let req: UpdateWorkoutRequest = serde_json::from_value(body.clone()).unwrap();
            assert!(req.validate().is_err(), "accepted {body}");
        }
    }

    /// Given a negative weight at creation, when validated, then it is rejected too.
    #[test]
    fn exercise_creation_rejects_negative_weight() {
        let req: CreateExerciseRequest =
            serde_json::from_value(json!({ "exerciseName": "Squat", "sets": 3, "reps": 5, "weight": -20.0 }))
                .unwrap();
        assert!(req.validate().is_err());
    }
}
