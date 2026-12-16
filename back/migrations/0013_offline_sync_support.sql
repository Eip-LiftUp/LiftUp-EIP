-- Migration 0013: Backend support of the offline sync (#92)
--
-- 1. exercises.updated_at: the exercises had no modification date. It is set
--    to created_at for existing rows, then kept up to date by a trigger.
-- 2. workouts.exercises_changed_at: last time one of the workout's exercises
--    was created, updated or deleted (trigger). It is kept apart from
--    workouts.updated_at on purpose: updated_at is the version of the workout's
--    own fields, used to detect conflicts (409), and an exercise change must not
--    make a pending edit of the workout look obsolete.
--    GET /users/:id/workouts?updated_since= uses GREATEST of both dates, so a
--    workout comes back when anything inside it changed, deletions of exercises
--    included.

-- ==================== exercises.updated_at ====================

ALTER TABLE exercises ADD COLUMN IF NOT EXISTS updated_at TIMESTAMPTZ;
UPDATE exercises SET updated_at = created_at WHERE updated_at IS NULL;
ALTER TABLE exercises
    ALTER COLUMN updated_at SET DEFAULT NOW(),
    ALTER COLUMN updated_at SET NOT NULL;

-- Reuse the function created in migration 0001.
CREATE TRIGGER set_exercises_updated_at
    BEFORE UPDATE ON exercises
    FOR EACH ROW
    EXECUTE FUNCTION trigger_set_updated_at();

-- ==================== workouts.exercises_changed_at ====================

ALTER TABLE workouts ADD COLUMN IF NOT EXISTS exercises_changed_at TIMESTAMPTZ;
UPDATE workouts AS w
SET exercises_changed_at = GREATEST(
    w.updated_at,
    COALESCE((SELECT MAX(e.updated_at) FROM exercises AS e WHERE e.workout_id = w.id), w.updated_at)
);
ALTER TABLE workouts
    ALTER COLUMN exercises_changed_at SET DEFAULT NOW(),
    ALTER COLUMN exercises_changed_at SET NOT NULL;

CREATE OR REPLACE FUNCTION trigger_touch_workout_exercises()
RETURNS TRIGGER AS $$
BEGIN
    IF TG_OP IN ('UPDATE', 'DELETE') THEN
        UPDATE workouts SET exercises_changed_at = NOW() WHERE id = OLD.workout_id;
    END IF;
    IF TG_OP IN ('INSERT', 'UPDATE') THEN
        UPDATE workouts SET exercises_changed_at = NOW() WHERE id = NEW.workout_id;
    END IF;
    RETURN NULL; -- AFTER trigger: the return value is ignored
END;
$$ LANGUAGE plpgsql;

CREATE TRIGGER touch_workout_on_exercise_change
    AFTER INSERT OR UPDATE OR DELETE ON exercises
    FOR EACH ROW
    EXECUTE FUNCTION trigger_touch_workout_exercises();

-- ?updated_since= of one user
CREATE INDEX IF NOT EXISTS idx_workouts_user_last_modified
    ON workouts (user_id, (GREATEST(updated_at, exercises_changed_at)));

COMMENT ON COLUMN exercises.updated_at IS 'Last modification of the exercise (trigger set_exercises_updated_at); version checked by PATCH baseUpdatedAt';
COMMENT ON COLUMN workouts.exercises_changed_at IS 'Last time an exercise of the workout was created, updated or deleted (trigger touch_workout_on_exercise_change); used by ?updated_since=, not by the conflict check';
