//! Compile-time embedded WebUI assets with Brotli/Gzip negotiation and ETag caching (mirrors `velvet-webui`).

use axum::body::Body;
use axum::response::Response;
use http::{HeaderMap, HeaderValue, StatusCode, header};

#[derive(Debug)]
pub struct EmbeddedAsset {
    pub path: &'static str,
    pub content_type: &'static str,
    pub etag: &'static str,
    pub raw: &'static [u8],
    pub br: &'static [u8],
    pub gz: &'static [u8],
}

include!(concat!(env!("OUT_DIR"), "/generated_assets.rs"));

pub fn get_asset(path: &str) -> Option<&'static EmbeddedAsset> {
    let clean = path.split('?').next().unwrap_or(path);
    let normalized = if clean.is_empty() || clean == "/" {
        "/index.html".to_string()
    } else if clean.starts_with('/') {
        clean.to_string()
    } else {
        format!("/{clean}")
    };
    ASSETS.iter().find(|a| a.path == normalized)
}

pub fn serve_asset(path: &str, headers: &HeaderMap) -> Response {
    let clean = path.split('?').next().unwrap_or(path);
    let asset = get_asset(clean).or_else(|| {
        if !clean.starts_with("/api/") && !clean.rsplit('/').next().unwrap_or("").contains('.') {
            get_asset("/index.html")
        } else {
            None
        }
    });

    let Some(asset) = asset else {
        return Response::builder()
            .status(StatusCode::NOT_FOUND)
            .body(Body::from("Not Found"))
            .unwrap();
    };

    if headers
        .get(header::IF_NONE_MATCH)
        .and_then(|v| v.to_str().ok())
        .map(|val| val.split(',').any(|c| c.trim() == asset.etag || c.trim() == "*"))
        .unwrap_or(false)
    {
        return Response::builder()
            .status(StatusCode::NOT_MODIFIED)
            .header(header::ETAG, asset.etag)
            .header(header::CACHE_CONTROL, "no-cache")
            .header(header::VARY, "Accept-Encoding")
            .body(Body::empty())
            .unwrap();
    }

    let ae = headers
        .get(header::ACCEPT_ENCODING)
        .and_then(|v| v.to_str().ok())
        .unwrap_or("");

    let (body, enc) = if ae.contains("br") && asset.br.len() < asset.raw.len() {
        (asset.br, Some("br"))
    } else if ae.contains("gzip") && asset.gz.len() < asset.raw.len() {
        (asset.gz, Some("gzip"))
    } else {
        (asset.raw, None)
    };

    let mut builder = Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, asset.content_type)
        .header(header::ETAG, asset.etag)
        .header(header::CACHE_CONTROL, "no-cache")
        .header(header::VARY, "Accept-Encoding")
        .header(header::CONTENT_LENGTH, body.len());

    if let Some(e) = enc {
        builder = builder.header(header::CONTENT_ENCODING, HeaderValue::from_static(e));
    }
    builder.body(Body::from(body)).unwrap()
}
