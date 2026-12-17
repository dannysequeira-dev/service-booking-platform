-- Versioned legal documents, acceptances, consents, privacy requests and audit.

CREATE TABLE legal_documents (
    id                   uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    business_id          uuid NOT NULL REFERENCES businesses (id),
    kind                 text NOT NULL CHECK (kind IN ('terms', 'privacy', 'cookies', 'whatsapp_notice')),
    locale               text NOT NULL CHECK (locale ~ '^[a-z]{2}(-[A-Z]{2})?$'),
    version              integer NOT NULL CHECK (version >= 1),
    content              text NOT NULL CHECK (btrim(content) <> '' AND char_length(content) <= 200000),
    content_hash         text NOT NULL CHECK (content_hash ~ '^[0-9a-f]{64}$'),
    status               text NOT NULL DEFAULT 'draft' CHECK (status IN ('draft', 'published', 'superseded')),
    effective_at         timestamptz,
    published_at         timestamptz,
    published_by_user_id uuid REFERENCES users (id),
    created_at           timestamptz NOT NULL DEFAULT now(),
    updated_at           timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT legal_documents_scope_key UNIQUE (business_id, id),
    CONSTRAINT legal_documents_hash_key UNIQUE (business_id, id, content_hash),
    CONSTRAINT legal_documents_version_key UNIQUE (business_id, kind, locale, version),
    CONSTRAINT legal_documents_publication
        CHECK (status = 'draft' OR (effective_at IS NOT NULL AND published_at IS NOT NULL))
);
CREATE INDEX legal_documents_effective_idx ON legal_documents (business_id, kind, locale, effective_at DESC)
    WHERE status = 'published';

-- Published text is evidence: the only permitted change is published -> superseded.
CREATE FUNCTION legal_documents_guard_immutable() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF TG_OP = 'DELETE' THEN
        IF OLD.status <> 'draft' THEN
            RAISE EXCEPTION 'published legal documents are immutable'
                USING ERRCODE = 'check_violation', CONSTRAINT = 'legal_documents_immutable';
        END IF;
        RETURN OLD;
    END IF;
    IF OLD.status <> 'draft' AND NOT (
           OLD.status = 'published' AND NEW.status = 'superseded'
           AND to_jsonb(NEW) - 'status' - 'updated_at' = to_jsonb(OLD) - 'status' - 'updated_at') THEN
        RAISE EXCEPTION 'published legal documents are immutable'
            USING ERRCODE = 'check_violation', CONSTRAINT = 'legal_documents_immutable';
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER legal_documents_immutable
    BEFORE UPDATE OR DELETE ON legal_documents
    FOR EACH ROW EXECUTE FUNCTION legal_documents_guard_immutable();

CREATE TABLE legal_acceptances (
    id            uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    business_id   uuid NOT NULL,
    user_id       uuid NOT NULL REFERENCES users (id),
    document_id   uuid NOT NULL,
    document_hash text NOT NULL,
    action        text NOT NULL CHECK (action IN ('acceptance', 'acknowledgement', 'required_processing_consent')),
    source        text NOT NULL CHECK (source ~ '^[a-z][a-z0-9_]{0,63}$'),
    accepted_at   timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT legal_acceptances_scope_key UNIQUE (business_id, id),
    CONSTRAINT legal_acceptances_dedupe_key UNIQUE (business_id, user_id, document_id, action),
    FOREIGN KEY (business_id, document_id, document_hash)
        REFERENCES legal_documents (business_id, id, content_hash)
);

CREATE TABLE consent_events (
    id            uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    business_id   uuid NOT NULL REFERENCES businesses (id),
    client_id     uuid,
    user_id       uuid REFERENCES users (id),
    purpose       text NOT NULL CHECK (purpose IN
                      ('whatsapp_transactional', 'cookie_analytics', 'cookie_marketing', 'processing_necessary')),
    granted       boolean NOT NULL,
    document_id   uuid,
    phone_e164    text CHECK (phone_e164 ~ '^\+[1-9][0-9]{6,14}$'),
    captured_at   timestamptz NOT NULL DEFAULT now(),
    source        text NOT NULL CHECK (source ~ '^[a-z][a-z0-9_]{0,63}$'),
    actor_user_id uuid REFERENCES users (id),
    evidence      jsonb NOT NULL DEFAULT '{}'::jsonb CHECK (jsonb_typeof(evidence) = 'object'),
    CONSTRAINT consent_events_scope_key UNIQUE (business_id, id),
    FOREIGN KEY (business_id, client_id) REFERENCES clients (business_id, id),
    FOREIGN KEY (business_id, document_id) REFERENCES legal_documents (business_id, id),
    CHECK (client_id IS NOT NULL OR user_id IS NOT NULL)
);
CREATE INDEX consent_events_client_idx ON consent_events (business_id, client_id, purpose, captured_at DESC);
CREATE INDEX consent_events_user_idx ON consent_events (business_id, user_id, purpose, captured_at DESC);

CREATE TABLE privacy_requests (
    id                     uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    business_id            uuid NOT NULL REFERENCES businesses (id),
    requester_user_id      uuid REFERENCES users (id),
    client_id              uuid,
    verified_contact_email text CHECK (char_length(verified_contact_email) <= 320),
    request_type           text NOT NULL CHECK (request_type IN ('access', 'correction', 'deletion', 'withdrawal')),
    details                text CHECK (char_length(details) <= 4000),
    status                 text NOT NULL DEFAULT 'received'
                               CHECK (status IN ('received', 'in_review', 'fulfilled', 'rejected')),
    received_at            timestamptz NOT NULL DEFAULT now(),
    due_at                 timestamptz NOT NULL,
    resolved_at            timestamptz,
    assigned_membership_id uuid,
    outcome                jsonb NOT NULL DEFAULT '{}'::jsonb CHECK (jsonb_typeof(outcome) = 'object'),
    updated_at             timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT privacy_requests_scope_key UNIQUE (business_id, id),
    FOREIGN KEY (business_id, client_id) REFERENCES clients (business_id, id),
    FOREIGN KEY (business_id, assigned_membership_id) REFERENCES memberships (business_id, id),
    CHECK (requester_user_id IS NOT NULL OR client_id IS NOT NULL OR verified_contact_email IS NOT NULL),
    CHECK ((status IN ('fulfilled', 'rejected')) = (resolved_at IS NOT NULL))
);
CREATE INDEX privacy_requests_queue_idx ON privacy_requests (business_id, status, due_at);
CREATE INDEX privacy_requests_requester_idx ON privacy_requests (business_id, requester_user_id, received_at DESC);

-- Append-only through the application; retention may prune. Never store tokens, contacts or note bodies.
CREATE TABLE audit_events (
    id            uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    business_id   uuid NOT NULL REFERENCES businesses (id),
    actor_user_id uuid REFERENCES users (id),
    action        text NOT NULL CHECK (action ~ '^[a-z][a-z0-9_.]{0,99}$'),
    entity_type   text NOT NULL CHECK (entity_type ~ '^[a-z][a-z0-9_]{0,63}$'),
    entity_id     uuid,
    request_id    uuid,
    occurred_at   timestamptz NOT NULL DEFAULT now(),
    metadata      jsonb NOT NULL DEFAULT '{}'::jsonb CHECK (jsonb_typeof(metadata) = 'object'),
    CONSTRAINT audit_events_scope_key UNIQUE (business_id, id)
);
CREATE INDEX audit_events_listing_idx ON audit_events (business_id, occurred_at DESC, id);
CREATE INDEX audit_events_entity_idx ON audit_events (business_id, entity_type, entity_id);
