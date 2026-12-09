// Connects the NotesController to the device (SQLite, app lifecycle) and to
// Convex (notes:list subscription, notes:upsert pushes, connection state).

import * as Crypto from "expo-crypto";
import { useConvex, useConvexAuth, useConvexConnectionState, useQuery } from "convex/react";
import { ConvexError } from "convex/values";
import { useEffect, useSyncExternalStore } from "react";
import { AppState } from "react-native";
import { api } from "../api";
import { CONVEX_URL } from "../config";
import { NotesController, type Pusher, type SyncStatus } from "./controller";
import { openExpoDb } from "./db.expo";
import type { RemoteNote } from "./model";
import { Store } from "./store";

let shared: NotesController | null = null;

/** One controller (and one SQLite connection) for the whole app. */
export function notesController(): NotesController {
  if (!shared) {
    shared = new NotesController({ store: new Store(openExpoDb()), newUuid: Crypto.randomUUID });
    shared.bindDeployment(CONVEX_URL);
  }
  return shared;
}

/**
 * Notes state for the signed-in screen. Keeps the controller in sync with
 * Convex while mounted.
 */
export function useNotes(email: string) {
  const controller = notesController();
  const convex = useConvex();
  const { isAuthenticated } = useConvexAuth();
  const connection = useConvexConnectionState();
  const list = useQuery(api.notes.list, isAuthenticated ? {} : "skip");

  // A different account must not see the previous one's notes.
  useEffect(() => controller.bindAccount(email), [controller, email]);

  // Pushes go through the shared Convex client (it queues them while offline).
  useEffect(() => {
    const pusher: Pusher = async (note) => {
      try {
        const r = await convex.mutation(api.notes.upsert, note);
        return r.applied ? { kind: "applied" } : { kind: "superseded" };
      } catch (e) {
        if (e instanceof ConvexError) {
          const message = typeof e.data === "string" ? e.data : JSON.stringify(e.data);
          // "Unauthenticated" means the token isn't attached yet: transient.
          return message === "Unauthenticated" ? { kind: "retry", message } : { kind: "rejected", message };
        }
        return { kind: "retry", message: e instanceof Error ? e.message : String(e) };
      }
    };
    controller.setPusher(pusher);
    return () => controller.setPusher(null);
  }, [controller, convex]);

  // `null` = the server doesn't see us signed in (or users.ensure hasn't run
  // yet): never treat that as "no notes", it would drop every synced note.
  const listed = list !== undefined && list !== null;
  useEffect(() => {
    if (list) controller.merge(list as RemoteNote[]);
  }, [controller, list]);

  // "online" means the list really arrived, like on the desktop.
  const status: SyncStatus = !isAuthenticated
    ? "connecting"
    : !connection.isWebSocketConnected
      ? connection.hasEverConnected
        ? "offline"
        : "connecting"
      : listed
        ? "online"
        : "connecting";
  useEffect(() => controller.setStatus(status), [controller, status]);

  // Android may kill a backgrounded app: save pending keystrokes right away.
  useEffect(() => {
    const sub = AppState.addEventListener("change", (state) => {
      if (state !== "active") controller.flush();
    });
    return () => sub.remove();
  }, [controller]);

  const state = useSyncExternalStore(controller.subscribe, controller.getState);
  return { state, controller };
}
