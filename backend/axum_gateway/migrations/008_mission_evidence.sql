-- Apply after 007. Old challenges have no evidence contract and remain historical.
BEGIN;
ALTER TABLE daily_challenges ADD COLUMN IF NOT EXISTS mission_day DATE;
ALTER TABLE daily_challenges ADD COLUMN IF NOT EXISTS proof_activity_id UUID REFERENCES activity_events(id) ON DELETE SET NULL;
ALTER TABLE daily_challenges ADD COLUMN IF NOT EXISTS recent_entries INTEGER;
CREATE UNIQUE INDEX IF NOT EXISTS one_daily_mission ON daily_challenges(user_id,mission_day,category);
ALTER TABLE habit_claims ADD COLUMN IF NOT EXISTS receipt_id UUID NOT NULL DEFAULT gen_random_uuid();
CREATE UNIQUE INDEX IF NOT EXISTS unique_habit_receipt ON habit_claims(receipt_id);
ALTER TABLE users DROP CONSTRAINT IF EXISTS users_role_check;
ALTER TABLE users ADD CONSTRAINT users_role_check CHECK (role IN ('user','admin','banned'));

-- Only this UPDATE can win a concurrent claim. Proof is an account-owned log,
-- never an assertion that the physical action actually took place.
CREATE OR REPLACE FUNCTION reconcile_mission(owner_id UUID, mission_id UUID)
RETURNS INTEGER LANGUAGE plpgsql AS $$
DECLARE
    award INTEGER;
BEGIN
    UPDATE daily_challenges c
    SET completed = TRUE, completed_at = NOW(), proof_activity_id = e.id
    FROM activity_events e
    WHERE c.id = mission_id AND c.user_id = owner_id AND NOT c.completed
      AND c.mission_day IS NOT NULL AND c.expires_at > NOW()
      AND e.user_id = owner_id AND e.category = c.category
      AND e.occurred_at <= NOW()
      AND (e.occurred_at AT TIME ZONE 'Asia/Kolkata')::date = c.mission_day
    RETURNING c.reward_points INTO award;
    IF FOUND THEN
        INSERT INTO green_points_ledger(user_id,delta,reason,reference_id)
        VALUES(owner_id, award, 'Daily mission log', mission_id);
    END IF;
    RETURN COALESCE(award, 0);
END;
$$;

CREATE OR REPLACE FUNCTION on_activity_mission()
RETURNS TRIGGER LANGUAGE plpgsql AS $$
BEGIN
    PERFORM reconcile_mission(NEW.user_id, c.id)
    FROM daily_challenges c
    WHERE c.user_id=NEW.user_id AND c.category=NEW.category
      AND c.mission_day=(NEW.occurred_at AT TIME ZONE 'Asia/Kolkata')::date
      AND NOT c.completed;
    RETURN NEW;
END;
$$;
DROP TRIGGER IF EXISTS mission_activity ON activity_events;
CREATE TRIGGER mission_activity AFTER INSERT ON activity_events
FOR EACH ROW EXECUTE FUNCTION on_activity_mission();
COMMIT;
