-- Migration 0011: Create analyses table
--
-- POST /ai/analyze used to be a plain proxy: the result of the AI service was
-- lost. Every successful analysis is now stored here, linked to its user and
-- its exercise, so GET /users/:user_id/analyses can show the history and the
-- progression of the form.

CREATE TABLE IF NOT EXISTS analyses (
    id                 UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id            UUID NOT NULL REFERENCES users(id) ON DELETE CASCADE,
    exercise           VARCHAR(100) NOT NULL,
    requested_exercise VARCHAR(100),
    quality_score      DOUBLE PRECISION NOT NULL,
    result             JSONB NOT NULL,
    created_at         TIMESTAMPTZ NOT NULL DEFAULT NOW()
);

-- History of a user, newest first (optionally for one exercise).
CREATE INDEX IF NOT EXISTS idx_analyses_user_created ON analyses (user_id, created_at DESC, id DESC);
CREATE INDEX IF NOT EXISTS idx_analyses_user_exercise_created ON analyses (user_id, exercise, created_at DESC, id DESC);

COMMENT ON TABLE analyses IS 'Results of POST /ai/analyze (video form analysis), one row per successful analysis';
COMMENT ON COLUMN analyses.user_id IS 'Owner of the analysis; rows deleted with the user (CASCADE)';
COMMENT ON COLUMN analyses.exercise IS 'Exercise analysed, as detected by the AI service (detected_exercise)';
COMMENT ON COLUMN analyses.requested_exercise IS 'exercise_type sent by the client, if any';
COMMENT ON COLUMN analyses.quality_score IS 'Overall form score of the analysis (quality_score), kept as a column for progression queries';
COMMENT ON COLUMN analyses.result IS 'Full AI response (AnalysisResponse, snake_case JSON): form scores, feedback, metrics';
