import { describe, expect, it } from "vitest";
import { deriveTitle } from "./model";
import { Store } from "./store";
import { memoryDb, note } from "./testing";

// Same cases as the tests in apps/desktop/src/store.rs.

describe("deriveTitle", () => {
  it("takes the first non-empty line without markers", () => {
    expect(deriveTitle("\n\n# Hello **world**\nbody")).toBe("Hello world");
    expect(deriveTitle("[] buy milk")).toBe("buy milk");
    expect(deriveTitle("[x] done")).toBe("done");
    expect(deriveTitle("")).toBe("");
  });
});

describe("Store", () => {
  it("round-trips and acknowledges pushes", () => {
    const s = new Store(memoryDb());
    const n = note({ content: "hi", updatedAt: 10, dirty: true });
    s.upsert(n);
    expect(s.dirtyNotes()).toHaveLength(1);
    s.markPushed(n.uuid, 10);
    let got = s.get(n.uuid)!;
    expect(got.dirty).toBe(false);
    expect(got.remote).toBe(true);
    // a newer local edit stays dirty after an older ack
    s.upsert({ ...n, updatedAt: 20, dirty: true, remote: true });
    s.markPushed(n.uuid, 10);
    expect(s.get(n.uuid)!.dirty).toBe(true);
    // acked tombstones are removed
    s.upsert({ ...n, updatedAt: 20, dirty: true, deleted: true, remote: true });
    s.markPushed(n.uuid, 20);
    expect(s.get(n.uuid)).toBeNull();
  });

  it("re-uploads everything when the deployment changes", () => {
    const s = new Store(memoryDb());
    const n = note({ content: "hi", updatedAt: 10, remote: true });
    s.upsert(n);
    s.rebindDeployment("a");
    let got = s.get(n.uuid)!;
    expect(got.dirty).toBe(true);
    expect(got.remote).toBe(false);
    s.markPushed(n.uuid, 10);
    s.rebindDeployment("a"); // same deployment: untouched
    expect(s.get(n.uuid)!.dirty).toBe(false);
    s.rebindDeployment("b");
    expect(s.get(n.uuid)!.dirty).toBe(true);
  });

  it("keeps lost tombstones and discards refused versions", () => {
    const s = new Store(memoryDb());
    const n = note({ content: "hi", updatedAt: 10, dirty: true, deleted: true });
    s.upsert(n);
    // a lost tombstone is kept (hidden) until the merge decides
    s.markSuperseded(n.uuid, 10);
    let got = s.get(n.uuid)!;
    expect(got.dirty).toBe(false);
    expect(got.remote).toBe(true);
    expect(got.deleted).toBe(true);
    // a newer local edit is not discarded by an older refusal
    s.upsert({ ...n, deleted: false, dirty: true, updatedAt: 30 });
    s.discardLocal(n.uuid, 20);
    expect(s.get(n.uuid)!.dirty).toBe(true);
    s.discardLocal(n.uuid, 30);
    got = s.get(n.uuid)!;
    expect(got.dirty).toBe(false);
    expect(got.updatedAt).toBe(0);
  });

  it("lists visible notes in creation order", () => {
    const s = new Store(memoryDb());
    s.upsert(note({ uuid: "b", createdAt: 2, content: "2" }));
    s.upsert(note({ uuid: "a", createdAt: 1, content: "1" }));
    s.upsert(note({ uuid: "c", createdAt: 3, content: "3", deleted: true }));
    expect(s.visibleNotes().map((n) => n.uuid)).toEqual(["a", "b"]);
  });

  it("clears notes and settings", () => {
    const s = new Store(memoryDb());
    s.upsert(note({ content: "x" }));
    s.kvSet("account", "me@example.com");
    s.clearAll();
    expect(s.allNotes()).toHaveLength(0);
    expect(s.kvGet("account")).toBeNull();
  });
});
