import { useConvexConnectionState } from "convex/react";

/** Live connection status of the Convex websocket. */
export function SyncBadge() {
  const state = useConvexConnectionState();
  const online = state.isWebSocketConnected;
  return (
    <span className={`badge ${online ? "ok" : "warn"}`} title={online ? "Live: updates arrive in real time" : "Reconnecting…"}>
      <span className="dot" />
      {online ? "live" : "offline"}
    </span>
  );
}
