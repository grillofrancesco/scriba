import { StatusBar } from "expo-status-bar";
import { ConvexProviderWithAuth, ConvexReactClient, useConvexAuth, useMutation, useQuery } from "convex/react";
import { createContext, useCallback, useContext, useEffect, useMemo, useState, type ReactNode } from "react";
import { ActivityIndicator, Pressable, StyleSheet, Text, View } from "react-native";
import { api } from "./src/api";
import { clearSession, convexJwt, loadSession, SessionExpired, signIn, type Session } from "./src/auth";
import { CONVEX_URL } from "./src/config";

const convex = new ConvexReactClient(CONVEX_URL, { unsavedChangesWarning: false });

// ---------------------------------------------------------------- auth state

type AuthState = {
  loading: boolean;
  session: Session | null;
  error: string | null;
  signIn: () => Promise<void>;
  signOut: (reason?: string) => Promise<void>;
};

const AuthContext = createContext<AuthState | null>(null);

function useAuthState(): AuthState {
  const ctx = useContext(AuthContext);
  if (!ctx) throw new Error("AuthContext missing");
  return ctx;
}

function AuthProvider({ children }: { children: ReactNode }) {
  const [loading, setLoading] = useState(true);
  const [session, setSession] = useState<Session | null>(null);
  const [error, setError] = useState<string | null>(null);

  useEffect(() => {
    loadSession()
      .then(setSession)
      .catch((e) => setError(String(e)))
      .finally(() => setLoading(false));
  }, []);

  const doSignIn = useCallback(async () => {
    setError(null);
    try {
      const s = await signIn();
      if (s) setSession(s);
    } catch (e) {
      setError(e instanceof Error ? e.message : String(e));
    }
  }, []);

  const signOut = useCallback(async (reason?: string) => {
    // Local only: the Better Auth session is shared with the browser that
    // signed in, so revoking it here would also sign that browser out.
    await clearSession();
    setSession(null);
    setError(reason ?? null);
  }, []);

  const value = useMemo(
    () => ({ loading, session, error, signIn: doSignIn, signOut }),
    [loading, session, error, doSignIn, signOut],
  );
  return <AuthContext.Provider value={value}>{children}</AuthContext.Provider>;
}

/** Adapter for ConvexProviderWithAuth: Convex JWTs from the stored session. */
function useConvexTokenAuth() {
  const { loading, session, signOut } = useAuthState();
  const fetchAccessToken = useCallback(
    async (_: { forceRefreshToken: boolean }) => {
      if (!session) return null;
      try {
        return await convexJwt(session.token);
      } catch (e) {
        if (e instanceof SessionExpired) void signOut("Session expired: sign in again.");
        return null;
      }
    },
    [session, signOut],
  );
  return useMemo(
    () => ({ isLoading: loading, isAuthenticated: session !== null, fetchAccessToken }),
    [loading, session, fetchAccessToken],
  );
}

// ---------------------------------------------------------------- screens

export default function App() {
  return (
    <AuthProvider>
      <ConvexProviderWithAuth client={convex} useAuth={useConvexTokenAuth}>
        <View style={styles.page}>
          <Screen />
        </View>
        <StatusBar style="dark" />
      </ConvexProviderWithAuth>
    </AuthProvider>
  );
}

function Screen() {
  const { loading, session } = useAuthState();
  if (loading) return <ActivityIndicator color={colors.muted} />;
  return session ? <SignedIn session={session} /> : <SignInScreen />;
}

function SignInScreen() {
  const { signIn, error } = useAuthState();
  const [busy, setBusy] = useState(false);
  const go = async () => {
    setBusy(true);
    await signIn();
    setBusy(false);
  };
  return (
    <View style={styles.card}>
      <Text style={styles.title}>Sign in to Scriba</Text>
      <Text style={styles.muted}>Your notes, synced across devices.</Text>
      <Pressable style={[styles.button, busy && styles.buttonBusy]} onPress={go} disabled={busy}>
        <Text style={styles.buttonText}>{busy ? "Waiting for the browser…" : "Sign in with Google"}</Text>
      </Pressable>
      {error ? <Text style={styles.error}>{error}</Text> : null}
    </View>
  );
}

function SignedIn({ session }: { session: Session }) {
  const { signOut } = useAuthState();
  const { isLoading, isAuthenticated } = useConvexAuth();
  const ensure = useMutation(api.users.ensure);
  const me = useQuery(api.users.me, isAuthenticated ? {} : "skip");
  const [ensureError, setEnsureError] = useState<string | null>(null);

  useEffect(() => {
    if (!isAuthenticated) return;
    ensure().catch((e) => setEnsureError(e instanceof Error ? e.message : String(e)));
  }, [isAuthenticated, ensure]);

  const status = isLoading
    ? "Connecting to Convex…"
    : isAuthenticated
      ? me
        ? "Connected to Convex"
        : "Loading your account…"
      : "Not connected to Convex";

  return (
    <View style={styles.card}>
      <Text style={styles.title}>Signed in</Text>
      <Text style={styles.body}>{me?.name ?? session.name}</Text>
      <Text style={styles.muted}>{me?.email ?? session.email}</Text>
      <View style={styles.statusRow}>
        <View style={[styles.dot, { backgroundColor: isAuthenticated && me ? colors.ok : colors.warn }]} />
        <Text style={styles.muted}>{status}</Text>
      </View>
      {ensureError ? <Text style={styles.error}>{ensureError}</Text> : null}
      <Pressable style={[styles.button, styles.ghost]} onPress={() => void signOut()}>
        <Text style={[styles.buttonText, styles.ghostText]}>Sign out</Text>
      </Pressable>
    </View>
  );
}

// ---------------------------------------------------------------- styles

const colors = {
  bg: "#f7f6f2",
  paper: "#ffffff",
  ink: "#26241f",
  muted: "#8a867c",
  line: "#e7e4dc",
  ok: "#3aa267",
  warn: "#d08a2c",
  error: "#c4473a",
};

const styles = StyleSheet.create({
  page: { flex: 1, backgroundColor: colors.bg, alignItems: "center", justifyContent: "center", padding: 24 },
  card: {
    width: "100%",
    maxWidth: 380,
    backgroundColor: colors.paper,
    borderColor: colors.line,
    borderWidth: 1,
    borderRadius: 12,
    paddingVertical: 20,
    paddingHorizontal: 20,
    alignItems: "center",
    gap: 6,
  },
  title: { fontSize: 20, fontWeight: "600", color: colors.ink, marginBottom: 4 },
  body: { fontSize: 16, color: colors.ink },
  muted: { fontSize: 14, color: colors.muted, textAlign: "center" },
  error: { fontSize: 14, color: colors.error, textAlign: "center", marginTop: 8 },
  statusRow: { flexDirection: "row", alignItems: "center", gap: 8, marginTop: 10 },
  dot: { width: 8, height: 8, borderRadius: 4 },
  button: {
    marginTop: 14,
    alignSelf: "stretch",
    backgroundColor: colors.ink,
    borderRadius: 9,
    paddingVertical: 11,
    alignItems: "center",
  },
  buttonBusy: { opacity: 0.6 },
  buttonText: { color: "#fff", fontSize: 15, fontWeight: "600" },
  ghost: { backgroundColor: "transparent", borderWidth: 1, borderColor: colors.line },
  ghostText: { color: colors.ink },
});
