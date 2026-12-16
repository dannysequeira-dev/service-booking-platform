-- Catalog, professionals, media, assignments and schedules.
-- Local wall-clock intervals are stored as minutes from local midnight, half-open
-- [from, to); 1440 means end of day. Overnight hours are two rows on two days.

CREATE EXTENSION IF NOT EXISTS btree_gist;

CREATE TABLE professionals (
    id                        uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    business_id               uuid NOT NULL REFERENCES businesses (id),
    membership_id             uuid,
    public_display_name       text NOT NULL CHECK (btrim(public_display_name) <> '' AND char_length(public_display_name) <= 120),
    bio                       text NOT NULL DEFAULT '' CHECK (char_length(bio) <= 2000),
    public_profile_published  boolean NOT NULL DEFAULT false,
    publication_authorized_at timestamptz,
    photo_consent_recorded_at timestamptz,
    photo_asset_id            uuid,
    active                    boolean NOT NULL DEFAULT true,
    schedule_version          integer NOT NULL DEFAULT 1 CHECK (schedule_version >= 1),
    version                   integer NOT NULL DEFAULT 1 CHECK (version >= 1),
    created_at                timestamptz NOT NULL DEFAULT now(),
    updated_at                timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT professionals_scope_key UNIQUE (business_id, id),
    FOREIGN KEY (business_id, membership_id) REFERENCES memberships (business_id, id),
    CONSTRAINT professionals_publication_authorized
        CHECK (NOT public_profile_published OR publication_authorized_at IS NOT NULL),
    CONSTRAINT professionals_photo_consent
        CHECK (photo_asset_id IS NULL OR photo_consent_recorded_at IS NOT NULL)
);
CREATE UNIQUE INDEX professionals_membership_key ON professionals (business_id, membership_id)
    WHERE membership_id IS NOT NULL;
CREATE INDEX professionals_listing_idx ON professionals (business_id, active, public_display_name, id);

CREATE TABLE specialties (
    id          uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    business_id uuid NOT NULL REFERENCES businesses (id),
    name        text NOT NULL CHECK (btrim(name) <> '' AND char_length(name) <= 80),
    active      boolean NOT NULL DEFAULT true,
    created_at  timestamptz NOT NULL DEFAULT now(),
    updated_at  timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT specialties_scope_key UNIQUE (business_id, id)
);
CREATE UNIQUE INDEX specialties_name_key ON specialties (business_id, lower(btrim(name)));

CREATE TABLE professional_specialties (
    business_id     uuid NOT NULL,
    professional_id uuid NOT NULL,
    specialty_id    uuid NOT NULL,
    active          boolean NOT NULL DEFAULT true,
    PRIMARY KEY (business_id, professional_id, specialty_id),
    FOREIGN KEY (business_id, professional_id) REFERENCES professionals (business_id, id),
    FOREIGN KEY (business_id, specialty_id) REFERENCES specialties (business_id, id)
);
CREATE INDEX professional_specialties_specialty_idx ON professional_specialties (business_id, specialty_id);

CREATE TABLE professional_media_assets (
    id                        uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    business_id               uuid NOT NULL,
    professional_id           uuid NOT NULL,
    storage_key               text NOT NULL CHECK (storage_key ~ '^[A-Za-z0-9_-]+(\.(jpg|webp))?$'),
    mime_type                 text NOT NULL CHECK (mime_type IN ('image/jpeg', 'image/webp')),
    byte_size                 integer NOT NULL CHECK (byte_size BETWEEN 1 AND 5242880),
    width                     integer NOT NULL CHECK (width BETWEEN 1 AND 8192),
    height                    integer NOT NULL CHECK (height BETWEEN 1 AND 8192),
    sha256                    bytea NOT NULL CHECK (octet_length(sha256) = 32),
    state                     text NOT NULL DEFAULT 'staged' CHECK (state IN ('staged', 'ready', 'retired')),
    uploaded_by_membership_id uuid NOT NULL,
    created_at                timestamptz NOT NULL DEFAULT now(),
    retired_at                timestamptz,
    CONSTRAINT professional_media_scope_key UNIQUE (business_id, id),
    CONSTRAINT professional_media_owner_key UNIQUE (business_id, professional_id, id),
    CONSTRAINT professional_media_storage_key UNIQUE (storage_key),
    FOREIGN KEY (business_id, professional_id) REFERENCES professionals (business_id, id),
    FOREIGN KEY (business_id, uploaded_by_membership_id) REFERENCES memberships (business_id, id),
    CHECK ((state = 'retired') = (retired_at IS NOT NULL))
);
CREATE INDEX professional_media_professional_idx ON professional_media_assets (business_id, professional_id);

-- The published photo must belong to the same professional.
ALTER TABLE professionals
    ADD CONSTRAINT professionals_photo_fk
    FOREIGN KEY (business_id, id, photo_asset_id)
    REFERENCES professional_media_assets (business_id, professional_id, id);

CREATE TABLE services (
    id                       uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    business_id              uuid NOT NULL REFERENCES businesses (id),
    name                     text NOT NULL CHECK (btrim(name) <> '' AND char_length(name) <= 120),
    description              text NOT NULL DEFAULT '' CHECK (char_length(description) <= 2000),
    default_duration_minutes integer CHECK (default_duration_minutes BETWEEN 1 AND 1440),
    default_price_minor      bigint CHECK (default_price_minor >= 0),
    currency                 char(3) CHECK (currency ~ '^[A-Z]{3}$'),
    active                   boolean NOT NULL DEFAULT true,
    version                  integer NOT NULL DEFAULT 1 CHECK (version >= 1),
    created_at               timestamptz NOT NULL DEFAULT now(),
    updated_at               timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT services_scope_key UNIQUE (business_id, id),
    CONSTRAINT services_price_pair CHECK ((default_price_minor IS NULL) = (currency IS NULL))
);
CREATE INDEX services_listing_idx ON services (business_id, active, name, id);

CREATE TABLE professional_services (
    business_id      uuid NOT NULL,
    professional_id  uuid NOT NULL,
    service_id       uuid NOT NULL,
    active           boolean NOT NULL DEFAULT true,
    duration_minutes integer NOT NULL CHECK (duration_minutes BETWEEN 1 AND 1440),
    price_minor      bigint CHECK (price_minor >= 0),
    currency         char(3) CHECK (currency ~ '^[A-Z]{3}$'),
    version          integer NOT NULL DEFAULT 1 CHECK (version >= 1),
    created_at       timestamptz NOT NULL DEFAULT now(),
    updated_at       timestamptz NOT NULL DEFAULT now(),
    PRIMARY KEY (business_id, professional_id, service_id),
    FOREIGN KEY (business_id, professional_id) REFERENCES professionals (business_id, id),
    FOREIGN KEY (business_id, service_id) REFERENCES services (business_id, id),
    CONSTRAINT professional_services_price_pair CHECK ((price_minor IS NULL) = (currency IS NULL))
);
CREATE INDEX professional_services_service_idx ON professional_services (business_id, service_id)
    WHERE active;

CREATE TABLE weekly_hours (
    id              uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    business_id     uuid NOT NULL,
    professional_id uuid NOT NULL,
    weekday         smallint NOT NULL CHECK (weekday BETWEEN 1 AND 7),
    opens_minute    integer NOT NULL CHECK (opens_minute BETWEEN 0 AND 1439),
    closes_minute   integer NOT NULL CHECK (closes_minute BETWEEN 1 AND 1440),
    version         integer NOT NULL DEFAULT 1 CHECK (version >= 1),
    created_at      timestamptz NOT NULL DEFAULT now(),
    updated_at      timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT weekly_hours_scope_key UNIQUE (business_id, id),
    FOREIGN KEY (business_id, professional_id) REFERENCES professionals (business_id, id),
    CHECK (opens_minute < closes_minute),
    CONSTRAINT weekly_hours_disjoint EXCLUDE USING gist (
        business_id WITH =,
        professional_id WITH =,
        weekday WITH =,
        int4range(opens_minute, closes_minute, '[)') WITH &&
    )
);

CREATE TABLE schedule_overrides (
    id              uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    business_id     uuid NOT NULL,
    professional_id uuid NOT NULL,
    local_date      date NOT NULL,
    closed          boolean NOT NULL DEFAULT false,
    created_at      timestamptz NOT NULL DEFAULT now(),
    updated_at      timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT schedule_overrides_scope_key UNIQUE (business_id, id),
    CONSTRAINT schedule_overrides_closed_key UNIQUE (business_id, id, closed),
    CONSTRAINT schedule_overrides_date_key UNIQUE (business_id, professional_id, local_date),
    FOREIGN KEY (business_id, professional_id) REFERENCES professionals (business_id, id)
);

-- override_closed is always false: the composite FK makes intervals on a closed override impossible.
CREATE TABLE override_intervals (
    id              uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    business_id     uuid NOT NULL,
    override_id     uuid NOT NULL,
    override_closed boolean NOT NULL DEFAULT false CHECK (NOT override_closed),
    from_minute     integer NOT NULL CHECK (from_minute BETWEEN 0 AND 1439),
    to_minute       integer NOT NULL CHECK (to_minute BETWEEN 1 AND 1440),
    CONSTRAINT override_intervals_scope_key UNIQUE (business_id, id),
    FOREIGN KEY (business_id, override_id, override_closed)
        REFERENCES schedule_overrides (business_id, id, closed) ON DELETE CASCADE,
    CHECK (from_minute < to_minute),
    CONSTRAINT override_intervals_disjoint EXCLUDE USING gist (
        business_id WITH =,
        override_id WITH =,
        int4range(from_minute, to_minute, '[)') WITH &&
    )
);

CREATE TABLE business_closures (
    id          uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    business_id uuid NOT NULL REFERENCES businesses (id),
    local_date  date NOT NULL,
    reason      text NOT NULL DEFAULT '' CHECK (char_length(reason) <= 500),
    created_at  timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT business_closures_scope_key UNIQUE (business_id, id),
    CONSTRAINT business_closures_date_key UNIQUE (business_id, local_date)
);
