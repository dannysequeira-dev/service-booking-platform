//! Environment configuration. Errors name variables, never their values.

use std::{collections::HashMap, fmt, net::SocketAddr, str::FromStr};

use chrono_tz::Tz;
use sha2::{Digest, Sha256};
use url::Url;

const MIN_SECRET_LEN: usize = 32;

#[derive(Clone)]
pub struct Secret(String);

impl Secret {
    pub fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(***)")
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AppEnv {
    Development,
    Test,
    Production,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum EmailDriver {
    Smtp,
    Fake,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SmtpTls {
    None,
    StartTls,
    Tls,
}

#[derive(Debug, Clone)]
pub struct SmtpConfig {
    pub host: String,
    pub port: u16,
    pub tls: SmtpTls,
    pub credentials: Option<(String, Secret)>,
}

#[derive(Debug, Clone)]
pub struct EmailConfig {
    pub driver: EmailDriver,
    pub from: String,
    /// Present when `driver` is `Smtp`.
    pub smtp: Option<SmtpConfig>,
}

#[derive(Debug, Clone)]
pub struct OidcConfig {
    pub client_id: String,
    pub client_secret: Secret,
    /// Discovery base: `{issuer}/.well-known/openid-configuration`.
    pub issuer: String,
    /// A non-production stand-in replaces the real provider (plain HTTP allowed).
    pub mock: bool,
}

#[derive(Debug, Clone)]
pub struct MetaWhatsAppConfig {
    pub graph_api_version: String,
    pub phone_number_id: String,
    pub access_token: Secret,
    pub app_secret: Secret,
    pub webhook_verify_token: Secret,
    pub template_locale: String,
    pub template_confirmation: String,
    pub template_rescheduled: String,
    pub template_cancelled: String,
    pub template_reminder: String,
}

#[derive(Debug, Clone)]
pub enum WhatsAppConfig {
    Disabled,
    Fake,
    Meta(Box<MetaWhatsAppConfig>),
}

#[derive(Debug, Clone)]
pub struct WorkerConfig {
    pub poll_seconds: u64,
    pub max_attempts: u32,
}

#[derive(Debug, Clone)]
pub struct Config {
    pub app_env: AppEnv,
    /// Base for redirects and email links.
    pub public_base_url: Url,
    /// Serialized origin, compared against the `Origin` header.
    pub public_origin: String,
    pub api_bind: SocketAddr,
    pub database_url: Secret,
    pub session_secret: Secret,
    job_key: Secret,
    pub session_idle_minutes: u64,
    pub session_absolute_hours: u64,
    pub default_locale: String,
    pub default_timezone: Tz,
    pub log_level: String,
    pub media_path: String,
    pub email: EmailConfig,
    pub google_oidc: Option<OidcConfig>,
    pub microsoft_oidc: Option<OidcConfig>,
    pub microsoft_tenant_mode: String,
    pub whatsapp: WhatsAppConfig,
    pub worker: WorkerConfig,
}

#[derive(Debug, thiserror::Error)]
#[error("invalid configuration: {}", .0.join("; "))]
pub struct ConfigError(pub Vec<String>);

struct Source<'a> {
    vars: &'a HashMap<String, String>,
    errors: Vec<String>,
}

impl Source<'_> {
    fn fail(&mut self, message: impl Into<String>) {
        self.errors.push(message.into());
    }

    /// Empty values count as unset.
    fn optional(&self, name: &str) -> Option<String> {
        self.vars.get(name).filter(|v| !v.is_empty()).cloned()
    }

    fn or(&self, name: &str, default: &str) -> String {
        self.optional(name).unwrap_or_else(|| default.to_owned())
    }

    fn required(&mut self, name: &str) -> String {
        self.optional(name).unwrap_or_else(|| {
            self.fail(format!("{name} is required"));
            String::new()
        })
    }

    fn number<T: FromStr + PartialOrd>(&mut self, name: &str, default: T, min: T, max: T) -> T {
        let Some(raw) = self.optional(name) else {
            return default;
        };
        match raw.parse::<T>() {
            Ok(value) if value >= min && value <= max => value,
            _ => {
                self.fail(format!("{name} is not a number in the allowed range"));
                default
            }
        }
    }

    fn flag(&mut self, name: &str) -> bool {
        match self.or(name, "false").as_str() {
            "true" => true,
            "false" => false,
            _ => {
                self.fail(format!("{name} must be true or false"));
                false
            }
        }
    }

    fn secret(&mut self, name: &str, production: bool) -> Secret {
        let value = self.required(name);
        if !value.is_empty() && value.len() < MIN_SECRET_LEN {
            self.fail(format!(
                "{name} must be at least {MIN_SECRET_LEN} characters"
            ));
        }
        if production && is_placeholder(&value) {
            self.fail(format!("{name} is a placeholder"));
        }
        Secret(value)
    }
}

fn is_placeholder(value: &str) -> bool {
    let lower = value.to_ascii_lowercase();
    ["change_me", "changeme", "replace_me", "placeholder"]
        .iter()
        .any(|marker| lower.contains(marker))
}

impl Config {
    pub fn from_env() -> Result<Self, ConfigError> {
        let vars = std::env::vars_os()
            .filter_map(|(k, v)| Some((k.into_string().ok()?, v.into_string().ok()?)))
            .collect();
        Self::from_vars(&vars)
    }

    /// Key for authenticated encryption of delayed job payloads.
    pub fn job_encryption_key(&self) -> [u8; 32] {
        Sha256::digest(self.job_key.expose().as_bytes()).into()
    }

    pub fn from_vars(vars: &HashMap<String, String>) -> Result<Self, ConfigError> {
        let mut s = Source {
            vars,
            errors: Vec::new(),
        };
        let app_env = match s.required("APP_ENV").as_str() {
            "development" => AppEnv::Development,
            "test" => AppEnv::Test,
            "production" => AppEnv::Production,
            _ => {
                s.fail("APP_ENV must be development, test or production");
                AppEnv::Production
            }
        };
        let production = app_env == AppEnv::Production;

        let raw_url = s.required("PUBLIC_BASE_URL");
        let parsed = parse_base_url(&raw_url);
        if parsed.is_none() {
            s.fail("PUBLIC_BASE_URL must be scheme://host[:port] without path, query or userinfo");
        }
        if production && parsed.as_ref().is_some_and(|u| u.scheme() != "https") {
            s.fail("PUBLIC_BASE_URL must use https in production");
        }
        if production && s.optional("TLS_MODE").is_some_and(|m| m != "trusted-ca") {
            s.fail("TLS_MODE must be trusted-ca in production");
        }

        let api_bind = s
            .or("API_BIND", "0.0.0.0:8081")
            .parse()
            .unwrap_or_else(|_| {
                s.fail("API_BIND must be ip:port");
                SocketAddr::from(([127, 0, 0, 1], 8081))
            });

        let database_url = s.required("DATABASE_URL");
        if !database_url.is_empty()
            && !database_url.starts_with("postgres://")
            && !database_url.starts_with("postgresql://")
        {
            s.fail("DATABASE_URL must be a postgres URL");
        }
        if production && is_placeholder(&database_url) {
            s.fail("DATABASE_URL contains a placeholder");
        }

        let session_secret = s.secret("SESSION_SIGNING_SECRET", production);
        let job_key = s.secret("JOB_PAYLOAD_ENCRYPTION_KEY", production);
        if !job_key.0.is_empty() && job_key.0 == session_secret.0 {
            s.fail("JOB_PAYLOAD_ENCRYPTION_KEY must differ from SESSION_SIGNING_SECRET");
        }

        let session_idle_minutes = s.number("SESSION_IDLE_MINUTES", 480, 5, 10_080);
        let session_absolute_hours = s.number("SESSION_ABSOLUTE_HOURS", 168, 1, 2_160);
        if session_idle_minutes > session_absolute_hours * 60 {
            s.fail("SESSION_IDLE_MINUTES exceeds the absolute session lifetime");
        }

        let default_timezone = s
            .or("APP_DEFAULT_TIMEZONE", "America/Costa_Rica")
            .parse::<Tz>()
            .unwrap_or_else(|_| {
                s.fail("APP_DEFAULT_TIMEZONE is not an IANA timezone");
                Tz::UTC
            });
        let log_level = s.or("APP_LOG_LEVEL", "info");
        if !["error", "warn", "info", "debug", "trace"].contains(&log_level.as_str()) {
            s.fail("APP_LOG_LEVEL is not a log level");
        }
        if s.or("MEDIA_STORAGE_DRIVER", "local") != "local" {
            s.fail("MEDIA_STORAGE_DRIVER supports only local");
        }
        let media_path = s.or("MEDIA_STORAGE_PATH", "/var/lib/appointments/media");
        if !media_path.starts_with('/') || media_path.split('/').any(|part| part == "..") {
            s.fail("MEDIA_STORAGE_PATH must be an absolute path");
        }

        let email = email_config(&mut s, production);
        let microsoft_tenant_mode = s.or("MICROSOFT_TENANT_MODE", "common");
        if !["common", "organizations", "consumers"].contains(&microsoft_tenant_mode.as_str())
            && uuid::Uuid::parse_str(&microsoft_tenant_mode).is_err()
        {
            s.fail("MICROSOFT_TENANT_MODE must be common, organizations, consumers or a tenant id");
        }
        let google_oidc = oidc_config(&mut s, "GOOGLE", "https://accounts.google.com", production);
        let microsoft_login = "https://login.microsoftonline.com";
        let microsoft_oidc =
            oidc_config(&mut s, "MICROSOFT", microsoft_login, production).map(|mut oidc| {
                oidc.issuer = format!("{}/{microsoft_tenant_mode}/v2.0", oidc.issuer);
                oidc
            });
        let whatsapp = whatsapp_config(&mut s, production);
        let worker = WorkerConfig {
            poll_seconds: s.number("WORKER_POLL_SECONDS", 5, 1, 60),
            max_attempts: s.number("WORKER_MAX_ATTEMPTS", 5, 1, 20),
        };
        let default_locale = s.or("APP_DEFAULT_LOCALE", "es-CR");

        let Some(public_base_url) = parsed.filter(|_| s.errors.is_empty()) else {
            return Err(ConfigError(s.errors));
        };
        Ok(Self {
            app_env,
            public_origin: public_base_url.origin().ascii_serialization(),
            public_base_url,
            api_bind,
            database_url: Secret(database_url),
            session_secret,
            job_key,
            session_idle_minutes,
            session_absolute_hours,
            default_locale,
            default_timezone,
            log_level,
            media_path,
            email,
            google_oidc,
            microsoft_oidc,
            microsoft_tenant_mode,
            whatsapp,
            worker,
        })
    }
}

fn parse_base_url(raw: &str) -> Option<Url> {
    if raw.chars().any(|c| c.is_whitespace() || c == ';') {
        return None;
    }
    let url = Url::parse(raw).ok()?;
    let plain = matches!(url.scheme(), "http" | "https")
        && url.host_str().is_some()
        && url.username().is_empty()
        && url.password().is_none()
        && url.path() == "/"
        && url.query().is_none()
        && url.fragment().is_none();
    plain.then_some(url)
}

fn email_config(s: &mut Source<'_>, production: bool) -> EmailConfig {
    let driver = match s.or("EMAIL_DRIVER", "smtp").as_str() {
        "smtp" => EmailDriver::Smtp,
        "fake" => EmailDriver::Fake,
        _ => {
            s.fail("EMAIL_DRIVER must be smtp or fake");
            EmailDriver::Smtp
        }
    };
    if production && driver == EmailDriver::Fake {
        s.fail("EMAIL_DRIVER fake is not allowed in production");
    }
    let from = s.required("EMAIL_FROM");
    if !from.is_empty() && from.parse::<lettre::message::Mailbox>().is_err() {
        s.fail("EMAIL_FROM is not a valid mailbox");
    }
    let smtp = (driver == EmailDriver::Smtp).then(|| smtp_config(s, production));
    EmailConfig { driver, from, smtp }
}

fn smtp_config(s: &mut Source<'_>, production: bool) -> SmtpConfig {
    let host = s.required("SMTP_HOST");
    let port = s.number("SMTP_PORT", 587, 1, u16::MAX);
    let tls = match s.or("SMTP_TLS", "starttls").as_str() {
        "none" => SmtpTls::None,
        "starttls" => SmtpTls::StartTls,
        "tls" => SmtpTls::Tls,
        _ => {
            s.fail("SMTP_TLS must be none, starttls or tls");
            SmtpTls::StartTls
        }
    };
    if production && tls == SmtpTls::None {
        s.fail("SMTP_TLS is required in production");
    }
    if production && host.eq_ignore_ascii_case("mailpit") {
        s.fail("SMTP_HOST mailpit is a development transport");
    }
    let credentials = match (s.optional("SMTP_USERNAME"), s.optional("SMTP_PASSWORD")) {
        (Some(user), Some(password)) => {
            if production && is_placeholder(&password) {
                s.fail("SMTP_PASSWORD is a placeholder");
            }
            Some((user, Secret(password)))
        }
        (None, None) => None,
        _ => {
            s.fail("SMTP_USERNAME and SMTP_PASSWORD must be set together");
            None
        }
    };
    SmtpConfig {
        host,
        port,
        tls,
        credentials,
    }
}

fn oidc_config(
    s: &mut Source<'_>,
    prefix: &str,
    real_issuer: &str,
    production: bool,
) -> Option<OidcConfig> {
    let mock = s.optional(&format!("{prefix}_OIDC_ISSUER"));
    if production && mock.is_some() {
        s.fail(format!(
            "{prefix}_OIDC_ISSUER override is not allowed in production"
        ));
    }
    if !s.flag(&format!("{prefix}_OIDC_ENABLED")) {
        return None;
    }
    let client_id = s.required(&format!("{prefix}_CLIENT_ID"));
    let client_secret = s.required(&format!("{prefix}_CLIENT_SECRET"));
    if production && (is_placeholder(&client_id) || is_placeholder(&client_secret)) {
        s.fail(format!("{prefix} OIDC credentials are placeholders"));
    }
    Some(OidcConfig {
        client_id,
        client_secret: Secret(client_secret),
        mock: mock.is_some(),
        issuer: mock
            .as_deref()
            .unwrap_or(real_issuer)
            .trim_end_matches('/')
            .to_owned(),
    })
}

fn whatsapp_config(s: &mut Source<'_>, production: bool) -> WhatsAppConfig {
    match s.or("WHATSAPP_DRIVER", "disabled").as_str() {
        "disabled" => WhatsAppConfig::Disabled,
        "fake" => {
            if production {
                s.fail("WHATSAPP_DRIVER fake is not allowed in production");
            }
            WhatsAppConfig::Fake
        }
        "meta" => {
            let mut get = |suffix: &str| {
                let name = format!("WHATSAPP_{suffix}");
                let value = s.required(&name);
                if production && is_placeholder(&value) {
                    s.fail(format!("{name} is a placeholder"));
                }
                value
            };
            let meta = MetaWhatsAppConfig {
                graph_api_version: get("GRAPH_API_VERSION"),
                phone_number_id: get("PHONE_NUMBER_ID"),
                access_token: Secret(get("ACCESS_TOKEN")),
                app_secret: Secret(get("APP_SECRET")),
                webhook_verify_token: Secret(get("WEBHOOK_VERIFY_TOKEN")),
                template_locale: get("TEMPLATE_LOCALE"),
                template_confirmation: get("TEMPLATE_CONFIRMATION"),
                template_rescheduled: get("TEMPLATE_RESCHEDULED"),
                template_cancelled: get("TEMPLATE_CANCELLED"),
                template_reminder: get("TEMPLATE_REMINDER"),
            };
            // Both become URL path segments.
            let digits = |v: &str| !v.is_empty() && v.bytes().all(|b| b.is_ascii_digit());
            let version = &meta.graph_api_version;
            if !version.is_empty()
                && !version
                    .strip_prefix('v')
                    .and_then(|v| v.split_once('.'))
                    .is_some_and(|(major, minor)| digits(major) && digits(minor))
            {
                s.fail("WHATSAPP_GRAPH_API_VERSION must look like v00.0");
            }
            if !meta.phone_number_id.is_empty() && !digits(&meta.phone_number_id) {
                s.fail("WHATSAPP_PHONE_NUMBER_ID must be numeric");
            }
            WhatsAppConfig::Meta(Box::new(meta))
        }
        _ => {
            s.fail("WHATSAPP_DRIVER must be disabled, fake or meta");
            WhatsAppConfig::Disabled
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn vars(pairs: &[(&str, &str)]) -> HashMap<String, String> {
        pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), (*v).to_owned()))
            .collect()
    }

    fn development() -> HashMap<String, String> {
        vars(&[
            ("APP_ENV", "development"),
            ("PUBLIC_BASE_URL", "https://localhost:8443"),
            ("DATABASE_URL", "postgresql://u:p@db:5432/app"),
            ("SESSION_SIGNING_SECRET", &"s".repeat(32)),
            ("JOB_PAYLOAD_ENCRYPTION_KEY", &"k".repeat(32)),
            ("EMAIL_FROM", "appointments@example.test"),
            ("SMTP_HOST", "mailpit"),
            ("SMTP_PORT", "1025"),
            ("SMTP_TLS", "none"),
        ])
    }

    fn production() -> HashMap<String, String> {
        let mut v = development();
        v.extend(vars(&[
            ("APP_ENV", "production"),
            ("PUBLIC_BASE_URL", "https://appointments.example.com"),
            ("SMTP_HOST", "smtp.example.com"),
            ("SMTP_TLS", "starttls"),
        ]));
        v
    }

    fn errors(base: HashMap<String, String>, name: &str, value: &str) -> String {
        let mut v = base;
        v.insert(name.to_owned(), value.to_owned());
        Config::from_vars(&v).expect_err(name).to_string()
    }

    #[test]
    fn accepts_valid_profiles() {
        let config = Config::from_vars(&development()).unwrap();
        assert_eq!(config.public_origin, "https://localhost:8443");
        assert_eq!(config.session_idle_minutes, 480);
        assert!(Config::from_vars(&production()).is_ok());
    }

    #[test]
    fn production_fails_closed() {
        let placeholder = "CHANGE_ME_GENERATE_RANDOM_CHANGE_ME";
        for (name, value) in [
            ("PUBLIC_BASE_URL", "http://appointments.example.com"),
            ("SESSION_SIGNING_SECRET", placeholder),
            ("JOB_PAYLOAD_ENCRYPTION_KEY", placeholder),
            ("DATABASE_URL", "postgresql://u:CHANGE_ME_LOCAL@db/app"),
            ("SMTP_TLS", "none"),
            ("SMTP_HOST", "mailpit"),
            ("EMAIL_DRIVER", "fake"),
            ("WHATSAPP_DRIVER", "fake"),
            ("TLS_MODE", "local-self-signed"),
        ] {
            assert!(errors(production(), name, value).contains(name), "{name}");
        }
    }

    #[test]
    fn rejects_malformed_values() {
        for (name, value) in [
            ("APP_ENV", "prod"),
            ("PUBLIC_BASE_URL", "https://localhost:8443/app"),
            ("PUBLIC_BASE_URL", "https://user@localhost"),
            ("PUBLIC_BASE_URL", "https://localhost?x=1"),
            ("SESSION_SIGNING_SECRET", "short"),
            ("APP_DEFAULT_TIMEZONE", "Mars/Base"),
            ("SESSION_IDLE_MINUTES", "0"),
            ("GOOGLE_OIDC_ENABLED", "true"),
            ("WHATSAPP_DRIVER", "meta"),
            ("SMTP_USERNAME", "only-user"),
        ] {
            errors(development(), name, value);
        }
    }

    #[test]
    fn mock_issuers_never_reach_production() {
        for name in ["GOOGLE_OIDC_ISSUER", "MICROSOFT_OIDC_ISSUER"] {
            assert!(errors(production(), name, "http://mock.test").contains(name));
        }
        errors(development(), "MICROSOFT_TENANT_MODE", "anyone");
        let mut v = development();
        v.extend(vars(&[
            ("MICROSOFT_OIDC_ENABLED", "true"),
            ("MICROSOFT_CLIENT_ID", "id"),
            ("MICROSOFT_CLIENT_SECRET", "secret"),
        ]));
        let microsoft = Config::from_vars(&v).unwrap().microsoft_oidc.unwrap();
        assert_eq!(
            microsoft.issuer,
            "https://login.microsoftonline.com/common/v2.0"
        );
        assert!(!microsoft.mock);
    }

    #[test]
    fn errors_and_debug_output_hide_secrets() {
        let message = errors(development(), "SESSION_SIGNING_SECRET", "hunter2");
        assert!(!message.contains("hunter2"));
        let debug = format!("{:?}", Config::from_vars(&development()).unwrap());
        assert!(!debug.contains(&"s".repeat(32)));
        assert!(!debug.contains("u:p@db"));
    }
}
