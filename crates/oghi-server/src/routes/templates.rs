//! `GET /v1/templates` + `GET /v1/templates/:id` — the public catalogue
//! (SPEC §6.5): metadata, slots and supported options per template.

use axum::Json;
use axum::extract::Path;
use axum::response::{IntoResponse, Response};
use serde::Serialize;
use serde_json::json;

use crate::error::{ApiError, ApiResult};

/// One catalogue row (the template meta plus its id).
#[derive(Debug, Clone, Serialize, PartialEq)]
pub struct TemplateCatalogEntry {
    /// Gallery id (`repo-classic`).
    pub id: String,
    /// Display name.
    pub name: String,
    /// One-line description.
    pub description: String,
    /// Supported animation presets (`kebab-case`).
    pub animations: Vec<String>,
    /// Designed dimension presets.
    pub presets: Vec<String>,
    /// Expected font families.
    pub fonts: Vec<String>,
}

impl From<oghi_templates::Template> for TemplateCatalogEntry {
    fn from(template: oghi_templates::Template) -> Self {
        Self {
            id: template.id,
            name: template.meta.name,
            description: template.meta.description,
            animations: template.meta.animations,
            presets: template.meta.presets,
            fonts: template.meta.fonts,
        }
    }
}

/// `GET /v1/templates` — every bundled template, stable order.
pub async fn list() -> impl IntoResponse {
    let entries: Vec<TemplateCatalogEntry> = oghi_templates::ids()
        .into_iter()
        .filter_map(|id| {
            oghi_templates::load(id)
                .ok()
                .map(TemplateCatalogEntry::from)
        })
        .collect();
    Json(json!({ "templates": entries, "count": entries.len() }))
}

/// `GET /v1/templates/:id` — one template's meta (404 on unknown ids).
pub async fn get(Path(id): Path<String>) -> ApiResult<Response> {
    let template = oghi_templates::load(&id)
        .map_err(|_| ApiError::not_found(format!("template `{id}` is not in the gallery")))?;
    Ok((
        axum::http::StatusCode::OK,
        Json(
            serde_json::to_value(TemplateCatalogEntry::from(template))
                .unwrap_or_else(|_| json!({})),
        ),
    )
        .into_response())
}

#[cfg(test)]
mod tests {

    /// TDD: the catalogue exposes exactly the gallery, in stable order.
    #[test]
    fn catalog_maps_every_template() {
        let entries: Vec<String> = oghi_templates::ids()
            .into_iter()
            .filter_map(|id| oghi_templates::load(id).ok())
            .map(|t| t.id)
            .collect();
        assert_eq!(entries, oghi_templates::ids(), "1:1 with the gallery");
        assert!(
            entries.contains(&"org-card".to_owned()),
            "M3 templates present"
        );
    }
}
