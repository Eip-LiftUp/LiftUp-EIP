use rust_decimal::Decimal;
use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    errors::{AppError, AppResult},
    models::{
        patch,
        user::{ActivityFrequency, CreateUserRequest, FitnessLevel, User, UpdateUserRequest},
    },
};

/// All database operations related to the `users` table.
pub struct UserRepository {
    pool: PgPool,
}

impl UserRepository {
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Check whether an email address already exists in the database, ignoring case.
    pub async fn email_exists(&self, email: &str) -> AppResult<bool> {
        // `LOWER(email)` uses the unique index `users_email_lower_key`.
        let row = sqlx::query_scalar::<_, bool>(
            "SELECT EXISTS(SELECT 1 FROM users WHERE LOWER(email) = LOWER($1))",
        )
        .bind(email)
        .fetch_one(&self.pool)
        .await?;

        Ok(row)
    }

    /// Insert a new user row and return the created entity.
    ///
    /// # Errors
    /// Returns [`AppError::Conflict`] if the email is already taken (unique
    /// violation, e.g. two concurrent registrations), and [`AppError::Database`]
    /// for any other database error.
    pub async fn create(&self, req: &CreateUserRequest, password_hash: &str) -> AppResult<User> {
        let fitness_level = req
            .fitness_level
            .as_ref()
            .unwrap_or(&FitnessLevel::Beginner);

        let fitness_level_str = match fitness_level {
            FitnessLevel::Beginner => "beginner",
            FitnessLevel::Intermediate => "intermediate",
            FitnessLevel::Advanced => "advanced",
        };

        let weight: Option<Decimal> = req
            .weight_kg
            .map(|w| Decimal::from_f64_retain(w).unwrap_or(Decimal::ZERO));

        let user = sqlx::query_as::<_, User>(
            r#"
            INSERT INTO users (
                email, username, display_name,
                birth_date, height_cm, weight_kg, fitness_level, password_hash
            )
            VALUES ($1, $2, $3, $4, $5, $6, $7, $8)
            RETURNING *
            "#,
        )
        .bind(&req.email)
        .bind(&req.username)
        .bind(&req.display_name)
        .bind(req.birth_date)
        .bind(req.height_cm)
        .bind(weight)
        .bind(fitness_level_str)
        .bind(password_hash)
        .fetch_one(&self.pool)
        .await
        .map_err(|e| {
            // 23505 = unique_violation. The only unique keys of `users` are on the
            // email (`email` and `LOWER(email)`), so this is the race lost against a
            // concurrent registration (`email_exists` said "free" for both requests).
            if let Some(db_error) = e.as_database_error() {
                if db_error.code().as_deref() == Some("23505") {
                    return AppError::Conflict("Email is already registered.".to_string());
                }
            }
            // Any other sqlx error keeps the usual conversion (`AppError::Database`).
            AppError::from(e)
        })?;

        Ok(user)
    }

    /// Fetch a user by its UUID.
    pub async fn find_by_id(&self, id: Uuid) -> AppResult<Option<User>> {
        let user = sqlx::query_as::<_, User>("SELECT * FROM users WHERE id = $1")
            .bind(id)
            .fetch_optional(&self.pool)
            .await?;

        Ok(user)
    }

    /// Fetch a user by email address, ignoring case.
    pub async fn find_by_email(&self, email: &str) -> AppResult<Option<User>> {
        // `LOWER(email)` uses the unique index `users_email_lower_key`.
        let user = sqlx::query_as::<_, User>("SELECT * FROM users WHERE LOWER(email) = LOWER($1)")
            .bind(email)
            .fetch_optional(&self.pool)
            .await?;

        Ok(user)
    }

    /// Update user profile fields.
    ///
    /// An absent field keeps its value. A nullable field given as `null` is cleared:
    /// each one is bound as two parameters, `present` and `value`, used as
    /// `CASE WHEN present THEN value ELSE column END` (see [`patch::sql_parts`]).
    pub async fn update(&self, user_id: Uuid, req: &UpdateUserRequest) -> AppResult<User> {
        let fitness_level_str = req.fitness_level.as_ref().map(|f| match f {
            FitnessLevel::Beginner => "beginner",
            FitnessLevel::Intermediate => "intermediate",
            FitnessLevel::Advanced => "advanced",
        });

        let activity_frequency = req.activity_frequency.as_ref().map(|value| {
            value.as_ref().map(|f| match f {
                ActivityFrequency::Sedentary => "sedentary",
                ActivityFrequency::Light => "light",
                ActivityFrequency::Moderate => "moderate",
                ActivityFrequency::Active => "active",
                ActivityFrequency::VeryActive => "very_active",
            })
        });

        let weight: Option<Option<Decimal>> = req.weight_kg.map(|value| {
            value.map(|w| Decimal::from_f64_retain(w).unwrap_or(Decimal::ZERO))
        });

        let (display_name_set, display_name) = patch::sql_parts(&req.display_name);
        let (birth_date_set, birth_date) = patch::sql_parts(&req.birth_date);
        let (height_set, height) = patch::sql_parts(&req.height_cm);
        let (weight_set, weight) = patch::sql_parts(&weight);
        let (goals_set, goals) = patch::sql_parts(&req.fitness_goals);
        let (frequency_set, frequency) = patch::sql_parts(&activity_frequency);
        let (injuries_set, injuries) = patch::sql_parts(&req.has_injuries);
        let (notes_set, notes) = patch::sql_parts(&req.medical_notes);
        let (zones_set, zones) = patch::sql_parts(&req.injured_zones);
        let (focus_set, focus) = patch::sql_parts(&req.training_focus);

        let user = sqlx::query_as::<_, User>(
            r#"
            UPDATE users
            SET
                display_name = CASE WHEN $1 THEN $2 ELSE display_name END,
                birth_date = CASE WHEN $3 THEN $4 ELSE birth_date END,
                height_cm = CASE WHEN $5 THEN $6 ELSE height_cm END,
                weight_kg = CASE WHEN $7 THEN $8 ELSE weight_kg END,
                fitness_level = COALESCE($9, fitness_level),
                fitness_goals = CASE WHEN $10 THEN $11 ELSE fitness_goals END,
                activity_frequency = CASE WHEN $12 THEN $13 ELSE activity_frequency END,
                has_injuries = CASE WHEN $14 THEN $15 ELSE has_injuries END,
                medical_notes = CASE WHEN $16 THEN $17 ELSE medical_notes END,
                injured_zones = CASE WHEN $18 THEN $19 ELSE injured_zones END,
                training_focus = CASE WHEN $20 THEN $21 ELSE training_focus END,
                onboarding_completed = COALESCE($22, onboarding_completed)
            WHERE id = $23
            RETURNING *
            "#,
        )
        .bind(display_name_set)
        .bind(display_name)
        .bind(birth_date_set)
        .bind(birth_date)
        .bind(height_set)
        .bind(height)
        .bind(weight_set)
        .bind(weight)
        .bind(fitness_level_str)
        .bind(goals_set)
        .bind(goals)
        .bind(frequency_set)
        .bind(frequency)
        .bind(injuries_set)
        .bind(injuries)
        .bind(notes_set)
        .bind(notes)
        .bind(zones_set)
        .bind(zones)
        .bind(focus_set)
        .bind(focus)
        .bind(req.onboarding_completed)
        .bind(user_id)
        .fetch_one(&self.pool)
        .await?;

        Ok(user)
    }
}
