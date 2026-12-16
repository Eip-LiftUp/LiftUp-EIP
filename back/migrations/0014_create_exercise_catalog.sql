-- Migration 0014: Exercise catalog
--
-- exercises.exercise_name is free text, so "Squat" and "squat" count as two
-- exercises in the stats. The catalog gives each exercise a stable id, a stable
-- machine key (slug, the same as the AI service's exercise names) and its muscle
-- groups (useful to the ML engine). Workout exercises reference it by id.
--
-- exercise_name stays: it is what the user typed and what the app shows.
-- Names are matched to the catalog case- and space-insensitively, on the
-- display name, the slug or one of the aliases (match_exercise_catalog).
-- A name that matches nothing keeps catalog_id NULL: free text typed by a user
-- is never added to the catalog, which every user can read.

-- ==================== Catalog ====================

CREATE TABLE IF NOT EXISTS exercise_catalog (
    id                      UUID PRIMARY KEY DEFAULT gen_random_uuid(),
    slug                    VARCHAR(100) NOT NULL UNIQUE CHECK (slug ~ '^[a-z0-9]+(_[a-z0-9]+)*$'),
    name                    VARCHAR(255) NOT NULL,
    -- Other names (lowercase): English names, plurals, spellings used by the clients.
    -- A name starting with an accented capital also needs its lowercase form here:
    -- under the C collation, LOWER() only lowercases ASCII letters.
    aliases                 TEXT[] NOT NULL DEFAULT '{}',
    primary_muscle_groups   TEXT[] NOT NULL,
    secondary_muscle_groups TEXT[] NOT NULL DEFAULT '{}',
    created_at              TIMESTAMPTZ NOT NULL DEFAULT NOW(),
    CONSTRAINT exercise_catalog_primary_not_empty CHECK (cardinality(primary_muscle_groups) >= 1),
    -- Closed vocabulary, kept in sync with MUSCLE_GROUPS in src/models/exercise_catalog.rs.
    CONSTRAINT exercise_catalog_muscle_groups_known CHECK (
        (primary_muscle_groups || secondary_muscle_groups) <@ ARRAY[
            'chest', 'back', 'lower_back', 'traps', 'shoulders', 'biceps', 'triceps',
            'forearms', 'abs', 'quadriceps', 'hamstrings', 'glutes', 'calves'
        ]::TEXT[]
    )
);

CREATE UNIQUE INDEX IF NOT EXISTS exercise_catalog_name_lower_key ON exercise_catalog (LOWER(name));

INSERT INTO exercise_catalog (slug, name, aliases, primary_muscle_groups, secondary_muscle_groups) VALUES
    ('squat', 'Squat', '{squats,back squat,squat barre}', '{quadriceps,glutes}', '{hamstrings,lower_back,abs}'),
    ('deadlift', 'Soulevé de terre', '{deadlift,deadlifts}', '{hamstrings,glutes,lower_back}', '{back,traps,forearms,quadriceps}'),
    ('romanian_deadlift', 'Soulevé de terre roumain', '{romanian deadlift,rdl}', '{hamstrings,glutes}', '{lower_back}'),
    ('bench_press', 'Développé couché', '{bench press,développé couché barre}', '{chest}', '{triceps,shoulders}'),
    ('incline_bench_press', 'Développé incliné', '{incline bench press,incline press}', '{chest}', '{shoulders,triceps}'),
    ('shoulder_press', 'Développé militaire', '{overhead press,shoulder press,military press}', '{shoulders}', '{triceps,traps}'),
    ('pull_up', 'Tractions', '{traction,pull-ups,pull-up,pull ups,pullups}', '{back}', '{biceps,forearms}'),
    ('barbell_row', 'Rowing barre', '{barbell row,bent over row}', '{back}', '{biceps,traps,lower_back}'),
    ('dumbbell_row', 'Rowing haltères', '{rowing haltère,dumbbell row}', '{back}', '{biceps}'),
    ('dips', 'Dips', '{dip}', '{triceps,chest}', '{shoulders}'),
    ('pushup', 'Pompes', '{pompe,push-ups,push-up,pushups,push ups}', '{chest}', '{triceps,shoulders,abs}'),
    ('bicep_curl', 'Curl biceps', '{bicep curl,biceps curl,curl}', '{biceps}', '{forearms}'),
    ('lateral_raise', 'Élévations latérales', '{élévations latérales,élévation latérale,lateral raise,lateral raises}', '{shoulders}', '{}'),
    ('face_pull', 'Face pulls', '{face pull}', '{shoulders}', '{traps,back}'),
    ('leg_press', 'Presse à cuisses', '{leg press}', '{quadriceps,glutes}', '{hamstrings}'),
    ('leg_curl', 'Leg curl', '{leg curls}', '{hamstrings}', '{calves}'),
    ('leg_extension', 'Leg extension', '{leg extensions}', '{quadriceps}', '{}'),
    ('calf_raise', 'Mollets debout', '{standing calf raise,calf raise,calf raises}', '{calves}', '{}'),
    ('lunge', 'Fentes', '{fente,lunge,lunges}', '{quadriceps,glutes}', '{hamstrings}'),
    ('plank', 'Planche', '{gainage,plank}', '{abs}', '{lower_back,shoulders}')
ON CONFLICT (slug) DO NOTHING;

-- Catalog id of a free-text exercise name, or NULL. Case- and space-insensitive;
-- an exact display name wins over a slug or an alias.
CREATE OR REPLACE FUNCTION match_exercise_catalog(raw_name TEXT)
RETURNS UUID
LANGUAGE sql
STABLE
AS $$
    SELECT c.id
    FROM exercise_catalog AS c
    WHERE LOWER(c.name) = LOWER(BTRIM(raw_name))
       OR c.slug = LOWER(BTRIM(raw_name))
       OR LOWER(BTRIM(raw_name)) = ANY (c.aliases)
    ORDER BY (LOWER(c.name) = LOWER(BTRIM(raw_name))) DESC, c.slug
    LIMIT 1
$$;

-- ==================== Link from the workout exercises ====================

ALTER TABLE exercises
    ADD COLUMN IF NOT EXISTS catalog_id UUID
        CONSTRAINT exercises_catalog_id_fkey REFERENCES exercise_catalog (id) ON DELETE SET NULL;

CREATE INDEX IF NOT EXISTS idx_exercises_catalog_id ON exercises (catalog_id);

-- Attach the existing names.
UPDATE exercises
SET catalog_id = match_exercise_catalog(exercise_name)
WHERE catalog_id IS NULL
  AND match_exercise_catalog(exercise_name) IS NOT NULL;

COMMENT ON TABLE exercise_catalog IS 'Reference list of exercises with their muscle groups (GET /exercises)';
COMMENT ON COLUMN exercise_catalog.slug IS 'Stable machine key, same as the AI service exercise names (e.g. bench_press)';
COMMENT ON COLUMN exercise_catalog.aliases IS 'Other names (lowercase) matched by match_exercise_catalog';
COMMENT ON COLUMN exercises.catalog_id IS 'Catalog exercise this workout exercise is; NULL when its free-text name matches no catalog entry';
