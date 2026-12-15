-- Phase 7 (7.2): the approvals queue. An agent asking for a consequential
-- action (a live policy load, a model promotion, turning the kill switch
-- off, a mandate change) gets a row here instead of the action; the owner
-- approves or declines it. On approval the brain re-runs the action's
-- checks against the state of that moment and only then acts.
--
-- The row is its own audit trail: who asked, what, when, who decided and
-- when, and what happened. What was asked and by whom can never change, a
-- decision is made once, and rows are never deleted (a trigger enforces it).
CREATE TABLE approvals (
    id            bigserial PRIMARY KEY,
    -- calibrate.live | model.promote | kill.off | mandate.change
    action        text NOT NULL,
    -- The request's arguments as the agent sent them (validated).
    request       jsonb NOT NULL,
    -- What it would do, in plain words, for the owner.
    summary       text NOT NULL,
    -- agent:<key name>, or "owner chat".
    requested_by  text NOT NULL,
    created_at    timestamptz NOT NULL DEFAULT now(),
    expires_at    timestamptz NOT NULL,
    status        text NOT NULL DEFAULT 'pending'
                  CHECK (status IN ('pending', 'approved', 'declined', 'expired', 'failed')),
    decided_by    text,
    decided_at    timestamptz,
    -- The owner's reason for declining (or a note on approving).
    reason        text,
    -- What happened on approval, or why the re-check refused it.
    outcome       jsonb,
    done_at       timestamptz
);
CREATE INDEX approvals_pending ON approvals (status, expires_at);
CREATE INDEX approvals_requested_by ON approvals (requested_by, id DESC);

CREATE FUNCTION approvals_audit() RETURNS trigger AS $$
BEGIN
    IF TG_OP = 'DELETE' THEN
        RAISE EXCEPTION 'approvals are never deleted';
    END IF;
    IF NEW.action IS DISTINCT FROM OLD.action
       OR NEW.request IS DISTINCT FROM OLD.request
       OR NEW.summary IS DISTINCT FROM OLD.summary
       OR NEW.requested_by IS DISTINCT FROM OLD.requested_by
       OR NEW.created_at IS DISTINCT FROM OLD.created_at THEN
        RAISE EXCEPTION 'what was asked, and by whom, never changes';
    END IF;
    IF OLD.decided_by IS NOT NULL AND NEW.decided_by IS DISTINCT FROM OLD.decided_by THEN
        RAISE EXCEPTION 'a decision is made once';
    END IF;
    IF OLD.status IN ('declined', 'expired', 'failed') AND NEW.status IS DISTINCT FROM OLD.status THEN
        RAISE EXCEPTION 'approval % is already %', OLD.id, OLD.status;
    END IF;
    IF OLD.status = 'approved' AND NEW.status NOT IN ('approved', 'failed') THEN
        RAISE EXCEPTION 'approval % is already approved', OLD.id;
    END IF;
    IF OLD.outcome IS NOT NULL AND NEW.outcome IS DISTINCT FROM OLD.outcome THEN
        RAISE EXCEPTION 'an outcome is recorded once';
    END IF;
    RETURN NEW;
END;
$$ LANGUAGE plpgsql;

CREATE TRIGGER approvals_audit
    BEFORE UPDATE OR DELETE ON approvals
    FOR EACH ROW EXECUTE FUNCTION approvals_audit();
