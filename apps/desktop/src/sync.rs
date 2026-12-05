//! Convex sync engine. Runs on a tokio runtime; talks to the UI through
//! channels. The UI owns SQLite and decides how to merge (last-write-wins).

use crate::auth::{self, Expired};
use crate::config::Config;
use anyhow::{Result, anyhow};
use convex::{
    AuthenticationToken, ConvexClient, ConvexClientBuilder, FunctionResult, Value, WebSocketState,
};
use futures::StreamExt;
use serde::Deserialize;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::time::Duration;
use tokio::runtime::Handle;

#[derive(Clone, Debug, PartialEq)]
pub enum SyncStatus {
    /// No account / sync not configured.
    Disabled,
    Connecting,
    Online,
    Offline,
    Error(String),
}

#[derive(Clone, Debug, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct RemoteNote {
    pub uuid: String,
    pub title: String,
    pub content: String,
    pub updated_at: f64,
    pub deleted_at: Option<f64>,
    pub role: String,
    pub author_name: Option<String>,
    pub created_at: f64,
}

#[derive(Clone, Debug)]
pub struct PushNote {
    pub uuid: String,
    pub title: String,
    pub content: String,
    pub updated_at: i64,
    pub deleted: bool,
}

pub enum SyncCmd {
    Start { session_token: String },
    Push(PushNote),
    Stop,
}

pub enum SyncEvent {
    Status(SyncStatus),
    Notes(Vec<RemoteNote>),
    /// The server stored version `updated_at`.
    Pushed {
        uuid: String,
        updated_at: i64,
    },
    /// The server kept its own copy (same or newer clock): version
    /// `updated_at` lost the last-write-wins race.
    Superseded {
        uuid: String,
        updated_at: i64,
    },
    /// The server refused version `updated_at` with an application error
    /// (read-only, not a member, too large, ...). Retrying won't help.
    PushRejected {
        uuid: String,
        updated_at: i64,
        message: String,
    },
    AuthExpired,
}

/// How long the initial handshake (ensure + first subscription result) and a
/// single push may take before the session is considered stuck and restarted.
const HANDSHAKE_TIMEOUT: Duration = Duration::from_secs(30);
const PUSH_TIMEOUT: Duration = Duration::from_secs(30);

pub struct SyncHandle {
    pub cmds: async_channel::Sender<SyncCmd>,
    pub events: async_channel::Receiver<SyncEvent>,
}

pub fn spawn(rt: &Handle, cfg: Config) -> SyncHandle {
    let (cmd_tx, cmd_rx) = async_channel::unbounded::<SyncCmd>();
    let (ev_tx, ev_rx) = async_channel::unbounded::<SyncEvent>();
    let handle = rt.clone();
    rt.spawn(async move {
        let mut session: Option<tokio::task::JoinHandle<()>> = None;
        let mut push_tx: Option<async_channel::Sender<PushNote>> = None;
        while let Ok(cmd) = cmd_rx.recv().await {
            match cmd {
                SyncCmd::Start { session_token } => {
                    if let Some(s) = session.take() {
                        s.abort();
                    }
                    let (ptx, prx) = async_channel::unbounded();
                    push_tx = Some(ptx);
                    let cfg = cfg.clone();
                    let ev = ev_tx.clone();
                    session = Some(
                        handle.spawn(async move { supervise(cfg, session_token, prx, ev).await }),
                    );
                }
                SyncCmd::Push(n) => {
                    if let Some(p) = &push_tx {
                        let _ = p.send(n).await;
                    }
                }
                SyncCmd::Stop => {
                    if let Some(s) = session.take() {
                        s.abort();
                    }
                    push_tx = None;
                    let _ = ev_tx.send(SyncEvent::Status(SyncStatus::Disabled)).await;
                }
            }
        }
    });
    SyncHandle {
        cmds: cmd_tx,
        events: ev_rx,
    }
}

/// Keeps a session alive, retrying with backoff on failure.
async fn supervise(
    cfg: Config,
    token: String,
    pushes: async_channel::Receiver<PushNote>,
    ev: async_channel::Sender<SyncEvent>,
) {
    let mut backoff = Duration::from_secs(1);
    loop {
        let _ = ev.send(SyncEvent::Status(SyncStatus::Connecting)).await;
        match run(&cfg, &token, &pushes, &ev).await {
            Ok(()) => return,
            Err(e) if e.is::<Expired>() => {
                let _ = ev.send(SyncEvent::AuthExpired).await;
                return;
            }
            Err(e) => {
                log::warn!("sync error: {e:#}");
                let _ = ev
                    .send(SyncEvent::Status(SyncStatus::Error(short(&e))))
                    .await;
            }
        }
        tokio::time::sleep(backoff).await;
        backoff = (backoff * 2).min(Duration::from_secs(60));
    }
}

fn short(e: &anyhow::Error) -> String {
    let s = e.to_string();
    s.chars().take(80).collect()
}

fn fetcher(
    site: String,
    token: String,
    ev: async_channel::Sender<SyncEvent>,
) -> convex::AuthTokenFetcher {
    let site = Arc::new(site);
    let token = Arc::new(token);
    Box::new(move |_force| {
        let site = site.clone();
        let token = token.clone();
        let ev = ev.clone();
        Box::pin(async move {
            match auth::convex_jwt(&site, &token).await {
                Ok(jwt) => Ok(AuthenticationToken::User(jwt)),
                Err(e) => {
                    if e.is::<Expired>() {
                        let _ = ev.send(SyncEvent::AuthExpired).await;
                    }
                    Err(e)
                }
            }
        })
    })
}

fn result_value(r: FunctionResult) -> Result<serde_json::Value> {
    match r {
        FunctionResult::Value(v) => Ok(v.export()),
        FunctionResult::ErrorMessage(m) => Err(anyhow!(m)),
        FunctionResult::ConvexError(e) => Err(anyhow!(e.message)),
    }
}

#[derive(Deserialize)]
struct UpsertResult {
    applied: bool,
}

/// Outcome of one `notes:upsert` call.
enum PushOutcome {
    Event(SyncEvent),
    /// Transient failure (auth not ready, server error): keep the note dirty,
    /// it is pushed again on the next reconnect.
    Retry(String),
}

fn push_outcome(n: &PushNote, r: FunctionResult) -> PushOutcome {
    let (uuid, updated_at) = (n.uuid.clone(), n.updated_at);
    match r {
        FunctionResult::Value(v) => match serde_json::from_value::<UpsertResult>(v.export()) {
            Ok(UpsertResult { applied: true }) => {
                PushOutcome::Event(SyncEvent::Pushed { uuid, updated_at })
            }
            Ok(UpsertResult { applied: false }) => {
                PushOutcome::Event(SyncEvent::Superseded { uuid, updated_at })
            }
            Err(e) => PushOutcome::Retry(format!("bad upsert result: {e}")),
        },
        // Thrown with ConvexError on the server: a deliberate refusal. The
        // only transient one is "Unauthenticated" (token not attached yet).
        FunctionResult::ConvexError(e) if e.message != "Unauthenticated" => {
            PushOutcome::Event(SyncEvent::PushRejected {
                uuid,
                updated_at,
                message: e.message,
            })
        }
        FunctionResult::ConvexError(e) => PushOutcome::Retry(e.message),
        FunctionResult::ErrorMessage(m) => PushOutcome::Retry(m),
    }
}

async fn with_timeout<T>(
    what: &str,
    d: Duration,
    f: impl std::future::Future<Output = Result<T>>,
) -> Result<T> {
    tokio::time::timeout(d, f)
        .await
        .map_err(|_| anyhow!("{what} timed out"))?
}

async fn run(
    cfg: &Config,
    token: &str,
    pushes: &async_channel::Receiver<PushNote>,
    ev: &async_channel::Sender<SyncEvent>,
) -> Result<()> {
    // Fail fast (and detect expired sessions) before opening the socket.
    auth::convex_jwt(cfg.site_url(), token).await?;

    let (state_tx, mut state_rx) = tokio::sync::mpsc::channel::<WebSocketState>(8);
    let mut client: ConvexClient = ConvexClientBuilder::new(cfg.convex_url())
        .with_on_state_change(state_tx)
        .build()
        .await?;
    client
        .set_auth_callback(Some(fetcher(
            cfg.site_url().into(),
            token.into(),
            ev.clone(),
        )))
        .await;

    with_timeout("users:ensure", HANDSHAKE_TIMEOUT, async {
        result_value(client.mutation("users:ensure", BTreeMap::new()).await?)
    })
    .await?;
    let mut sub = with_timeout("notes:list subscribe", HANDSHAKE_TIMEOUT, async {
        Ok(client.subscribe("notes:list", BTreeMap::new()).await?)
    })
    .await?;
    // Wait for the first result so "Online" means the list really arrived.
    let first = tokio::time::timeout(HANDSHAKE_TIMEOUT, sub.next())
        .await
        .map_err(|_| anyhow!("notes:list timed out"))?
        .ok_or_else(|| anyhow!("subscription closed"))?;
    on_list(first, ev).await?;
    let _ = ev.send(SyncEvent::Status(SyncStatus::Online)).await;

    // pushes run sequentially on their own client handle
    let mut push_client = client.clone();
    let push_ev = ev.clone();
    let pushes = pushes.clone();
    // Ends with an error when a push hangs or the transport fails, so the
    // session is torn down and restarted (dirty notes are re-pushed then).
    let mut pusher = tokio::spawn(async move {
        while let Ok(n) = pushes.recv().await {
            let mut args = BTreeMap::new();
            args.insert("uuid".to_string(), Value::from(n.uuid.clone()));
            args.insert("title".to_string(), Value::from(n.title.clone()));
            args.insert("content".to_string(), Value::from(n.content.clone()));
            args.insert("updatedAt".to_string(), Value::Float64(n.updated_at as f64));
            args.insert("deleted".to_string(), Value::Boolean(n.deleted));
            let r = with_timeout("notes:upsert", PUSH_TIMEOUT, async {
                Ok(push_client.mutation("notes:upsert", args).await?)
            })
            .await?;
            match push_outcome(&n, r) {
                PushOutcome::Event(e) => {
                    let _ = push_ev.send(e).await;
                }
                PushOutcome::Retry(m) => log::warn!("push {} failed (will retry): {m}", n.uuid),
            }
        }
        Ok::<(), anyhow::Error>(())
    });
    let abort = pusher.abort_handle();
    struct AbortOnDrop(tokio::task::AbortHandle);
    impl Drop for AbortOnDrop {
        fn drop(&mut self) {
            self.0.abort();
        }
    }
    let _pusher = AbortOnDrop(abort);

    // refresh the JWT before it expires, even without reconnects
    let mut refresh = tokio::time::interval(Duration::from_secs(10 * 60));
    refresh.tick().await;

    loop {
        tokio::select! {
            r = sub.next() => {
                let Some(r) = r else { return Err(anyhow!("subscription closed")) };
                on_list(r, ev).await?;
            }
            r = &mut pusher => {
                return match r {
                    Ok(Ok(())) => Err(anyhow!("push queue closed")),
                    Ok(Err(e)) => Err(e),
                    Err(e) => Err(anyhow!("pusher crashed: {e}")),
                };
            }
            s = state_rx.recv() => {
                let status = match s {
                    Some(WebSocketState::Connected) => SyncStatus::Online,
                    Some(WebSocketState::Connecting) => SyncStatus::Offline,
                    None => continue,
                };
                let _ = ev.send(SyncEvent::Status(status)).await;
            }
            _ = refresh.tick() => {
                client.set_auth_callback(Some(fetcher(cfg.site_url().into(), token.into(), ev.clone()))).await;
            }
        }
    }
}

/// Forwards one `notes:list` result to the UI. `null` means the server doesn't
/// see us as signed in: never turn that into "no notes" (the UI would drop
/// every synced local note); restart the session instead.
async fn on_list(r: FunctionResult, ev: &async_channel::Sender<SyncEvent>) -> Result<()> {
    match result_value(r) {
        Ok(serde_json::Value::Null) => Err(anyhow!("notes:list: not authenticated")),
        Ok(v) => {
            let notes: Vec<RemoteNote> = serde_json::from_value(v)?;
            let _ = ev.send(SyncEvent::Notes(notes)).await;
            Ok(())
        }
        Err(e) => {
            log::warn!("notes:list error: {e:#}");
            Ok(())
        }
    }
}
