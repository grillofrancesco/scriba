//! Desktop sign-in through the hosted page on Convex (Better Auth + Google,
//! see `convex/signIn.ts`):
//!
//! 1. listen on a random loopback port
//! 2. open `{convex site}/sign-in?port=…&state=…` in the browser
//! 3. the page signs the user in and redirects to
//!    `http://127.0.0.1:{port}/callback?token=<one-time token>&state=…`
//! 4. exchange the one-time token with Better Auth (on Convex) for a session
//!    token, stored in `~/.local/share/scriba/session.json` (mode 0600)
//! 5. the session token is traded for short-lived Convex JWTs as needed.

use crate::config::{Config, data_dir};
use anyhow::{Context as _, Result, anyhow, bail};
use serde::{Deserialize, Serialize};
use std::time::Duration;
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::TcpListener;

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Session {
    pub token: String,
    pub name: String,
    pub email: String,
    #[serde(default)]
    pub image: Option<String>,
}

#[derive(Debug)]
pub struct Expired;
impl std::fmt::Display for Expired {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("session expired")
    }
}
impl std::error::Error for Expired {}

fn session_path() -> std::path::PathBuf {
    data_dir().join("session.json")
}

pub fn load_session() -> Option<Session> {
    let s = std::fs::read_to_string(session_path()).ok()?;
    serde_json::from_str(&s).ok()
}

pub fn save_session(s: &Session) -> Result<()> {
    let path = session_path();
    std::fs::create_dir_all(path.parent().unwrap())?;
    let json = serde_json::to_string_pretty(s)?;
    #[cfg(unix)]
    {
        use std::io::Write;
        use std::os::unix::fs::OpenOptionsExt;
        let mut f = std::fs::OpenOptions::new()
            .write(true)
            .create(true)
            .truncate(true)
            .mode(0o600)
            .open(&path)?;
        f.write_all(json.as_bytes())?;
    }
    #[cfg(not(unix))]
    std::fs::write(&path, json)?;
    Ok(())
}

pub fn clear_session() {
    let _ = std::fs::remove_file(session_path());
}

fn http() -> reqwest::Client {
    reqwest::Client::builder()
        .timeout(Duration::from_secs(20))
        .user_agent(concat!("scriba-desktop/", env!("CARGO_PKG_VERSION")))
        .build()
        .expect("http client")
}

/// Full interactive sign-in. Resolves once the browser hands back a token.
pub async fn login(cfg: Config) -> Result<Session> {
    if !cfg.sync_configured() {
        bail!("Convex URL not configured (see docs/desktop.md)");
    }
    let listener = TcpListener::bind("127.0.0.1:0")
        .await
        .context("bind loopback")?;
    let port = listener.local_addr()?.port();
    let state = uuid::Uuid::new_v4().simple().to_string();
    let url = format!("{}/sign-in?port={port}&state={state}", cfg.site_url());
    open::that_detached(&url).with_context(|| format!("open browser at {url}"))?;
    log::info!("waiting for browser sign-in on port {port}");
    let ott = tokio::time::timeout(Duration::from_secs(300), accept_callback(&listener, &state))
        .await
        .map_err(|_| anyhow!("sign-in timed out"))??;
    exchange(&cfg, &ott).await
}

async fn accept_callback(listener: &TcpListener, state: &str) -> Result<String> {
    loop {
        let (mut sock, _) = listener.accept().await?;
        let mut buf = vec![0u8; 8192];
        let mut n = 0;
        while n < buf.len() {
            let r = sock.read(&mut buf[n..]).await?;
            if r == 0 {
                break;
            }
            n += r;
            if buf[..n].windows(4).any(|w| w == b"\r\n\r\n") {
                break;
            }
        }
        let req = String::from_utf8_lossy(&buf[..n]);
        let target = req
            .lines()
            .next()
            .and_then(|l| l.split_whitespace().nth(1))
            .unwrap_or("");
        let (path, query) = target.split_once('?').unwrap_or((target, ""));
        if path != "/callback" {
            respond(&mut sock, 404, "Not found").await;
            continue;
        }
        let params: Vec<(String, String)> = query
            .split('&')
            .filter_map(|kv| kv.split_once('='))
            .map(|(k, v)| (percent_decode(k), percent_decode(v)))
            .collect();
        let get = |k: &str| {
            params
                .iter()
                .find(|(kk, _)| kk == k)
                .map(|(_, v)| v.clone())
        };
        if get("state").as_deref() != Some(state) {
            respond(
                &mut sock,
                400,
                "State mismatch — start the sign-in again from Scriba.",
            )
            .await;
            continue;
        }
        let Some(token) = get("token") else {
            respond(&mut sock, 400, "Missing token").await;
            continue;
        };
        respond(
            &mut sock,
            200,
            "Scriba is signed in. You can close this tab.",
        )
        .await;
        return Ok(token);
    }
}

async fn respond(sock: &mut tokio::net::TcpStream, status: u16, msg: &str) {
    let body = format!(
        "<!doctype html><meta charset=utf-8><title>Scriba</title>\
         <body style=\"font-family:system-ui;background:#f7f6f2;color:#26241f;display:grid;place-items:center;height:90vh\">\
         <p style=\"font-size:18px\">{msg}</p></body>"
    );
    let reason = match status {
        200 => "OK",
        400 => "Bad Request",
        _ => "Not Found",
    };
    let resp = format!(
        "HTTP/1.1 {status} {reason}\r\nContent-Type: text/html; charset=utf-8\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    );
    let _ = sock.write_all(resp.as_bytes()).await;
    let _ = sock.shutdown().await;
}

fn percent_decode(s: &str) -> String {
    let b = s.as_bytes();
    let mut out = Vec::with_capacity(b.len());
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'%' if i + 2 < b.len() => {
                let hex = std::str::from_utf8(&b[i + 1..i + 3])
                    .ok()
                    .and_then(|h| u8::from_str_radix(h, 16).ok());
                match hex {
                    Some(v) => {
                        out.push(v);
                        i += 3;
                    }
                    None => {
                        out.push(b'%');
                        i += 1;
                    }
                }
            }
            b'+' => {
                out.push(b' ');
                i += 1;
            }
            c => {
                out.push(c);
                i += 1;
            }
        }
    }
    String::from_utf8_lossy(&out).into_owned()
}

#[derive(Deserialize)]
struct VerifyResponse {
    session: VerifySession,
    user: VerifyUser,
}
#[derive(Deserialize)]
struct VerifySession {
    token: String,
}
#[derive(Deserialize)]
struct VerifyUser {
    #[serde(default)]
    name: Option<String>,
    email: String,
    #[serde(default)]
    image: Option<String>,
}

async fn exchange(cfg: &Config, ott: &str) -> Result<Session> {
    let resp = http()
        .post(format!("{}/api/auth/one-time-token/verify", cfg.site_url()))
        .header("Origin", cfg.site_url())
        .json(&serde_json::json!({ "token": ott }))
        .send()
        .await
        .context("contact auth server")?;
    let status = resp.status();
    if !status.is_success() {
        let body = resp.text().await.unwrap_or_default();
        bail!("token exchange failed ({status}): {body}");
    }
    let v: VerifyResponse = resp.json().await.context("parse session")?;
    let s = Session {
        token: v.session.token,
        name: v.user.name.unwrap_or_else(|| v.user.email.clone()),
        email: v.user.email,
        image: v.user.image,
    };
    save_session(&s)?;
    Ok(s)
}

/// Trades the session token for a Convex JWT (valid ~15 minutes).
pub async fn convex_jwt(site_url: &str, session_token: &str) -> Result<String> {
    let resp = http()
        .get(format!("{site_url}/api/auth/convex/token"))
        .bearer_auth(session_token)
        .send()
        .await
        .context("contact auth server")?;
    if resp.status() == reqwest::StatusCode::UNAUTHORIZED {
        return Err(Expired.into());
    }
    if !resp.status().is_success() {
        bail!("token endpoint returned {}", resp.status());
    }
    #[derive(Deserialize)]
    struct T {
        token: Option<String>,
    }
    let t: T = resp.json().await?;
    t.token.ok_or_else(|| Expired.into())
}

#[cfg(test)]
mod tests {
    #[test]
    fn decode() {
        assert_eq!(super::percent_decode("a%20b+c"), "a b c");
        assert_eq!(super::percent_decode("abc%2"), "abc%2");
        assert_eq!(super::percent_decode("%41"), "A");
    }
}
