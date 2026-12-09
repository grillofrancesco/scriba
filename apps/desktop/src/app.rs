//! Root view: owns the notes, the editor, sync and the window chrome.

use crate::auth::{self, Session};
use crate::config::{self, Config};
use crate::editor::{Editor, EditorEvent};
use crate::platform;
use crate::store::{Note, Store, derive_title};
use crate::sync::{self, PushNote, RemoteNote, SyncCmd, SyncEvent, SyncHandle, SyncStatus};
use crate::theme;
use crate::tooltip::Tooltip;
use gpui::{
    AnyElement, App, Bounds, Context, DispatchPhase, Entity, FocusHandle, Focusable, FontWeight,
    Hsla, MouseButton, MouseDownEvent, MouseMoveEvent, MouseUpEvent, ScrollDelta, ScrollWheelEvent, SharedString, Task, Window, actions, canvas, div,
    fill, point, prelude::*, px, size,
};
use std::collections::HashMap;
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};

actions!(
    scriba,
    [
        NextNote,
        PrevNote,
        NewNote,
        ToggleOverview,
        CloseOverview,
        DeleteNote
    ]
);

pub fn bindings() -> Vec<gpui::KeyBinding> {
    use gpui::KeyBinding as K;
    vec![
        K::new("ctrl-alt-right", NextNote, None),
        K::new("ctrl-alt-left", PrevNote, None),
        K::new("ctrl-pagedown", NextNote, None),
        K::new("ctrl-pageup", PrevNote, None),
        K::new("ctrl-n", NewNote, None),
        K::new("ctrl-d", ToggleOverview, None),
        K::new("ctrl-o", ToggleOverview, None),
        K::new("escape", CloseOverview, None),
        K::new("ctrl-shift-backspace", DeleteNote, None),
    ]
}

pub fn now_ms() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_millis() as i64)
        .unwrap_or(0)
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum Mode {
    Login,
    Editor,
    Overview,
}

#[derive(Clone, PartialEq)]
enum LoginState {
    Idle,
    Waiting,
    Error(String),
}

#[derive(Default)]
struct Gesture {
    acc_x: f32,
    acc_zoom: f32,
    last: Option<Instant>,
    fired: bool,
    /// A horizontal swipe is dragging the note (axis locked until release).
    swiping: bool,
    /// Recent (time, acc_x) samples, to measure the release velocity.
    samples: Vec<(Instant, f32)>,
}

impl Gesture {
    /// Horizontal velocity (px/ms) over the last moments of the swipe.
    fn velocity(&self) -> f32 {
        let Some(&(t1, x1)) = self.samples.last() else {
            return 0.;
        };
        let Some(&(t0, x0)) = self
            .samples
            .iter()
            .find(|(t, _)| t1.duration_since(*t) <= SWIPE_VELOCITY_WINDOW)
        else {
            return 0.;
        };
        let dt = t1.duration_since(t0).as_secs_f32() * 1000.;
        if dt < 1. { 0. } else { (x1 - x0) / dt }
    }
}

/// Fraction of the page width a swipe must drag to switch on release.
const SWIPE_THRESHOLD: f32 = 0.3;
/// A release faster than this (px/ms) towards a note switches too (flick).
const SWIPE_FLICK: f32 = 0.5;
const SWIPE_VELOCITY_WINDOW: Duration = Duration::from_millis(80);
/// No scroll events for this long = fingers lifted (GPUI has no end phase).
const SWIPE_RELEASE: Duration = Duration::from_millis(110);
/// Drag resistance when there is no note to switch to.
const SWIPE_RUBBER: f32 = 0.25;
/// Gap between pages while swiping (matches the editor's PAGE_GAP).
const PAGE_GAP: f32 = 24.0;
/// Slide-in distance when switching with the keyboard.
const SLIDE_KEYS: f32 = 36.0;
const ZOOM_THRESHOLD: f32 = 60.0;
const GESTURE_GAP: Duration = Duration::from_millis(260);
const SAVE_DEBOUNCE: Duration = Duration::from_millis(350);

pub struct Scriba {
    cfg: Config,
    store: Store,
    notes: Vec<Note>,
    current: usize,
    editor: Entity<Editor>,
    mode: Mode,
    header_hover: bool,
    /// The header's drag area. Tracked on its own because on Windows it
    /// occludes the header behind it (see `platform::drag_window`).
    drag_hover: bool,
    focus: FocusHandle,
    sync: Option<SyncHandle>,
    sync_status: SyncStatus,
    /// Last `notes:list` result, to re-run the merge after a push outcome.
    last_remote: Option<Vec<RemoteNote>>,
    /// Versions the server refused for good (e.g. too large), by uuid:
    /// (updated_at, message). Not re-pushed until the note is edited again.
    rejected: HashMap<String, (i64, String)>,
    session: Option<Session>,
    login: LoginState,
    gesture: Gesture,
    swipe_release: Option<Task<()>>,
    /// Window x where a middle-button (wheel click) drag started.
    middle_drag: Option<f32>,
    pending_save: bool,
    save_task: Option<Task<()>>,
    rt: tokio::runtime::Handle,
    _tasks: Vec<Task<()>>,
    _subs: Vec<gpui::Subscription>,
}

impl Focusable for Scriba {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus.clone()
    }
}

impl Scriba {
    pub fn new(
        rt: tokio::runtime::Handle,
        commands: async_channel::Receiver<crate::ipc::Command>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        let cfg = Config::load();
        let store =
            Store::open(&config::data_dir().join("notes.sqlite3")).expect("open notes database");
        if cfg.sync_configured()
            && let Err(e) = store.rebind_deployment(cfg.convex_url())
        {
            log::error!("rebind deployment: {e:#}");
        }
        let editor = cx.new(Editor::new);
        let subs = vec![cx.subscribe(
            &editor,
            |this: &mut Self, _, ev: &EditorEvent, cx| match ev {
                EditorEvent::Changed => this.on_edit(cx),
            },
        )];

        let offline = config::offline_mode();
        let session = if offline { None } else { auth::load_session() };
        let mode = if offline || session.is_some() {
            Mode::Editor
        } else {
            Mode::Login
        };

        let mut this = Self {
            cfg,
            store,
            notes: Vec::new(),
            current: 0,
            editor,
            mode,
            header_hover: false,
            drag_hover: false,
            focus: cx.focus_handle(),
            sync: None,
            sync_status: SyncStatus::Disabled,
            last_remote: None,
            rejected: HashMap::new(),
            session,
            login: LoginState::Idle,
            gesture: Gesture::default(),
            swipe_release: None,
            middle_drag: None,
            pending_save: false,
            save_task: None,
            rt,
            _tasks: Vec::new(),
            _subs: subs,
        };
        this.reload_notes(None, cx);
        let last = this.store.kv_get("current").ok().flatten();
        if let Some(i) = last.and_then(|u| this.notes.iter().position(|n| n.uuid == u)) {
            this.current = i;
        } else {
            this.current = this.notes.len().saturating_sub(1);
        }
        this.ensure_note();
        this.load_current(None, cx);

        this._tasks.push(cx.spawn_in(window, async move |this, cx| {
            while let Ok(cmd) = commands.recv().await {
                let r = this.update_in(cx, |this, window, cx| match cmd {
                    crate::ipc::Command::Show => window.activate_window(),
                    crate::ipc::Command::Quit => this.quit(cx),
                });
                if r.is_err() {
                    break;
                }
            }
        }));

        if !offline && this.cfg.sync_configured() {
            this.start_sync(cx);
        }

        window.focus(&this.editor.focus_handle(cx));
        this
    }

    // ----- notes ------------------------------------------------------------

    fn ensure_note(&mut self) {
        if self.notes.is_empty() {
            self.notes.push(Note::new_local(now_ms()));
            self.current = 0;
        }
        self.current = self.current.min(self.notes.len() - 1);
    }

    /// Reloads from SQLite, keeping `keep` (an unsaved in-memory note).
    fn reload_notes(&mut self, keep: Option<Note>, _cx: &mut Context<Self>) {
        let current_uuid = self.notes.get(self.current).map(|n| n.uuid.clone());
        let mut notes = self.store.visible_notes().unwrap_or_default();
        if let Some(k) = keep
            && !notes.iter().any(|n| n.uuid == k.uuid)
        {
            notes.push(k);
            notes.sort_by(|a, b| (a.created_at, &a.uuid).cmp(&(b.created_at, &b.uuid)));
        }
        self.notes = notes;
        if let Some(u) = current_uuid
            && let Some(i) = self.notes.iter().position(|n| n.uuid == u)
        {
            self.current = i;
        }
    }

    fn current_note(&self) -> Option<&Note> {
        self.notes.get(self.current)
    }

    fn load_current(&mut self, slide: Option<f32>, cx: &mut Context<Self>) {
        let (text, ro, uuid) = match self.current_note() {
            Some(n) => (n.content.clone(), n.read_only(), n.uuid.clone()),
            None => return,
        };
        let _ = self.store.kv_set("current", &uuid);
        self.editor.update(cx, |e, cx| e.load(text, ro, slide, cx));
        cx.notify();
    }

    fn on_edit(&mut self, cx: &mut Context<Self>) {
        let text = self.editor.read(cx).buffer.text().to_string();
        let Some(n) = self.notes.get_mut(self.current) else {
            return;
        };
        if n.content == text {
            return;
        }
        n.content = text;
        n.title = derive_title(&n.content);
        n.updated_at = now_ms().max(n.updated_at + 1);
        n.dirty = true;
        self.pending_save = true;
        if self.save_task.is_none() {
            self.save_task = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(SAVE_DEBOUNCE).await;
                let _ = this.update(cx, |this, cx| {
                    this.save_task = None;
                    this.flush_save(cx);
                });
            }));
        }
        cx.notify();
    }

    /// Writes the current note to SQLite and queues it for sync.
    fn flush_save(&mut self, _cx: &mut Context<Self>) {
        if !self.pending_save {
            return;
        }
        self.pending_save = false;
        let Some(n) = self.notes.get(self.current).cloned() else {
            return;
        };
        if n.is_blank() && !n.remote {
            // never persist an empty local-only note
            let _ = self.store.delete_row(&n.uuid);
            return;
        }
        if let Err(e) = self.store.upsert(&n) {
            log::error!("save failed: {e:#}");
            return;
        }
        self.push(&n);
    }

    fn push(&self, n: &Note) {
        if self
            .rejected
            .get(&n.uuid)
            .is_some_and(|(at, _)| *at == n.updated_at)
        {
            return;
        }
        if let Some(s) = &self.sync {
            let _ = s.cmds.try_send(SyncCmd::Push(PushNote {
                uuid: n.uuid.clone(),
                title: n.title.clone(),
                content: n.content.clone(),
                updated_at: n.updated_at,
                deleted: n.deleted,
            }));
        }
    }

    /// Deletes the note at `i` (tombstone if the server knows it).
    fn delete_at(&mut self, i: usize) {
        let Some(mut n) = self.notes.get(i).cloned() else {
            return;
        };
        if n.remote {
            n.deleted = true;
            n.dirty = true;
            n.updated_at = now_ms().max(n.updated_at + 1);
            let _ = self.store.upsert(&n);
            self.push(&n);
        } else {
            let _ = self.store.delete_row(&n.uuid);
        }
        self.notes.remove(i);
        if self.current > i || self.current >= self.notes.len() {
            self.current = self.current.saturating_sub(1);
        }
    }

    /// Deletes the current note if it is empty (and not the only one).
    fn drop_current_if_blank(&mut self) -> bool {
        self.save_task = None;
        let blank = self.current_note().is_some_and(|n| n.is_blank());
        if blank && self.notes.len() > 1 {
            let i = self.current;
            self.delete_at(i);
            return true;
        }
        false
    }

    /// Whether `go(dir)` would switch to another note.
    fn can_go(&self, dir: i32) -> bool {
        if dir > 0 {
            let last = self.current + 1 >= self.notes.len();
            !(last && self.current_note().is_some_and(|n| n.is_blank()))
        } else {
            self.current > 0
        }
    }

    /// Text of the note `go(dir)` would show ("" for a new note), if any.
    fn neighbor_text(&self, dir: i32) -> Option<String> {
        if !self.can_go(dir) {
            return None;
        }
        let i = if dir > 0 {
            self.current + 1
        } else {
            self.current - 1
        };
        Some(
            self.notes
                .get(i)
                .map(|n| n.content.clone())
                .unwrap_or_default(),
        )
    }

    fn go(&mut self, dir: i32, cx: &mut Context<Self>) {
        self.go_from(dir, dir as f32 * SLIDE_KEYS, cx)
    }

    /// Switches note; the new one slides in from `slide` px.
    fn go_from(&mut self, dir: i32, slide: f32, cx: &mut Context<Self>) {
        self.flush_save(cx);
        let i = self.current;
        let last = i + 1 >= self.notes.len();
        let blank = self.current_note().is_some_and(|n| n.is_blank());
        if dir > 0 {
            if last {
                // past the last note: start a new one (unless this one is empty)
                if blank {
                    return;
                }
                self.notes.push(Note::new_local(now_ms()));
                self.current = self.notes.len() - 1;
            } else if self.drop_current_if_blank() {
                // removal shifted the next note into index i
                self.current = i;
            } else {
                self.current = i + 1;
            }
        } else {
            if i == 0 {
                return;
            }
            self.drop_current_if_blank();
            self.current = i - 1;
        }
        self.ensure_note();
        self.load_current(Some(slide), cx);
    }

    fn new_note(&mut self, cx: &mut Context<Self>) {
        self.flush_save(cx);
        if self
            .current_note()
            .is_some_and(|n| n.is_blank() && !n.remote)
        {
            self.mode = Mode::Editor;
            cx.notify();
            return;
        }
        self.drop_current_if_blank();
        self.notes.push(Note::new_local(now_ms()));
        self.current = self.notes.len() - 1;
        self.mode = Mode::Editor;
        self.load_current(Some(SLIDE_KEYS), cx);
    }

    fn open_index(&mut self, i: usize, window: &mut Window, cx: &mut Context<Self>) {
        self.flush_save(cx);
        let target = self.notes.get(i).map(|n| n.uuid.clone());
        if i != self.current {
            self.drop_current_if_blank();
        }
        if let Some(u) = target
            && let Some(j) = self.notes.iter().position(|n| n.uuid == u)
        {
            self.current = j;
        }
        self.ensure_note();
        self.mode = Mode::Editor;
        self.load_current(None, cx);
        window.focus(&self.editor.focus_handle(cx));
    }

    /// Save and exit: the header's × button (and `scriba --quit`).
    fn quit(&mut self, cx: &mut Context<Self>) {
        self.flush_save(cx);
        cx.quit();
    }

    // ----- sync -------------------------------------------------------------

    fn start_sync(&mut self, cx: &mut Context<Self>) {
        let Some(session) = self.session.clone() else {
            return;
        };
        if self.sync.is_none() {
            let handle = sync::spawn(&self.rt, self.cfg.clone());
            let events = handle.events.clone();
            self._tasks.push(cx.spawn(async move |this, cx| {
                while let Ok(ev) = events.recv().await {
                    if this
                        .update(cx, |this, cx| this.on_sync_event(ev, cx))
                        .is_err()
                    {
                        break;
                    }
                }
            }));
            self.sync = Some(handle);
        }
        if let Some(s) = &self.sync {
            let _ = s.cmds.try_send(SyncCmd::Start {
                session_token: session.token,
            });
        }
    }

    fn on_sync_event(&mut self, ev: SyncEvent, cx: &mut Context<Self>) {
        match ev {
            SyncEvent::Status(s) => {
                let became_online =
                    s == SyncStatus::Online && self.sync_status != SyncStatus::Online;
                self.sync_status = s;
                if became_online {
                    for n in self.store.dirty_notes().unwrap_or_default() {
                        self.push(&n);
                    }
                }
            }
            SyncEvent::Notes(remote) => {
                self.last_remote = Some(remote.clone());
                self.merge_remote(remote, cx);
            }
            SyncEvent::Pushed { uuid, updated_at } => {
                self.rejected.remove(&uuid);
                let _ = self.store.mark_pushed(&uuid, updated_at);
                if let Some(n) = self.notes.iter_mut().find(|n| n.uuid == uuid) {
                    n.remote = true;
                    if n.updated_at <= updated_at {
                        n.dirty = false;
                    }
                }
            }
            SyncEvent::Superseded { uuid, updated_at } => {
                // The server copy is as new or newer: stop pushing ours and
                // let the merge bring the server copy in.
                let _ = self.store.mark_superseded(&uuid, updated_at);
                self.remerge(cx);
            }
            SyncEvent::PushRejected {
                uuid,
                updated_at,
                message,
            } => {
                log::warn!("server rejected {uuid}: {message}");
                if message.contains("Read-only") || message.contains("Not a member") {
                    // Our change can never be applied: throw it away so the
                    // server copy (or its absence) wins on the next merge.
                    let _ = self.store.discard_local(&uuid, updated_at);
                    self.remerge(cx);
                } else {
                    // e.g. "Note too large": keep it locally, retry after the
                    // next edit.
                    self.rejected.insert(uuid, (updated_at, message));
                }
            }
            SyncEvent::AuthExpired => {
                auth::clear_session();
                self.session = None;
                self.sync_status = SyncStatus::Disabled;
                self.login = LoginState::Error("Session expired — please sign in again.".into());
                self.mode = Mode::Login;
            }
        }
        cx.notify();
    }

    /// Re-runs the merge against the last server list (or just reloads).
    fn remerge(&mut self, cx: &mut Context<Self>) {
        match self.last_remote.clone() {
            Some(r) => self.merge_remote(r, cx),
            None => {
                let keep = self
                    .current_note()
                    .filter(|n| self.store.get(&n.uuid).ok().flatten().is_none())
                    .cloned();
                self.reload_notes(keep, cx);
            }
        }
    }

    /// Last-write-wins merge of the server's note list into SQLite.
    fn merge_remote(&mut self, remote: Vec<RemoteNote>, cx: &mut Context<Self>) {
        self.flush_save(cx);
        let locals: HashMap<String, Note> = self
            .store
            .all_notes()
            .unwrap_or_default()
            .into_iter()
            .map(|n| (n.uuid.clone(), n))
            .collect();
        let open_uuid = self.current_note().map(|n| n.uuid.clone());
        let unsaved_open = self
            .current_note()
            .filter(|n| !locals.contains_key(&n.uuid))
            .cloned();
        let mut open_changed: Option<String> = None;
        let mut seen = std::collections::HashSet::new();

        for r in &remote {
            seen.insert(r.uuid.clone());
            let r_up = r.updated_at as i64;
            match locals.get(&r.uuid) {
                None => {
                    if r.deleted_at.is_none() {
                        let n = Note {
                            uuid: r.uuid.clone(),
                            title: r.title.clone(),
                            content: r.content.clone(),
                            author: r.author_name.clone(),
                            role: r.role.clone(),
                            created_at: r.created_at as i64,
                            updated_at: r_up,
                            deleted: false,
                            dirty: false,
                            remote: true,
                        };
                        let _ = self.store.upsert(&n);
                    }
                }
                Some(l) => {
                    let mut n = l.clone();
                    n.remote = true;
                    n.role = r.role.clone();
                    n.author = r.author_name.clone();
                    if r_up > l.updated_at {
                        if r.deleted_at.is_some() {
                            let _ = self.store.delete_row(&r.uuid);
                            continue;
                        }
                        n.content = r.content.clone();
                        n.title = r.title.clone();
                        n.updated_at = r_up;
                        n.dirty = false;
                        n.deleted = false;
                        if open_uuid.as_deref() == Some(r.uuid.as_str()) {
                            open_changed = Some(n.content.clone());
                        }
                    } else if r_up < l.updated_at {
                        if !n.dirty {
                            n.dirty = true;
                            self.push(&n);
                        }
                    } else {
                        // Same clock: the server copy wins, like in notes:upsert.
                        if r.deleted_at.is_some() {
                            let _ = self.store.delete_row(&r.uuid);
                            continue;
                        }
                        if n.content != r.content && open_uuid.as_deref() == Some(r.uuid.as_str()) {
                            open_changed = Some(r.content.clone());
                        }
                        n.content = r.content.clone();
                        n.title = r.title.clone();
                        n.deleted = false;
                        n.dirty = false;
                    }
                    if n != *l {
                        let _ = self.store.upsert(&n);
                    }
                }
            }
        }
        // notes the server no longer lists for us (unshared / hard-deleted)
        for l in locals.values() {
            if l.remote && !l.dirty && !seen.contains(&l.uuid) {
                let _ = self.store.delete_row(&l.uuid);
            }
        }

        self.reload_notes(unsaved_open, cx);
        let still_open = open_uuid
            .as_ref()
            .is_some_and(|u| self.notes.iter().any(|n| &n.uuid == u));
        if !still_open {
            self.current = self.current.min(self.notes.len().saturating_sub(1));
            self.ensure_note();
            self.load_current(None, cx);
        } else if let Some(text) = open_changed {
            let ro = self.current_note().is_some_and(|n| n.read_only());
            self.editor.update(cx, |e, cx| {
                e.read_only = ro;
                e.replace_from_remote(text, cx)
            });
        }
        cx.notify();
    }

    // ----- auth -------------------------------------------------------------

    fn sign_in(&mut self, cx: &mut Context<Self>) {
        if !self.cfg.sync_configured() {
            self.login = LoginState::Error(
                "Convex isn't configured. Set convex_url in ~/.config/scriba/config.json (see docs/desktop.md).".into(),
            );
            cx.notify();
            return;
        }
        self.login = LoginState::Waiting;
        let (tx, rx) = async_channel::bounded(1);
        let cfg = self.cfg.clone();
        self.rt.spawn(async move {
            let _ = tx
                .send(auth::login(cfg).await.map_err(|e| format!("{e:#}")))
                .await;
        });
        self._tasks.push(cx.spawn(async move |this, cx| {
            let Ok(res) = rx.recv().await else { return };
            let _ = this.update(cx, |this, cx| {
                match res {
                    Ok(session) => {
                        // a different account must not see the previous one's notes
                        let prev = this.store.kv_get("account").ok().flatten();
                        if prev.as_deref().is_some_and(|p| p != session.email) {
                            let _ = this.store.clear_all();
                            this.notes.clear();
                            this.ensure_note();
                            this.load_current(None, cx);
                        }
                        let _ = this.store.kv_set("account", &session.email);
                        this.session = Some(session);
                        this.login = LoginState::Idle;
                        this.mode = Mode::Editor;
                        this.start_sync(cx);
                    }
                    Err(e) => this.login = LoginState::Error(e),
                }
                cx.notify();
            });
        }));
        cx.notify();
    }

    fn sign_out(&mut self, cx: &mut Context<Self>) {
        if let Some(s) = &self.sync {
            let _ = s.cmds.try_send(SyncCmd::Stop);
        }
        auth::clear_session();
        let _ = self.store.clear_all();
        self.session = None;
        self.notes.clear();
        self.ensure_note();
        self.load_current(None, cx);
        self.sync_status = SyncStatus::Disabled;
        self.login = LoginState::Idle;
        self.mode = Mode::Login;
        cx.notify();
    }

    // ----- gestures ---------------------------------------------------------

    fn on_scroll(&mut self, ev: &ScrollWheelEvent, window: &mut Window, cx: &mut Context<Self>) {
        let d = match ev.delta {
            ScrollDelta::Pixels(p) => point(f32::from(p.x), f32::from(p.y)),
            ScrollDelta::Lines(l) => point(l.x * 40.0, l.y * 40.0),
        };
        let now = Instant::now();
        if self.gesture.last.is_none_or(|t| now - t > GESTURE_GAP) {
            self.gesture = Gesture::default();
        }
        self.gesture.last = Some(now);
        if self.gesture.fired {
            return;
        }
        if ev.modifiers.control {
            // Ctrl+scroll ≈ pinch: zoom out to the overview, in to a note
            self.gesture.acc_zoom += d.y;
            if self.mode == Mode::Editor && self.gesture.acc_zoom < -ZOOM_THRESHOLD {
                self.gesture.fired = true;
                self.show_overview(window, cx);
            } else if self.mode == Mode::Overview && self.gesture.acc_zoom > ZOOM_THRESHOLD {
                self.gesture.fired = true;
                let i = self.current;
                self.open_index(i, window, cx);
            }
            return;
        }
        if self.mode != Mode::Editor || (!self.gesture.swiping && d.x.abs() <= d.y.abs()) {
            return;
        }
        if self.middle_drag.is_some() {
            return;
        }
        // the note follows the fingers with its neighbour beside it; the
        // switch happens on release
        let acc = self.gesture.acc_x + d.x;
        self.swipe_to(acc, now, cx);
        self.swipe_release = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SWIPE_RELEASE).await;
            let _ = this.update(cx, |this, cx| this.end_swipe(cx));
        }));
    }

    /// Drags the note `acc` px sideways (its neighbour peeking in beside it).
    fn swipe_to(&mut self, acc: f32, now: Instant, cx: &mut Context<Self>) {
        self.gesture.swiping = true;
        self.gesture.acc_x = acc;
        self.gesture.samples.push((now, acc));
        self.gesture
            .samples
            .retain(|(t, _)| now.duration_since(*t) <= SWIPE_VELOCITY_WINDOW * 2);
        let dir = if acc < 0. { 1 } else { -1 };
        let peek = self.neighbor_text(dir);
        let dx = if peek.is_some() {
            acc
        } else {
            acc * SWIPE_RUBBER
        };
        self.editor.update(cx, |e, cx| e.set_drag(dx, peek, cx));
    }

    /// Wheel click pressed: the note follows the mouse until release.
    fn middle_down(&mut self, ev: &MouseDownEvent, _: &mut Window, cx: &mut Context<Self>) {
        if self.mode != Mode::Editor || self.gesture.swiping {
            return;
        }
        self.gesture = Gesture::default();
        self.middle_drag = Some(f32::from(ev.position.x));
        cx.notify();
    }

    fn middle_move(&mut self, ev: &MouseMoveEvent, cx: &mut Context<Self>) {
        let Some(x0) = self.middle_drag else {
            return;
        };
        if ev.pressed_button != Some(MouseButton::Middle) {
            // released somewhere we didn't hear about
            return self.middle_up(cx);
        }
        let dx = f32::from(ev.position.x) - x0;
        if !self.gesture.swiping && dx.abs() < 3. {
            return;
        }
        self.swipe_to(dx, Instant::now(), cx);
    }

    fn middle_up(&mut self, cx: &mut Context<Self>) {
        if self.middle_drag.take().is_some() && self.gesture.swiping {
            self.end_swipe(cx);
        }
        cx.notify();
    }

    /// Fingers lifted: switch note if dragged far enough, else snap back.
    fn end_swipe(&mut self, cx: &mut Context<Self>) {
        self.swipe_release = None;
        let acc = self.gesture.acc_x;
        let v = self.gesture.velocity();
        self.gesture.acc_x = 0.;
        self.gesture.swiping = false;
        self.gesture.samples.clear();
        let dir = if acc < 0. { 1 } else { -1 };
        let (width, drag_x, old_text) = {
            let e = self.editor.read(cx);
            (e.page_width(), e.drag_x(), e.buffer.text().to_string())
        };
        // GNOME-like: far enough, or a flick towards the neighbour
        let far = acc.abs() >= width * SWIPE_THRESHOLD;
        let flick = v.abs() >= SWIPE_FLICK && v.signum() == acc.signum();
        if self.mode == Mode::Editor && (far || flick) && self.can_go(dir) {
            // the new note continues from where it was peeking
            let from = drag_x + dir as f32 * (width + PAGE_GAP);
            self.go_from(dir, from, cx);
            self.editor
                .update(cx, |e, cx| e.swipe_in(from, old_text, cx));
        } else {
            self.editor.update(cx, |e, cx| e.cancel_drag(cx));
        }
    }

    fn show_overview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.flush_save(cx);
        self.mode = Mode::Overview;
        // The editor is no longer rendered, so its focus would be lost and
        // keys (Esc, Ctrl+O, …) would reach nothing until a click.
        window.focus(&self.focus);
        cx.notify();
    }

    // ----- actions ----------------------------------------------------------

    fn next_note(&mut self, _: &NextNote, _: &mut Window, cx: &mut Context<Self>) {
        if self.mode == Mode::Editor {
            self.go(1, cx)
        }
    }
    fn prev_note(&mut self, _: &PrevNote, _: &mut Window, cx: &mut Context<Self>) {
        if self.mode == Mode::Editor {
            self.go(-1, cx)
        }
    }
    fn new_note_action(&mut self, _: &NewNote, window: &mut Window, cx: &mut Context<Self>) {
        if self.mode != Mode::Login {
            self.new_note(cx);
            window.focus(&self.editor.focus_handle(cx));
        }
    }
    fn toggle_overview(&mut self, _: &ToggleOverview, window: &mut Window, cx: &mut Context<Self>) {
        match self.mode {
            Mode::Editor => self.show_overview(window, cx),
            Mode::Overview => {
                let i = self.current;
                self.open_index(i, window, cx)
            }
            Mode::Login => {}
        }
    }
    fn close_overview(&mut self, _: &CloseOverview, window: &mut Window, cx: &mut Context<Self>) {
        if self.mode == Mode::Overview {
            let i = self.current;
            self.open_index(i, window, cx)
        }
    }
    fn delete_note(&mut self, _: &DeleteNote, window: &mut Window, cx: &mut Context<Self>) {
        if self.mode == Mode::Editor {
            self.flush_save(cx);
            let i = self.current;
            self.delete_at(i);
            self.ensure_note();
            self.load_current(Some(-SLIDE_KEYS), cx);
            window.focus(&self.editor.focus_handle(cx));
        }
    }

    // ----- rendering ----------------------------------------------------------

    fn status_color(&self) -> Hsla {
        match self.sync_status {
            SyncStatus::Online => theme::ok(),
            SyncStatus::Connecting | SyncStatus::Offline => theme::warn(),
            SyncStatus::Error(_) => theme::error(),
            SyncStatus::Disabled => theme::marker(),
        }
    }

    fn status_text(&self) -> String {
        let dirty = self.notes.iter().filter(|n| n.dirty).count();
        if let Some(n) = self.notes.iter().find(|n| {
            self.rejected
                .get(&n.uuid)
                .is_some_and(|(at, _)| *at == n.updated_at)
        }) {
            let msg = &self.rejected[&n.uuid].1;
            let name = if n.title.is_empty() {
                "a note"
            } else {
                n.title.as_str()
            };
            return format!("Not synced ({name}): {msg}");
        }
        let base = match &self.sync_status {
            SyncStatus::Online => "Synced".to_string(),
            SyncStatus::Connecting => "Connecting…".into(),
            SyncStatus::Offline => "Offline".into(),
            SyncStatus::Error(e) => format!("Sync error: {e}"),
            SyncStatus::Disabled => "Local only".into(),
        };
        if dirty > 0 && self.sync_status != SyncStatus::Disabled {
            format!("{base} · {dirty} pending")
        } else {
            base
        }
    }

    fn render_header(&mut self, window: &Window, cx: &mut Context<Self>) -> impl IntoElement {
        // GPUI only updates element hover on mouse moves inside the window,
        // so a cursor that leaves the window straight from the header would
        // leave it open; the window's own hover state (re-rendered when it
        // changes) closes it. The flags are kept: on Windows, moving onto
        // the drag area (a caption) briefly "leaves" the client area.
        let hovered = (self.header_hover || self.drag_hover) && window.is_window_hovered();
        let visible = hovered || self.mode == Mode::Overview;
        let icon_btn = |id: &'static str| {
            div()
                .id(id)
                .w(px(26.))
                .h(px(24.))
                .flex()
                .items_center()
                .justify_center()
                .rounded(px(6.))
                .cursor_pointer()
                .hover(|s| s.bg(theme::hover()))
                .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
        };
        let grid_icon = div()
            .flex()
            .flex_col()
            .gap(px(2.))
            .children((0..2).map(|_| {
                div()
                    .flex()
                    .gap(px(2.))
                    .children((0..2).map(|_| div().size(px(5.)).rounded(px(1.)).bg(theme::muted())))
            }));
        let glyph =
            |t: &'static str, color: Hsla| div().text_size(px(17.)).text_color(color).child(t);
        let status = Tooltip::new(self.status_text()).detail(
            "Green: synced. Orange: connecting, offline or changes waiting to sync.              Red: sync error. Grey: local only (not signed in).",
        );

        div()
            .id("header")
            .absolute()
            .top_0()
            .left_0()
            .right_0()
            .h(px(theme::HEADER_H))
            .rounded_t(px(theme::WINDOW_RADIUS))
            .px(px(8.))
            .flex()
            .items_center()
            .justify_between()
            .when(visible, |d| d.bg(theme::header_bg()))
            .opacity(if visible { 1.0 } else { 0.0 })
            .on_hover(cx.listener(|this, h: &bool, _, cx| {
                this.header_hover = *h;
                cx.notify();
            }))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(6.))
                    .child(
                        icon_btn("overview")
                            .child(grid_icon)
                            .tooltip(
                                Tooltip::new(if self.mode == Mode::Overview {
                                    "Back to the note"
                                } else {
                                    "Dashboard"
                                })
                                .detail("All your notes as cards, plus the shortcuts.")
                                .shortcut("Ctrl+D")
                                .build(),
                            )
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.toggle_overview(&ToggleOverview, window, cx);
                            })),
                    )
                    .child(
                        // a bigger hit area than the 7 px dot, for the tooltip
                        div()
                            .id("status")
                            .size(px(15.))
                            .flex()
                            .items_center()
                            .justify_center()
                            .child(div().size(px(7.)).rounded_full().bg(self.status_color()))
                            .tooltip(status.build()),
                    ),
            )
            // the empty middle drags the window (not the buttons: on Windows
            // the drag area is a caption, which would swallow their clicks)
            .child(platform::drag_window(
                div().id("drag").flex_1().h_full().on_hover(cx.listener(
                    |this, h: &bool, _, cx| {
                        this.drag_hover = *h;
                        cx.notify();
                    },
                )),
            ))
            .child(
                div()
                    .flex()
                    .gap(px(2.))
                    .child(
                        icon_btn("new")
                            .child(glyph("+", theme::muted()))
                            .tooltip(
                                Tooltip::new("New note")
                                    .detail("Starts an empty note after the last one.")
                                    .shortcut("Ctrl+N")
                                    .build(),
                            )
                            .on_click(cx.listener(|this, _, window, cx| {
                                this.new_note_action(&NewNote, window, cx);
                            })),
                    )
                    .child(
                        icon_btn("close")
                            .child(glyph("×", theme::error()))
                            .tooltip(
                                Tooltip::new("Close Scriba")
                                    .detail("Saves your notes, then quits.")
                                    .build(),
                            )
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.quit(cx);
                            })),
                    ),
            )
    }

    /// While a wheel-click drag is in progress, follows the mouse even
    /// outside the window (element listeners only fire while hovered).
    fn middle_drag_tracker(&self, cx: &mut Context<Self>) -> impl IntoElement {
        let this = cx.entity().downgrade();
        canvas(
            |_, _, _| (),
            move |_, _, window, _| {
                let t = this.clone();
                window.on_mouse_event(move |ev: &MouseMoveEvent, phase, _, cx| {
                    if phase == DispatchPhase::Bubble {
                        let _ = t.update(cx, |this, cx| this.middle_move(ev, cx));
                    }
                });
                let t = this.clone();
                window.on_mouse_event(move |ev: &MouseUpEvent, phase, _, cx| {
                    if phase == DispatchPhase::Bubble && ev.button == MouseButton::Middle {
                        let _ = t.update(cx, |this, cx| this.middle_up(cx));
                    }
                });
            },
        )
        .absolute()
        .size_0()
    }

    fn render_overview(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let cards = self.notes.iter().enumerate().map(|(i, n)| {
            let title: SharedString = if n.title.is_empty() {
                "Untitled".into()
            } else {
                n.title.clone().into()
            };
            let preview: SharedString = preview_text(&n.content).into();
            let current = i == self.current;
            div()
                .id(("note", i))
                .group("card")
                .relative()
                .h(px(108.))
                .p(px(10.))
                .flex()
                .flex_col()
                .gap(px(4.))
                .rounded(px(10.))
                .bg(gpui::white())
                .border_1()
                .border_color(if current {
                    theme::accent()
                } else {
                    theme::border()
                })
                .cursor_pointer()
                .hover(|s| s.shadow_md())
                .overflow_hidden()
                .on_click(cx.listener(move |this, _, window, cx| this.open_index(i, window, cx)))
                .child(
                    div()
                        .text_size(px(13.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme::ink())
                        .truncate()
                        .child(title),
                )
                .child(
                    div()
                        .text_size(px(11.5))
                        .text_color(theme::muted())
                        .line_height(px(15.))
                        .child(preview),
                )
                .when(n.dirty, |d| {
                    d.child(
                        div()
                            .absolute()
                            .bottom(px(8.))
                            .right(px(8.))
                            .size(px(6.))
                            .rounded_full()
                            .bg(theme::warn()),
                    )
                })
                .when(n.role != "owner", |d| {
                    d.child(
                        div()
                            .absolute()
                            .bottom(px(6.))
                            .left(px(10.))
                            .text_size(px(10.))
                            .text_color(theme::muted())
                            .child(format!("shared · {}", n.role)),
                    )
                })
                .child(
                    div()
                        .id(("del", i))
                        .absolute()
                        .top(px(6.))
                        .right(px(6.))
                        .size(px(18.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .rounded(px(5.))
                        .text_size(px(13.))
                        .text_color(theme::muted())
                        .invisible()
                        .group_hover("card", |s| s.visible())
                        .hover(|s| s.bg(theme::hover()))
                        .child("×")
                        .on_click(cx.listener(move |this, _, _, cx| {
                            cx.stop_propagation();
                            this.flush_save(cx);
                            this.delete_at(i);
                            this.ensure_note();
                            this.load_current(None, cx);
                        })),
                )
        });
        let new_card = div()
            .id("new-card")
            .h(px(108.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(10.))
            .border_1()
            .border_dashed()
            .border_color(theme::marker())
            .text_color(theme::muted())
            .text_size(px(22.))
            .cursor_pointer()
            .hover(|s| s.bg(theme::hover()))
            .child("+")
            .on_click(
                cx.listener(|this, _, window, cx| this.new_note_action(&NewNote, window, cx)),
            );

        let account: SharedString = self
            .session
            .as_ref()
            .map(|s| s.email.clone())
            .unwrap_or_else(|| "Not signed in".into())
            .into();
        let has_session = self.session.is_some();

        div()
            .id("overview")
            .size_full()
            .pt(px(theme::HEADER_H + 10.))
            .px(px(14.))
            .pb(px(14.))
            .overflow_y_scroll()
            .child(
                div()
                    .grid()
                    .grid_cols(2)
                    .gap(px(10.))
                    .children(cards)
                    .child(new_card),
            )
            .child(crate::shortcuts::panel())
            .child(
                div()
                    .mt(px(16.))
                    .flex()
                    .justify_between()
                    .items_center()
                    .text_size(px(11.5))
                    .text_color(theme::muted())
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .child(account)
                            .child(self.status_text()),
                    )
                    .when(has_session, |d| {
                        d.child(
                            div()
                                .id("signout")
                                .px(px(8.))
                                .py(px(4.))
                                .rounded(px(6.))
                                .cursor_pointer()
                                .hover(|s| s.bg(theme::hover()))
                                .child("Sign out")
                                .on_click(cx.listener(|this, _, _, cx| this.sign_out(cx))),
                        )
                    }),
            )
            .into_any_element()
    }

    fn render_login(&mut self, cx: &mut Context<Self>) -> AnyElement {
        let (button, note): (SharedString, Option<(SharedString, Hsla)>) = match &self.login {
            LoginState::Idle => ("Sign in with Google".into(), None),
            LoginState::Waiting => (
                "Waiting for browser…".into(),
                Some(("Finish signing in in your browser.".into(), theme::muted())),
            ),
            LoginState::Error(e) => ("Try again".into(), Some((e.clone().into(), theme::error()))),
        };
        div()
            .size_full()
            .flex()
            .flex_col()
            .items_center()
            .justify_center()
            .gap(px(10.))
            .px(px(28.))
            .child(
                div()
                    .text_size(px(26.))
                    .font_weight(FontWeight::BOLD)
                    .text_color(theme::ink())
                    .child("scriba"),
            )
            .child(
                div()
                    .text_size(px(13.))
                    .text_color(theme::muted())
                    .child("Notes that follow you everywhere."),
            )
            .child(
                div()
                    .id("signin")
                    .mt(px(10.))
                    .px(px(16.))
                    .py(px(8.))
                    .rounded(px(8.))
                    .bg(theme::ink())
                    .text_color(gpui::white())
                    .text_size(px(13.5))
                    .cursor_pointer()
                    .hover(|s| s.opacity(0.9))
                    .child(button)
                    .on_click(cx.listener(|this, _, _, cx| {
                        if this.login != LoginState::Waiting {
                            this.sign_in(cx)
                        }
                    })),
            )
            .children(note.map(|(t, c)| {
                div()
                    .text_size(px(12.))
                    .text_color(c)
                    .text_center()
                    .child(t)
            }))
            .into_any_element()
    }
}

fn preview_text(content: &str) -> String {
    let mut out = String::new();
    for l in content.lines().skip(1) {
        let l = l
            .trim()
            .trim_start_matches(['#', '>', '-', '*', '+'])
            .trim();
        let l = l
            .trim_start_matches("[] ")
            .trim_start_matches("[x] ")
            .trim_start_matches("[X] ");
        if l.is_empty() || l.starts_with("```") {
            continue;
        }
        if !out.is_empty() {
            out.push(' ');
        }
        out.extend(l.chars().filter(|c| !matches!(c, '*' | '_' | '`' | '~')));
        if out.len() > 140 {
            break;
        }
    }
    out.chars().take(140).collect()
}

fn dots() -> impl IntoElement {
    canvas(
        |_, _, _| (),
        |bounds: Bounds<gpui::Pixels>, _, window, _| {
            let s = theme::DOT_SPACING;
            let d = px(1.6);
            let cols = (f32::from(bounds.size.width) / s) as i32 + 1;
            let rows = (f32::from(bounds.size.height) / s) as i32 + 1;
            for r in 0..rows {
                for c in 0..cols {
                    let p = point(
                        bounds.origin.x + px(c as f32 * s + s / 2.),
                        bounds.origin.y + px(r as f32 * s + s / 2.),
                    );
                    window.paint_quad(
                        fill(Bounds::new(p, size(d, d)), theme::dots()).corner_radii(d / 2.),
                    );
                }
            }
        },
    )
    .absolute()
    .size_full()
}

impl Render for Scriba {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let body: AnyElement = match self.mode {
            Mode::Login => self.render_login(cx),
            Mode::Overview => self.render_overview(cx),
            Mode::Editor => div()
                .size_full()
                .child(self.editor.clone())
                .into_any_element(),
        };
        div()
            .id("root")
            .track_focus(&self.focus)
            .key_context("Scriba")
            .relative()
            .size_full()
            .rounded(px(theme::WINDOW_RADIUS))
            .overflow_hidden()
            .bg(theme::bg())
            .font_family(theme::UI_FONT)
            .text_color(theme::ink())
            .on_action(cx.listener(Self::next_note))
            .on_action(cx.listener(Self::prev_note))
            .on_action(cx.listener(Self::new_note_action))
            .on_action(cx.listener(Self::toggle_overview))
            .on_action(cx.listener(Self::close_overview))
            .on_action(cx.listener(Self::delete_note))
            .on_scroll_wheel(cx.listener(Self::on_scroll))
            .on_mouse_down(MouseButton::Middle, cx.listener(Self::middle_down))
            .child(dots())
            .child(body)
            .when(self.mode != Mode::Login, |d| {
                d.child(self.render_header(window, cx))
            })
            .when(self.middle_drag.is_some(), |d| {
                d.child(self.middle_drag_tracker(cx))
            })
            .when(self.mode == Mode::Login, |d| {
                // the login screen still needs a drag handle
                d.child(platform::drag_window(
                    div()
                        .id("drag")
                        .absolute()
                        .top_0()
                        .left_0()
                        .right_0()
                        .h(px(theme::HEADER_H)),
                ))
            })
    }
}
