-- Durable outbox / scheduler, delivery attempts, provider webhook dedup, per-business settings.

CREATE TABLE notification_jobs (
    id                  uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    business_id         uuid REFERENCES businesses (id),
    user_id             uuid REFERENCES users (id) ON DELETE CASCADE,
    client_id           uuid,
    appointment_id      uuid,
    appointment_version integer CHECK (appointment_version >= 1),
    event_type          text NOT NULL CHECK (event_type ~ '^[a-z][a-z0-9_.]{0,63}$'),
    channel             text NOT NULL CHECK (channel IN ('email', 'whatsapp')),
    recipient           text CHECK (char_length(recipient) <= 320),
    payload             jsonb NOT NULL DEFAULT '{}'::jsonb CHECK (jsonb_typeof(payload) = 'object'),
    -- Authenticated-encrypted short-lived delivery secret; erased after delivery or expiry.
    secret_ciphertext   bytea,
    secret_nonce        bytea,
    secret_expires_at   timestamptz,
    dedupe_key          text NOT NULL CHECK (char_length(dedupe_key) BETWEEN 1 AND 300),
    state               text NOT NULL DEFAULT 'queued' CHECK (state IN
                            ('queued', 'processing', 'sent', 'delivered', 'failed', 'unknown', 'skipped', 'cancelled')),
    scheduled_at        timestamptz NOT NULL DEFAULT now(),
    available_at        timestamptz NOT NULL DEFAULT now(),
    lease_token         uuid,
    lease_until         timestamptz,
    attempts            integer NOT NULL DEFAULT 0 CHECK (attempts >= 0),
    max_attempts        integer NOT NULL DEFAULT 5 CHECK (max_attempts >= 1),
    provider_message_id text CHECK (char_length(provider_message_id) <= 300),
    last_error_code     text CHECK (char_length(last_error_code) <= 100),
    created_at          timestamptz NOT NULL DEFAULT now(),
    updated_at          timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT notification_jobs_dedupe_key UNIQUE (dedupe_key),
    CONSTRAINT notification_jobs_scope_key UNIQUE (business_id, id),
    FOREIGN KEY (business_id, client_id) REFERENCES clients (business_id, id),
    FOREIGN KEY (business_id, appointment_id) REFERENCES appointments (business_id, id),
    -- Global identity mail has no business and therefore no business-scoped references.
    CONSTRAINT notification_jobs_scoped_refs
        CHECK (business_id IS NOT NULL OR (client_id IS NULL AND appointment_id IS NULL)),
    CONSTRAINT notification_jobs_lease CHECK (
        CASE WHEN state = 'processing'
             THEN lease_token IS NOT NULL AND lease_until IS NOT NULL
             ELSE lease_token IS NULL AND lease_until IS NULL END),
    CONSTRAINT notification_jobs_secret_pair
        CHECK ((secret_ciphertext IS NULL) = (secret_nonce IS NULL))
);
CREATE INDEX notification_jobs_state_idx ON notification_jobs (state, available_at);
CREATE INDEX notification_jobs_lease_idx ON notification_jobs (lease_until) WHERE state = 'processing';
CREATE INDEX notification_jobs_provider_idx ON notification_jobs (provider_message_id)
    WHERE provider_message_id IS NOT NULL;
CREATE INDEX notification_jobs_appointment_idx ON notification_jobs (business_id, appointment_id)
    WHERE appointment_id IS NOT NULL;
CREATE INDEX notification_jobs_listing_idx ON notification_jobs (business_id, created_at DESC, id);

CREATE TABLE notification_attempts (
    id             uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    job_id         uuid NOT NULL REFERENCES notification_jobs (id) ON DELETE CASCADE,
    attempt_number integer NOT NULL CHECK (attempt_number >= 1),
    started_at     timestamptz NOT NULL DEFAULT now(),
    finished_at    timestamptz,
    result         text CHECK (result ~ '^[a-z][a-z0-9_]{0,63}$'),
    provider_code  text CHECK (char_length(provider_code) <= 100),
    CONSTRAINT notification_attempts_number_key UNIQUE (job_id, attempt_number)
);

CREATE TABLE notification_webhook_events (
    id           uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    provider     text NOT NULL CHECK (provider ~ '^[a-z][a-z0-9_-]{0,31}$'),
    event_key    text NOT NULL CHECK (char_length(event_key) BETWEEN 1 AND 300),
    received_at  timestamptz NOT NULL DEFAULT now(),
    job_id       uuid REFERENCES notification_jobs (id) ON DELETE SET NULL,
    processed_at timestamptz,
    metadata     jsonb NOT NULL DEFAULT '{}'::jsonb CHECK (jsonb_typeof(metadata) = 'object'),
    CONSTRAINT notification_webhook_events_key UNIQUE (provider, event_key)
);
CREATE INDEX notification_webhook_events_job_idx ON notification_webhook_events (job_id);
CREATE INDEX notification_webhook_events_received_idx ON notification_webhook_events (received_at);

-- The reminder offset lives in businesses.reminder_offset_minutes. No secrets here.
CREATE TABLE notification_settings (
    business_id      uuid PRIMARY KEY REFERENCES businesses (id),
    whatsapp_enabled boolean NOT NULL DEFAULT false,
    reminder_enabled boolean NOT NULL DEFAULT true,
    template_locale  text NOT NULL DEFAULT 'es-CR',
    templates        jsonb NOT NULL DEFAULT '{}'::jsonb CHECK (jsonb_typeof(templates) = 'object'),
    updated_at       timestamptz NOT NULL DEFAULT now()
);
