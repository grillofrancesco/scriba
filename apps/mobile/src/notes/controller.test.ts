import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { NotesController, type PushOutcome, type Pusher } from "./controller";
import type { PushNote, RemoteNote } from "./model";
import { Store } from "./store";
import { memoryDb, testUuid } from "./testing";

/** Minimal model of convex/notes.ts (upsert + list) for one owner. */
class FakeServer {
  notes = new Map<string, RemoteNote>();
  calls: PushNote[] = [];
  next: PushOutcome | null = null; // force the next outcome

  pusher: Pusher = async (p) => {
    this.calls.push(p);
    if (this.next) {
      const o = this.next;
      this.next = null;
      return o;
    }
    const cur = this.notes.get(p.uuid);
    if (!cur) {
      if (!p.deleted) this.put(p);
      return { kind: "applied" };
    }
    if (p.updatedAt <= cur.updatedAt) return { kind: "superseded" };
    this.put(p);
    return { kind: "applied" };
  };

  put(p: PushNote, createdAt = 1): void {
    const prev = this.notes.get(p.uuid);
    this.notes.set(p.uuid, {
      uuid: p.uuid,
      title: p.title,
      content: p.content,
      updatedAt: p.updatedAt,
      deletedAt: p.deleted ? p.updatedAt : null,
      role: "owner",
      authorName: "Me",
      createdAt: prev?.createdAt ?? createdAt,
    });
  }

  list(): RemoteNote[] {
    return [...this.notes.values()];
  }
}

/** Lets the push queue run (it awaits the fake server). */
async function settle(): Promise<void> {
  for (let i = 0; i < 20; i++) await Promise.resolve();
}

let clock = 1000;
function setup(server = new FakeServer(), store = new Store(memoryDb())) {
  const c = new NotesController({ store, newUuid: testUuid, now: () => ++clock, saveDelayMs: 350 });
  c.setPusher(server.pusher);
  c.setStatus("online");
  return { c, store, server };
}
const open = (c: NotesController) => c.getState().notes[c.getState().current]!;

beforeEach(() => {
  vi.useFakeTimers();
});
afterEach(() => {
  vi.useRealTimers();
});

describe("NotesController", () => {
  it("starts with one empty, unsaved note", () => {
    const { c, store } = setup();
    expect(c.getState().notes).toHaveLength(1);
    expect(store.allNotes()).toHaveLength(0);
  });

  it("saves after the debounce and pushes the latest version once", async () => {
    const { c, store, server } = setup();
    const uuid = open(c).uuid;
    c.edit(uuid, "h");
    c.edit(uuid, "he");
    c.edit(uuid, "hello\nworld");
    expect(store.get(uuid)).toBeNull();
    vi.advanceTimersByTime(350);
    await settle();
    expect(server.calls).toHaveLength(1);
    expect(server.calls[0]).toMatchObject({ uuid, content: "hello\nworld", title: "hello", deleted: false });
    const saved = store.get(uuid)!;
    expect(saved.dirty).toBe(false);
    expect(saved.remote).toBe(true);
    expect(open(c).dirty).toBe(false);
  });

  it("never stores or uploads an empty local note", async () => {
    const { c, store, server } = setup();
    const uuid = open(c).uuid;
    c.edit(uuid, "x");
    c.edit(uuid, "  ");
    c.flush();
    await settle();
    expect(store.get(uuid)).toBeNull();
    expect(server.calls).toHaveLength(0);
  });

  it("creates a note when swiping past the last one, drops it when left empty", () => {
    const { c } = setup();
    c.edit(open(c).uuid, "first");
    c.goNew();
    expect(c.getState().notes).toHaveLength(2);
    expect(c.getState().current).toBe(1);
    // empty last note: swiping further doesn't add another
    c.goNew();
    expect(c.getState().notes).toHaveLength(2);
    // back to the first: the empty one is dropped
    c.goTo(0);
    expect(c.getState().notes.map((n) => n.content)).toEqual(["first"]);
    expect(c.getState().current).toBe(0);
  });

  it("deletes a synced note with a tombstone, removed once acknowledged", async () => {
    const { c, store, server } = setup();
    const uuid = open(c).uuid;
    c.edit(uuid, "bye");
    c.flush();
    await settle();
    c.delete(uuid);
    await settle();
    expect(server.calls.at(-1)).toMatchObject({ uuid, deleted: true });
    expect(store.get(uuid)).toBeNull();
    expect(server.notes.get(uuid)!.deletedAt).not.toBeNull();
    // the open note is a fresh empty one
    expect(c.getState().notes).toHaveLength(1);
    expect(open(c).uuid).not.toBe(uuid);
  });

  it("deletes a local-only note without telling the server", async () => {
    const { c, server } = setup({ pusher: async () => ({ kind: "retry", message: "offline" }) } as unknown as FakeServer);
    const uuid = open(c).uuid;
    c.edit(uuid, "draft");
    c.flush();
    await settle();
    c.delete(uuid);
    expect(c.getState().notes.some((n) => n.uuid === uuid)).toBe(false);
    void server;
  });

  it("adds notes from the server and shows server edits in the open note", () => {
    const { c, server } = setup();
    server.put({ uuid: "r1", title: "remote", content: "remote", updatedAt: 5, deleted: false }, 1);
    c.merge(server.list());
    // the empty unsaved note stays open, the server note is added
    expect(c.getState().notes.map((n) => n.uuid)).toContain("r1");
    c.open("r1");
    expect(open(c).content).toBe("remote");
    server.put({ uuid: "r1", title: "edited", content: "edited elsewhere", updatedAt: 6, deleted: false });
    c.merge(server.list());
    expect(open(c).content).toBe("edited elsewhere");
  });

  it("doesn't lose typing when a server list arrives before the save", async () => {
    const { c, server } = setup();
    server.put({ uuid: "r1", title: "a", content: "a", updatedAt: 5, deleted: false });
    c.merge(server.list());
    c.open("r1");
    c.edit("r1", "a and more"); // not saved yet (debounce)
    c.merge(server.list()); // server still has the old text
    expect(open(c).content).toBe("a and more");
    await settle();
    expect(server.notes.get("r1")!.content).toBe("a and more");
  });

  it("takes the server copy when our push lost (superseded)", async () => {
    const { c, server } = setup();
    server.put({ uuid: "r1", title: "a", content: "a", updatedAt: 5, deleted: false });
    c.merge(server.list());
    c.open("r1");
    // another device wrote a newer version the phone hasn't seen yet
    server.put({ uuid: "r1", title: "b", content: "newer elsewhere", updatedAt: 1_000_000, deleted: false });
    c.edit("r1", "mine");
    c.flush();
    await settle();
    expect(server.calls).toHaveLength(1); // not pushed again from the stale list
    // the subscription delivers the server copy
    c.merge(server.list());
    await settle();
    expect(open(c).content).toBe("newer elsewhere");
    expect(server.calls).toHaveLength(1);
  });

  it("throws away a change the server refuses for good (read-only)", async () => {
    const { c, server } = setup();
    server.put({ uuid: "r1", title: "a", content: "server text", updatedAt: 5, deleted: false });
    c.merge(server.list());
    c.open("r1");
    server.next = { kind: "rejected", message: "Read-only note" };
    c.edit("r1", "my change");
    c.flush();
    await settle();
    expect(open(c).content).toBe("server text");
    expect(open(c).dirty).toBe(false);
  });

  it("keeps a too-large note locally and retries only after the next edit", async () => {
    const { c, store, server } = setup();
    const uuid = open(c).uuid;
    server.next = { kind: "rejected", message: "Note too large" };
    c.edit(uuid, "huge");
    c.flush();
    await settle();
    expect(c.getState().rejected[uuid]).toBe("Note too large");
    expect(store.get(uuid)!.dirty).toBe(true);
    c.pushAllDirty();
    await settle();
    expect(server.calls).toHaveLength(1); // same version: not retried
    c.edit(uuid, "smaller");
    c.flush();
    await settle();
    expect(server.calls).toHaveLength(2);
    expect(c.getState().rejected[uuid]).toBeUndefined();
  });

  it("re-pushes unacknowledged notes when back online", async () => {
    const { c, store, server } = setup();
    const uuid = open(c).uuid;
    server.next = { kind: "retry", message: "offline" };
    c.edit(uuid, "written offline");
    c.flush();
    await settle();
    expect(store.get(uuid)!.dirty).toBe(true);
    c.setStatus("offline");
    c.setStatus("online");
    await settle();
    expect(store.get(uuid)!.dirty).toBe(false);
    expect(server.notes.get(uuid)!.content).toBe("written offline");
  });

  it("retries a transient failure after a few seconds while online", async () => {
    const { c, store, server } = setup();
    const uuid = open(c).uuid;
    server.next = { kind: "retry", message: "Unauthenticated" };
    c.edit(uuid, "hello");
    c.flush();
    await settle();
    expect(store.get(uuid)!.dirty).toBe(true);
    vi.advanceTimersByTime(5000);
    await settle();
    expect(store.get(uuid)!.dirty).toBe(false);
    expect(server.calls).toHaveLength(2);
  });

  it("pushes a newer local note found during the merge", async () => {
    const store = new Store(memoryDb());
    store.upsert({
      uuid: "r1", title: "mine", content: "mine", author: null, role: "owner",
      createdAt: 1, updatedAt: 50, deleted: false, dirty: false, remote: true,
    });
    const { c, server } = setup(new FakeServer(), store);
    server.put({ uuid: "r1", title: "old", content: "old", updatedAt: 10, deleted: false });
    c.merge(server.list());
    await settle();
    expect(server.notes.get("r1")!.content).toBe("mine");
  });

  it("clears local notes when another account signs in", () => {
    const { c, store } = setup();
    c.bindAccount("a@example.com");
    c.edit(open(c).uuid, "a's note");
    c.flush();
    c.bindAccount("a@example.com");
    expect(store.visibleNotes()).toHaveLength(1);
    c.bindAccount("b@example.com");
    expect(store.visibleNotes()).toHaveLength(0);
    expect(c.getState().notes).toHaveLength(1);
    expect(open(c).content).toBe("");
  });

  it("remembers the open note across restarts", () => {
    const store = new Store(memoryDb());
    const { c } = setup(new FakeServer(), store);
    c.edit(open(c).uuid, "one");
    c.goNew();
    c.edit(open(c).uuid, "two");
    c.goTo(0);
    c.dispose();
    const again = new NotesController({ store, newUuid: testUuid });
    expect(again.getState().notes[again.getState().current]!.content).toBe("one");
  });

  it("doesn't edit read-only notes", () => {
    const { c, server } = setup();
    server.put({ uuid: "r1", title: "ro", content: "ro", updatedAt: 5, deleted: false });
    c.merge(server.list().map((n) => ({ ...n, role: "viewer" as const })));
    c.open("r1");
    c.edit("r1", "changed");
    expect(open(c).content).toBe("ro");
  });
});
