//! Stored video analyses (`analyses` table) and the DTOs of `GET /users/:user_id/analyses`.

use chrono::{DateTime, Utc};
use serde::{Deserialize, Serialize};
use sqlx::FromRow;
use uuid::Uuid;
use validator::Validate;

/// Default number of analyses per page.
pub const DEFAULT_PAGE_SIZE: i64 = 20;
/// Maximum number of analyses per page.
pub const MAX_PAGE_SIZE: i64 = 100;

/// A stored analysis, mapped 1-to-1 with the `analyses` table.
#[derive(Debug, Clone, FromRow)]
pub struct Analysis {
    pub id: Uuid,
    pub user_id: Uuid,
    /// Exercise detected by the AI service.
    pub exercise: String,
    /// `exercise_type` sent by the client, if any.
    pub requested_exercise: Option<String>,
    pub quality_score: f64,
    /// Full AI response (snake_case JSON).
    pub result: serde_json::Value,
    pub created_at: DateTime<Utc>,
}

/// Data needed to store a new analysis.
#[derive(Debug)]
pub struct NewAnalysis {
    pub exercise: String,
    pub requested_exercise: Option<String>,
    pub quality_score: f64,
    pub result: serde_json::Value,
}

/// Query parameters of `GET /users/:user_id/analyses`.
#[derive(Debug, Deserialize, Validate)]
#[serde(rename_all = "camelCase")]
pub struct AnalysesQuery {
    /// Page number, starting at 1 (default 1).
    #[validate(range(min = 1, message = "page must be at least 1"))]
    pub page: Option<i64>,
    /// Analyses per page, from 1 to [`MAX_PAGE_SIZE`] (default [`DEFAULT_PAGE_SIZE`]).
    #[validate(range(min = 1, max = 100, message = "pageSize must be between 1 and 100"))]
    pub page_size: Option<i64>,
    /// Only the analyses of this exercise (as detected by the AI service).
    pub exercise: Option<String>,
}

/// One analysis of the history.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AnalysisItem {
    pub id: Uuid,
    pub exercise: String,
    pub requested_exercise: Option<String>,
    pub quality_score: f64,
    /// Full AI response, as returned by `POST /ai/analyze` (snake_case).
    pub result: serde_json::Value,
    pub created_at: DateTime<Utc>,
}

impl From<Analysis> for AnalysisItem {
    fn from(a: Analysis) -> Self {
        Self {
            id: a.id,
            exercise: a.exercise,
            requested_exercise: a.requested_exercise,
            quality_score: a.quality_score,
            result: a.result,
            created_at: a.created_at,
        }
    }
}

/// One page of the analysis history, newest first.
#[derive(Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AnalysesPage {
    pub items: Vec<AnalysisItem>,
    pub page: i64,
    pub page_size: i64,
    /// Number of analyses matching the query, all pages included.
    pub total: i64,
}
