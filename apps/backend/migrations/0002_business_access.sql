-- Businesses, permission catalog, memberships, roles and staff invitations.

CREATE TABLE businesses (
    id                          uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    slug                        text NOT NULL CHECK (slug ~ '^[a-z0-9]+(-[a-z0-9]+)*$' AND char_length(slug) <= 63),
    display_name                text NOT NULL CHECK (btrim(display_name) <> '' AND char_length(display_name) <= 200),
    legal_name                  text CHECK (char_length(legal_name) <= 200),
    contact_email               text CHECK (char_length(contact_email) <= 320),
    contact_phone               text CHECK (char_length(contact_phone) <= 32),
    contact_address             text CHECK (char_length(contact_address) <= 500),
    locale                      text NOT NULL DEFAULT 'es-CR',
    timezone                    text NOT NULL DEFAULT 'America/Costa_Rica' CHECK (timezone <> ''),
    status                      text NOT NULL DEFAULT 'active' CHECK (status IN ('active', 'suspended')),
    theme                       jsonb NOT NULL DEFAULT '{}'::jsonb CHECK (jsonb_typeof(theme) = 'object'),
    lead_minutes                integer NOT NULL DEFAULT 60 CHECK (lead_minutes BETWEEN 0 AND 43200),
    horizon_days                integer NOT NULL DEFAULT 60 CHECK (horizon_days BETWEEN 1 AND 730),
    cancellation_cutoff_minutes integer NOT NULL DEFAULT 1440 CHECK (cancellation_cutoff_minutes BETWEEN 0 AND 43200),
    slot_step_minutes           integer NOT NULL DEFAULT 15 CHECK (slot_step_minutes BETWEEN 5 AND 240),
    reminder_offset_minutes     integer NOT NULL DEFAULT 1440 CHECK (reminder_offset_minutes BETWEEN 1 AND 43200),
    currency                    char(3) NOT NULL DEFAULT 'CRC' CHECK (currency ~ '^[A-Z]{3}$'),
    version                     integer NOT NULL DEFAULT 1 CHECK (version >= 1),
    created_at                  timestamptz NOT NULL DEFAULT now(),
    updated_at                  timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT businesses_slug_key UNIQUE (slug)
);

CREATE TABLE permissions (
    key         text PRIMARY KEY,
    description text NOT NULL,
    owner_only  boolean NOT NULL DEFAULT false
);

INSERT INTO permissions (key, description, owner_only) VALUES
    ('appointments.read.all',        'Read all appointments', false),
    ('appointments.write.all',       'Create, reschedule and cancel all appointments', false),
    ('appointments.read.own',        'Read own appointments', false),
    ('appointments.write.own',       'Create, reschedule and cancel own appointments', false),
    ('appointments.outcome.all',     'Record outcome of any appointment', false),
    ('appointments.outcome.own',     'Record outcome of own appointments', false),
    ('schedule.read.all',            'Read all schedules', false),
    ('schedule.write.all',           'Edit all schedules and closures', false),
    ('schedule.read.own',            'Read own schedule', false),
    ('schedule.write.own',           'Edit own schedule', false),
    ('catalog.read',                 'Read services, professionals and specialties', false),
    ('catalog.write',                'Edit services, professionals and specialties', false),
    ('clients.read.all',             'Read all clients', false),
    ('clients.write.all',            'Edit all clients', false),
    ('clients.read.assigned',        'Read assigned clients', false),
    ('clients.notes.read.all',       'Read all client notes', false),
    ('clients.notes.write.all',      'Edit all client notes', false),
    ('clients.notes.read.assigned',  'Read notes of assigned clients', false),
    ('clients.notes.write.assigned', 'Edit notes of assigned clients', false),
    ('team.read',                    'Read team directory', false),
    ('team.manage',                  'Invite and manage team members', true),
    ('roles.manage',                 'Manage roles and role assignments', true),
    ('settings.read',                'Read business settings', false),
    ('settings.write',               'Edit business settings', false),
    ('notifications.read',           'Read notification status', false),
    ('notifications.retry',          'Retry failed notifications', false),
    ('privacy.manage',               'Handle privacy requests', true),
    ('legal.publish',                'Draft and publish legal documents', true),
    ('audit.read',                   'Read audit log', false);

CREATE TABLE memberships (
    id           uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    business_id  uuid NOT NULL REFERENCES businesses (id),
    user_id      uuid NOT NULL REFERENCES users (id),
    status       text NOT NULL DEFAULT 'invited' CHECK (status IN ('invited', 'active', 'suspended')),
    system_owner boolean NOT NULL DEFAULT false,
    created_at   timestamptz NOT NULL DEFAULT now(),
    updated_at   timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT memberships_scope_key UNIQUE (business_id, id),
    CONSTRAINT memberships_user_key UNIQUE (business_id, user_id),
    CONSTRAINT memberships_owner_not_suspended CHECK (NOT system_owner OR status <> 'suspended')
);
CREATE UNIQUE INDEX memberships_single_owner_key ON memberships (business_id) WHERE system_owner;
CREATE INDEX memberships_user_idx ON memberships (user_id);

CREATE TABLE roles (
    id          uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    business_id uuid NOT NULL REFERENCES businesses (id),
    name        text NOT NULL CHECK (btrim(name) <> '' AND char_length(name) <= 80),
    description text NOT NULL DEFAULT '' CHECK (char_length(description) <= 500),
    protected   boolean NOT NULL DEFAULT false,
    created_at  timestamptz NOT NULL DEFAULT now(),
    updated_at  timestamptz NOT NULL DEFAULT now(),
    CONSTRAINT roles_scope_key UNIQUE (business_id, id)
);
CREATE UNIQUE INDEX roles_name_key ON roles (business_id, lower(btrim(name)));

CREATE TABLE role_permissions (
    business_id    uuid NOT NULL,
    role_id        uuid NOT NULL,
    permission_key text NOT NULL REFERENCES permissions (key),
    PRIMARY KEY (business_id, role_id, permission_key),
    FOREIGN KEY (business_id, role_id) REFERENCES roles (business_id, id) ON DELETE CASCADE
);

-- Reserved permissions may only be held by a protected (system) role.
CREATE FUNCTION role_permissions_guard_owner_only() RETURNS trigger
LANGUAGE plpgsql AS $$
BEGIN
    IF EXISTS (SELECT 1 FROM permissions p WHERE p.key = NEW.permission_key AND p.owner_only)
       AND NOT EXISTS (SELECT 1 FROM roles r
                       WHERE r.business_id = NEW.business_id AND r.id = NEW.role_id AND r.protected) THEN
        RAISE EXCEPTION 'permission % is reserved for the owner', NEW.permission_key
            USING ERRCODE = 'check_violation', CONSTRAINT = 'role_permissions_owner_only';
    END IF;
    RETURN NEW;
END $$;
CREATE TRIGGER role_permissions_owner_only
    BEFORE INSERT OR UPDATE ON role_permissions
    FOR EACH ROW EXECUTE FUNCTION role_permissions_guard_owner_only();

-- A role with members cannot be deleted (no cascade from roles).
CREATE TABLE member_roles (
    business_id   uuid NOT NULL,
    membership_id uuid NOT NULL,
    role_id       uuid NOT NULL,
    PRIMARY KEY (business_id, membership_id, role_id),
    FOREIGN KEY (business_id, membership_id) REFERENCES memberships (business_id, id) ON DELETE CASCADE,
    FOREIGN KEY (business_id, role_id) REFERENCES roles (business_id, id)
);
CREATE INDEX member_roles_role_idx ON member_roles (business_id, role_id);

CREATE TABLE staff_invitations (
    id                       uuid PRIMARY KEY DEFAULT gen_random_uuid(),
    business_id              uuid NOT NULL REFERENCES businesses (id),
    normalized_email         text NOT NULL CHECK (char_length(normalized_email) BETWEEN 3 AND 320),
    token_hash               bytea NOT NULL CHECK (octet_length(token_hash) = 32),
    created_by_membership_id uuid NOT NULL,
    created_at               timestamptz NOT NULL DEFAULT now(),
    expires_at               timestamptz NOT NULL,
    accepted_at              timestamptz,
    revoked_at               timestamptz,
    CONSTRAINT staff_invitations_scope_key UNIQUE (business_id, id),
    CONSTRAINT staff_invitations_token_hash_key UNIQUE (token_hash),
    FOREIGN KEY (business_id, created_by_membership_id) REFERENCES memberships (business_id, id),
    CHECK (expires_at > created_at),
    CHECK (accepted_at IS NULL OR revoked_at IS NULL)
);
-- An expired, unaccepted invitation must be revoked before re-inviting the same address.
CREATE UNIQUE INDEX staff_invitations_pending_key ON staff_invitations (business_id, normalized_email)
    WHERE accepted_at IS NULL AND revoked_at IS NULL;
CREATE INDEX staff_invitations_created_idx ON staff_invitations (business_id, created_at DESC, id);

CREATE TABLE staff_invitation_roles (
    business_id   uuid NOT NULL,
    invitation_id uuid NOT NULL,
    role_id       uuid NOT NULL,
    PRIMARY KEY (business_id, invitation_id, role_id),
    FOREIGN KEY (business_id, invitation_id) REFERENCES staff_invitations (business_id, id) ON DELETE CASCADE,
    FOREIGN KEY (business_id, role_id) REFERENCES roles (business_id, id)
);
