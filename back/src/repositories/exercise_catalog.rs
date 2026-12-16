//! Database access for the `exercise_catalog` table.

use sqlx::PgPool;

use crate::{errors::AppResult, models::exercise_catalog::CatalogExercise};

/// All database operations related to the `exercise_catalog` table.
pub struct ExerciseCatalogRepository {
    pool: PgPool,
}

impl ExerciseCatalogRepository {
    /// Creates a repository that uses the given connection pool.
    pub fn new(pool: PgPool) -> Self {
        Self { pool }
    }

    /// Returns the catalog sorted by name; with `muscle_group`, only the exercises
    /// working it (as a primary or secondary muscle group).
    ///
    /// # Errors
    /// Returns [`crate::errors::AppError::Database`] if the query fails.
    pub async fn list(&self, muscle_group: Option<&str>) -> AppResult<Vec<CatalogExercise>> {
        let exercises = sqlx::query_as::<_, CatalogExercise>(
            r#"
            SELECT * FROM exercise_catalog
            WHERE $1::text IS NULL
               OR $1 = ANY (primary_muscle_groups)
               OR $1 = ANY (secondary_muscle_groups)
            ORDER BY name
            "#,
        )
        .bind(muscle_group)
        .fetch_all(&self.pool)
        .await?;

        Ok(exercises)
    }
}
