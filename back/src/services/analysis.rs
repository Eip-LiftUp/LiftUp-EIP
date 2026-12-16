//! Business logic of the video analysis history (`analyses` table).

use uuid::Uuid;
use validator::Validate;

use crate::{
    errors::{AppError, AppResult},
    models::analysis::{
        Analysis, AnalysesPage, AnalysesQuery, AnalysisItem, NewAnalysis, DEFAULT_PAGE_SIZE,
    },
    repositories::analysis::AnalysisRepository,
};

/// Stores the results of `POST /ai/analyze` and serves the history.
pub struct AnalysisService {
    repository: AnalysisRepository,
}

impl AnalysisService {
    pub fn new(repository: AnalysisRepository) -> Self {
        Self { repository }
    }

    /// Stores a successful analysis of `user_id`.
    ///
    /// # Errors
    /// Returns [`AppError::Database`] if the insert fails.
    pub async fn record(&self, user_id: Uuid, analysis: NewAnalysis) -> AppResult<Analysis> {
        let stored = self.repository.create(user_id, &analysis).await?;
        tracing::info!(%user_id, analysis_id = %stored.id, "video analysis stored");
        Ok(stored)
    }

    /// Returns one page of the analyses of `user_id`, newest first.
    ///
    /// # Errors
    /// - [`AppError::Validation`] if `page` or `pageSize` is out of range.
    /// - [`AppError::Database`] if a query fails.
    pub async fn list(&self, user_id: Uuid, query: AnalysesQuery) -> AppResult<AnalysesPage> {
        query.validate().map_err(|e| AppError::Validation(e.to_string()))?;

        let page = query.page.unwrap_or(1);
        let page_size = query.page_size.unwrap_or(DEFAULT_PAGE_SIZE);
        // A huge page number would overflow the offset: reject it instead of a 500.
        let offset = (page - 1)
            .checked_mul(page_size)
            .ok_or_else(|| AppError::Validation("page is too large".to_string()))?;

        let (items, total) = self
            .repository
            .find_page_by_user(user_id, query.exercise.as_deref(), page_size, offset)
            .await?;

        Ok(AnalysesPage {
            items: items.into_iter().map(AnalysisItem::from).collect(),
            page,
            page_size,
            total,
        })
    }
}
