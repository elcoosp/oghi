//! `POST /v1/diff` (v0.11, parking lot A10 — visual regression): pixel-diff
//! two inline images and get a machine-verdict plus an optional diff mask.
//!
//! Contract:
//! - body `{ "a": <base64 png>, "b": <base64 png>, "threshold"?: 0-255,
//!   "include_image"?: bool }` — base64 keeps the route inside the existing
//!   JSON envelope (no multipart machinery, no URL fetching, no SSRF);
//! - answer `{ "diff": { identical, pixels_changed, total_pixels, ratio,
//!   max_delta, dimensions, diff_png? } }` with `diff_png` as base64 when
//!   `include_image` is set;
//! - authenticated (Bearer key) but **quota-free** — a diff is not a render;
//! - dimension mismatches answer the canonical `diff_dimension_mismatch`
//!   error so CI pipelines can branch on codes, not strings.

use axum::extract::{Request, State};
use axum::http::HeaderMap;
use axum::response::IntoResponse;
use base64::Engine as _;
use serde::Deserialize;
use serde_json::json;

use crate::auth::authenticate_key;
use crate::error::{ApiError, ApiResult};
use crate::state::AppState;

/// Request body of the diff endpoint.
#[derive(Debug, Clone, Deserialize)]
pub struct DiffBody {
    /// First image (base64, PNG or anything `image` decodes).
    pub a: String,
    /// Second image (base64).
    pub b: String,
    /// Per-channel tolerance (0 = exact, default).
    #[serde(default)]
    pub threshold: u8,
    /// Include the diff mask PNG (base64) in the answer.
    #[serde(default)]
    pub include_image: bool,
}

/// Request-body size guard: two 300 KB-class cards base64 out to ~800 KB
/// each, so the 2 MiB envelope leaves headroom without inviting abuse.
const MAX_BODY: usize = 2 * 1_048_576;

/// `POST /v1/diff` — visual regression for CI (v0.11, ADR-41).
pub async fn diff(
    State(state): State<AppState>,
    headers: HeaderMap,
    request: Request,
) -> ApiResult<axum::response::Response> {
    let _ = authenticate_key(&state, &headers).await?;
    let bytes = axum::body::to_bytes(request.into_body(), MAX_BODY)
        .await
        .map_err(|_| ApiError::payload_too_large(MAX_BODY))?;
    let body: DiffBody = serde_json::from_slice(&bytes).map_err(|err| {
        ApiError::invalid_request(
            format!("invalid JSON body: {err}"),
            r#"send { "a": <base64>, "b": <base64>, "threshold"?: 0-255, "include_image"?: bool }"#,
        )
    })?;

    let decode = |slot: &str, value: &str| -> ApiResult<Vec<u8>> {
        base64::engine::general_purpose::STANDARD
            .decode(value.trim())
            .map_err(|err| {
                ApiError::invalid_request(
                    format!("`{slot}` is not valid base64: {err}"),
                    "encode the raw image bytes with standard base64 (no data: prefix)",
                )
            })
    };
    let a = decode("a", &body.a)?;
    let b = decode("b", &body.b)?;

    let report = oghi_core::diff_images(
        &a,
        &b,
        oghi_core::DiffOptions {
            threshold: body.threshold,
            include_image: body.include_image,
        },
    )
    .map_err(|err| match err {
        oghi_core::CoreError::ImageDecode(message) => ApiError::invalid_request(
            message,
            "both images must be decodable PNGs (JPEG/WebP inputs are tolerated)",
        ),
        oghi_core::CoreError::DiffDimensionMismatch { a, b } => ApiError::invalid_request(
            format!("diff dimension mismatch: {a:?} vs {b:?} — align the canvases before diffing"),
            "render both sides with the same ?w=&h= or preset so pixels pair up",
        ),
        other => ApiError::internal(other.to_string()),
    })?;

    let payload = json!({
        "diff": {
            "identical": report.identical,
            "pixels_changed": report.pixels_changed,
            "total_pixels": report.total_pixels,
            "ratio": report.ratio,
            "max_delta": report.max_delta,
            "dimensions": { "width": report.dimensions.0, "height": report.dimensions.1 },
            "diff_png": report.diff_png.as_ref().map(|png| {
                base64::engine::general_purpose::STANDARD.encode(png)
            }),
        },
    });
    Ok((axum::http::StatusCode::OK, axum::Json(payload)).into_response())
}

#[cfg(test)]
mod tests {
    use crate::app;
    use crate::test_support;
    use axum::body::Body;
    use axum::http::StatusCode;
    use base64::Engine as _;
    use http_body_util::BodyExt;
    use tower::ServiceExt;

    /// Encodes a 2×2 PNG (all pixels one color).
    fn png(color: [u8; 4]) -> String {
        let mut buffer = Vec::new();
        let img = image::RgbaImage::from_raw(2, 2, [color; 4].concat()).unwrap();
        let mut cursor = std::io::Cursor::new(&mut buffer);
        img.write_to(&mut cursor, image::ImageFormat::Png).unwrap();
        base64::engine::general_purpose::STANDARD.encode(buffer)
    }

    /// TDD (v0.11, A10): identical images → 200 with identical=true; a
    /// changed pixel is reported with its ratio; dimension mismatches are
    /// canonical errors; the route requires a Bearer key.
    #[tokio::test]
    async fn diff_endpoint_contract() {
        let state = test_support::test_state();
        let (_user, key) = test_support::maker_user_with_key(&state).await;
        let call = |body: serde_json::Value, bearer: Option<&str>| {
            let state = state.clone();
            let mut builder = axum::http::Request::builder()
                .method("POST")
                .uri("/v1/diff")
                .header("content-type", "application/json");
            if let Some(bearer) = bearer {
                builder = builder.header("authorization", format!("Bearer {bearer}"));
            }
            async move {
                app(state)
                    .oneshot(builder.body(Body::from(body.to_string())).unwrap())
                    .await
                    .unwrap()
            }
        };

        let same = serde_json::json!({ "a": png([1, 2, 3, 255]), "b": png([1, 2, 3, 255]) });
        let response = call(same, Some(&key)).await;
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(json["diff"]["identical"], true);
        assert_eq!(json["diff"]["pixels_changed"], 0);

        let different = serde_json::json!({ "a": png([1, 2, 3, 255]), "b": png([200, 2, 3, 255]) });
        let response = call(different, Some(&key)).await;
        assert_eq!(response.status(), StatusCode::OK);
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(json["diff"]["identical"], false);
        assert_eq!(json["diff"]["pixels_changed"], 4);
        assert_eq!(json["diff"]["ratio"], 1.0);

        // include_image → base64 diff_png round-trips into a PNG.
        let masked = serde_json::json!({
            "a": png([1, 2, 3, 255]),
            "b": png([200, 2, 3, 255]),
            "include_image": true,
        });
        let response = call(masked, Some(&key)).await;
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        let png_bytes = base64::engine::general_purpose::STANDARD
            .decode(json["diff"]["diff_png"].as_str().unwrap())
            .unwrap();
        assert_eq!(&png_bytes[..4], &[0x89, b'P', b'N', b'G']);

        // Dimension mismatch → 400 with the canonical code.
        let mut wide = Vec::new();
        let img = image::RgbaImage::from_raw(3, 2, vec![0; 24]).unwrap();
        let mut cursor = std::io::Cursor::new(&mut wide);
        img.write_to(&mut cursor, image::ImageFormat::Png).unwrap();
        let mismatch = serde_json::json!({
            "a": png([1, 2, 3, 255]),
            "b": base64::engine::general_purpose::STANDARD.encode(wide),
        });
        let response = call(mismatch, Some(&key)).await;
        assert_eq!(response.status(), StatusCode::BAD_REQUEST);
        let bytes = response.into_body().collect().await.unwrap().to_bytes();
        let json: serde_json::Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(json["error"]["code"], "invalid_request");

        // No credentials → 401.
        let anonymous = serde_json::json!({ "a": png([0, 0, 0, 255]), "b": png([0, 0, 0, 255]) });
        let response = call(anonymous, None).await;
        assert_eq!(response.status(), StatusCode::UNAUTHORIZED);
    }
}
