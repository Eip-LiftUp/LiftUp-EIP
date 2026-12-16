//! Business logic of `GET /workouts/program` and `POST /workouts/program/regenerate`.
//!
//! The service asks the Python ML engine for a program and stores the result in
//! the `cached_programs` table. `GET` serves that cache while it is recent (less
//! than `PROGRAM_CACHE_TTL_DAYS` days) and the profile it was generated for has
//! not changed (see [`program_inputs`]); otherwise it generates a new program,
//! and falls back to the old one when the engine fails. `regenerate` always asks
//! the engine. An AI outage must never produce a 500: the worst case is a 503.
//!
//! **Privacy:** `injured_zones` is health data. The request and response bodies
//! exchanged with the ML engine are never logged; warnings only contain the cause
//! (see [`MlError`]).

use std::time::Duration;

use chrono::Utc;
use rust_decimal::prelude::ToPrimitive;
use serde::{Deserialize, Serialize};
use thiserror::Error;
use uuid::Uuid;

use crate::{
    errors::{AppError, AppResult},
    models::{
        program::{CachedProgram, ProgramExercise, ProgramResponse, ProgramSource, ProgramWorkout},
        user::User,
        workout::{WeightUnit, WorkoutResponse},
    },
    repositories::{program::ProgramRepository, user::UserRepository, workout::WorkoutRepository},
};

/// Maximum time allowed to open the TCP connection to the ML engine.
const AI_CONNECT_TIMEOUT: Duration = Duration::from_secs(1);

/// Path of the ML endpoint, appended to `AI_SERVICE_URL`
/// (`server/app/api/endpoints/program.py`).
const ML_GENERATE_PATH: &str = "/api/v1/program/generate";

/// Body sent to the ML engine.
///
/// Contract with the Python service (`server/app/models/program.py`,
/// `ProgramRequest`): snake_case, change both sides together. Unknown fields are
/// ignored there, so a field can be added here first. Kept separate from
/// [`ProgramResponse`] on purpose, so the public API does not change when the ML
/// contract does.
#[derive(Debug, Serialize)]
struct MlProgramRequest {
    /// `beginner`, `intermediate` or `advanced`.
    fitness_level: String,
    fitness_goals: Option<String>,
    height_cm: Option<i16>,
    weight_kg: Option<f64>,
    /// Health data: never log it.
    injured_zones: Option<Vec<String>>,
    /// `sedentary` ... `very_active`: sets the number of sessions per week.
    activity_frequency: Option<String>,
    /// Labels of the app (`Force`, `Perte de poids`, `Dos`...): goal and focused muscles.
    training_focus: Option<Vec<String>>,
}

/// Body returned by the ML engine (`ProgramResponse` in `server/app/models/program.py`).
///
/// It has no `generated_at` nor `source`: the backend adds them itself.
#[derive(Debug, Deserialize)]
struct MlProgramResponse {
    workouts: Vec<MlWorkout>,
}

/// One workout in the ML response.
#[derive(Debug, Deserialize)]
struct MlWorkout {
    name: String,
    exercises: Vec<MlExercise>,
}

/// One exercise in the ML response.
#[derive(Debug, Deserialize)]
struct MlExercise {
    exercise_name: String,
    sets: i32,
    reps: i32,
    /// `None` for bodyweight exercises.
    weight: Option<f64>,
    weight_unit: WeightUnit,
}

/// Why a call to the ML engine failed.
///
/// Only the kind of failure is kept (never the body), so it is safe to log.
#[derive(Debug, Error)]
enum MlError {
    #[error("timeout")]
    Timeout,
    #[error("connection failed")]
    Connection,
    #[error("unexpected HTTP status {0}")]
    Status(u16),
    #[error("invalid JSON in response")]
    InvalidJson,
    #[error("request failed")]
    Other,
}

impl From<reqwest::Error> for MlError {
    /// Classifies a `reqwest` error without keeping its message, which could
    /// contain details we do not want in the logs.
    fn from(error: reqwest::Error) -> Self {
        if error.is_timeout() {
            MlError::Timeout
        } else if error.is_connect() {
            MlError::Connection
        } else if error.is_decode() {
            MlError::InvalidJson
        } else {
            MlError::Other
        }
    }
}

/// Builds training programs by calling the ML engine, with a cache fallback.
pub struct ProgramService {
    /// Built once: a `reqwest::Client` keeps a connection pool, so it must be reused.
    client: reqwest::Client,
    /// Base URL of the AI service, without trailing slash.
    ai_service_url: String,
    user_repository: UserRepository,
    program_repository: ProgramRepository,
    /// Used to create a workout from a program day.
    workout_repository: WorkoutRepository,
    /// Age, in days, after which the cached program is generated again.
    cache_ttl_days: i32,
}

/// The profile fields that change the generated program: when one of them changes,
/// the cached program is generated again. Height and weight are left out on purpose:
/// they change often (weigh-ins), and the TTL renews the program anyway.
///
/// Hashed in the database (`cached_programs.inputs_hash`), never stored as is.
#[derive(Serialize)]
struct ProgramInputs<'a> {
    fitness_level: &'a str,
    fitness_goals: Option<&'a str>,
    injured_zones: Option<&'a [String]>,
    activity_frequency: Option<&'a str>,
    training_focus: Option<&'a [String]>,
}

/// Returns the [`ProgramInputs`] of `user` as JSON.
fn program_inputs(user: &User) -> serde_json::Value {
    let inputs = ProgramInputs {
        fitness_level: &user.fitness_level,
        fitness_goals: user.fitness_goals.as_deref(),
        injured_zones: user.injured_zones.as_deref(),
        activity_frequency: user.activity_frequency.as_deref(),
        training_focus: user.training_focus.as_deref(),
    };
    // Plain strings and lists: serializing to a `Value` cannot fail.
    serde_json::to_value(inputs).unwrap_or(serde_json::Value::Null)
}

impl ProgramService {
    /// Creates the service and its HTTP client.
    ///
    /// `timeout` is the total time allowed for one ML call; the connection
    /// phase alone is limited to 1 second. `cache_ttl_days` is the age after which
    /// the cached program is generated again (`PROGRAM_CACHE_TTL_DAYS`).
    ///
    /// # Errors
    /// Returns an error if the HTTP client cannot be built, or if `cache_ttl_days`
    /// does not fit in an `i32`.
    pub fn new(
        ai_service_url: String,
        timeout: Duration,
        cache_ttl_days: u32,
        user_repository: UserRepository,
        program_repository: ProgramRepository,
        workout_repository: WorkoutRepository,
    ) -> anyhow::Result<Self> {
        let client = reqwest::Client::builder()
            .timeout(timeout)
            .connect_timeout(AI_CONNECT_TIMEOUT)
            .build()?;

        Ok(Self {
            client,
            ai_service_url,
            user_repository,
            program_repository,
            workout_repository,
            cache_ttl_days: i32::try_from(cache_ttl_days)?,
        })
    }

    /// Creates a workout pre-filled with the exercises of day `index` (0-based) of
    /// the user's current program, i.e. `workouts[index]` of `GET /workouts/program`.
    ///
    /// The program is read from the cache, not regenerated: the ML engine could
    /// return a different program than the one the user is looking at. The workout
    /// keeps a reference to it (`programGeneratedAt`, `programDayIndex`).
    ///
    /// # Errors
    /// - [`AppError::NotFound`] if the user has no program yet, if `index` is out of
    ///   range, or if the user does not exist.
    /// - [`AppError::Database`] / [`AppError::Internal`] if a query fails.
    pub async fn start_program_day(&self, user_id: Uuid, index: usize) -> AppResult<WorkoutResponse> {
        let program = self.cached_program(user_id).await?.ok_or_else(|| {
            AppError::NotFound(
                "No program found for this user: get one with GET /workouts/program first".to_string(),
            )
        })?;

        let day = program.workouts.get(index).ok_or_else(|| {
            AppError::NotFound(format!(
                "Program day {index} not found (the program has {} days)",
                program.workouts.len()
            ))
        })?;
        // `index < workouts.len()`, which is small, so this never fails in practice.
        let day_index = i32::try_from(index)
            .map_err(|_| AppError::NotFound(format!("Program day {index} not found")))?;

        let (workout, exercises) = self
            .workout_repository
            .create_workout_from_program(user_id, program.generated_at, day_index, day)
            .await?;

        tracing::info!(%user_id, workout_id = %workout.id, day_index, "workout started from program");
        Ok(WorkoutResponse::new(workout, exercises))
    }

    /// Returns the program of a user.
    ///
    /// The cached program is served (`source: cache`) while it is less than
    /// `cache_ttl_days` days old and was generated for the current profile inputs.
    /// Otherwise a new one is generated (`source: generated`); if the ML engine
    /// fails, the old cached program is served anyway, as a fallback.
    ///
    /// # Errors
    /// - [`AppError::NotFound`] if the user does not exist.
    /// - [`AppError::ServiceUnavailable`] if the ML engine failed and there is no usable cache.
    /// - [`AppError::Database`] if reading the user or the cache fails.
    pub async fn get_program(&self, user_id: Uuid) -> AppResult<ProgramResponse> {
        let user = self.find_user(user_id).await?;
        let inputs = program_inputs(&user);

        if let Some(cached) =
            self.program_repository.find_fresh(user_id, &inputs, self.cache_ttl_days).await?
        {
            if let Some(program) = parse_cached(user_id, cached) {
                return Ok(program);
            }
        }

        match self.generate_and_cache(&user, &inputs).await {
            Ok(program) => Ok(program),
            Err(cause) => {
                // Log the cause only, never the bodies (health data).
                tracing::warn!(%user_id, %cause, "ML engine failed, trying the cache");
                self.read_from_cache(user_id).await
            }
        }
    }

    /// Generates a new program for the user, whatever the age of the cached one,
    /// and caches it.
    ///
    /// If the ML engine fails, the cached program is left unchanged and a 503 is
    /// returned: the user asked for a new program, so the old one is not passed off
    /// as one.
    ///
    /// # Errors
    /// - [`AppError::NotFound`] if the user does not exist.
    /// - [`AppError::ServiceUnavailable`] if the ML engine failed.
    /// - [`AppError::Database`] if reading the user fails.
    pub async fn regenerate_program(&self, user_id: Uuid) -> AppResult<ProgramResponse> {
        let user = self.find_user(user_id).await?;
        let inputs = program_inputs(&user);

        self.generate_and_cache(&user, &inputs).await.map_err(|cause| {
            tracing::warn!(%user_id, %cause, "ML engine failed, program not regenerated");
            AppError::ServiceUnavailable(
                "Program generation is unavailable; the current program is kept".to_string(),
            )
        })
    }

    /// Loads the user whose program is requested.
    async fn find_user(&self, user_id: Uuid) -> AppResult<User> {
        self.user_repository
            .find_by_id(user_id)
            .await?
            .ok_or_else(|| AppError::NotFound(format!("User {user_id} not found")))
    }

    /// Asks the ML engine for a program, then caches it with the profile `inputs` it
    /// was generated for.
    async fn generate_and_cache(
        &self,
        user: &User,
        inputs: &serde_json::Value,
    ) -> Result<ProgramResponse, MlError> {
        let program = to_program_response(self.generate_remote(user).await?);
        self.save_to_cache(user.id, &program, inputs).await;
        Ok(program)
    }

    /// Calls the ML engine. The contract is frozen in docs/program_generation/API_CONTRACT.md §3.
    ///
    /// # Errors
    /// Returns an [`MlError`] on timeout, connection failure, non-2xx status
    /// or invalid JSON.
    async fn generate_remote(&self, user: &User) -> Result<MlProgramResponse, MlError> {
        let body = MlProgramRequest {
            fitness_level: user.fitness_level.clone(),
            fitness_goals: user.fitness_goals.clone(),
            height_cm: user.height_cm,
            // `Decimal` -> `f64` can fail in theory; `None` simply omits the value.
            weight_kg: user.weight_kg.and_then(|w| w.to_f64()),
            injured_zones: user.injured_zones.clone(),
            activity_frequency: user.activity_frequency.clone(),
            training_focus: user.training_focus.clone(),
        };

        let url = format!("{}{}", self.ai_service_url, ML_GENERATE_PATH);
        // `?` converts `reqwest::Error` into `MlError` through the `From` impl above.
        let response = self.client.post(url).json(&body).send().await?;

        let status = response.status();
        if !status.is_success() {
            return Err(MlError::Status(status.as_u16()));
        }

        Ok(response.json::<MlProgramResponse>().await?)
    }

    /// Stores the program as the user's "last known program".
    ///
    /// A failure here is only logged: the user still gets the program that was
    /// just generated.
    async fn save_to_cache(&self, user_id: Uuid, program: &ProgramResponse, inputs: &serde_json::Value) {
        let json = match serde_json::to_value(program) {
            Ok(json) => json,
            Err(error) => {
                tracing::warn!(%user_id, %error, "could not serialize the program for the cache");
                return;
            }
        };
        if let Err(error) = self.program_repository.upsert(user_id, &json, inputs).await {
            tracing::warn!(%user_id, %error, "could not save the program in the cache");
        }
    }

    /// Reads the cached program, used when the ML engine failed.
    ///
    /// # Errors
    /// [`AppError::ServiceUnavailable`] if there is no usable cache.
    async fn read_from_cache(&self, user_id: Uuid) -> AppResult<ProgramResponse> {
        self.cached_program(user_id).await?.ok_or_else(|| {
            AppError::ServiceUnavailable(
                "Program generation is unavailable and no cached program exists".to_string(),
            )
        })
    }

    /// Returns the cached program of a user (`source: cache`), or `None` if there is none.
    ///
    /// A cache row that no longer matches the current schema is treated as
    /// "no cache": a 503 or a 404 is better than a 500.
    async fn cached_program(&self, user_id: Uuid) -> AppResult<Option<ProgramResponse>> {
        Ok(self
            .program_repository
            .find_by_user(user_id)
            .await?
            .and_then(|cached| parse_cached(user_id, cached)))
    }
}

/// Reads a cache row as a [`ProgramResponse`] (`source: cache`).
///
/// A row that no longer matches the current schema gives `None` ("no cache"):
/// a 503, a 404 or a new generation is better than a 500.
fn parse_cached(user_id: Uuid, cached: CachedProgram) -> Option<ProgramResponse> {
    // `from_value` takes ownership of the JSON, so no copy is made.
    let mut program: ProgramResponse = match serde_json::from_value(cached.program) {
        Ok(program) => program,
        Err(_) => {
            tracing::warn!(%user_id, "cached program does not match the current schema");
            return None;
        }
    };

    // The SQL column is the reliable date; the one inside the JSON is overwritten.
    program.generated_at = cached.generated_at;
    program.source = ProgramSource::Cache;
    Some(program)
}

/// Converts the (provisional) ML response into the public [`ProgramResponse`].
///
/// `generated_at` and `source` are added here: the ML engine does not send them.
fn to_program_response(ml: MlProgramResponse) -> ProgramResponse {
    ProgramResponse {
        generated_at: Utc::now(),
        source: ProgramSource::Generated,
        // `into_iter` consumes the ML data, so strings are moved, not cloned.
        workouts: ml
            .workouts
            .into_iter()
            .map(|workout| ProgramWorkout {
                name: workout.name,
                exercises: workout
                    .exercises
                    .into_iter()
                    .map(|e| ProgramExercise {
                        exercise_name: e.exercise_name,
                        sets: e.sets,
                        reps: e.reps,
                        weight: e.weight,
                        weight_unit: e.weight_unit,
                    })
                    .collect(),
            })
            .collect(),
    }
}
