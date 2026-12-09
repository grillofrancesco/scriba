import { describe, expect, it } from "vitest";
import { mergeRemote } from "./merge";
import { note, remote } from "./testing";

describe("mergeRemote", () => {
  it("adds notes that only the server has", () => {
    const r = remote({ uuid: "a", content: "hello", updatedAt: 5, authorName: "Me" });
    const out = mergeRemote([], [r]);
    expect(out.writes).toHaveLength(1);
    expect(out.writes[0]).toMatchObject({ uuid: "a", content: "hello", remote: true, dirty: false, author: "Me" });
  });

  it("ignores server tombstones of notes we don't have", () => {
    expect(mergeRemote([], [remote({ uuid: "a", deletedAt: 5 })]).writes).toHaveLength(0);
  });

  it("takes the server copy when it is newer", () => {
    const l = note({ uuid: "a", content: "old", updatedAt: 5, remote: true });
    const out = mergeRemote([l], [remote({ uuid: "a", content: "new", updatedAt: 9 })]);
    expect(out.writes[0]).toMatchObject({ content: "new", updatedAt: 9, dirty: false });
    expect(out.pushes).toHaveLength(0);
  });

  it("deletes locally when a newer tombstone arrives", () => {
    const l = note({ uuid: "a", content: "x", updatedAt: 5, remote: true });
    const out = mergeRemote([l], [remote({ uuid: "a", updatedAt: 9, deletedAt: 9 })]);
    expect(out.deletes).toEqual(["a"]);
  });

  it("pushes a newer local version once", () => {
    const l = note({ uuid: "a", content: "mine", updatedAt: 9, remote: true });
    const out = mergeRemote([l], [remote({ uuid: "a", content: "theirs", updatedAt: 5 })]);
    expect(out.pushes.map((n) => n.content)).toEqual(["mine"]);
    expect(out.writes[0]).toMatchObject({ content: "mine", dirty: true });
    // already dirty: a push is pending, don't queue another
    const again = mergeRemote([{ ...l, dirty: true }], [remote({ uuid: "a", updatedAt: 5 })]);
    expect(again.pushes).toHaveLength(0);
  });

  it("lets the server copy win a tie", () => {
    const l = note({ uuid: "a", content: "mine", updatedAt: 7, dirty: true, remote: true });
    const out = mergeRemote([l], [remote({ uuid: "a", content: "theirs", updatedAt: 7 })]);
    expect(out.writes[0]).toMatchObject({ content: "theirs", dirty: false });
    const tomb = mergeRemote([l], [remote({ uuid: "a", updatedAt: 7, deletedAt: 7 })]);
    expect(tomb.deletes).toEqual(["a"]);
  });

  it("drops synced notes the server no longer lists, keeps unsynced ones", () => {
    const gone = note({ uuid: "gone", content: "x", remote: true });
    const pending = note({ uuid: "pending", content: "x", remote: true, dirty: true });
    const local = note({ uuid: "local", content: "x" });
    const out = mergeRemote([gone, pending, local], []);
    expect(out.deletes).toEqual(["gone"]);
  });

  it("updates role and author without touching content", () => {
    const l = note({ uuid: "a", content: "x", updatedAt: 5, remote: true, role: "owner" });
    const out = mergeRemote([l], [remote({ uuid: "a", content: "x", updatedAt: 5, role: "viewer", authorName: "Ann" })]);
    expect(out.writes[0]).toMatchObject({ role: "viewer", author: "Ann", content: "x" });
  });

  it("writes nothing when nothing changed", () => {
    const l = note({ uuid: "a", content: "x", title: "x", updatedAt: 5, remote: true });
    const out = mergeRemote([l], [remote({ uuid: "a", content: "x", title: "x", updatedAt: 5 })]);
    expect(out).toEqual({ writes: [], deletes: [], pushes: [] });
  });
});
