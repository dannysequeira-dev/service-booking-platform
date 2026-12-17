-- Database backstops for booking invariants. Constraint triggers do not re-check
-- existing rows.

-- At commit: an appointment's items add up to its total (positive, so at least one item).
CREATE FUNCTION appointments_check_items() RETURNS trigger
LANGUAGE plpgsql AS $$
DECLARE
    checked uuid[];
BEGIN
    IF TG_TABLE_NAME = 'appointments' THEN
        checked := ARRAY[NEW.id];
    ELSIF TG_OP = 'INSERT' THEN
        checked := ARRAY[NEW.appointment_id];
    ELSIF TG_OP = 'DELETE' THEN
        checked := ARRAY[OLD.appointment_id];
    ELSE
        checked := ARRAY[OLD.appointment_id, NEW.appointment_id];
    END IF;
    IF EXISTS (
        SELECT 1 FROM appointments a
        WHERE a.id = ANY(checked)
          AND a.total_service_minutes IS DISTINCT FROM
              (SELECT sum(i.duration_minutes_snapshot) FROM appointment_items i
               WHERE i.business_id = a.business_id AND i.appointment_id = a.id)
    ) THEN
        RAISE EXCEPTION 'appointment items do not add up to the service total'
            USING ERRCODE = 'check_violation', CONSTRAINT = 'appointments_items_total';
    END IF;
    RETURN NULL;
END $$;
CREATE CONSTRAINT TRIGGER appointments_items_total
    AFTER INSERT OR UPDATE OF total_service_minutes ON appointments
    DEFERRABLE INITIALLY DEFERRED
    FOR EACH ROW EXECUTE FUNCTION appointments_check_items();
CREATE CONSTRAINT TRIGGER appointment_items_total
    AFTER INSERT OR UPDATE OR DELETE ON appointment_items
    DEFERRABLE INITIALLY DEFERRED
    FOR EACH ROW EXECUTE FUNCTION appointments_check_items();

-- History: items of a terminal appointment never change. Adding one is already
-- impossible, because the frozen total would no longer match. Items carry catalog
-- snapshots only, so anonymization never has to touch them.
CREATE FUNCTION appointment_items_guard_history() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF EXISTS (SELECT 1 FROM appointments
               WHERE business_id = OLD.business_id AND id = OLD.appointment_id
                 AND status <> 'confirmed') THEN
        RAISE EXCEPTION 'items of a closed appointment are immutable'
            USING ERRCODE = 'check_violation', CONSTRAINT = 'appointment_items_immutable';
    END IF;
    IF TG_OP = 'DELETE' THEN
        RETURN OLD;
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER appointment_items_immutable
    BEFORE UPDATE OR DELETE ON appointment_items
    FOR EACH ROW EXECUTE FUNCTION appointment_items_guard_history();

-- An appointment never moves to another client.
CREATE FUNCTION appointments_guard_client() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF NEW.client_id IS DISTINCT FROM OLD.client_id THEN
        RAISE EXCEPTION 'appointment client is immutable'
            USING ERRCODE = 'check_violation', CONSTRAINT = 'appointments_client_immutable';
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER appointments_client_immutable
    BEFORE UPDATE OF client_id ON appointments
    FOR EACH ROW EXECUTE FUNCTION appointments_guard_client();

-- Future occupied blocks, for schedule-change conflict checks. Range overlap queries
-- use the exclusion constraint's own index.
CREATE INDEX appointments_occupied_end_idx
    ON appointments (business_id, professional_id, blocked_end_at)
    WHERE status IN ('confirmed', 'completed', 'no_show');
