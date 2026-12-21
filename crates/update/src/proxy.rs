use std::{collections::HashMap, env, sync::Mutex};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum RouteMode {
    Proxy,
    Direct,
}

#[derive(Debug, Clone)]
pub(crate) struct RouteUsed {
    pub host: String,
    pub via: RouteMode,
}

/// Per-host proxy/direct route tracker matching Node `routes` map.
#[derive(Default)]
pub(crate) struct RouteTable {
    modes: Mutex<HashMap<String, RouteMode>>,
}

impl RouteTable {
    pub fn mode_for(&self, host: &str) -> RouteMode {
        self.modes
            .lock()
            .ok()
            .and_then(|map| map.get(host).copied())
            .unwrap_or(RouteMode::Proxy)
    }

    pub fn flip(&self, used: &RouteUsed) {
        if let Ok(mut map) = self.modes.lock() {
            let next = match used.via {
                RouteMode::Proxy => RouteMode::Direct,
                RouteMode::Direct => RouteMode::Proxy,
            };
            map.insert(used.host.clone(), next);
        }
    }
}

/// Discovers proxy URL from `HTTPS_PROXY`/`ALL_PROXY` env vars, falling back to Windows Internet Settings.
pub(crate) fn detect_proxy_url() -> Option<String> {
    for key in ["HTTPS_PROXY", "https_proxy", "ALL_PROXY", "all_proxy"] {
        if let Ok(val) = env::var(key) {
            let trimmed = val.trim();
            if trimmed.starts_with("http://") || trimmed.starts_with("https://") {
                return Some(trimmed.to_string());
            }
        }
    }
    detect_windows_registry_proxy()
}

#[cfg(windows)]
fn detect_windows_registry_proxy() -> Option<String> {
    use std::{os::windows::process::CommandExt, process::Command};
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;

    let out = Command::new("reg")
        .args([
            "query",
            r"HKCU\Software\Microsoft\Windows\CurrentVersion\Internet Settings",
        ])
        .creation_flags(CREATE_NO_WINDOW)
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&out.stdout);
    let enabled = text
        .lines()
        .any(|line| line.contains("ProxyEnable") && line.contains("0x1"));
    if !enabled {
        return None;
    }
    let raw = text
        .lines()
        .find(|line| line.contains("ProxyServer"))
        .and_then(|line| line.split_whitespace().last())?;
    parse_windows_proxy_server(raw)
}

#[cfg(not(windows))]
fn detect_windows_registry_proxy() -> Option<String> {
    None
}

pub(crate) fn parse_windows_proxy_server(raw: &str) -> Option<String> {
    let parts: Vec<&str> = raw.split(';').filter(|p| !p.is_empty()).collect();
    let pick = parts
        .iter()
        .find(|p| p.to_ascii_lowercase().starts_with("https="))
        .or_else(|| {
            parts
                .iter()
                .find(|p| p.to_ascii_lowercase().starts_with("http="))
        })
        .or_else(|| parts.iter().find(|p| !p.contains('=')))?;
    let stripped = pick.split_once('=').map_or(*pick, |(_, rhs)| rhs);
    if stripped.contains("://") {
        Some(stripped.to_string())
    } else if stripped.contains(':') {
        Some(format!("http://{stripped}"))
    } else {
        Some(format!("http://{stripped}:80"))
    }
}
