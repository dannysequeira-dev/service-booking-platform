//! Professional photos: decoded, re-encoded to a metadata-free JPEG and stored
//! under a random key. Client file names and declared types are never used.

use std::{io::Cursor, path::PathBuf};

use axum::{
    extract::{multipart::MultipartError, Multipart, State},
    http::{header, StatusCode},
    response::{IntoResponse, Response},
    Json,
};
use image::{
    codecs::{jpeg::JpegEncoder, png::PngDecoder, webp::WebPDecoder},
    DynamicImage, ImageDecoder, ImageFormat, ImageReader, Limits, Rgb, RgbImage,
};
use serde::Serialize;
use serde_json::json;
use sha2::{Digest, Sha256};
use sqlx::PgConnection;
use tokio::sync::Semaphore;
use utoipa::ToSchema;
use uuid::Uuid;

use crate::{
    app::AppState,
    http::{
        error::{ApiError, ErrorBody},
        extract::ApiPath,
    },
    modules::{
        access::{perm, Staff},
        audit, businesses,
    },
    shared::crypto,
};

pub const MAX_UPLOAD: usize = 5 * 1024 * 1024;
/// Image plus multipart framing.
pub const BODY_LIMIT: usize = MAX_UPLOAD + 64 * 1024;
const MAX_SIDE: u32 = 8000;
const MAX_PIXELS: u64 = 30_000_000;
const STORED_SIDE: u32 = 1600;
/// Decoding is memory heavy: bound it.
static DECODERS: Semaphore = Semaphore::const_new(2);

pub struct Photo {
    pub jpeg: Vec<u8>,
    pub width: u32,
    pub height: u32,
}

fn invalid(code: &str) -> ApiError {
    ApiError::field("file", code)
}

fn unreadable<E>(_: E) -> ApiError {
    invalid("invalid_image")
}

fn decoder_of(bytes: &[u8]) -> Result<Box<dyn ImageDecoder + '_>, ApiError> {
    let format = image::guess_format(bytes).map_err(|_| invalid("unsupported_type"))?;
    match format {
        ImageFormat::Png => {
            let png = PngDecoder::new(Cursor::new(bytes)).map_err(unreadable)?;
            if png.is_apng().map_err(unreadable)? {
                return Err(invalid("animated"));
            }
        }
        ImageFormat::WebP => {
            if WebPDecoder::new(Cursor::new(bytes))
                .map_err(unreadable)?
                .has_animation()
            {
                return Err(invalid("animated"));
            }
        }
        ImageFormat::Jpeg => {}
        _ => return Err(invalid("unsupported_type")),
    }
    let mut reader = ImageReader::with_format(Cursor::new(bytes), format);
    let mut limits = Limits::default();
    limits.max_image_width = Some(MAX_SIDE);
    limits.max_image_height = Some(MAX_SIDE);
    limits.max_alloc = Some(256 * 1024 * 1024);
    reader.limits(limits);
    Ok(Box::new(reader.into_decoder().map_err(unreadable)?))
}

/// Validates by content and re-encodes, which drops EXIF, profiles and trailing bytes.
pub fn process(bytes: &[u8]) -> Result<Photo, ApiError> {
    if bytes.is_empty() {
        return Err(invalid("required"));
    }
    if bytes.len() > MAX_UPLOAD {
        return Err(ApiError::PayloadTooLarge);
    }
    let mut decoder = decoder_of(bytes)?;
    let (width, height) = decoder.dimensions();
    if width == 0 || height == 0 || u64::from(width) * u64::from(height) > MAX_PIXELS {
        return Err(invalid("dimensions"));
    }
    let orientation = decoder.orientation().map_err(unreadable)?;
    let mut decoded = DynamicImage::from_decoder(decoder).map_err(unreadable)?;
    decoded.apply_orientation(orientation);
    if decoded.width() > STORED_SIDE || decoded.height() > STORED_SIDE {
        decoded = decoded.thumbnail(STORED_SIDE, STORED_SIDE);
    }
    // Flatten transparency onto white; JPEG has no alpha.
    let rgba = decoded.to_rgba8();
    let flat = RgbImage::from_fn(rgba.width(), rgba.height(), |x, y| {
        let [r, g, b, a] = rgba.get_pixel(x, y).0;
        let blend = |c: u8| ((u32::from(c) * u32::from(a) + 255 * u32::from(255 - a)) / 255) as u8;
        Rgb([blend(r), blend(g), blend(b)])
    });
    let mut jpeg = Vec::new();
    flat.write_with_encoder(JpegEncoder::new_with_quality(&mut jpeg, 85))
        .map_err(|_| ApiError::Internal(anyhow::anyhow!("image encoding failed")))?;
    Ok(Photo {
        width: flat.width(),
        height: flat.height(),
        jpeg,
    })
}

fn path_of(state: &AppState, key: &str) -> PathBuf {
    PathBuf::from(&state.config.media_path).join(key)
}

async fn store(state: &AppState, key: &str, bytes: &[u8]) -> std::io::Result<()> {
    tokio::fs::create_dir_all(&state.config.media_path).await?;
    let staged = path_of(state, &format!("{key}.tmp"));
    tokio::fs::write(&staged, bytes).await?;
    tokio::fs::rename(staged, path_of(state, key)).await
}

async fn discard(state: &AppState, key: &str) {
    if tokio::fs::remove_file(path_of(state, key)).await.is_err() {
        tracing::warn!("media cleanup failed");
    }
}

#[derive(Serialize, ToSchema)]
#[serde(rename_all = "camelCase")]
pub struct UploadedPhoto {
    pub asset_id: Uuid,
    pub width: u32,
    pub height: u32,
}

#[derive(ToSchema)]
#[serde(rename_all = "camelCase")]
#[allow(dead_code)]
pub struct PhotoForm {
    /// JPEG, PNG or WebP, at most 5 MiB.
    #[schema(value_type = String, format = Binary)]
    file: Vec<u8>,
    /// Must be `true`: the professional authorized publishing this photo.
    photo_consent: bool,
}

/// Locks the professional, retires the current asset and returns its storage key.
async fn retire(
    conn: &mut PgConnection,
    business_id: Uuid,
    professional_id: Uuid,
) -> Result<Option<String>, ApiError> {
    let found: Option<Uuid> = sqlx::query_scalar(
        "SELECT id FROM professionals WHERE business_id = $1 AND id = $2 FOR NO KEY UPDATE",
    )
    .bind(business_id)
    .bind(professional_id)
    .fetch_optional(&mut *conn)
    .await?;
    found.ok_or(ApiError::NotFound)?;
    sqlx::query(
        "UPDATE professionals SET photo_asset_id = NULL, version = version + 1, updated_at = now()
         WHERE business_id = $1 AND id = $2",
    )
    .bind(business_id)
    .bind(professional_id)
    .execute(&mut *conn)
    .await?;
    Ok(sqlx::query_scalar(
        "UPDATE professional_media_assets SET state = 'retired', retired_at = now()
         WHERE business_id = $1 AND professional_id = $2 AND state <> 'retired'
         RETURNING storage_key",
    )
    .bind(business_id)
    .bind(professional_id)
    .fetch_optional(conn)
    .await?)
}

fn multipart_error(error: MultipartError) -> ApiError {
    if error.status() == StatusCode::PAYLOAD_TOO_LARGE {
        ApiError::PayloadTooLarge
    } else {
        ApiError::BadRequest
    }
}

#[utoipa::path(post, path = "/api/v1/b/{slug}/admin/professionals/{id}/photo", tag = "catalog",
    operation_id = "uploadProfessionalPhoto",
    params(("slug" = String, Path), ("id" = Uuid, Path)),
    request_body(content = PhotoForm, content_type = "multipart/form-data"),
    responses((status = 201, body = UploadedPhoto), (status = 403, body = ErrorBody),
              (status = 404, body = ErrorBody), (status = 413, body = ErrorBody),
              (status = 422, body = ErrorBody)))]
pub async fn upload(
    State(state): State<AppState>,
    staff: Staff,
    ApiPath((_, id)): ApiPath<(String, Uuid)>,
    mut multipart: Multipart,
) -> Result<(StatusCode, Json<UploadedPhoto>), ApiError> {
    staff.require(perm::CATALOG_WRITE)?;
    let mut file = None;
    let mut consent = false;
    while let Some(field) = multipart.next_field().await.map_err(multipart_error)? {
        match field.name() {
            Some("file") if file.is_none() => {
                file = Some(field.bytes().await.map_err(multipart_error)?);
            }
            Some("photoConsent") => {
                consent = field.text().await.map_err(multipart_error)? == "true";
            }
            _ => return Err(ApiError::BadRequest),
        }
    }
    if !consent {
        return Err(ApiError::field("photoConsent", "required"));
    }
    let file = file.ok_or_else(|| invalid("required"))?;
    let photo = {
        let _permit = DECODERS
            .acquire()
            .await
            .map_err(|_| ApiError::Internal(anyhow::anyhow!("decoder pool closed")))?;
        tokio::task::spawn_blocking(move || process(&file))
            .await
            .map_err(unreadable)??
    };
    let key = format!("{}.jpg", crypto::random_token());
    store(&state, &key, &photo.jpeg)
        .await
        .map_err(|_| ApiError::Internal(anyhow::anyhow!("media storage failed")))?;

    let recorded = async {
        let mut tx = state.pool.begin().await?;
        businesses::lock_exclusive(&mut tx, staff.business.id).await?;
        let old = retire(&mut tx, staff.business.id, id).await?;
        let asset_id: Uuid = sqlx::query_scalar(
            "INSERT INTO professional_media_assets (business_id, professional_id, storage_key,
                 mime_type, byte_size, width, height, sha256, state, uploaded_by_membership_id)
             VALUES ($1, $2, $3, 'image/jpeg', $4, $5, $6, $7, 'ready', $8) RETURNING id",
        )
        .bind(staff.business.id)
        .bind(id)
        .bind(&key)
        .bind(photo.jpeg.len() as i32)
        .bind(photo.width as i32)
        .bind(photo.height as i32)
        .bind(Sha256::digest(&photo.jpeg).to_vec())
        .bind(staff.membership_id)
        .fetch_one(&mut *tx)
        .await?;
        sqlx::query(
            "UPDATE professionals SET photo_asset_id = $3, photo_consent_recorded_at = now()
             WHERE business_id = $1 AND id = $2",
        )
        .bind(staff.business.id)
        .bind(id)
        .bind(asset_id)
        .execute(&mut *tx)
        .await?;
        audit::record(
            &mut tx,
            staff.business.id,
            Some(staff.user_id),
            "professional.photo_uploaded",
            "professional",
            id,
            json!({ "assetId": asset_id }),
        )
        .await?;
        tx.commit().await?;
        Ok::<_, ApiError>((asset_id, old))
    }
    .await;
    match recorded {
        Ok((asset_id, old)) => {
            if let Some(old) = old {
                discard(&state, &old).await;
            }
            let body = UploadedPhoto {
                asset_id,
                width: photo.width,
                height: photo.height,
            };
            Ok((StatusCode::CREATED, Json(body)))
        }
        Err(error) => {
            discard(&state, &key).await;
            Err(error)
        }
    }
}

#[utoipa::path(delete, path = "/api/v1/b/{slug}/admin/professionals/{id}/photo", tag = "catalog",
    operation_id = "deleteProfessionalPhoto",
    params(("slug" = String, Path), ("id" = Uuid, Path)),
    responses((status = 204), (status = 403, body = ErrorBody), (status = 404, body = ErrorBody)))]
pub async fn remove(
    State(state): State<AppState>,
    staff: Staff,
    ApiPath((_, id)): ApiPath<(String, Uuid)>,
) -> Result<StatusCode, ApiError> {
    staff.require(perm::CATALOG_WRITE)?;
    let mut tx = state.pool.begin().await?;
    businesses::lock_exclusive(&mut tx, staff.business.id).await?;
    let old = retire(&mut tx, staff.business.id, id).await?;
    audit::record(
        &mut tx,
        staff.business.id,
        Some(staff.user_id),
        "professional.photo_removed",
        "professional",
        id,
        json!({}),
    )
    .await?;
    tx.commit().await?;
    if let Some(old) = old {
        discard(&state, &old).await;
    }
    Ok(StatusCode::NO_CONTENT)
}

#[utoipa::path(get, path = "/api/v1/b/{slug}/public/professionals/{id}/photo/{assetId}",
    tag = "public", operation_id = "getProfessionalPhoto",
    params(("slug" = String, Path), ("id" = Uuid, Path), ("assetId" = Uuid, Path)),
    responses((status = 200, content_type = "image/jpeg"), (status = 404, body = ErrorBody)))]
pub async fn serve(
    State(state): State<AppState>,
    ApiPath((slug, id, asset_id)): ApiPath<(String, Uuid, Uuid)>,
) -> Result<Response, ApiError> {
    let mut conn = state.pool.acquire().await?;
    let business = businesses::by_slug(&mut conn, &slug).await?;
    let (key, mime): (String, String) = sqlx::query_as(
        "SELECT m.storage_key, m.mime_type FROM professionals p
         JOIN professional_media_assets m
           ON m.business_id = p.business_id AND m.professional_id = p.id AND m.id = p.photo_asset_id
         WHERE p.business_id = $1 AND p.id = $2 AND p.photo_asset_id = $3
           AND p.active AND p.public_profile_published AND m.state = 'ready'",
    )
    .bind(business.id)
    .bind(id)
    .bind(asset_id)
    .fetch_one(&mut *conn)
    .await?;
    let bytes = tokio::fs::read(path_of(&state, &key))
        .await
        .map_err(|_| ApiError::NotFound)?;
    // Short lifetime so depublication takes effect quickly.
    let headers = [
        (header::CONTENT_TYPE, mime),
        (header::CACHE_CONTROL, "public, max-age=300".to_owned()),
    ];
    Ok((headers, bytes).into_response())
}
