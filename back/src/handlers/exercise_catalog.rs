//! Handler of `GET /exercises` (exercise catalog).

use axum::{
    extract::{Query, State},
    Json,
};

use crate::{
    auth::AuthUser,
    errors::AppResult,
    models::exercise_catalog::{CatalogExerciseResponse, CatalogQuery},
    AppState,
};

/// `GET /exercises`
///
/// The exercise catalog, sorted by name, with the muscle groups of each exercise.
/// A workout exercise references it with `catalogId`.
///
/// # Query parameters
/// - `muscle_group` (optional) — only the exercises working this muscle group,
///   as a primary or secondary one (e.g. `chest`).
///
/// # Responses
/// - `200 OK` — a list of [`CatalogExerciseResponse`].
/// - `401 Unauthorized` — missing or invalid Bearer token.
/// - `422 Unprocessable Entity` — unknown `muscle_group`.
pub async fn list_exercises(
    _auth: AuthUser,
    State(state): State<AppState>,
    Query(query): Query<CatalogQuery>,
) -> AppResult<Json<Vec<CatalogExerciseResponse>>> {
    let exercises = state.exercise_catalog_service.list(query).await?;
    Ok(Json(exercises))
}
