-- Identity (global, not business scoped) and rate limiting.
-- updated_at columns are maintained by the application.

CREATE TABLE users (
    id                uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    email             text NOT NULL CHECK (char_length(email) BETWEEN 3 AND 320),
    email_normalized  text NOT NULL CHECK (char_length(email_normalized) BETWEEN 3 AND 320
                          AND email_normalized = btrim(email_normalized)
                          AND email_normalized !~ '[A-Z]'),
    display_name      text NOT NULL DEFAULT '' CHECK (char_length(display_name) <= 250),
    email_verified_at timestamptz,
    status            text NOT NULL DEFAULT 'pending' CHECK (status IN ('pending', 'active', 'suspended')),
    anonymized_at     timestamptz,
    created_at        timestamptz NOT NULL DEFAULT now(),
    updated_at        timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT users_email_normalized_key UNIQUE (email_normalized)
);

-- Absent for OIDC-only accounts.
CREATE TABLE password_credentials (
    user_id       uuid PRIMARY KEY REFERENCES users (id) ON DELETE CASCADE,
    password_hash text NOT NULL CHECK (password_hash LIKE '$argon2id$%'),
    updated_at    timestamptz NOT NULL DEFAULT now()
);

CREATE TABLE external_identities (
    id        uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id   uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    provider  text NOT NULL CHECK (provider ~ '^[a-z][a-z0-9_-]{0,31}$'),
    issuer    text NOT NULL CHECK (issuer <> ''),
    subject   text NOT NULL CHECK (subject <> ''),
    linked_at timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT external_identities_subject_key UNIQUE (provider, issuer, subject)
);
CREATE INDEX external_identities_user_idx ON external_identities (user_id);

CREATE TABLE sessions (
    id                  uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id             uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    token_hash          bytea NOT NULL CHECK (octet_length(token_hash) = 32),
    csrf_token_hash     bytea NOT NULL CHECK (octet_length(csrf_token_hash) = 32),
    created_at          timestamptz NOT NULL DEFAULT now(),
    last_seen_at        timestamptz NOT NULL DEFAULT now(),
    reauthenticated_at  timestamptz,
    idle_expires_at     timestamptz NOT NULL,
    absolute_expires_at timestamptz NOT NULL,
    revoked_at          timestamptz,
    CONSTRAINT sessions_token_hash_key UNIQUE (token_hash),
    CHECK (idle_expires_at <= absolute_expires_at)
);
CREATE INDEX sessions_user_idx ON sessions (user_id) WHERE revoked_at IS NULL;
CREATE INDEX sessions_expiry_idx ON sessions (absolute_expires_at);

CREATE TABLE identity_tokens (
    id           uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    user_id      uuid NOT NULL REFERENCES users (id) ON DELETE CASCADE,
    purpose      text NOT NULL CHECK (purpose IN ('verify_email', 'reset_password')),
    token_hash   bytea NOT NULL CHECK (octet_length(token_hash) = 32),
    target_email text NOT NULL,
    created_at   timestamptz NOT NULL DEFAULT now(),
    expires_at   timestamptz NOT NULL,
    consumed_at  timestamptz,
    revoked_at   timestamptz,
    CONSTRAINT identity_tokens_token_hash_key UNIQUE (token_hash),
    CHECK (expires_at > created_at)
);
CREATE INDEX identity_tokens_user_idx ON identity_tokens (user_id, purpose)
    WHERE consumed_at IS NULL AND revoked_at IS NULL;
CREATE INDEX identity_tokens_expiry_idx ON identity_tokens (expires_at);

CREATE TABLE oidc_transactions (
    id                   uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    state_hash           bytea NOT NULL CHECK (octet_length(state_hash) = 32),
    nonce                text NOT NULL CHECK (nonce <> ''),
    pkce_verifier_enc    bytea NOT NULL,
    provider             text NOT NULL CHECK (provider ~ '^[a-z][a-z0-9_-]{0,31}$'),
    browser_binding_hash bytea NOT NULL CHECK (octet_length(browser_binding_hash) = 32),
    return_key           text NOT NULL CHECK (return_key ~ '^[a-z][a-z0-9_-]{0,63}$'),
    linking_user_id      uuid REFERENCES users (id) ON DELETE CASCADE,
    created_at           timestamptz NOT NULL DEFAULT now(),
    expires_at           timestamptz NOT NULL,
    consumed_at          timestamptz,
    CONSTRAINT oidc_transactions_state_hash_key UNIQUE (state_hash)
);
CREATE INDEX oidc_transactions_expiry_idx ON oidc_transactions (expires_at);

-- key_hash is a keyed hash of scope + subject; never a raw IP or email.
CREATE TABLE rate_limits (
    key_hash     bytea NOT NULL,
    window_start timestamptz NOT NULL,
    count        integer NOT NULL DEFAULT 1 CHECK (count >= 0),
    expires_at   timestamptz NOT NULL,
    PRIMARY KEY (key_hash, window_start)
);
CREATE INDEX rate_limits_expiry_idx ON rate_limits (expires_at);
