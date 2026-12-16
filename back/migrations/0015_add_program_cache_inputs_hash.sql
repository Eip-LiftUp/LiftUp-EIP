-- Migration 0015: fingerprint of the profile a cached program was generated for
--
-- GET /workouts/program now serves the cached program while it is recent and the
-- profile it was generated for has not changed (issue #99). The profile inputs
-- that change the program (fitness level, goals, injured zones) are stored as an
-- md5 of their canonical JSONB text: comparing fingerprints is enough, and the
-- health data (injured zones) is not copied into this table.
--
-- Existing rows get NULL, which matches no profile: their program is generated
-- again on the next request (and still served if the AI service is down).

ALTER TABLE cached_programs ADD COLUMN inputs_hash TEXT;

COMMENT ON COLUMN cached_programs.inputs_hash IS 'md5 of the JSONB profile inputs (fitness level, goals, injured zones) the program was generated for; NULL = unknown, never matches';
