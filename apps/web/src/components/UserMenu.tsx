import { useQuery } from "convex/react";
import { api } from "@convex/_generated/api";
import { authClient } from "@/lib/auth-client";

export function UserMenu() {
  const me = useQuery(api.users.me);
  const signOut = async () => {
    await authClient.signOut({
      fetchOptions: { onSuccess: () => location.assign("/sign-in") },
    });
  };
  return (
    <div className="usermenu">
      {me?.image ? <img src={me.image} alt="" className="avatar" referrerPolicy="no-referrer" /> : null}
      <span className="muted">{me?.name ?? me?.email ?? ""}</span>
      <button className="btn ghost" onClick={signOut}>
        Sign out
      </button>
    </div>
  );
}
