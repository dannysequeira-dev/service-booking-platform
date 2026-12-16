-- Clients, notes, contact preferences, appointments (header + ordered items), events, idempotency.

CREATE TABLE clients (
    id                   uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    business_id          uuid NOT NULL REFERENCES businesses (id),
    linked_user_id       uuid REFERENCES users (id),
    given_names          text CHECK (btrim(given_names) <> '' AND char_length(given_names) <= 120),
    family_names         text CHECK (btrim(family_names) <> '' AND char_length(family_names) <= 120),
    display_name         text NOT NULL GENERATED ALWAYS AS
                             (btrim(COALESCE(given_names, '') || ' ' || COALESCE(family_names, ''))) STORED,
    email                text CHECK (char_length(email) BETWEEN 3 AND 320),
    normalized_email     text CHECK (char_length(normalized_email) BETWEEN 3 AND 320),
    whatsapp_phone_e164  text CHECK (whatsapp_phone_e164 ~ '^\+[1-9][0-9]{6,14}$'),
    address_country_code text CHECK (address_country_code ~ '^[A-Z]{2}$'),
    address_line         text CHECK (btrim(address_line) <> '' AND char_length(address_line) <= 300),
    address_province     text CHECK (char_length(address_province) <= 120),
    address_locality     text CHECK (char_length(address_locality) <= 120),
    address_district     text CHECK (char_length(address_district) <= 120),
    origin               text NOT NULL CHECK (origin IN ('self_service', 'staff')),
    status               text NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'archived', 'anonymized')),
    profile_completed_at timestamptz,
    created_at           timestamptz NOT NULL DEFAULT now(),
    updated_at           timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT clients_scope_key UNIQUE (business_id, id),
    CONSTRAINT clients_email_pair CHECK ((email IS NULL) = (normalized_email IS NULL)),
    CONSTRAINT clients_complete_profile CHECK (
        profile_completed_at IS NULL OR status = 'anonymized' OR (
            given_names IS NOT NULL AND family_names IS NOT NULL AND email IS NOT NULL
            AND whatsapp_phone_e164 IS NOT NULL AND address_country_code IS NOT NULL
            AND address_line IS NOT NULL))
);
CREATE UNIQUE INDEX clients_linked_user_key ON clients (business_id, linked_user_id)
    WHERE linked_user_id IS NOT NULL;
CREATE INDEX clients_listing_idx ON clients (business_id, display_name, id);
CREATE INDEX clients_email_idx ON clients (business_id, normalized_email);
CREATE INDEX clients_phone_idx ON clients (business_id, whatsapp_phone_e164);

CREATE TABLE client_notes (
    id                   uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    business_id          uuid NOT NULL,
    client_id            uuid NOT NULL,
    author_membership_id uuid NOT NULL,
    body                 text NOT NULL CHECK (char_length(body) <= 4000),
    created_at           timestamptz NOT NULL DEFAULT now(),
    updated_at           timestamptz NOT NULL DEFAULT now(),
    deleted_at           timestamptz,
    CONSTRAINT client_notes_scope_key UNIQUE (business_id, id),
    FOREIGN KEY (business_id, client_id) REFERENCES clients (business_id, id),
    FOREIGN KEY (business_id, author_membership_id) REFERENCES memberships (business_id, id)
);
CREATE INDEX client_notes_client_idx ON client_notes (business_id, client_id, created_at DESC, id)
    WHERE deleted_at IS NULL;

CREATE TABLE client_contact_preferences (
    business_id         uuid NOT NULL,
    client_id           uuid NOT NULL,
    verification_state  text NOT NULL DEFAULT 'unverified'
                            CHECK (verification_state IN ('unverified', 'pending', 'verified')),
    verified_phone_e164 text CHECK (verified_phone_e164 ~ '^\+[1-9][0-9]{6,14}$'),
    verified_at         timestamptz,
    whatsapp_enabled    boolean NOT NULL DEFAULT false,
    revised_at          timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (business_id, client_id),
    FOREIGN KEY (business_id, client_id) REFERENCES clients (business_id, id),
    CONSTRAINT client_contact_preferences_verification CHECK (
        CASE WHEN verification_state = 'verified'
             THEN verified_phone_e164 IS NOT NULL AND verified_at IS NOT NULL
             ELSE verified_phone_e164 IS NULL AND verified_at IS NULL END)
);

CREATE TABLE appointments (
    id                      uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    business_id             uuid NOT NULL REFERENCES businesses (id),
    client_id               uuid NOT NULL,
    professional_id         uuid NOT NULL,
    status                  text NOT NULL DEFAULT 'confirmed'
                                CHECK (status IN ('confirmed', 'cancelled', 'completed', 'no_show')),
    start_at                timestamptz NOT NULL,
    end_at                  timestamptz NOT NULL,
    blocked_start_at        timestamptz NOT NULL,
    blocked_end_at          timestamptz NOT NULL,
    total_service_minutes   integer NOT NULL,
    buffer_minutes          integer NOT NULL DEFAULT 30,
    timezone                text NOT NULL CHECK (timezone <> ''),
    professional_name       text NOT NULL CHECK (professional_name <> ''),
    total_price_minor       bigint CHECK (total_price_minor >= 0),
    currency                char(3) CHECK (currency ~ '^[A-Z]{3}$'),
    version                 integer NOT NULL DEFAULT 1 CHECK (version >= 1),
    created_by_user_id      uuid REFERENCES users (id),
    customer_visible_reason text CHECK (char_length(customer_visible_reason) <= 500),
    cancelled_at            timestamptz,
    cancelled_by_user_id    uuid REFERENCES users (id),
    cancellation_category   text CHECK (cancellation_category ~ '^[a-z][a-z0-9_]{0,63}$'),
    outcome_at              timestamptz,
    outcome_by_user_id      uuid REFERENCES users (id),
    created_at              timestamptz NOT NULL DEFAULT now(),
    updated_at              timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT appointments_scope_key UNIQUE (business_id, id),
    FOREIGN KEY (business_id, client_id) REFERENCES clients (business_id, id),
    FOREIGN KEY (business_id, professional_id) REFERENCES professionals (business_id, id),
    CONSTRAINT appointments_total_positive CHECK (total_service_minutes > 0),
    CONSTRAINT appointments_buffer_fixed CHECK (buffer_minutes = 30),
    CONSTRAINT appointments_start_before_end CHECK (start_at < end_at),
    CONSTRAINT appointments_blocked_start CHECK (blocked_start_at = start_at),
    CONSTRAINT appointments_service_end CHECK (end_at = start_at + total_service_minutes * interval '1 minute'),
    CONSTRAINT appointments_blocked_end CHECK (blocked_end_at = end_at + buffer_minutes * interval '1 minute'),
    CONSTRAINT appointments_price_pair CHECK ((total_price_minor IS NULL) = (currency IS NULL)),
    CONSTRAINT appointments_cancel_metadata CHECK ((status = 'cancelled') = (cancelled_at IS NOT NULL)),
    CONSTRAINT appointments_outcome_metadata CHECK ((status IN ('completed', 'no_show')) = (outcome_at IS NOT NULL))
);

ALTER TABLE appointments ADD CONSTRAINT no_occupied_overlap
EXCLUDE USING gist (
    business_id WITH =,
    professional_id WITH =,
    tstzrange(blocked_start_at, blocked_end_at, '[)') WITH &&
) WHERE (status IN ('confirmed', 'completed', 'no_show'));

CREATE INDEX appointments_start_idx ON appointments (business_id, start_at);
CREATE INDEX appointments_professional_idx ON appointments (business_id, professional_id, start_at);
CREATE INDEX appointments_client_idx ON appointments (business_id, client_id, start_at DESC);
CREATE INDEX appointments_status_idx ON appointments (business_id, status, start_at);

-- Only confirmed appointments may change status; terminal appointments keep their
-- occupancy and identity, and an outcome or cancellation can never move or shorten the interval.
CREATE FUNCTION appointments_guard_transition() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF OLD.status <> 'confirmed' AND NEW.status <> OLD.status THEN
        RAISE EXCEPTION 'invalid appointment transition % -> %', OLD.status, NEW.status
            USING ERRCODE = 'check_violation', CONSTRAINT = 'appointments_transition';
    END IF;
    IF (OLD.status <> 'confirmed' OR NEW.status <> 'confirmed')
       AND (NEW.business_id, NEW.client_id, NEW.professional_id, NEW.start_at, NEW.end_at,
            NEW.blocked_start_at, NEW.blocked_end_at, NEW.total_service_minutes)
           IS DISTINCT FROM
           (OLD.business_id, OLD.client_id, OLD.professional_id, OLD.start_at, OLD.end_at,
            OLD.blocked_start_at, OLD.blocked_end_at, OLD.total_service_minutes) THEN
        RAISE EXCEPTION 'appointment interval is immutable outside a confirmed reschedule'
            USING ERRCODE = 'check_violation', CONSTRAINT = 'appointments_transition';
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER appointments_transition
    BEFORE UPDATE ON appointments
    FOR EACH ROW EXECUTE FUNCTION appointments_guard_transition();

-- The header total equals the sum of item durations: enforced by the booking transaction.
CREATE TABLE appointment_items (
    id                           uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    business_id                  uuid NOT NULL,
    appointment_id               uuid NOT NULL,
    service_id                   uuid NOT NULL,
    position                     integer NOT NULL CHECK (position >= 1),
    service_name_snapshot        text NOT NULL CHECK (service_name_snapshot <> ''),
    duration_minutes_snapshot    integer NOT NULL CHECK (duration_minutes_snapshot > 0),
    price_minor_snapshot         bigint CHECK (price_minor_snapshot >= 0),
    currency_snapshot            char(3) CHECK (currency_snapshot ~ '^[A-Z]{3}$'),
    service_version              integer NOT NULL CHECK (service_version >= 1),
    professional_service_version integer NOT NULL CHECK (professional_service_version >= 1),
    created_at                   timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT appointment_items_scope_key UNIQUE (business_id, id),
    CONSTRAINT appointment_items_position_key UNIQUE (business_id, appointment_id, position),
    CONSTRAINT appointment_items_service_key UNIQUE (business_id, appointment_id, service_id),
    FOREIGN KEY (business_id, appointment_id) REFERENCES appointments (business_id, id),
    FOREIGN KEY (business_id, service_id) REFERENCES services (business_id, id),
    CONSTRAINT appointment_items_price_pair CHECK ((price_minor_snapshot IS NULL) = (currency_snapshot IS NULL))
);
CREATE INDEX appointment_items_service_idx ON appointment_items (business_id, service_id, appointment_id);

CREATE TABLE appointment_events (
    id                       uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    business_id              uuid NOT NULL,
    appointment_id           uuid NOT NULL,
    version                  integer NOT NULL CHECK (version >= 1),
    event_type               text NOT NULL
                                 CHECK (event_type IN ('created', 'rescheduled', 'cancelled', 'completed', 'no_show')),
    actor_user_id            uuid REFERENCES users (id),
    occurred_at              timestamptz NOT NULL DEFAULT now(),
    before_data              jsonb,
    after_data               jsonb NOT NULL,
    internal_reason_category text CHECK (internal_reason_category ~ '^[a-z][a-z0-9_]{0,63}$'),
    customer_visible_reason  text CHECK (char_length(customer_visible_reason) <= 500),
    CONSTRAINT appointment_events_scope_key UNIQUE (business_id, id),
    CONSTRAINT appointment_events_version_key UNIQUE (business_id, appointment_id, version),
    FOREIGN KEY (business_id, appointment_id) REFERENCES appointments (business_id, id)
);

CREATE TABLE idempotency_keys (
    business_id      uuid NOT NULL REFERENCES businesses (id),
    actor_user_id    uuid NOT NULL REFERENCES users (id),
    operation        text NOT NULL CHECK (operation ~ '^[a-z][a-z0-9_.]{0,63}$'),
    key              text NOT NULL CHECK (char_length(key) BETWEEN 8 AND 128),
    request_hash     bytea NOT NULL CHECK (octet_length(request_hash) = 32),
    result_reference uuid,
    result_status    smallint,
    result_body      jsonb,
    created_at       timestamptz NOT NULL DEFAULT now(),
    expires_at       timestamptz NOT NULL,
    PRIMARY KEY (business_id, actor_user_id, operation, key),
    CHECK (expires_at > created_at)
);
CREATE INDEX idempotency_keys_expiry_idx ON idempotency_keys (expires_at);
