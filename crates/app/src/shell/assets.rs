//! Frontend static assets for the HTTP shell: disk override (`--web-root`) or the embedded `web/dist`.

use std::{
    fs,
    path::{Component, Path, PathBuf},
};

use axum::{
    body::Body,
    http::{Response, StatusCode, header},
};
use percent_encoding::percent_decode_str;
use rust_embed::Embed;

#[derive(Embed)]
#[folder = "web/dist"]
#[allow_missing = true]
struct WebDistAssets;

#[derive(Clone)]
pub struct StaticAssets {
    web_root: Option<PathBuf>,
}

impl StaticAssets {
    pub fn new(web_root: Option<PathBuf>) -> Self {
        Self { web_root }
    }

    pub fn serve(&self, raw_path: &str) -> Response<Body> {
        let Some(rel) = sanitize_path(raw_path) else {
            return not_found();
        };
        let target = if rel.is_empty() { "index.html" } else { &rel };

        if let Some(root) = &self.web_root {
            return serve_from_disk(root, target);
        }
        serve_embedded::<WebDistAssets>(target)
    }
}

fn serve_from_disk(root: &Path, target: &str) -> Response<Body> {
    let candidate = root.join(target);
    if let Ok(bytes) = fs::read(&candidate) {
        return file_response(target, bytes);
    }
    if !has_extension(target)
        && let Ok(bytes) = fs::read(root.join("index.html"))
    {
        return file_response("index.html", bytes);
    }
    not_found()
}

fn serve_embedded<A: Embed>(target: &str) -> Response<Body> {
    if let Some(file) = A::get(target) {
        return file_response(target, file.data.into_owned());
    }
    if !has_extension(target)
        && let Some(file) = A::get("index.html")
    {
        return file_response("index.html", file.data.into_owned());
    }
    not_found()
}

fn file_response(path: &str, bytes: Vec<u8>) -> Response<Body> {
    Response::builder()
        .status(StatusCode::OK)
        .header(header::CONTENT_TYPE, content_type_for(path))
        .body(Body::from(bytes))
        .unwrap_or_else(|_| not_found())
}

fn not_found() -> Response<Body> {
    Response::builder()
        .status(StatusCode::NOT_FOUND)
        .header(header::CONTENT_TYPE, "text/plain; charset=utf-8")
        .body(Body::from("not found"))
        .unwrap_or_else(|_| Response::new(Body::empty()))
}

fn sanitize_path(raw: &str) -> Option<String> {
    let trimmed = raw.trim_start_matches('/');
    let decoded = percent_decode_str(trimmed).decode_utf8().ok()?;
    if decoded.contains('\\') || decoded.contains('\0') {
        return None;
    }
    let mut parts = Vec::new();
    for component in Path::new(decoded.as_ref()).components() {
        match component {
            Component::Normal(seg) => parts.push(seg.to_str()?),
            Component::CurDir => {}
            _ => return None,
        }
    }
    Some(parts.join("/"))
}

fn has_extension(path: &str) -> bool {
    Path::new(path).extension().is_some()
}

fn content_type_for(path: &str) -> &'static str {
    let ext = Path::new(path)
        .extension()
        .and_then(|e| e.to_str())
        .map(str::to_ascii_lowercase);
    match ext.as_deref() {
        Some("html" | "htm") => "text/html; charset=utf-8",
        Some("js" | "mjs") => "text/javascript; charset=utf-8",
        Some("css") => "text/css; charset=utf-8",
        Some("json") => "application/json",
        Some("svg") => "image/svg+xml",
        Some("png") => "image/png",
        Some("ico") => "image/x-icon",
        Some("jpg" | "jpeg") => "image/jpeg",
        Some("webp") => "image/webp",
        Some("woff2") => "font/woff2",
        Some("woff") => "font/woff",
        Some("ttf") => "font/ttf",
        _ => "application/octet-stream",
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_path_traversal() {
        assert_eq!(sanitize_path("/../Cargo.toml"), None);
        assert_eq!(sanitize_path("/a/../../b"), None);
        assert_eq!(sanitize_path("/a\\b"), None);
        assert_eq!(
            sanitize_path("/assets/app.js"),
            Some("assets/app.js".into())
        );
        assert_eq!(sanitize_path("/"), Some(String::new()));
    }

    #[test]
    fn serves_the_built_index() {
        let assets = StaticAssets::new(None);
        let res = assets.serve("/");
        assert_eq!(res.status(), StatusCode::OK);
        assert_eq!(
            res.headers()
                .get(header::CONTENT_TYPE)
                .and_then(|v| v.to_str().ok()),
            Some("text/html; charset=utf-8")
        );
    }
}
