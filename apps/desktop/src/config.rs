//! Configuration: `config.json` in the config dir (`~/.config/scriba` on
//! Linux, `%APPDATA%\scriba` on Windows), overridable by env vars.
//!
//! ```json
//! {
//!   "convex_url": "https://xxx.convex.cloud",
//!   "convex_site_url": "https://xxx.convex.site",
//!   "web_url": "http://localhost:3010"
//! }
//! ```

use serde::{Deserialize, Serialize};
use std::path::PathBuf;

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct Config {
    #[serde(default)]
    pub convex_url: Option<String>,
    #[serde(default)]
    pub convex_site_url: Option<String>,
    #[serde(default)]
    pub web_url: Option<String>,
}

impl Config {
    pub fn load() -> Self {
        let mut cfg: Config = std::fs::read_to_string(config_dir().join("config.json"))
            .ok()
            .and_then(|s| {
                serde_json::from_str(&s)
                    .map_err(|e| log::warn!("bad config.json: {e}"))
                    .ok()
            })
            .unwrap_or_default();
        let env = |k: &str| std::env::var(k).ok().filter(|v| !v.is_empty());
        if let Some(v) = env("SCRIBA_CONVEX_URL") {
            cfg.convex_url = Some(v);
        }
        if let Some(v) = env("SCRIBA_CONVEX_SITE_URL") {
            cfg.convex_site_url = Some(v);
        }
        if let Some(v) = env("SCRIBA_WEB_URL") {
            cfg.web_url = Some(v);
        }
        // .convex.site is derivable from .convex.cloud
        if cfg.convex_site_url.is_none() {
            cfg.convex_site_url = cfg
                .convex_url
                .as_ref()
                .map(|u| u.replace(".convex.cloud", ".convex.site"));
        }
        if cfg.web_url.is_none() {
            cfg.web_url = Some("http://localhost:3010".into());
        }
        cfg
    }

    pub fn sync_configured(&self) -> bool {
        self.convex_url.is_some() && self.convex_site_url.is_some()
    }

    pub fn convex_url(&self) -> &str {
        self.convex_url.as_deref().unwrap_or_default()
    }
    pub fn site_url(&self) -> &str {
        self.convex_site_url
            .as_deref()
            .unwrap_or_default()
            .trim_end_matches('/')
    }
    pub fn web_url(&self) -> &str {
        self.web_url
            .as_deref()
            .unwrap_or_default()
            .trim_end_matches('/')
    }
}

pub fn config_dir() -> PathBuf {
    dirs::config_dir()
        .unwrap_or_else(|| PathBuf::from("."))
        .join("scriba")
}

/// Notes database + session; OS-specific (see `platform::data_dir`).
pub fn data_dir() -> PathBuf {
    crate::platform::data_dir()
}

pub fn offline_mode() -> bool {
    std::env::var("SCRIBA_OFFLINE").is_ok_and(|v| v == "1")
}
