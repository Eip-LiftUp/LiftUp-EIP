-- Migration 0012: CHECK constraints on workouts and exercises
--
-- The update DTOs had no validation: sets: -5, an empty name, a negative weight
-- or an arbitrary sets_data JSON could be stored. The service now validates them
-- with the same bounds as at creation; these constraints are the last line of
-- defence, with the same bounds.
--
-- Rows already breaking a rule are fixed first, otherwise adding the constraint
-- would fail: values are clamped to the nearest bound, an empty name gets a
-- default one, an out-of-range duration becomes NULL (it is optional) and a
-- sets_data that is not an array becomes NULL (the exercise keeps sets/reps).

-- ==================== Fix existing rows ====================

UPDATE workouts SET name = 'Workout' WHERE char_length(name) = 0;
UPDATE workouts SET duration_minutes = NULL WHERE duration_minutes NOT BETWEEN 1 AND 600;

UPDATE exercises SET exercise_name = 'Exercise' WHERE char_length(exercise_name) = 0;
UPDATE exercises SET sets = LEAST(GREATEST(sets, 1), 100) WHERE sets NOT BETWEEN 1 AND 100;
UPDATE exercises SET reps = LEAST(GREATEST(reps, 1), 1000) WHERE reps NOT BETWEEN 1 AND 1000;
UPDATE exercises SET weight = 0 WHERE weight < 0;
-- CASE (not AND/OR, whose order is not guaranteed): jsonb_array_length fails on a non-array.
UPDATE exercises SET sets_data = NULL
WHERE sets_data IS NOT NULL
  AND NOT CASE WHEN jsonb_typeof(sets_data) = 'array' THEN jsonb_array_length(sets_data) <= 100 ELSE false END;

-- ==================== Constraints ====================

ALTER TABLE workouts
    ADD CONSTRAINT workouts_name_not_empty CHECK (char_length(name) >= 1),
    ADD CONSTRAINT workouts_duration_range CHECK (duration_minutes IS NULL OR duration_minutes BETWEEN 1 AND 600);

-- weight is NUMERIC(6, 2): its upper bound (9999.99) is already enforced by the type.
-- The shape of each set in sets_data is validated by the service (SetData);
-- the database only checks that it is an array of at most 100 sets.
ALTER TABLE exercises
    ADD CONSTRAINT exercises_name_not_empty CHECK (char_length(exercise_name) >= 1),
    ADD CONSTRAINT exercises_sets_range CHECK (sets BETWEEN 1 AND 100),
    ADD CONSTRAINT exercises_reps_range CHECK (reps BETWEEN 1 AND 1000),
    ADD CONSTRAINT exercises_weight_non_negative CHECK (weight IS NULL OR weight >= 0),
    ADD CONSTRAINT exercises_sets_data_array CHECK (
        CASE
            WHEN sets_data IS NULL THEN true
            WHEN jsonb_typeof(sets_data) = 'array' THEN jsonb_array_length(sets_data) <= 100
            ELSE false
        END
    );
