use std::{
    sync::atomic::{AtomicBool, Ordering},
    thread,
    time::{Duration, Instant},
};

use reqwest::{
    Client, Proxy, Response, StatusCode, Url,
    header::{ACCEPT, ACCEPT_ENCODING, LOCATION, RANGE, USER_AGENT},
    redirect::Policy,
};
use tokio::runtime::{Builder as RtBuilder, Runtime};

use crate::{
    error::UpdateError,
    proxy::{RouteMode, RouteTable, RouteUsed, detect_proxy_url},
};

const MAX_REDIRECTS: usize = 8;
const MAX_MANIFEST_BYTES: usize = 8 << 20;

pub(crate) struct OpenedResponse {
    pub response: Response,
    pub route: Option<RouteUsed>,
}

/// Sync-facade HTTP transport backed by an internal Tokio runtime + async `reqwest::Client`.
/// Using async `reqwest` internally allows exact 20s header timeouts, 25s per-chunk idle timeouts
/// without capping total large-file duration, and prompt cancellation.
pub(crate) struct HttpTransport {
    rt: Runtime,
    direct: Client,
    proxied: Option<Client>,
    routes: RouteTable,
    user_agent: String,
    allow_http: bool,
    connect_timeout: Duration,
    idle_timeout: Duration,
    retry_delays: Vec<Duration>,
}

impl HttpTransport {
    pub fn new(
        current_version: &str,
        allow_http: bool,
        connect_timeout: Duration,
        idle_timeout: Duration,
        retry_delays: Vec<Duration>,
    ) -> Result<Self, UpdateError> {
        let rt = RtBuilder::new_multi_thread()
            .worker_threads(2)
            .enable_all()
            .build()
            .map_err(|e| UpdateError::Network(e.to_string()))?;
        let direct = build_client(None, connect_timeout, idle_timeout)?;
        let proxied = detect_proxy_url()
            .and_then(|url| build_client(Some(&url), connect_timeout, idle_timeout).ok());
        Ok(Self {
            rt,
            direct,
            proxied,
            routes: RouteTable::default(),
            user_agent: format!("Rust-updater/{current_version}"),
            allow_http,
            connect_timeout,
            idle_timeout,
            retry_delays,
        })
    }

    /// Downloads a small resource (up to 8 MiB, e.g. `update.json` / `update.sig`) with retries.
    pub fn fetch_bytes(&self, url: &str) -> Result<Vec<u8>, UpdateError> {
        self.retry(
            None,
            || {},
            || {
                let mut opened = self.open(url, 0, None)?;
                let status = opened.response.status();
                if status != StatusCode::OK {
                    return Err((status_error(status), None));
                }
                let mut out = Vec::new();
                while let Some(chunk) =
                    self.next_chunk(&mut opened.response, opened.route.clone(), None)?
                {
                    if out.len() + chunk.len() > MAX_MANIFEST_BYTES {
                        return Err((UpdateError::ManifestTooLarge, None));
                    }
                    out.extend_from_slice(&chunk);
                }
                Ok(out)
            },
        )
    }

    /// Opens a GET request, following up to 8 redirects while enforcing HTTPS and per-host routing.
    pub fn open(
        &self,
        initial_url: &str,
        offset: u64,
        cancel: Option<&AtomicBool>,
    ) -> Result<OpenedResponse, (UpdateError, Option<RouteUsed>)> {
        let mut current =
            Url::parse(initial_url).map_err(|e| (UpdateError::Network(e.to_string()), None))?;

        for _ in 0..=MAX_REDIRECTS {
            if is_cancelled(cancel) {
                return Err((UpdateError::Cancelled, None));
            }
            let scheme = current.scheme();
            if scheme != "https" && !(scheme == "http" && self.allow_http) {
                return Err((UpdateError::HttpsRequired, None));
            }
            let host = current.host_str().unwrap_or_default().to_string();
            let can_proxy = self.proxied.is_some() && scheme == "https";
            let (client, route) = self.pick_client(&host, can_proxy);

            let mut req = client
                .get(current.clone())
                .header(USER_AGENT, &self.user_agent)
                .header(ACCEPT, "*/*")
                .header(ACCEPT_ENCODING, "identity");
            if offset > 0 {
                req = req.header(RANGE, format!("bytes={offset}-"));
            }

            let response = self.send_cancellable(req, route.clone(), cancel)?;
            let status = response.status();
            if is_redirect(status)
                && let Some(loc) = response
                    .headers()
                    .get(LOCATION)
                    .and_then(|v| v.to_str().ok())
            {
                current = current
                    .join(loc)
                    .map_err(|e| (UpdateError::Network(e.to_string()), None))?;
                continue;
            }
            return Ok(OpenedResponse { response, route });
        }

        Err((UpdateError::TooManyRedirects, None))
    }

    /// Reads the next response body chunk with per-chunk idle timeout and prompt cancellation.
    pub fn next_chunk(
        &self,
        response: &mut Response,
        route: Option<RouteUsed>,
        cancel: Option<&AtomicBool>,
    ) -> Result<Option<Vec<u8>>, (UpdateError, Option<RouteUsed>)> {
        let idle = self.idle_timeout;
        self.rt.block_on(async {
            let fut = response.chunk();
            tokio::pin!(fut);
            let deadline = tokio::time::Instant::now() + idle;
            loop {
                if is_cancelled(cancel) {
                    return Err((UpdateError::Cancelled, None));
                }
                let wake = (tokio::time::Instant::now() + Duration::from_millis(50)).min(deadline);
                match tokio::time::timeout_at(wake, &mut fut).await {
                    Ok(Ok(Some(bytes))) => return Ok(Some(bytes.to_vec())),
                    Ok(Ok(None)) => return Ok(None),
                    Ok(Err(err)) => return Err((map_body_error(&err), route)),
                    Err(_) if tokio::time::Instant::now() >= deadline => {
                        return Err((UpdateError::IdleTimeout, route));
                    }
                    Err(_) => {}
                }
            }
        })
    }

    /// Runs `op` with backoff retries, flipping the host's proxy/direct route on transport failure.
    pub fn retry<T, F, R>(
        &self,
        cancel: Option<&AtomicBool>,
        mut on_retry: R,
        mut op: F,
    ) -> Result<T, UpdateError>
    where
        F: FnMut() -> Result<T, (UpdateError, Option<RouteUsed>)>,
        R: FnMut(),
    {
        for attempt in 0.. {
            if is_cancelled(cancel) {
                return Err(UpdateError::Cancelled);
            }
            match op() {
                Ok(val) => return Ok(val),
                Err((err, route)) => {
                    if is_cancelled(cancel) || matches!(err, UpdateError::Cancelled) {
                        return Err(UpdateError::Cancelled);
                    }
                    if let Some(used) = route {
                        self.routes.flip(&used);
                    }
                    if attempt >= self.retry_delays.len() {
                        return Err(err);
                    }
                    on_retry();
                    sleep_cancellable(self.retry_delays[attempt], cancel)?;
                }
            }
        }
        unreachable!()
    }

    fn send_cancellable(
        &self,
        req: reqwest::RequestBuilder,
        route: Option<RouteUsed>,
        cancel: Option<&AtomicBool>,
    ) -> Result<Response, (UpdateError, Option<RouteUsed>)> {
        let timeout = self.connect_timeout;
        self.rt.block_on(async {
            let fut = req.send();
            tokio::pin!(fut);
            let deadline = tokio::time::Instant::now() + timeout;
            loop {
                if is_cancelled(cancel) {
                    return Err((UpdateError::Cancelled, None));
                }
                let wake = (tokio::time::Instant::now() + Duration::from_millis(50)).min(deadline);
                match tokio::time::timeout_at(wake, &mut fut).await {
                    Ok(Ok(resp)) => return Ok(resp),
                    Ok(Err(err)) => return Err((map_connect_error(&err), route)),
                    Err(_) if tokio::time::Instant::now() >= deadline => {
                        return Err((UpdateError::ConnectTimeout, route));
                    }
                    Err(_) => {}
                }
            }
        })
    }

    fn pick_client(&self, host: &str, can_proxy: bool) -> (&Client, Option<RouteUsed>) {
        if !can_proxy {
            return (&self.direct, None);
        }
        match (self.routes.mode_for(host), &self.proxied) {
            (RouteMode::Proxy, Some(px)) => (
                px,
                Some(RouteUsed {
                    host: host.to_string(),
                    via: RouteMode::Proxy,
                }),
            ),
            _ => (
                &self.direct,
                Some(RouteUsed {
                    host: host.to_string(),
                    via: RouteMode::Direct,
                }),
            ),
        }
    }
}

pub(crate) fn status_error(status: StatusCode) -> UpdateError {
    if status == StatusCode::NOT_FOUND {
        UpdateError::ReleaseNotFound
    } else {
        UpdateError::HttpStatus(status.as_u16())
    }
}

fn map_connect_error(err: &reqwest::Error) -> UpdateError {
    if err.is_timeout() {
        UpdateError::ConnectTimeout
    } else {
        UpdateError::Network(err.to_string())
    }
}

fn map_body_error(err: &reqwest::Error) -> UpdateError {
    if err.is_timeout() {
        UpdateError::IdleTimeout
    } else {
        UpdateError::Network(err.to_string())
    }
}

fn is_redirect(status: StatusCode) -> bool {
    matches!(
        status,
        StatusCode::MOVED_PERMANENTLY
            | StatusCode::FOUND
            | StatusCode::SEE_OTHER
            | StatusCode::TEMPORARY_REDIRECT
            | StatusCode::PERMANENT_REDIRECT
    )
}

fn is_cancelled(cancel: Option<&AtomicBool>) -> bool {
    cancel.is_some_and(|flag| flag.load(Ordering::Acquire))
}

fn sleep_cancellable(duration: Duration, cancel: Option<&AtomicBool>) -> Result<(), UpdateError> {
    let deadline = Instant::now() + duration;
    loop {
        if is_cancelled(cancel) {
            return Err(UpdateError::Cancelled);
        }
        let now = Instant::now();
        if now >= deadline {
            return Ok(());
        }
        thread::sleep((deadline - now).min(Duration::from_millis(50)));
    }
}

fn build_client(
    proxy_url: Option<&str>,
    connect_timeout: Duration,
    idle_timeout: Duration,
) -> Result<Client, UpdateError> {
    let mut builder = Client::builder()
        .redirect(Policy::none())
        .connect_timeout(connect_timeout)
        .read_timeout(idle_timeout)
        .no_proxy();
    if let Some(url) = proxy_url {
        let proxy = Proxy::all(url).map_err(|e| UpdateError::Network(e.to_string()))?;
        builder = builder.proxy(proxy);
    }
    builder
        .build()
        .map_err(|e| UpdateError::Network(e.to_string()))
}
