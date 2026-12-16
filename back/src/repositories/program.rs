//! Database access for the `cached_programs` table.

use sqlx::PgPool;
use uuid::Uuid;

use crate::{errors::AppResult, models::program::CachedProgram};

/// All database operations related to the `cached_programs` table.
pub struct ProgramRepository {
    pool: PgPool,
}

impl ProgramRepository {
    /// Creates a repository that uses the given connection pool.
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Saves `program` as the cached program of `user_id`, replacing any previous one.
    ///
    /// `inputs` are the profile inputs the program was generated for; only their
    /// md5 is stored (`inputs_hash`), see [`Self::find_fresh`].
    ///
    /// Inserts a row, or updates it if the user already has one; `generated_at`
    /// is reset to now in both cases. Returns the stored row.
    ///
    /// # Errors
    /// Returns [`crate::errors::AppError::Database`] if the query fails
    /// (for example when `user_id` does not exist in `users`).
    pub async fn upsert(
        &self,
        user_id: Uuid,
        program: &serde_json::Value,
        inputs: &serde_json::Value,
    ) -> AppResult<CachedProgram> {
        // `&Value` is borrowed for the query only; sqlx encodes it as JSONB
        // through `bind`, so no manual serialization is needed. The `jsonb` text
        // form is canonical (sorted keys, fixed spacing), so equal inputs give
        // equal hashes.
        let cached = sqlx::query_as::<_, CachedProgram>(
            r#"
            INSERT INTO cached_programs (user_id, program, inputs_hash)
            VALUES ($1, $2, md5($3::jsonb::text))
            ON CONFLICT (user_id) DO UPDATE
                SET program = EXCLUDED.program,
                    inputs_hash = EXCLUDED.inputs_hash,
                    generated_at = NOW()
            RETURNING *
            "#,
        )
        .bind(user_id)
        .bind(program)
        .bind(inputs)
        .fetch_one(&self.pool)
        .await?;

        Ok(cached)
    }

    /// Returns the cached program of `user_id` if it can be served as is: generated
    /// less than `max_age_days` days ago, for the same profile `inputs`.
    /// Returns `None` otherwise (no cache, too old, or the profile changed).
    ///
    /// # Errors
    /// Returns [`crate::errors::AppError::Database`] if the query fails.
    pub async fn find_fresh(
        &self,
        user_id: Uuid,
        inputs: &serde_json::Value,
        max_age_days: i32,
    ) -> AppResult<Option<CachedProgram>> {
        let cached = sqlx::query_as::<_, CachedProgram>(
            r#"
            SELECT * FROM cached_programs
            WHERE user_id = $1
              AND inputs_hash = md5($2::jsonb::text)
              AND generated_at > NOW() - make_interval(days => $3)
            "#,
        )
        .bind(user_id)
        .bind(inputs)
        .bind(max_age_days)
        .fetch_optional(&self.pool)
        .await?;

        Ok(cached)
    }

    /// Returns the cached program of `user_id`, or `None` if there is none.
    ///
    /// # Errors
    /// Returns [`crate::errors::AppError::Database`] if the query fails.
    pub async fn find_by_user(&self, user_id: Uuid) -> AppResult<Option<CachedProgram>> {
        let cached = sqlx::query_as::<_, CachedProgram>(
            "SELECT * FROM cached_programs WHERE user_id = $1",
        )
        .bind(user_id)
        .fetch_optional(&self.pool)
        .await?;

        Ok(cached)
    }
}
