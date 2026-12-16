//! SMTP delivery. Errors are classified so only definitely-unaccepted mail is retried.

use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use anyhow::Context;
use lettre::{
    message::{header::ContentType, Mailbox},
    transport::smtp::authentication::Credentials,
    AsyncSmtpTransport, AsyncTransport, Message, Tokio1Executor,
};

use crate::config::{EmailConfig, EmailDriver, SmtpTls};

/// Below the job lease, so a slow provider cannot outlive the claim.
const SMTP_TIMEOUT: Duration = Duration::from_secs(20);

#[derive(Debug, Clone)]
pub struct Outgoing {
    pub to: String,
    pub subject: String,
    pub body: String,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SendError {
    /// Definitely not accepted; safe to try again.
    Retry,
    /// Rejected for good.
    Permanent,
    /// May or may not have been accepted: never replay blindly.
    Unknown,
}

pub enum Mailer {
    Smtp {
        transport: AsyncSmtpTransport<Tokio1Executor>,
        from: Box<Mailbox>,
    },
    /// Development/test only (rejected by config in production): nothing leaves the process.
    Fake,
    /// Test harness: records messages in memory.
    Memory(Arc<Mutex<Vec<Outgoing>>>),
}

impl Mailer {
    pub fn from_config(config: &EmailConfig) -> anyhow::Result<Self> {
        if config.driver == EmailDriver::Fake {
            return Ok(Self::Fake);
        }
        let smtp = config.smtp.as_ref().context("SMTP is not configured")?;
        let mut builder = match smtp.tls {
            SmtpTls::None => AsyncSmtpTransport::<Tokio1Executor>::builder_dangerous(&smtp.host),
            SmtpTls::StartTls => AsyncSmtpTransport::<Tokio1Executor>::starttls_relay(&smtp.host)
                .context("invalid SMTP_HOST")?,
            SmtpTls::Tls => AsyncSmtpTransport::<Tokio1Executor>::relay(&smtp.host)
                .context("invalid SMTP_HOST")?,
        }
        .port(smtp.port)
        .timeout(Some(SMTP_TIMEOUT));
        if let Some((user, password)) = &smtp.credentials {
            builder =
                builder.credentials(Credentials::new(user.clone(), password.expose().to_owned()));
        }
        Ok(Self::Smtp {
            transport: builder.build(),
            from: Box::new(config.from.parse().context("invalid EMAIL_FROM")?),
        })
    }

    pub async fn send(&self, mail: &Outgoing) -> Result<(), SendError> {
        match self {
            Self::Fake => Ok(()),
            Self::Memory(sent) => {
                sent.lock()
                    .map_err(|_| SendError::Unknown)?
                    .push(mail.clone());
                Ok(())
            }
            Self::Smtp { transport, from } => {
                let message = Message::builder()
                    .from(from.as_ref().clone())
                    .to(mail.to.parse().map_err(|_| SendError::Permanent)?)
                    .subject(&mail.subject)
                    .header(ContentType::TEXT_PLAIN)
                    .body(mail.body.clone())
                    .map_err(|_| SendError::Permanent)?;
                // A failed probe means nothing was submitted.
                if !matches!(transport.test_connection().await, Ok(true)) {
                    return Err(SendError::Retry);
                }
                match transport.send(message).await {
                    Ok(_) => Ok(()),
                    Err(error) if error.is_transient() => Err(SendError::Retry),
                    Err(error) if error.is_permanent() => Err(SendError::Permanent),
                    Err(_) => Err(SendError::Unknown),
                }
            }
        }
    }
}
