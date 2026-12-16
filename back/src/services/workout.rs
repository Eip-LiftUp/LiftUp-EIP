use chrono::{DateTime, Utc};
use uuid::Uuid;
use validator::Validate;

use crate::{
    errors::{AppError, AppResult},
    models::{
        stats::{StatsQuery, UserStats, DEFAULT_WEEKS},
        workout::{
            CreateExerciseRequest, CreateWorkoutRequest, UpdateExerciseRequest,
            UpdateWorkoutRequest, WorkoutResponse, ExerciseResponse,
        },
    },
    repositories::workout::WorkoutRepository,
    services::stats::compute_stats,
};

/// Result of a creation that may be a replay (offline sync with a client id).
pub struct Created<T> {
    pub value: T,
    /// `false` when the row already existed: the same request was sent again.
    pub is_new: bool,
}

/// Error of an update refused because the row changed after `baseUpdatedAt`.
fn stale_version(what: &str, current: DateTime<Utc>) -> AppError {
    AppError::Conflict(format!(
        "{what} was modified on the server since baseUpdatedAt (current updatedAt: {})",
        current.to_rfc3339_opts(chrono::SecondsFormat::Micros, true)
    ))
}

/// Business logic for workout management
pub struct WorkoutService {
    repository: WorkoutRepository,
}

impl WorkoutService {
    pub fn new(repository: WorkoutRepository) -> Self {
        Self { repository }
    }

    // ==================== WORKOUTS ====================

    /// Create a new workout for a user (see [`Self::create_or_replay_workout`]).
    pub async fn create_workout(
        &self,
        user_id: Uuid,
        req: CreateWorkoutRequest,
    ) -> AppResult<WorkoutResponse> {
        Ok(self.create_or_replay_workout(user_id, req).await?.value)
    }

    /// Create a new workout for a user, with the client's id if `req.id` is given.
    ///
    /// If a workout with that id already exists and belongs to `user_id`, the request
    /// is a replay (e.g. the answer was lost offline): the existing workout is
    /// returned unchanged with `is_new: false`, and no duplicate is created.
    ///
    /// # Errors
    /// - [`AppError::Validation`] if the request is invalid.
    /// - [`AppError::Conflict`] if the id is already used by another user's workout.
    /// - [`AppError::NotFound`] if the user does not exist.
    pub async fn create_or_replay_workout(
        &self,
        user_id: Uuid,
        req: CreateWorkoutRequest,
    ) -> AppResult<Created<WorkoutResponse>> {
        // Validate input
        req.validate()
            .map_err(|e| AppError::Validation(e.to_string()))?;

        let (workout, is_new) = match self.repository.create_workout(user_id, &req).await? {
            Some(workout) => (workout, true),
            None => {
                // Only possible with a client id: that id is already taken.
                let id = req.id.ok_or_else(|| AppError::Internal("Workout insert returned no row".to_string()))?;
                let existing = self
                    .repository
                    .find_workout_by_id(id)
                    .await?
                    .ok_or_else(|| AppError::Conflict(format!("Workout id '{id}' is not available")))?;
                if existing.user_id != user_id {
                    return Err(AppError::Conflict(format!("Workout id '{id}' is not available")));
                }
                (existing, false)
            }
        };

        // Exercises: empty for a new workout, the current ones for a replay.
        let exercises = self.repository.find_exercises_by_workout(workout.id).await?;

        if is_new {
            tracing::info!("Workout created: {} for user {}", workout.id, user_id);
        } else {
            tracing::info!("Workout creation replayed: {} for user {}", workout.id, user_id);
        }

        Ok(Created { value: WorkoutResponse::new(workout, exercises), is_new })
    }

    /// Get workout by ID with exercises
    pub async fn get_workout(&self, workout_id: Uuid, user_id: Uuid) -> AppResult<WorkoutResponse> {
        let workout = self
            .repository
            .find_workout_by_id(workout_id)
            .await?
            .ok_or_else(|| AppError::NotFound(format!("Workout with id '{}' not found", workout_id)))?;

        // Verify ownership
        if workout.user_id != user_id {
            return Err(AppError::Forbidden("You don't have access to this workout".to_string()));
        }

        // Get exercises
        let exercises = self.repository.find_exercises_by_workout(workout_id).await?;

        Ok(WorkoutResponse::new(workout, exercises))
    }

    /// Get all workouts for a user; with `updated_since`, only those that changed
    /// (own fields or exercises) at or after that instant.
    pub async fn get_user_workouts(
        &self,
        user_id: Uuid,
        updated_since: Option<DateTime<Utc>>,
    ) -> AppResult<Vec<WorkoutResponse>> {
        let workouts = self.repository.find_workouts_by_user(user_id, updated_since).await?;
        
        let mut responses = Vec::new();
        for workout in workouts {
            let exercises = self.repository.find_exercises_by_workout(workout.id).await?;
            responses.push(WorkoutResponse::new(workout, exercises));
        }

        Ok(responses)
    }

    /// Statistics of a user (see [`compute_stats`]): weekly volume, personal records,
    /// streak and number of completed workouts.
    ///
    /// # Errors
    /// - [`AppError::Validation`] if `weeks` is out of range.
    /// - [`AppError::Internal`] if the query fails.
    pub async fn get_stats(&self, user_id: Uuid, query: StatsQuery) -> AppResult<UserStats> {
        query.validate().map_err(|e| AppError::Validation(e.to_string()))?;

        let today = query.today.unwrap_or_else(|| Utc::now().date_naive());
        let rows = self.repository.find_completed_stats_rows(user_id).await?;
        Ok(compute_stats(&rows, today, query.weeks.unwrap_or(DEFAULT_WEEKS)))
    }

    /// Update workout.
    ///
    /// # Errors
    /// [`AppError::Conflict`] if `req.base_updated_at` is given and the workout
    /// changed after it (the version the client edited is obsolete).
    pub async fn update_workout(
        &self,
        workout_id: Uuid,
        user_id: Uuid,
        req: UpdateWorkoutRequest,
    ) -> AppResult<WorkoutResponse> {
        // Validate input
        req.validate()
            .map_err(|e| AppError::Validation(e.to_string()))?;

        // Check ownership
        let existing_workout = self
            .repository
            .find_workout_by_id(workout_id)
            .await?
            .ok_or_else(|| AppError::NotFound(format!("Workout with id '{}' not found", workout_id)))?;

        if existing_workout.user_id != user_id {
            return Err(AppError::Forbidden("You don't have access to this workout".to_string()));
        }

        // Update workout (only if still at the client's version, when one is given)
        let workout = match self.repository.update_workout(workout_id, &req).await? {
            Some(workout) => workout,
            None => {
                // Either deleted meanwhile, or changed after `baseUpdatedAt`.
                let current = self
                    .repository
                    .find_workout_by_id(workout_id)
                    .await?
                    .ok_or_else(|| AppError::NotFound(format!("Workout with id '{}' not found", workout_id)))?;
                return Err(stale_version("Workout", current.updated_at));
            }
        };

        // Get exercises
        let exercises = self.repository.find_exercises_by_workout(workout_id).await?;

        tracing::info!("Workout updated: {} by user {}", workout_id, user_id);

        Ok(WorkoutResponse::new(workout, exercises))
    }

    /// Delete workout
    pub async fn delete_workout(&self, workout_id: Uuid, user_id: Uuid) -> AppResult<()> {
        // Check ownership
        let workout = self
            .repository
            .find_workout_by_id(workout_id)
            .await?
            .ok_or_else(|| AppError::NotFound(format!("Workout with id '{}' not found", workout_id)))?;

        if workout.user_id != user_id {
            return Err(AppError::Forbidden("You don't have access to this workout".to_string()));
        }

        self.repository.delete_workout(workout_id).await?;
        
        tracing::info!("Workout deleted: {} by user {}", workout_id, user_id);
        Ok(())
    }

    // ==================== EXERCISES ====================

    /// Add exercise to workout (see [`Self::add_or_replay_exercise`]).
    pub async fn add_exercise(
        &self,
        workout_id: Uuid,
        user_id: Uuid,
        req: CreateExerciseRequest,
    ) -> AppResult<ExerciseResponse> {
        Ok(self.add_or_replay_exercise(workout_id, user_id, req).await?.value)
    }

    /// Add exercise to workout, with the client's id if `req.id` is given.
    ///
    /// If an exercise with that id already exists in this workout, the request is a
    /// replay: the existing exercise is returned unchanged with `is_new: false`.
    ///
    /// # Errors
    /// - [`AppError::Conflict`] if the id is already used by an exercise of another workout.
    /// - [`AppError::NotFound`] / [`AppError::Forbidden`] for the workout, as before.
    pub async fn add_or_replay_exercise(
        &self,
        workout_id: Uuid,
        user_id: Uuid,
        req: CreateExerciseRequest,
    ) -> AppResult<Created<ExerciseResponse>> {
        // Validate input
        req.validate()
            .map_err(|e| AppError::Validation(e.to_string()))?;

        // Check workout ownership
        let workout = self
            .repository
            .find_workout_by_id(workout_id)
            .await?
            .ok_or_else(|| AppError::NotFound(format!("Workout with id '{}' not found", workout_id)))?;

        if workout.user_id != user_id {
            return Err(AppError::Forbidden("You don't have access to this workout".to_string()));
        }

        // Create exercise
        let (exercise, is_new) = match self.repository.create_exercise(workout_id, &req).await? {
            Some(exercise) => (exercise, true),
            None => {
                // Only possible with a client id: that id is already taken.
                let id = req.id.ok_or_else(|| AppError::Internal("Exercise insert returned no row".to_string()))?;
                let existing = self
                    .repository
                    .find_exercise_by_id(id)
                    .await?
                    .ok_or_else(|| AppError::Conflict(format!("Exercise id '{id}' is not available")))?;
                if existing.workout_id != workout_id {
                    return Err(AppError::Conflict(format!("Exercise id '{id}' is not available")));
                }
                (existing, false)
            }
        };

        if is_new {
            tracing::info!("Exercise added: {} to workout {}", exercise.id, workout_id);
        } else {
            tracing::info!("Exercise creation replayed: {} in workout {}", exercise.id, workout_id);
        }

        Ok(Created { value: ExerciseResponse::from(exercise), is_new })
    }

    /// Update exercise.
    ///
    /// # Errors
    /// [`AppError::Conflict`] if `req.base_updated_at` is given and the exercise
    /// changed after it (the version the client edited is obsolete).
    pub async fn update_exercise(
        &self,
        exercise_id: Uuid,
        user_id: Uuid,
        req: UpdateExerciseRequest,
    ) -> AppResult<ExerciseResponse> {
        // Validate input
        req.validate()
            .map_err(|e| AppError::Validation(e.to_string()))?;

        // Check exercise exists and get workout
        let exercise = self
            .repository
            .find_exercise_by_id(exercise_id)
            .await?
            .ok_or_else(|| AppError::NotFound(format!("Exercise with id '{}' not found", exercise_id)))?;

        // Check workout ownership
        let workout = self
            .repository
            .find_workout_by_id(exercise.workout_id)
            .await?
            .ok_or_else(|| AppError::NotFound("Workout not found".to_string()))?;

        if workout.user_id != user_id {
            return Err(AppError::Forbidden("You don't have access to this exercise".to_string()));
        }

        // Update exercise (only if still at the client's version, when one is given)
        let updated_exercise = match self.repository.update_exercise(exercise_id, &req).await? {
            Some(exercise) => exercise,
            None => {
                // Either deleted meanwhile, or changed after `baseUpdatedAt`.
                let current = self
                    .repository
                    .find_exercise_by_id(exercise_id)
                    .await?
                    .ok_or_else(|| AppError::NotFound(format!("Exercise with id '{}' not found", exercise_id)))?;
                return Err(stale_version("Exercise", current.updated_at));
            }
        };

        tracing::info!("Exercise updated: {} by user {}", exercise_id, user_id);

        Ok(ExerciseResponse::from(updated_exercise))
    }

    /// Delete exercise
    pub async fn delete_exercise(&self, exercise_id: Uuid, user_id: Uuid) -> AppResult<()> {
        // Check exercise exists and get workout
        let exercise = self
            .repository
            .find_exercise_by_id(exercise_id)
            .await?
            .ok_or_else(|| AppError::NotFound(format!("Exercise with id '{}' not found", exercise_id)))?;

        // Check workout ownership
        let workout = self
            .repository
            .find_workout_by_id(exercise.workout_id)
            .await?
            .ok_or_else(|| AppError::NotFound("Workout not found".to_string()))?;

        if workout.user_id != user_id {
            return Err(AppError::Forbidden("You don't have access to this exercise".to_string()));
        }

        self.repository.delete_exercise(exercise_id).await?;
        
        tracing::info!("Exercise deleted: {} by user {}", exercise_id, user_id);
        Ok(())
    }
}
