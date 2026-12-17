//! Field validation shared by identity, profile and invitation payloads.

use serde::{Deserialize, Serialize};
use utoipa::ToSchema;

use crate::http::error::{ApiError, FieldError};

/// Collects every field error before failing.
#[derive(Default)]
pub struct Errors(Vec<FieldError>);

impl Errors {
    pub fn add(&mut self, field: &str, code: &str) {
        self.0.push(FieldError::new(field, code));
    }

    pub fn finish(self) -> Result<(), ApiError> {
        if self.0.is_empty() {
            Ok(())
        } else {
            Err(ApiError::Validation(self.0))
        }
    }

    /// Trimmed, non-empty text without control characters.
    pub fn text(&mut self, field: &str, value: &str, max: usize) -> String {
        let value = value.trim().to_owned();
        if value.is_empty() {
            self.add(field, "required");
        } else if value.chars().count() > max {
            self.add(field, "too_long");
        } else if value.chars().any(char::is_control) {
            self.add(field, "invalid");
        }
        value
    }

    fn optional_text(&mut self, field: &str, value: Option<&str>) -> Option<String> {
        let value = value.map(str::trim).filter(|v| !v.is_empty())?;
        Some(self.text(field, value, 120))
    }

    /// Returns the display form (trimmed); [`normalize_email`] gives the unique key.
    pub fn email(&mut self, field: &str, value: &str) -> String {
        let value = value.trim().to_owned();
        if value.len() > 254 || value.parse::<lettre::Address>().is_err() {
            self.add(field, "invalid");
        }
        value
    }

    /// New passwords only: length, no composition rules.
    pub fn new_password(&mut self, field: &str, value: &str) {
        let length = value.chars().count();
        if length < PASSWORD_MIN {
            self.add(field, "too_short");
        } else if length > PASSWORD_MAX {
            self.add(field, "too_long");
        }
    }

    /// E.164 as typed: `+` followed by 7 to 15 digits. No country guessing.
    pub fn phone(&mut self, field: &str, value: &str) -> String {
        let value = value.trim().to_owned();
        let valid = value.strip_prefix('+').is_some_and(|digits| {
            (7..=15).contains(&digits.len())
                && digits.bytes().all(|b| b.is_ascii_digit())
                && !digits.starts_with('0')
        });
        if !valid {
            self.add(field, "invalid");
        }
        value
    }

    pub fn address(&mut self, value: &Address) -> Address {
        let country_code = value.country_code.trim().to_owned();
        if country_code.len() != 2 || !country_code.bytes().all(|b| b.is_ascii_uppercase()) {
            self.add("address.countryCode", "invalid");
        }
        Address {
            country_code,
            line: self.text("address.line", &value.line, 300),
            province: self.optional_text("address.province", value.province.as_deref()),
            locality: self.optional_text("address.locality", value.locality.as_deref()),
            district: self.optional_text("address.district", value.district.as_deref()),
        }
    }
}

pub const PASSWORD_MIN: usize = 10;
pub const PASSWORD_MAX: usize = 200;

/// Case-insensitive key; no plus or dot rewriting.
pub fn normalize_email(email: &str) -> String {
    email.trim().to_lowercase()
}

#[derive(Clone, Serialize, Deserialize, ToSchema)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub struct Address {
    pub country_code: String,
    pub line: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub province: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub locality: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub district: Option<String>,
}
