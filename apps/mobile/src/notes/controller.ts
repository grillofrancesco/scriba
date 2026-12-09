// Notes state for the UI + the sync queue. Port of the note handling in
// apps/desktop/src/app.rs (edit / save / push / merge / delete / swipe) and
// of the push loop in apps/desktop/src/sync.rs. No React or Expo imports, so
// it runs in the unit tests.

import { mergeRemote } from "./merge";
import {
  byCreation,
  deriveTitle,
  isBlank,
  isReadOnly,
  newLocalNote,
  nextClock,
  toPush,
  type Note,
  type PushNote,
  type RemoteNote,
} from "./model";
import type { Store } from "./store";

const RETRY_DELAY_MS = 5000;

export type SyncStatus = "disabled" | "connecting" | "online" | "offline";

/** What happened to one `notes:upsert` call. */
export type PushOutcome =
  | { kind: "applied" }
  /** The server kept its own copy (same or newer clock). */
  | { kind: "superseded" }
  /** Refused with a ConvexError (read-only, not a member, too large…). */
  | { kind: "rejected"; message: string }
  /** Transient (offline, not authenticated yet): the note stays dirty. */
  | { kind: "retry"; message: string };

export type Pusher = (note: PushNote) => Promise<PushOutcome>;

export type NotesState = {
  /** Visible notes in swipe order; may include one unsaved blank note. */
  notes: Note[];
  /** Index of the open note in `notes`. */
  current: number;
  status: SyncStatus;
  /** uuid → why the server refused the last version ("Note too large"). */
  rejected: Record<string, string>;
};

export type ControllerOptions = {
  store: Store;
  newUuid: () => string;
  now?: () => number;
  /** Saves are debounced like on the desktop. */
  saveDelayMs?: number;
};

export class NotesController {
  private store: Store;
  private newUuid: () => string;
  private now: () => number;
  private saveDelayMs: number;

  private notes: Note[] = [];
  private current = 0;
  private status: SyncStatus = "disabled";
  private rejected = new Map<string, { updatedAt: number; message: string }>();
  /** uuid → version that lost to the server copy: never pushed again. */
  private superseded = new Map<string, number>();

  private pending = new Set<string>();
  private saveTimer: ReturnType<typeof setTimeout> | null = null;

  private pusher: Pusher | null = null;
  private queue = new Map<string, PushNote>();
  private working = false;
  private retryTimer: ReturnType<typeof setTimeout> | null = null;
  private lastRemote: RemoteNote[] | null = null;

  private listeners = new Set<() => void>();
  private snapshot: NotesState;

  constructor(opts: ControllerOptions) {
    this.store = opts.store;
    this.newUuid = opts.newUuid;
    this.now = opts.now ?? Date.now;
    this.saveDelayMs = opts.saveDelayMs ?? 350;

    this.notes = this.store.visibleNotes();
    const last = this.store.kvGet("current");
    const i = last ? this.notes.findIndex((n) => n.uuid === last) : -1;
    this.current = i >= 0 ? i : Math.max(0, this.notes.length - 1);
    this.ensureNote();
    this.snapshot = this.makeSnapshot();
  }

  // ------------------------------------------------------------ React glue

  subscribe = (listener: () => void): (() => void) => {
    this.listeners.add(listener);
    return () => this.listeners.delete(listener);
  };

  getState = (): NotesState => this.snapshot;

  private emit(): void {
    this.snapshot = this.makeSnapshot();
    for (const l of this.listeners) l();
  }

  private makeSnapshot(): NotesState {
    const rejected: Record<string, string> = {};
    for (const [uuid, r] of this.rejected) rejected[uuid] = r.message;
    return { notes: [...this.notes], current: this.current, status: this.status, rejected };
  }

  // ------------------------------------------------------------ account

  /** A different account must not see the previous one's notes. */
  bindAccount(email: string): void {
    const prev = this.store.kvGet("account");
    if (prev !== null && prev !== email) this.resetLocal();
    this.store.kvSet("account", email);
  }

  /** The notes now sync with `convexUrl` (see Store.rebindDeployment). */
  bindDeployment(convexUrl: string): void {
    this.store.rebindDeployment(convexUrl);
    this.reload();
    this.emit();
  }

  /** Sign-out: forget every local note. */
  resetLocal(): void {
    this.cancelSaveTimer();
    this.cancelRetry();
    this.pending.clear();
    this.queue.clear();
    this.rejected.clear();
    this.superseded.clear();
    this.lastRemote = null;
    this.store.clearAll();
    this.notes = [];
    this.current = 0;
    this.ensureNote();
    this.emit();
  }

  // ------------------------------------------------------------ sync wiring

  /** Starts (or, with null, stops) pushing to the server. */
  setPusher(pusher: Pusher | null): void {
    this.pusher = pusher;
    if (!pusher) {
      this.cancelRetry();
      this.queue.clear();
      this.lastRemote = null;
      this.setStatus("disabled");
    }
  }

  setStatus(status: SyncStatus): void {
    if (status === this.status) return;
    const becameOnline = status === "online";
    this.status = status;
    if (becameOnline) this.pushAllDirty();
    this.emit();
  }

  /** Re-queues every note with unacknowledged changes. */
  pushAllDirty(): void {
    this.flushSave();
    for (const n of this.store.dirtyNotes()) this.schedulePush(n);
  }

  /** A new `notes:list` result. */
  merge(remote: RemoteNote[]): void {
    this.flushSave();
    const result = mergeRemote(this.store.allNotes(), remote);
    this.store.transaction(() => {
      for (const n of result.writes) this.store.upsert(n);
      for (const uuid of result.deletes) this.store.deleteRow(uuid);
    });
    for (const n of result.pushes) this.schedulePush(n);
    this.lastRemote = remote;
    this.reload();
    this.emit();
  }

  private remerge(): void {
    if (this.lastRemote) {
      this.merge(this.lastRemote);
    } else {
      this.reload();
      this.emit();
    }
  }

  private schedulePush(n: Note): void {
    const r = this.rejected.get(n.uuid);
    if (r && r.updatedAt === n.updatedAt) return; // retried only after the next edit
    // Lost already: wait for the server copy (next notes:list) instead of
    // pushing the same version again from a stale list.
    if (this.superseded.get(n.uuid) === n.updatedAt) return;
    this.queue.set(n.uuid, toPush(n));
    void this.runQueue();
  }

  /** Pushes one note at a time, always its latest version. */
  private async runQueue(): Promise<void> {
    if (this.working) return;
    this.working = true;
    try {
      while (this.pusher && this.queue.size > 0) {
        const [uuid, note] = this.queue.entries().next().value as [string, PushNote];
        this.queue.delete(uuid);
        let outcome: PushOutcome;
        try {
          outcome = await this.pusher(note);
        } catch (e) {
          outcome = { kind: "retry", message: e instanceof Error ? e.message : String(e) };
        }
        this.onOutcome(note, outcome);
        if (outcome.kind === "retry") {
          // Transient failure: try every dirty note again in a few seconds
          // (and on the next "online").
          this.scheduleRetry();
          break;
        }
      }
    } finally {
      this.working = false;
    }
  }

  private scheduleRetry(): void {
    if (this.retryTimer) return;
    this.retryTimer = setTimeout(() => {
      this.retryTimer = null;
      if (this.pusher) this.pushAllDirty();
    }, RETRY_DELAY_MS);
  }

  private cancelRetry(): void {
    if (this.retryTimer) {
      clearTimeout(this.retryTimer);
      this.retryTimer = null;
    }
  }

  private onOutcome(p: PushNote, outcome: PushOutcome): void {
    switch (outcome.kind) {
      case "applied": {
        this.rejected.delete(p.uuid);
        this.superseded.delete(p.uuid);
        this.store.markPushed(p.uuid, p.updatedAt);
        this.notes = this.notes.map((n) =>
          n.uuid === p.uuid
            ? { ...n, remote: true, dirty: n.updatedAt <= p.updatedAt ? false : n.dirty }
            : n,
        );
        this.emit();
        return;
      }
      case "superseded":
        // The server copy is as new or newer: stop pushing ours and let the
        // merge bring the server copy in.
        this.store.markSuperseded(p.uuid, p.updatedAt);
        this.superseded.set(p.uuid, p.updatedAt);
        this.remerge();
        return;
      case "rejected":
        if (/Read-only|Not a member/.test(outcome.message)) {
          // Can never be applied: the server copy (or its absence) wins.
          this.store.discardLocal(p.uuid, p.updatedAt);
          this.remerge();
        } else {
          // e.g. "Note too large": keep it locally, retry after the next edit.
          this.rejected.set(p.uuid, { updatedAt: p.updatedAt, message: outcome.message });
          this.emit();
        }
        return;
      case "retry":
        return;
    }
  }

  // ------------------------------------------------------------ editing

  edit(uuid: string, text: string): void {
    const i = this.notes.findIndex((n) => n.uuid === uuid);
    const n = this.notes[i];
    if (!n || isReadOnly(n) || n.content === text) return;
    this.notes[i] = {
      ...n,
      content: text,
      title: deriveTitle(text),
      updatedAt: nextClock(n, this.now()),
      dirty: true,
    };
    this.pending.add(uuid);
    if (!this.saveTimer) {
      this.saveTimer = setTimeout(() => {
        this.saveTimer = null;
        this.flushSave();
      }, this.saveDelayMs);
    }
    this.emit();
  }

  /** Writes pending edits to SQLite and queues them for sync. */
  flushSave(): void {
    this.cancelSaveTimer();
    if (this.pending.size === 0) return;
    const uuids = [...this.pending];
    this.pending.clear();
    for (const uuid of uuids) {
      const n = this.notes.find((x) => x.uuid === uuid);
      if (!n) continue;
      if (isBlank(n) && !n.remote) {
        // never persist an empty local-only note
        this.store.deleteRow(uuid);
        continue;
      }
      this.store.upsert(n);
      this.schedulePush(n);
    }
  }

  private cancelSaveTimer(): void {
    if (this.saveTimer) {
      clearTimeout(this.saveTimer);
      this.saveTimer = null;
    }
  }

  // ------------------------------------------------------------ navigation

  /** Opens the note at `index` (swipe); an empty note left behind is deleted. */
  goTo(index: number): void {
    if (index === this.current || index < 0 || index >= this.notes.length) return;
    this.flushSave();
    const target = this.notes[index]!.uuid;
    this.dropCurrentIfBlank();
    this.current = Math.max(0, this.notes.findIndex((n) => n.uuid === target));
    this.afterMove();
  }

  /**
   * Swiped past the last note: start a new one (unless the last one is
   * already empty, then just go there).
   */
  goNew(): void {
    this.flushSave();
    const last = this.notes[this.notes.length - 1];
    if (last && isBlank(last)) {
      if (this.current !== this.notes.length - 1) this.dropCurrentIfBlank();
      this.current = this.notes.length - 1;
    } else {
      this.dropCurrentIfBlank();
      this.notes.push(newLocalNote(this.newUuid(), this.now()));
      this.current = this.notes.length - 1;
    }
    this.afterMove();
  }

  /** "+" button: like goNew, from anywhere. */
  newNote(): void {
    const cur = this.notes[this.current];
    if (cur && isBlank(cur) && !cur.remote) return; // already on an empty note
    this.goNew();
  }

  /** Opens a note from the overview. */
  open(uuid: string): void {
    this.flushSave();
    if (this.notes[this.current]?.uuid !== uuid) this.dropCurrentIfBlank();
    const i = this.notes.findIndex((n) => n.uuid === uuid);
    if (i >= 0) this.current = i;
    this.afterMove();
  }

  /** Explicit delete (trash button / overview). */
  delete(uuid: string): void {
    this.flushSave();
    const i = this.notes.findIndex((n) => n.uuid === uuid);
    if (i < 0) return;
    this.deleteAt(i);
    this.afterMove();
  }

  /** Called when the app goes to the background: nothing may stay unsaved. */
  flush(): void {
    this.flushSave();
  }

  dispose(): void {
    this.flushSave();
    this.cancelRetry();
    this.listeners.clear();
    this.pusher = null;
  }

  private afterMove(): void {
    this.ensureNote();
    const cur = this.notes[this.current];
    if (cur) this.store.kvSet("current", cur.uuid);
    this.emit();
  }

  private dropCurrentIfBlank(): void {
    const cur = this.notes[this.current];
    if (cur && isBlank(cur) && this.notes.length > 1) this.deleteAt(this.current);
  }

  /** Deletes the note at `i` (tombstone if the server knows it). */
  private deleteAt(i: number): void {
    const n = this.notes[i];
    if (!n) return;
    this.pending.delete(n.uuid);
    if (n.remote) {
      const tomb: Note = { ...n, deleted: true, dirty: true, updatedAt: nextClock(n, this.now()) };
      this.store.upsert(tomb);
      this.schedulePush(tomb);
    } else {
      this.store.deleteRow(n.uuid);
    }
    this.notes.splice(i, 1);
    if (this.current > i || this.current >= this.notes.length) {
      this.current = Math.max(0, this.current - 1);
    }
  }

  private ensureNote(): void {
    if (this.notes.length === 0) {
      this.notes.push(newLocalNote(this.newUuid(), this.now()));
      this.current = 0;
    }
    this.current = Math.min(this.current, this.notes.length - 1);
  }

  /** Reloads from SQLite, keeping the open note if it isn't saved yet. */
  private reload(): void {
    // Pending keystrokes go to SQLite first, or the reload would drop them.
    this.flushSave();
    const open = this.notes[this.current];
    const notes = this.store.visibleNotes();
    if (open && !open.remote && !notes.some((n) => n.uuid === open.uuid) && !this.store.get(open.uuid)) {
      notes.push(open);
      notes.sort(byCreation);
    }
    this.notes = notes;
    const i = open ? notes.findIndex((n) => n.uuid === open.uuid) : -1;
    this.current = i >= 0 ? i : Math.min(this.current, Math.max(0, notes.length - 1));
    this.ensureNote();
  }
}
