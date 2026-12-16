//! Handler of `GET /users/:user_id/stats`.

use axum::{
    extract::{Path, Query, State},
    Json,
};
use uuid::Uuid;

use crate::{
    auth::AuthUser,
    errors::AppResult,
    models::stats::{StatsQuery, UserStats},
    AppState,
};

/// `GET /users/:user_id/stats`
///
/// Statistics of the user, from their completed workouts: volume per week,
/// personal record of each exercise, streak and number of workouts.
///
/// # Query parameters
/// - `today` (optional, `YYYY-MM-DD`) — the user's local date, for the streak and the
///   current week; defaults to the server's date (UTC).
/// - `weeks` (optional, 1 to 104, default 12) — weeks in `weeklyVolume`.
///
/// # Responses
/// - `200 OK` — a [`UserStats`].
/// - `400 Bad Request` — a query parameter cannot be parsed (rejected by [`Query`]).
/// - `401 Unauthorized` — missing or invalid Bearer token.
/// - `403 Forbidden` — the path user id is not the token's user.
/// - `422 Unprocessable Entity` — `weeks` out of range.
pub async fn get_user_stats(
    auth: AuthUser,
    State(state): State<AppState>,
    Path(user_id): Path<Uuid>,
    Query(query): Query<StatsQuery>,
) -> AppResult<Json<UserStats>> {
    auth.ensure_user(user_id)?;
    let stats = state.workout_service.get_stats(user_id, query).await?;
    Ok(Json(stats))
}
