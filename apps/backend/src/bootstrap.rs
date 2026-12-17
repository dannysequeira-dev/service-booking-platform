//! Operator commands: guarded first-owner bootstrap and development demo data.

use anyhow::{bail, Context};
use sha2::{Digest, Sha256};
use sqlx::{PgConnection, PgPool};
use uuid::Uuid;

use crate::{
    config::{AppEnv, Config},
    modules::{
        access::{invitations, perm},
        audit, businesses,
    },
    shared::validate::{normalize_email, Errors},
};

const RECEPTION: &[&str] = &[
    perm::APPOINTMENTS_READ_ALL,
    perm::APPOINTMENTS_WRITE_ALL,
    perm::APPOINTMENTS_OUTCOME_ALL,
    perm::SCHEDULE_READ_ALL,
    perm::CATALOG_READ,
    perm::CLIENTS_READ_ALL,
    perm::CLIENTS_WRITE_ALL,
    perm::CLIENTS_READ_ASSIGNED,
    perm::SETTINGS_READ,
    perm::NOTIFICATIONS_READ,
];

const PROFESSIONAL: &[&str] = &[
    perm::APPOINTMENTS_READ_OWN,
    perm::APPOINTMENTS_WRITE_OWN,
    perm::APPOINTMENTS_OUTCOME_OWN,
    perm::SCHEDULE_READ_OWN,
    perm::CATALOG_READ,
    perm::CLIENTS_READ_ASSIGNED,
];

/// Idempotent: creates the business if missing, with its default editable roles.
async fn ensure_business(conn: &mut PgConnection, slug: &str, name: &str) -> anyhow::Result<Uuid> {
    let created: Option<Uuid> = sqlx::query_scalar(
        "INSERT INTO businesses (slug, display_name) VALUES ($1, $2)
         ON CONFLICT (slug) DO NOTHING RETURNING id",
    )
    .bind(slug)
    .bind(name)
    .fetch_optional(&mut *conn)
    .await?;
    let Some(id) = created else {
        return Ok(
            sqlx::query_scalar("SELECT id FROM businesses WHERE slug = $1")
                .bind(slug)
                .fetch_one(conn)
                .await?,
        );
    };
    sqlx::query("INSERT INTO notification_settings (business_id) VALUES ($1)")
        .bind(id)
        .execute(&mut *conn)
        .await?;
    for (role, permissions) in [("Recepción", RECEPTION), ("Profesional", PROFESSIONAL)] {
        let role_id: Uuid = sqlx::query_scalar(
            "INSERT INTO roles (business_id, name) VALUES ($1, $2) RETURNING id",
        )
        .bind(id)
        .bind(role)
        .fetch_one(&mut *conn)
        .await?;
        sqlx::query(
            "INSERT INTO role_permissions (business_id, role_id, permission_key)
             SELECT $1, $2, unnest($3::text[])",
        )
        .bind(id)
        .bind(role_id)
        .bind(permissions)
        .execute(&mut *conn)
        .await?;
    }
    Ok(id)
}

/// Creates the business, a pending owner membership and an emailed invitation.
/// No password is set. Refuses once any owner exists unless `new_business` is set
/// (and always for a business that has one); re-running for the same, still pending,
/// address only replaces the invitation.
pub async fn bootstrap_owner(
    pool: &PgPool,
    config: &Config,
    email: &str,
    slug: &str,
    new_business: bool,
) -> anyhow::Result<()> {
    let mut errors = Errors::default();
    let email = errors.email("email", email);
    if errors.finish().is_err() {
        bail!("--email is not a valid address");
    }
    if !businesses::valid_slug(slug) {
        bail!("--business-slug must be lowercase letters, digits and hyphens");
    }
    let normalized = normalize_email(&email);
    let mut tx = pool.begin().await?;
    // Serializes concurrent bootstrap runs.
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('bootstrap-owner'))")
        .execute(&mut *tx)
        .await?;
    let business_id = ensure_business(&mut tx, slug, slug).await?;
    let owner: Option<(Uuid, String, String)> = sqlx::query_as(
        "SELECT m.id, m.status, u.email_normalized FROM memberships m
         JOIN users u ON u.id = m.user_id WHERE m.business_id = $1 AND m.system_owner",
    )
    .bind(business_id)
    .fetch_optional(&mut *tx)
    .await?;
    let membership_id = match owner {
        Some((id, status, existing)) if status == "invited" && existing == normalized => id,
        Some(_) => bail!("an owner already exists for this business"),
        None => {
            let elsewhere: bool =
                sqlx::query_scalar("SELECT EXISTS (SELECT 1 FROM memberships WHERE system_owner)")
                    .fetch_one(&mut *tx)
                    .await?;
            if elsewhere && !new_business {
                bail!("a system owner already exists; pass --new-business to add a business");
            }
            sqlx::query(
                "INSERT INTO users (email, email_normalized) VALUES ($1, $2)
                 ON CONFLICT (email_normalized) DO NOTHING",
            )
            .bind(&email)
            .bind(&normalized)
            .execute(&mut *tx)
            .await?;
            sqlx::query_scalar(
                "INSERT INTO memberships (business_id, user_id, system_owner)
                 SELECT $1, id, true FROM users WHERE email_normalized = $2
                 ON CONFLICT (business_id, user_id) DO UPDATE SET system_owner = true
                 RETURNING id",
            )
            .bind(business_id)
            .bind(&normalized)
            .fetch_one(&mut *tx)
            .await?
        }
    };
    let name: String = sqlx::query_scalar("SELECT display_name FROM businesses WHERE id = $1")
        .bind(business_id)
        .fetch_one(&mut *tx)
        .await?;
    invitations::issue(
        &mut tx,
        config,
        business_id,
        &name,
        &email,
        membership_id,
        &[],
    )
    .await
    .context("cannot create the owner invitation")?;
    audit::record(
        &mut tx,
        business_id,
        None,
        "owner.bootstrapped",
        "membership",
        membership_id,
        serde_json::json!({}),
    )
    .await?;
    tx.commit().await?;
    Ok(())
}

const DEMO_DOCUMENTS: [(&str, &str); 4] = [
    (
        "terms",
        include_str!("../fixtures/legal/terms.es-CR.demo.md"),
    ),
    (
        "privacy",
        include_str!("../fixtures/legal/privacy.es-CR.demo.md"),
    ),
    (
        "cookies",
        include_str!("../fixtures/legal/cookies.es-CR.demo.md"),
    ),
    (
        "whatsapp_notice",
        include_str!("../fixtures/legal/whatsapp.es-CR.demo.md"),
    ),
];

/// Development data only: business `demo-salon` and clearly marked DEMO documents.
pub async fn seed_demo(pool: &PgPool, env: AppEnv) -> anyhow::Result<()> {
    if env == AppEnv::Production {
        bail!("seed-demo is refused when APP_ENV=production");
    }
    let mut tx = pool.begin().await?;
    sqlx::query("SELECT pg_advisory_xact_lock(hashtext('seed-demo'))")
        .execute(&mut *tx)
        .await?;
    let business_id = ensure_business(&mut tx, "demo-salon", "Salón Demo").await?;
    // Bootstrap may have created it first with the slug as a placeholder name.
    sqlx::query(
        "UPDATE businesses SET display_name = 'Salón Demo', updated_at = now()
         WHERE id = $1 AND display_name = slug",
    )
    .bind(business_id)
    .execute(&mut *tx)
    .await?;
    for (kind, content) in DEMO_DOCUMENTS {
        let hash: String = Sha256::digest(content.as_bytes())
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect();
        sqlx::query(
            "INSERT INTO legal_documents (business_id, kind, locale, version, content,
                 content_hash, status, effective_at, published_at)
             SELECT $1, $2, 'es-CR', 1, $3, $4, 'published', now(), now()
             WHERE NOT EXISTS (SELECT 1 FROM legal_documents
                               WHERE business_id = $1 AND kind = $2 AND locale = 'es-CR')",
        )
        .bind(business_id)
        .bind(kind)
        .bind(content)
        .bind(hash)
        .execute(&mut *tx)
        .await?;
    }
    demo_catalog(&mut tx, business_id).await?;
    tx.commit().await?;
    Ok(())
}

/// Name, price in minor units.
const DEMO_SERVICES: [(&str, i64); 3] = [
    ("Uñas", 800_000),
    ("Corte de pelo", 600_000),
    ("Tinte", 1_800_000),
];

/// Synthetic professionals with their duration per demo service (same order).
const DEMO_PROFESSIONALS: [(&str, &str, [Option<i32>; 3]); 3] = [
    (
        "Ana (demo)",
        "Perfil ficticio de demostración: uñas, corte y color.",
        [Some(60), Some(45), Some(75)],
    ),
    (
        "Leo (demo)",
        "Perfil ficticio de demostración: color y corte rápido.",
        [Some(45), Some(30), Some(90)],
    ),
    (
        "Sole (demo)",
        "Perfil ficticio de demostración: solo corte.",
        [None, Some(30), None],
    ),
];

/// Runs once per business: skipped as soon as any service or professional exists,
/// so rows an operator has edited are never rewritten.
async fn demo_catalog(conn: &mut PgConnection, business_id: Uuid) -> anyhow::Result<()> {
    let existing: i64 = sqlx::query_scalar(
        "SELECT (SELECT count(*) FROM services WHERE business_id = $1)
              + (SELECT count(*) FROM professionals WHERE business_id = $1)",
    )
    .bind(business_id)
    .fetch_one(&mut *conn)
    .await?;
    if existing > 0 {
        return Ok(());
    }
    sqlx::query("UPDATE notification_settings SET whatsapp_enabled = true WHERE business_id = $1")
        .bind(business_id)
        .execute(&mut *conn)
        .await?;
    let mut services = Vec::new();
    for (name, price) in DEMO_SERVICES {
        let id: Uuid = sqlx::query_scalar(
            "INSERT INTO services (business_id, name, default_price_minor, currency)
             SELECT id, $2, $3, currency FROM businesses WHERE id = $1 RETURNING id",
        )
        .bind(business_id)
        .bind(name)
        .bind(price)
        .fetch_one(&mut *conn)
        .await?;
        services.push((id, name));
    }
    for (name, bio, durations) in DEMO_PROFESSIONALS {
        let professional: Uuid = sqlx::query_scalar(
            "INSERT INTO professionals (business_id, public_display_name, bio,
                 public_profile_published, publication_authorized_at)
             VALUES ($1, $2, $3, true, now()) RETURNING id",
        )
        .bind(business_id)
        .bind(name)
        .bind(bio)
        .fetch_one(&mut *conn)
        .await?;
        for ((service_id, specialty), duration) in services.iter().zip(durations) {
            let Some(duration) = duration else { continue };
            sqlx::query(
                "INSERT INTO professional_services
                     (business_id, professional_id, service_id, duration_minutes)
                 VALUES ($1, $2, $3, $4)",
            )
            .bind(business_id)
            .bind(professional)
            .bind(service_id)
            .bind(duration)
            .execute(&mut *conn)
            .await?;
            let specialty_id: Uuid = sqlx::query_scalar(
                "INSERT INTO specialties (business_id, name) VALUES ($1, $2)
                 ON CONFLICT (business_id, lower(btrim(name))) DO UPDATE SET name = specialties.name
                 RETURNING id",
            )
            .bind(business_id)
            .bind(specialty)
            .fetch_one(&mut *conn)
            .await?;
            sqlx::query(
                "INSERT INTO professional_specialties (business_id, professional_id, specialty_id)
                 VALUES ($1, $2, $3)",
            )
            .bind(business_id)
            .bind(professional)
            .bind(specialty_id)
            .execute(&mut *conn)
            .await?;
        }
        // Monday to Saturday, 09:00-18:00 with lunch 13:00-14:00.
        sqlx::query(
            "INSERT INTO weekly_hours
                 (business_id, professional_id, weekday, opens_minute, closes_minute)
             SELECT $1, $2, day, hours.opens, hours.closes
             FROM generate_series(1, 6) AS day,
                  (VALUES (540, 780), (840, 1080)) AS hours(opens, closes)",
        )
        .bind(business_id)
        .bind(professional)
        .execute(&mut *conn)
        .await?;
    }
    Ok(())
}
