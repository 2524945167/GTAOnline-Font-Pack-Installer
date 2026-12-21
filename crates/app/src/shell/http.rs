//! Local HTTP + SSE shell for `--browser` and `--serve` modes.

use std::{env, ffi::OsStr, net::SocketAddr, path::PathBuf, sync::Arc, time::Duration};

use app::backend::{Backend, Host, Options, Reply};
use axum::{
    Router,
    body::{Body, Bytes},
    extract::{DefaultBodyLimit, Path as AxumPath, Request, State},
    http::{HeaderMap, HeaderValue, Method, Response, StatusCode, header},
    middleware::{self, Next},
    response::{
        IntoResponse,
        sse::{KeepAlive, Sse},
    },
    routing::{any, get, post},
};
use percent_encoding::percent_decode_str;
use serde_json::{Value, json};
use tokio::sync::Notify;

use super::{assets::StaticAssets, events::EventHub, host::HttpHost, open_with_os};

const VITE_ORIGIN: &str = "http://localhost:5173";
const SSE_KEEPALIVE: Duration = Duration::from_secs(15);

pub struct HttpConfig {
    pub port: u16,
    pub token: String,
    pub print_token: bool,
    pub open_browser: bool,
    pub allow_vite_cors: bool,
    pub idle_timeout: Option<Duration>,
    pub web_root: Option<PathBuf>,
}

#[derive(Clone)]
struct AppState {
    backend: Arc<Backend>,
    events: Arc<EventHub>,
    assets: StaticAssets,
    token: Arc<str>,
    allow_vite_cors: bool,
}

pub fn generate_token() -> Result<String, String> {
    let mut bytes = [0u8; 32];
    getrandom::fill(&mut bytes).map_err(|e| format!("生成随机令牌失败：{e}"))?;
    let mut hex = String::with_capacity(bytes.len() * 2);
    for b in bytes {
        use std::fmt::Write;
        let _ = write!(&mut hex, "{b:02x}");
    }
    Ok(hex)
}

/// Returns `(token, was_generated)` for `--serve` mode.
pub fn dev_token() -> Result<(String, bool), String> {
    if let Ok(token) = env::var("RUST_DEV_TOKEN")
        && !token.is_empty()
    {
        return Ok((token, false));
    }
    Ok((generate_token()?, true))
}

pub fn run(options: Options, config: HttpConfig) -> Result<(), String> {
    let rt = tokio::runtime::Builder::new_multi_thread()
        .enable_all()
        .build()
        .map_err(|e| format!("创建异步运行时失败：{e}"))?;
    rt.block_on(serve(options, config))
}

async fn serve(options: Options, config: HttpConfig) -> Result<(), String> {
    let addr = SocketAddr::from(([127, 0, 0, 1], config.port));
    let listener = tokio::net::TcpListener::bind(addr)
        .await
        .map_err(|e| format!("监听 {addr} 失败：{e}"))?;
    let port = listener
        .local_addr()
        .map_err(|e| format!("获取监听端口失败：{e}"))?
        .port();

    let shutdown = Arc::new(Notify::new());
    let events = EventHub::new(config.idle_timeout, Arc::clone(&shutdown));
    let host: Arc<dyn Host> = Arc::new(HttpHost {
        events: Arc::clone(&events),
        shutdown: Arc::clone(&shutdown),
    });
    let backend = Backend::new(options, host);
    events.attach_backend(&backend);

    let state = AppState {
        backend: Arc::clone(&backend),
        events,
        assets: StaticAssets::new(config.web_root),
        token: Arc::from(config.token.as_str()),
        allow_vite_cors: config.allow_vite_cors,
    };
    let router = build_router(state);

    if config.open_browser {
        let url = format!("http://127.0.0.1:{port}/?token={}", config.token);
        eprintln!("{url}");
        open_with_os(OsStr::new(&url));
    } else {
        eprintln!("http://127.0.0.1:{port}");
        if config.print_token {
            eprintln!("token: {}", config.token);
        }
    }

    let result = axum::serve(listener, router)
        .with_graceful_shutdown(async move {
            tokio::select! {
                () = shutdown.notified() => {}
                _ = tokio::signal::ctrl_c() => {}
            }
        })
        .await
        .map_err(|e| format!("HTTP 服务异常：{e}"));

    backend.remove_uploads();
    result
}

fn build_router(state: AppState) -> Router {
    let api = Router::new()
        .route("/call/{name}", post(handle_call))
        .route(
            "/upload",
            post(handle_upload).layer(DefaultBodyLimit::disable()),
        )
        .route("/events", get(handle_events))
        .fallback(any(handle_api_not_found))
        .layer(middleware::from_fn_with_state(state.clone(), auth_layer));

    Router::new()
        .nest("/api", api)
        .fallback(get(handle_static))
        .layer(middleware::from_fn_with_state(state.clone(), cors_layer))
        .with_state(state)
}

async fn cors_layer(State(state): State<AppState>, req: Request, next: Next) -> Response<Body> {
    if !state.allow_vite_cors {
        return next.run(req).await;
    }
    let allowed = req
        .headers()
        .get(header::ORIGIN)
        .and_then(|v| v.to_str().ok())
        == Some(VITE_ORIGIN);
    if req.method() == Method::OPTIONS && allowed {
        return Response::builder()
            .status(StatusCode::NO_CONTENT)
            .header(header::ACCESS_CONTROL_ALLOW_ORIGIN, VITE_ORIGIN)
            .header(header::ACCESS_CONTROL_ALLOW_METHODS, "GET, POST, OPTIONS")
            .header(
                header::ACCESS_CONTROL_ALLOW_HEADERS,
                "content-type, x-token, x-file-name",
            )
            .header(header::ACCESS_CONTROL_MAX_AGE, "600")
            .header(header::VARY, "Origin")
            .body(Body::empty())
            .unwrap_or_else(|_| Response::new(Body::empty()));
    }
    let mut res = next.run(req).await;
    if allowed {
        let headers = res.headers_mut();
        headers.insert(
            header::ACCESS_CONTROL_ALLOW_ORIGIN,
            HeaderValue::from_static(VITE_ORIGIN),
        );
        headers.insert(header::VARY, HeaderValue::from_static("Origin"));
    }
    res
}

async fn auth_layer(State(state): State<AppState>, req: Request, next: Next) -> Response<Body> {
    let provided = req
        .headers()
        .get("x-token")
        .and_then(|v| v.to_str().ok())
        .map(str::to_owned)
        .or_else(|| query_param(req.uri().query(), "token"));
    let authorized = provided
        .as_deref()
        .is_some_and(|t| constant_time_eq(t.as_bytes(), state.token.as_bytes()));
    if !authorized {
        return error_response(StatusCode::FORBIDDEN, "令牌无效");
    }
    next.run(req).await
}

async fn handle_call(
    State(state): State<AppState>,
    AxumPath(name): AxumPath<String>,
    body: Bytes,
) -> Response<Body> {
    let payload: Value = if body.is_empty() {
        json!({})
    } else {
        match serde_json::from_slice(&body) {
            Ok(v) => v,
            Err(e) => {
                return error_response(StatusCode::BAD_REQUEST, &format!("请求 JSON 无效：{e}"));
            }
        }
    };
    let backend = Arc::clone(&state.backend);
    match tokio::task::spawn_blocking(move || backend.dispatch(&name, &payload)).await {
        Ok(reply) => reply_response(reply),
        Err(e) => error_response(
            StatusCode::INTERNAL_SERVER_ERROR,
            &format!("命令执行失败：{e}"),
        ),
    }
}

async fn handle_upload(
    State(state): State<AppState>,
    headers: HeaderMap,
    body: Bytes,
) -> Response<Body> {
    // Validate header encoding when provided; `Backend::kit_upload` only uses the raw bytes.
    if let Some(raw) = headers.get("x-file-name")
        && let Ok(text) = raw.to_str()
    {
        let _ = percent_decode_str(text).decode_utf8();
    }
    let backend = Arc::clone(&state.backend);
    match tokio::task::spawn_blocking(move || backend.kit_upload(&body)).await {
        Ok(reply) => reply_response(reply),
        Err(e) => error_response(StatusCode::INTERNAL_SERVER_ERROR, &format!("上传失败：{e}")),
    }
}

async fn handle_events(State(state): State<AppState>) -> impl IntoResponse {
    let stream = state.events.subscribe();
    Sse::new(stream).keep_alive(KeepAlive::new().interval(SSE_KEEPALIVE))
}

async fn handle_api_not_found() -> Response<Body> {
    error_response(StatusCode::NOT_FOUND, "未知接口")
}

async fn handle_static(State(state): State<AppState>, req: Request) -> Response<Body> {
    state.assets.serve(req.uri().path())
}

fn reply_response(reply: Reply) -> Response<Body> {
    match reply {
        Ok(raw) => Response::builder()
            .status(StatusCode::OK)
            .header(header::CONTENT_TYPE, "application/json")
            .body(Body::from(raw.get().to_owned()))
            .unwrap_or_else(|_| error_response(StatusCode::INTERNAL_SERVER_ERROR, "响应构造失败")),
        Err(msg) => {
            let status = if msg.starts_with("未知命令：") {
                StatusCode::NOT_FOUND
            } else {
                StatusCode::BAD_REQUEST
            };
            error_response(status, &msg)
        }
    }
}

fn error_response(status: StatusCode, message: &str) -> Response<Body> {
    let body = json!({ "error": message }).to_string();
    Response::builder()
        .status(status)
        .header(header::CONTENT_TYPE, "application/json")
        .body(Body::from(body))
        .unwrap_or_else(|_| Response::new(Body::empty()))
}

fn query_param(query: Option<&str>, key: &str) -> Option<String> {
    let query = query?;
    for pair in query.split('&') {
        let Some((k, v)) = pair.split_once('=') else {
            continue;
        };
        if k == key {
            return percent_decode_str(v)
                .decode_utf8()
                .ok()
                .map(std::borrow::Cow::into_owned);
        }
    }
    None
}

fn constant_time_eq(a: &[u8], b: &[u8]) -> bool {
    if a.len() != b.len() {
        return false;
    }
    let mut diff = 0u8;
    for (&x, &y) in a.iter().zip(b.iter()) {
        diff |= x ^ y;
    }
    diff == 0
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn generates_64_char_hex_token() {
        let t1 = generate_token().unwrap_or_default();
        let t2 = generate_token().unwrap_or_default();
        assert_eq!(t1.len(), 64);
        assert!(t1.bytes().all(|b| b.is_ascii_hexdigit()));
        assert_ne!(t1, t2);
    }

    #[test]
    fn extracts_token_from_query_string() {
        assert_eq!(
            query_param(Some("a=1&token=abc%201&b=2"), "token"),
            Some("abc 1".into())
        );
        assert_eq!(
            query_param(Some("flag&token=xyz"), "token"),
            Some("xyz".into())
        );
        assert_eq!(query_param(Some("a=1"), "token"), None);
    }

    #[test]
    fn constant_time_compare_works() {
        assert!(constant_time_eq(b"secret", b"secret"));
        assert!(!constant_time_eq(b"secret", b"secrex"));
        assert!(!constant_time_eq(b"secret", b"short"));
    }
}
