//! Database access for the `analyses` table.

use sqlx::PgPool;
use uuid::Uuid;

use crate::{
    errors::AppResult,
    models::analysis::{Analysis, NewAnalysis},
};

/// All database operations related to the `analyses` table.
pub struct AnalysisRepository {
    pool: PgPool,
}

impl AnalysisRepository {
    /// Creates a repository that uses the given connection pool.
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Stores an analysis of `user_id` and returns the created row.
    ///
    /// # Errors
    /// Returns [`crate::errors::AppError::Database`] if the query fails
    /// (for example when `user_id` does not exist in `users`).
    pub async fn create(&self, user_id: Uuid, analysis: &NewAnalysis) -> AppResult<Analysis> {
        let created = sqlx::query_as::<_, Analysis>(
            r#"
            INSERT INTO analyses (user_id, exercise, requested_exercise, quality_score, result)
            VALUES ($1, $2, $3, $4, $5)
            RETURNING *
            "#,
        )
        .bind(user_id)
        .bind(&analysis.exercise)
        .bind(&analysis.requested_exercise)
        .bind(analysis.quality_score)
        .bind(&analysis.result)
        .fetch_one(&self.pool)
        .await?;

        Ok(created)
    }

    /// Returns one page of the analyses of `user_id`, newest first, and the total
    /// number of analyses matching (all pages). `exercise` filters on one exercise.
    ///
    /// # Errors
    /// Returns [`crate::errors::AppError::Database`] if a query fails.
    pub async fn find_page_by_user(
        &self,
        user_id: Uuid,
        exercise: Option<&str>,
        limit: i64,
        offset: i64,
    ) -> AppResult<(Vec<Analysis>, i64)> {
        // `$2 IS NULL OR ...` makes the filter optional with one query.
        let items = sqlx::query_as::<_, Analysis>(
            r#"
            SELECT * FROM analyses
            WHERE user_id = $1 AND ($2::text IS NULL OR exercise = $2)
            ORDER BY created_at DESC, id DESC
            LIMIT $3 OFFSET $4
            "#,
        )
        .bind(user_id)
        .bind(exercise)
        .bind(limit)
        .bind(offset)
        .fetch_all(&self.pool)
        .await?;

        let total = sqlx::query_scalar::<_, i64>(
            "SELECT COUNT(*) FROM analyses WHERE user_id = $1 AND ($2::text IS NULL OR exercise = $2)",
        )
        .bind(user_id)
        .bind(exercise)
        .fetch_one(&self.pool)
        .await?;

        Ok((items, total))
    }
}
