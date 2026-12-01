import { createFileRoute, Outlet, redirect } from "@tanstack/react-router";
import { useMutation } from "convex/react";
import { useEffect } from "react";
import { api } from "@convex/_generated/api";

export const Route = createFileRoute("/_authed")({
  beforeLoad: ({ context, location }) => {
    if (!context.isAuthenticated) {
      throw redirect({ to: "/sign-in", search: { redirect: location.href } });
    }
  },
  component: AuthedLayout,
});

function AuthedLayout() {
  const ensure = useMutation(api.users.ensure);
  useEffect(() => {
    ensure().catch((e) => console.error("users.ensure failed", e));
  }, [ensure]);
  return <Outlet />;
}
