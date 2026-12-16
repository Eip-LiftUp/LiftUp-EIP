-- Migration 0009: Link a workout to the program day it was started from
--
-- POST /workouts/program/:index/start creates a workout pre-filled with the
-- exercises of one day of the user's program. These columns keep a reference
-- to that program. `cached_programs` has one row per user and no stable id, so
-- the program is identified by its generation date (`cached_programs.generated_at`)
-- and the day by its 0-based index in `workouts`. Both are NULL for workouts
-- created by hand.

ALTER TABLE workouts
    ADD COLUMN IF NOT EXISTS program_generated_at TIMESTAMPTZ,
    ADD COLUMN IF NOT EXISTS program_day_index INTEGER;

ALTER TABLE workouts
    ADD CONSTRAINT workouts_program_reference_complete
        CHECK ((program_generated_at IS NULL) = (program_day_index IS NULL)),
    ADD CONSTRAINT workouts_program_day_index_non_negative
        CHECK (program_day_index IS NULL OR program_day_index >= 0);

COMMENT ON COLUMN workouts.program_generated_at IS 'generated_at of the program this workout was started from (POST /workouts/program/:index/start); NULL for a manual workout';
COMMENT ON COLUMN workouts.program_day_index IS '0-based index of the program day this workout was started from; NULL for a manual workout';
