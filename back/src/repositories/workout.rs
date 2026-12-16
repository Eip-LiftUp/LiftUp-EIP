use chrono::{DateTime, Utc};
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    errors::{AppError, AppResult},
    models::{
        patch,
        program::ProgramWorkout,
        stats::StatsRow,
        workout::{
            CreateExerciseRequest, CreateWorkoutRequest, Exercise, UpdateExerciseRequest,
            UpdateWorkoutRequest, WeightUnit, Workout,
        },
    },
};

/// Maps an `INSERT INTO workouts` error: the only foreign key of `workouts` is
/// `user_id → users(id)`, so a violation means the user does not exist (404, not 500).
/// Checking in the same INSERT avoids a race with a concurrent user deletion.
fn map_create_workout_error(e: sqlx::Error, user_id: Uuid) -> AppError {
    let is_fk_violation = e
        .as_database_error()
        .is_some_and(|db_err| db_err.is_foreign_key_violation());
    if is_fk_violation {
        AppError::NotFound(format!("User with id '{user_id}' not found"))
    } else {
        AppError::Internal(format!("Failed to create workout: {e}"))
    }
}

/// Maps an error of an `INSERT` / `UPDATE` on `exercises`: an unknown `catalog_id`
/// (foreign key `exercises_catalog_id_fkey`) is a client error (422), anything
/// else an internal one.
fn map_exercise_write_error(e: sqlx::Error, action: &str) -> AppError {
    let unknown_catalog = e.as_database_error().is_some_and(|db_err| {
        db_err.is_foreign_key_violation() && db_err.constraint() == Some("exercises_catalog_id_fkey")
    });
    if unknown_catalog {
        AppError::Validation("catalogId does not match any exercise of the catalog".to_string())
    } else {
        AppError::Internal(format!("Failed to {action}: {e}"))
    }
}

/// Value stored in `exercises.weight_unit` (`kg` or `lbs`).
fn weight_unit_str(unit: &WeightUnit) -> &'static str {
    match unit {
        WeightUnit::Kg => "kg",
        WeightUnit::Lbs => "lbs",
    }
}

/// Repository for workout and exercise database operations
pub struct WorkoutRepository {
    pool: PgPool,
}

impl WorkoutRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    // ==================== WORKOUTS ====================

    /// Create a new workout, with the client's id if `req.id` is given.
    ///
    /// Returns `None` when a workout with that id already exists (nothing is
    /// inserted): the caller decides whether it is a replay or a conflict.
    ///
    /// # Errors
    /// Returns [`AppError::NotFound`] if `user_id` does not exist (foreign key
    /// violation), and [`AppError::Internal`] for any other database error.
    pub async fn create_workout(
        &self,
        user_id: Uuid,
        req: &CreateWorkoutRequest,
    ) -> AppResult<Option<Workout>> {
        // `ON CONFLICT (id) DO NOTHING` makes a replayed creation a no-op, even when
        // two copies of the same request race.
        let workout = sqlx::query_as::<_, Workout>(
            r#"
            INSERT INTO workouts (id, user_id, name, workout_date, duration_minutes, notes)
            VALUES (COALESCE($6, gen_random_uuid()), $1, $2, COALESCE($3, CURRENT_DATE), $4, $5)
            ON CONFLICT (id) DO NOTHING
            RETURNING *
            "#,
        )
        .bind(user_id)
        .bind(&req.name)
        .bind(req.workout_date)
        .bind(req.duration_minutes)
        .bind(&req.notes)
        .bind(req.id)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| map_create_workout_error(e, user_id))?;

        Ok(workout)
    }

    /// Creates a workout pre-filled with the exercises of one program day.
    ///
    /// The workout keeps a reference to its program (`program_generated_at`,
    /// `program_day_index`); it is dated today and not completed. The workout and
    /// its exercises are inserted in one transaction: either all rows exist, or none.
    /// Exercises keep the program order (`order_index` 0, 1, 2…).
    ///
    /// # Errors
    /// Returns [`AppError::NotFound`] if `user_id` does not exist, and
    /// [`AppError::Internal`] for any other database error.
    pub async fn create_workout_from_program(
        &self,
        user_id: Uuid,
        program_generated_at: DateTime<Utc>,
        program_day_index: i32,
        day: &ProgramWorkout,
    ) -> AppResult<(Workout, Vec<Exercise>)> {
        let internal = |e: sqlx::Error| AppError::Internal(format!("Failed to start program workout: {e}"));

        // Dropping `tx` without `commit` (early return on error) rolls everything back.
        let mut tx = self.pool.begin().await.map_err(internal)?;

        let workout = sqlx::query_as::<_, Workout>(
            r#"
            INSERT INTO workouts (user_id, name, program_generated_at, program_day_index)
            VALUES ($1, $2, $3, $4)
            RETURNING *
            "#,
        )
        .bind(user_id)
        .bind(&day.name)
        .bind(program_generated_at)
        .bind(program_day_index)
        .fetch_one(&mut *tx)
        .await
        .map_err(|e| map_create_workout_error(e, user_id))?;

        let mut exercises = Vec::with_capacity(day.exercises.len());
        for (order_index, exercise) in (0_i32..).zip(&day.exercises) {
            // The program only has names: the catalog link is found from them.
            let created = sqlx::query_as::<_, Exercise>(
                r#"
                INSERT INTO exercises (workout_id, exercise_name, sets, reps, weight, weight_unit, order_index, catalog_id)
                VALUES ($1, $2, $3, $4, $5, $6, $7, match_exercise_catalog($2))
                RETURNING *
                "#,
            )
            .bind(workout.id)
            .bind(&exercise.exercise_name)
            .bind(exercise.sets)
            .bind(exercise.reps)
            .bind(exercise.weight)
            .bind(weight_unit_str(&exercise.weight_unit))
            .bind(order_index)
            .fetch_one(&mut *tx)
            .await
            .map_err(internal)?;
            exercises.push(created);
        }

        tx.commit().await.map_err(internal)?;

        Ok((workout, exercises))
    }

    /// Get workout by ID
    pub async fn find_workout_by_id(&self, workout_id: Uuid) -> AppResult<Option<Workout>> {
        let workout = sqlx::query_as::<_, Workout>(
            "SELECT * FROM workouts WHERE id = $1",
        )
        .bind(workout_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| AppError::Internal(format!("Failed to fetch workout: {}", e)))?;

        Ok(workout)
    }

    /// Get all workouts for a user; with `updated_since`, only those whose own fields
    /// or exercises changed at or after that instant.
    pub async fn find_workouts_by_user(
        &self,
        user_id: Uuid,
        updated_since: Option<DateTime<Utc>>,
    ) -> AppResult<Vec<Workout>> {
        // `>=` rather than `>`: a change made in the same microsecond as the
        // client's last known one is sent again rather than missed.
        let workouts = sqlx::query_as::<_, Workout>(
            r#"
            SELECT * FROM workouts
            WHERE user_id = $1
              AND ($2::timestamptz IS NULL OR GREATEST(updated_at, exercises_changed_at) >= $2)
            ORDER BY workout_date DESC, created_at DESC
            "#,
        )
        .bind(user_id)
        .bind(updated_since)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| AppError::Internal(format!("Failed to fetch workouts: {}", e)))?;

        Ok(workouts)
    }

    /// Every exercise of the completed workouts of a user, oldest workout first,
    /// for the statistics. A completed workout without exercises gives one row
    /// whose exercise fields are all `NULL` (it still counts as a workout).
    pub async fn find_completed_stats_rows(&self, user_id: Uuid) -> AppResult<Vec<StatsRow>> {
        let rows = sqlx::query_as::<_, StatsRow>(
            r#"
            SELECT w.id AS workout_id, w.workout_date,
                   e.exercise_name, e.catalog_id, c.name AS catalog_name,
                   e.sets, e.reps, e.weight, e.weight_unit, e.sets_data
            FROM workouts AS w
            LEFT JOIN exercises AS e ON e.workout_id = w.id
            LEFT JOIN exercise_catalog AS c ON c.id = e.catalog_id
            WHERE w.user_id = $1 AND w.is_completed
            ORDER BY w.workout_date, w.created_at, w.id, e.order_index, e.created_at
            "#,
        )
        .bind(user_id)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| AppError::Internal(format!("Failed to fetch stats rows: {e}")))?;

        Ok(rows)
    }

    /// Update workout.
    ///
    /// With `req.base_updated_at`, the update only happens if the workout was not
    /// changed after that version; the check and the write are one statement, so
    /// no concurrent update can slip in between. Returns `None` when the workout
    /// does not exist or its version is newer than `base_updated_at`.
    pub async fn update_workout(
        &self,
        workout_id: Uuid,
        req: &UpdateWorkoutRequest,
    ) -> AppResult<Option<Workout>> {
        // Nullable fields: `CASE WHEN present THEN value ELSE column END`, so `null`
        // clears the column and an absent field keeps it.
        let (duration_set, duration) = patch::sql_parts(&req.duration_minutes);
        let (notes_set, notes) = patch::sql_parts(&req.notes);

        let workout = sqlx::query_as::<_, Workout>(
            r#"
            UPDATE workouts
            SET name = COALESCE($1, name),
                workout_date = COALESCE($2, workout_date),
                duration_minutes = CASE WHEN $3 THEN $4 ELSE duration_minutes END,
                notes = CASE WHEN $5 THEN $6 ELSE notes END,
                is_completed = COALESCE($7, is_completed),
                updated_at = NOW()
            WHERE id = $8
              AND ($9::timestamptz IS NULL OR updated_at <= $9)
            RETURNING *
            "#,
        )
        .bind(&req.name)
        .bind(req.workout_date)
        .bind(duration_set)
        .bind(duration)
        .bind(notes_set)
        .bind(notes)
        .bind(req.is_completed)
        .bind(workout_id)
        .bind(req.base_updated_at)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| AppError::Internal(format!("Failed to update workout: {}", e)))?;

        Ok(workout)
    }

    /// Delete workout
    pub async fn delete_workout(&self, workout_id: Uuid) -> AppResult<()> {
        sqlx::query("DELETE FROM workouts WHERE id = $1")
            .bind(workout_id)
            .execute(&self.pool)
            .await
            .map_err(|e| AppError::Internal(format!("Failed to delete workout: {}", e)))?;

        Ok(())
    }

    // ==================== EXERCISES ====================

    /// Create exercise, with the client's id if `req.id` is given.
    ///
    /// Returns `None` when an exercise with that id already exists (nothing is
    /// inserted): the caller decides whether it is a replay or a conflict.
    pub async fn create_exercise(
        &self,
        workout_id: Uuid,
        req: &CreateExerciseRequest,
    ) -> AppResult<Option<Exercise>> {
        let weight_unit = req.weight_unit.as_ref().map(|u| format!("{:?}", u).to_lowercase()).unwrap_or_else(|| "kg".to_string());

        // Without an explicit catalog id, the link is found from the name.
        let exercise = sqlx::query_as::<_, Exercise>(
            r#"
            INSERT INTO exercises (id, workout_id, exercise_name, sets, reps, weight, weight_unit, order_index, notes, catalog_id)
            VALUES (
                COALESCE($9, gen_random_uuid()), $1, $2, $3, $4, $5, $6, COALESCE($7, 0), $8,
                COALESCE($10, match_exercise_catalog($2))
            )
            ON CONFLICT (id) DO NOTHING
            RETURNING *
            "#,
        )
        .bind(workout_id)
        .bind(&req.exercise_name)
        .bind(req.sets)
        .bind(req.reps)
        .bind(req.weight)
        .bind(&weight_unit)
        .bind(req.order_index)
        .bind(&req.notes)
        .bind(req.id)
        .bind(req.catalog_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| map_exercise_write_error(e, "create exercise"))?;

        Ok(exercise)
    }

    /// Get exercises for a workout
    pub async fn find_exercises_by_workout(&self, workout_id: Uuid) -> AppResult<Vec<Exercise>> {
        let exercises = sqlx::query_as::<_, Exercise>(
            "SELECT * FROM exercises WHERE workout_id = $1 ORDER BY order_index ASC, created_at ASC",
        )
        .bind(workout_id)
        .fetch_all(&self.pool)
        .await
        .map_err(|e| AppError::Internal(format!("Failed to fetch exercises: {}", e)))?;

        Ok(exercises)
    }

    /// Get exercise by ID
    pub async fn find_exercise_by_id(&self, exercise_id: Uuid) -> AppResult<Option<Exercise>> {
        let exercise = sqlx::query_as::<_, Exercise>(
            "SELECT * FROM exercises WHERE id = $1",
        )
        .bind(exercise_id)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| AppError::Internal(format!("Failed to fetch exercise: {}", e)))?;

        Ok(exercise)
    }

    /// Update exercise.
    ///
    /// With `req.base_updated_at`, the update only happens if the exercise was not
    /// changed after that version (checked in the same statement). Returns `None`
    /// when the exercise does not exist or its version is newer than `base_updated_at`.
    pub async fn update_exercise(
        &self,
        exercise_id: Uuid,
        req: &UpdateExerciseRequest,
    ) -> AppResult<Option<Exercise>> {
        let weight_unit = req.weight_unit.as_ref().map(|u| format!("{:?}", u).to_lowercase());

        // Nullable fields: `CASE WHEN present THEN value ELSE column END`, so `null`
        // clears the column and an absent field keeps it.
        let (weight_set, weight) = patch::sql_parts(&req.weight);
        let (notes_set, notes) = patch::sql_parts(&req.notes);
        let (sets_data_set, sets_data) = patch::sql_parts(&req.sets_data);
        let (catalog_set, catalog_id) = patch::sql_parts(&req.catalog_id);

        let exercise = sqlx::query_as::<_, Exercise>(
            r#"
            UPDATE exercises
            SET exercise_name = COALESCE($1, exercise_name),
                sets = COALESCE($2, sets),
                reps = COALESCE($3, reps),
                weight = CASE WHEN $4 THEN $5 ELSE weight END,
                weight_unit = COALESCE($6, weight_unit),
                order_index = COALESCE($7, order_index),
                notes = CASE WHEN $8 THEN $9 ELSE notes END,
                is_completed = COALESCE($10, is_completed),
                sets_data = CASE WHEN $11 THEN $12 ELSE sets_data END,
                -- A given catalog id (or null, to unlink) wins; a new name alone is
                -- matched again.
                catalog_id = CASE
                    WHEN $13 THEN $14
                    WHEN $1::text IS NOT NULL THEN match_exercise_catalog($1)
                    ELSE catalog_id
                END
            WHERE id = $15
              AND ($16::timestamptz IS NULL OR updated_at <= $16)
            RETURNING *
            "#,
        )
        .bind(&req.exercise_name)
        .bind(req.sets)
        .bind(req.reps)
        .bind(weight_set)
        .bind(weight)
        .bind(&weight_unit)
        .bind(req.order_index)
        .bind(notes_set)
        .bind(notes)
        .bind(req.is_completed)
        // Stored as JSONB, in the same camelCase shape as it was received.
        .bind(sets_data_set)
        .bind(sets_data.map(sqlx::types::Json))
        .bind(catalog_set)
        .bind(catalog_id)
        .bind(exercise_id)
        .bind(req.base_updated_at)
        .fetch_optional(&self.pool)
        .await
        .map_err(|e| map_exercise_write_error(e, "update exercise"))?;

        Ok(exercise)
    }

    /// Delete exercise
    pub async fn delete_exercise(&self, exercise_id: Uuid) -> AppResult<()> {
        sqlx::query("DELETE FROM exercises WHERE id = $1")
            .bind(exercise_id)
            .execute(&self.pool)
            .await
            .map_err(|e| AppError::Internal(format!("Failed to delete exercise: {}", e)))?;

        Ok(())
    }
}
