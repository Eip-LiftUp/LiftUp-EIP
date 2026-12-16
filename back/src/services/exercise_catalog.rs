//! Business logic of `GET /exercises` (exercise catalog).

use crate::{
    errors::{AppError, AppResult},
    models::exercise_catalog::{CatalogExerciseResponse, CatalogQuery, MUSCLE_GROUPS},
    repositories::exercise_catalog::ExerciseCatalogRepository,
};

/// Serves the exercise catalog.
pub struct ExerciseCatalogService {
    repository: ExerciseCatalogRepository,
}

impl ExerciseCatalogService {
    pub fn new(repository: ExerciseCatalogRepository) -> Self {
        Self { repository }
    }

    /// Returns the catalog, optionally filtered on one muscle group.
    ///
    /// # Errors
    /// - [`AppError::Validation`] if `muscle_group` is not one of [`MUSCLE_GROUPS`].
    /// - [`AppError::Database`] if the query fails.
    pub async fn list(&self, query: CatalogQuery) -> AppResult<Vec<CatalogExerciseResponse>> {
        if let Some(group) = &query.muscle_group {
            if !MUSCLE_GROUPS.contains(&group.as_str()) {
                return Err(AppError::Validation(format!(
                    "Unknown muscle_group '{group}' (expected one of: {})",
                    MUSCLE_GROUPS.join(", ")
                )));
            }
        }

        let exercises = self.repository.list(query.muscle_group.as_deref()).await?;
        Ok(exercises.into_iter().map(CatalogExerciseResponse::from).collect())
    }
}
