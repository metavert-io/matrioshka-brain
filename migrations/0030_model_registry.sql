-- Phase 5 (5.14): the model registry. Artifacts live on disk by content
-- (`<models_dir>/<hash>/`, where the engine loads them); this is what the
-- brain knows about each one and the history of its stage.

CREATE TABLE models (
    -- The artifact hash (mb-models `hash_files`), 64 hex.
    hash          text PRIMARY KEY CHECK (hash ~ '^[0-9a-f]{64}$'),
    name          text NOT NULL,
    format        text NOT NULL,
    stage         text NOT NULL
                  CHECK (stage IN ('candidate', 'trial', 'promoted', 'retired')),
    -- manifest.toml as JSON (inputs, feature set, registry hash, provenance).
    manifest      jsonb NOT NULL,
    registry_hash text NOT NULL,
    imported_at   timestamptz NOT NULL DEFAULT now(),
    -- Who imported it: `owner` or `agent:<name>`.
    author        text NOT NULL,
    stage_at      timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX models_stage ON models (stage, stage_at DESC);

-- Every stage change, with who made it and why. The import is the first
-- row (from_stage NULL). Append-only.
CREATE TABLE model_stages (
    id          bigserial PRIMARY KEY,
    hash        text NOT NULL REFERENCES models (hash),
    from_stage  text,
    to_stage    text NOT NULL,
    author      text NOT NULL,
    reason      text NOT NULL,
    at          timestamptz NOT NULL DEFAULT now()
);
CREATE INDEX model_stages_hash ON model_stages (hash, id);

CREATE FUNCTION model_stages_append_only() RETURNS trigger AS $$
BEGIN
    RAISE EXCEPTION 'model_stages is append-only';
END;
$$ LANGUAGE plpgsql;

CREATE TRIGGER model_stages_append_only
    BEFORE UPDATE OR DELETE ON model_stages
    FOR EACH ROW EXECUTE FUNCTION model_stages_append_only();
