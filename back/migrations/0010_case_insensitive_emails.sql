-- Migration 0010: Case-insensitive emails
--
-- Until now `Alice@x.com` and `alice@x.com` could register two accounts, and
-- login failed when the case did not match. The service now normalizes emails
-- (trim + lowercase); this migration cleans the existing data:
--
-- 1. Accounts whose emails only differ by case or surrounding spaces are merged
--    into one "survivor": the one that completed onboarding, else the oldest.
--    The survivor keeps its own password and email; it receives the workouts of
--    the duplicates, the profile fields it lacks (from the most recently updated
--    duplicate) and the most recent cached program. The duplicates are deleted.
-- 2. Every stored email is normalized (trim + lowercase).
-- 3. A unique index on LOWER(email) prevents new case-only duplicates.

-- Duplicate account -> survivor account. Dropped at the end of the migration.
CREATE TEMP TABLE email_merge AS
SELECT id AS duplicate_id, survivor_id
FROM (
    SELECT
        id,
        FIRST_VALUE(id) OVER (
            PARTITION BY LOWER(BTRIM(email))
            ORDER BY onboarding_completed DESC, created_at ASC, id ASC
        ) AS survivor_id
    FROM users
) AS ranked
WHERE id <> survivor_id;

-- Profile fields the survivor lacks are taken from its most recently updated duplicate.
UPDATE users AS s
SET display_name         = COALESCE(s.display_name, d.display_name),
    birth_date           = COALESCE(s.birth_date, d.birth_date),
    height_cm            = COALESCE(s.height_cm, d.height_cm),
    weight_kg            = COALESCE(s.weight_kg, d.weight_kg),
    fitness_goals        = COALESCE(s.fitness_goals, d.fitness_goals),
    activity_frequency   = COALESCE(s.activity_frequency, d.activity_frequency),
    has_injuries         = COALESCE(s.has_injuries, d.has_injuries),
    medical_notes        = COALESCE(s.medical_notes, d.medical_notes),
    injured_zones        = COALESCE(s.injured_zones, d.injured_zones),
    training_focus       = COALESCE(s.training_focus, d.training_focus),
    onboarding_completed = s.onboarding_completed OR d.onboarding_completed
FROM (
    SELECT DISTINCT ON (m.survivor_id) m.survivor_id, u.*
    FROM email_merge AS m
    JOIN users AS u ON u.id = m.duplicate_id
    ORDER BY m.survivor_id, u.updated_at DESC
) AS d
WHERE s.id = d.survivor_id;

-- Workouts (and their exercises, through workout_id) move to the survivor.
UPDATE workouts AS w
SET user_id = m.survivor_id
FROM email_merge AS m
WHERE w.user_id = m.duplicate_id;

-- The survivor keeps the most recent cached program among all merged accounts.
INSERT INTO cached_programs (user_id, program, generated_at)
SELECT DISTINCT ON (m.survivor_id) m.survivor_id, c.program, c.generated_at
FROM email_merge AS m
JOIN cached_programs AS c ON c.user_id = m.duplicate_id
ORDER BY m.survivor_id, c.generated_at DESC
ON CONFLICT (user_id) DO UPDATE
    SET program = EXCLUDED.program,
        generated_at = EXCLUDED.generated_at
    WHERE EXCLUDED.generated_at > cached_programs.generated_at;

-- Nothing is left on the duplicates (their remaining cached programs cascade).
DELETE FROM users
WHERE id IN (SELECT duplicate_id FROM email_merge);

DROP TABLE email_merge;

UPDATE users
SET email = LOWER(BTRIM(email))
WHERE email <> LOWER(BTRIM(email));

CREATE UNIQUE INDEX IF NOT EXISTS users_email_lower_key ON users (LOWER(email));

COMMENT ON INDEX users_email_lower_key IS 'Emails are unique regardless of case; also used by the login and registration lookups (WHERE LOWER(email) = ...)';
