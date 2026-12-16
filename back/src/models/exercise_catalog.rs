//! Exercise catalog (`exercise_catalog` table) and the DTOs of `GET /exercises`.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use uuid::Uuid;

/// Muscle groups a catalog exercise can work. Closed vocabulary, kept in sync
/// with the CHECK constraint `exercise_catalog_muscle_groups_known` (migration 0014).
pub const MUSCLE_GROUPS: &[&str] = &[
    "chest", "back", "lower_back", "traps", "shoulders", "biceps", "triceps",
    "forearms", "abs", "quadriceps", "hamstrings", "glutes", "calves",
];

/// A catalog exercise, mapped 1-to-1 with the `exercise_catalog` table.
#[derive(Debug, Clone, FromRow)]
pub struct CatalogExercise {
    pub id: Uuid,
    /// Stable machine key, the same as the AI service's names (e.g. `bench_press`).
    pub slug: String,
    /// Display name.
    pub name: String,
    /// Other names (lowercase) matched to this exercise.
    pub aliases: Vec<String>,
    pub primary_muscle_groups: Vec<String>,
    pub secondary_muscle_groups: Vec<String>,
    pub created_at: DateTime<Utc>,
}

/// Query parameters of `GET /exercises`.
#[derive(Debug, Deserialize)]
pub struct CatalogQuery {
    /// Only the exercises working this muscle group (primary or secondary), one of [`MUSCLE_GROUPS`].
    pub muscle_group: Option<String>,
}

/// One exercise of `GET /exercises`.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct CatalogExerciseResponse {
    pub id: Uuid,
    pub slug: String,
    pub name: String,
    pub aliases: Vec<String>,
    pub primary_muscle_groups: Vec<String>,
    pub secondary_muscle_groups: Vec<String>,
}

impl From<CatalogExercise> for CatalogExerciseResponse {
    fn from(c: CatalogExercise) -> Self {
        Self {
            id: c.id,
            slug: c.slug,
            name: c.name,
            aliases: c.aliases,
            primary_muscle_groups: c.primary_muscle_groups,
            secondary_muscle_groups: c.secondary_muscle_groups,
        }
    }
}
