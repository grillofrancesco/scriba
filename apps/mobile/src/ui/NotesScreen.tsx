// Signed-in UI: swipe between notes (like the desktop), header with overview,
// sync status, position, new note and a menu; overview grid of all notes.

import { useCallback, useEffect, useRef, useState } from "react";
import {
  Alert,
  FlatList,
  Pressable,
  StyleSheet,
  Text,
  TextInput,
  useWindowDimensions,
  View,
  type NativeScrollEvent,
  type NativeSyntheticEvent,
} from "react-native";
import { useSafeAreaInsets } from "react-native-safe-area-context";
import type { SyncStatus } from "../notes/controller";
import { isBlank, isReadOnly, type Note } from "../notes/model";
import { useNotes } from "../notes/useNotes";
import { colors } from "./theme";
import { useKeyboardPadding } from "./useKeyboardPadding";

type Props = { email: string; onSignOut: () => void };

/** A page of the pager: a note, or the empty page past the last note. */
type Page = { kind: "note"; note: Note } | { kind: "new" };

export function NotesScreen({ email, onSignOut }: Props) {
  const { state, controller } = useNotes(email);
  const { notes, current, status, rejected } = state;
  const [overview, setOverview] = useState(false);
  const insets = useSafeAreaInsets();
  const { width } = useWindowDimensions();
  const pager = useRef<FlatList<Page>>(null);
  const keyboard = useKeyboardPadding();

  // Past the last note there is an empty page that becomes a new note
  // (none when the last note is already empty).
  const last = notes[notes.length - 1];
  const pages: Page[] = notes.map((note) => ({ kind: "note", note }) as Page);
  if (last && !isBlank(last)) pages.push({ kind: "new" });

  // Keep the pager on the open note (it can move: new note, empty one dropped).
  useEffect(() => {
    pager.current?.scrollToOffset({ offset: current * width, animated: false });
  }, [current, notes.length, width]);

  const onSwipeEnd = useCallback(
    (e: NativeSyntheticEvent<NativeScrollEvent>) => {
      const i = Math.round(e.nativeEvent.contentOffset.x / width);
      if (i === current) return;
      if (i >= notes.length) controller.goNew();
      else controller.goTo(i);
    },
    [controller, current, notes.length, width],
  );

  const open = notes[current];
  const menu = () => {
    Alert.alert(email, undefined, [
      {
        text: "Delete this note",
        style: "destructive",
        onPress: () => open && confirmDelete(open, () => controller.delete(open.uuid)),
      },
      { text: "Sign out", onPress: onSignOut },
      { text: "Cancel", style: "cancel" },
    ]);
  };

  if (overview) {
    return (
      <Overview
        notes={notes}
        current={current}
        topInset={insets.top}
        bottomInset={insets.bottom}
        onClose={() => setOverview(false)}
        onOpen={(uuid) => {
          controller.open(uuid);
          setOverview(false);
        }}
        onNew={() => {
          controller.newNote();
          setOverview(false);
        }}
        onDelete={(n) => confirmDelete(n, () => controller.delete(n.uuid))}
      />
    );
  }

  return (
    <View
      style={[styles.screen, { paddingTop: insets.top, paddingBottom: Math.max(keyboard.padding, insets.bottom) }]}
      onLayout={keyboard.onLayout}
    >
      <View style={styles.header}>
        <IconButton label="▦" onPress={() => setOverview(true)} hint="All notes" />
        <View style={styles.headerMiddle}>
          <StatusDot status={status} />
          <Text style={styles.position}>
            {current + 1} / {notes.length}
          </Text>
        </View>
        <IconButton label="+" onPress={() => controller.newNote()} hint="New note" />
        <IconButton label="⋯" onPress={menu} hint="Menu" />
      </View>
      {open && rejected[open.uuid] ? (
        <Text style={styles.notice}>Not synced ({rejected[open.uuid]})</Text>
      ) : open && isReadOnly(open) ? (
        <Text style={styles.notice}>Read-only{open.author ? ` · shared by ${open.author}` : ""}</Text>
      ) : null}
      <FlatList
        ref={pager}
        data={pages}
        horizontal
        pagingEnabled
        showsHorizontalScrollIndicator={false}
        keyboardShouldPersistTaps="handled"
        keyExtractor={(p) => (p.kind === "note" ? p.note.uuid : "new")}
        getItemLayout={(_, index) => ({ length: width, offset: width * index, index })}
        initialScrollIndex={Math.min(current, pages.length - 1)}
        onMomentumScrollEnd={onSwipeEnd}
        windowSize={3}
        renderItem={({ item }) => (
          <View style={{ width }}>
            {item.kind === "note" ? (
              <TextInput
                style={styles.editor}
                value={item.note.content}
                onChangeText={(t) => controller.edit(item.note.uuid, t)}
                editable={!isReadOnly(item.note)}
                multiline
                scrollEnabled
                textAlignVertical="top"
                placeholder="Write something…"
                placeholderTextColor={colors.muted}
                autoCorrect
                autoCapitalize="sentences"
              />
            ) : (
              <View style={styles.newPage}>
                <Text style={styles.muted}>Release to start a new note</Text>
              </View>
            )}
          </View>
        )}
      />
    </View>
  );
}

function confirmDelete(n: Note, onConfirm: () => void) {
  if (isBlank(n)) {
    onConfirm();
    return;
  }
  Alert.alert("Delete this note?", n.title || "Untitled", [
    { text: "Cancel", style: "cancel" },
    { text: "Delete", style: "destructive", onPress: onConfirm },
  ]);
}

function Overview(props: {
  notes: Note[];
  current: number;
  topInset: number;
  bottomInset: number;
  onClose: () => void;
  onOpen: (uuid: string) => void;
  onNew: () => void;
  onDelete: (n: Note) => void;
}) {
  const visible = props.notes.filter((n) => !isBlank(n));
  return (
    <View style={[styles.screen, { paddingTop: props.topInset, paddingBottom: props.bottomInset }]}>
      <View style={styles.header}>
        <IconButton label="‹" onPress={props.onClose} hint="Back" />
        <Text style={[styles.headerTitle]}>All notes</Text>
        <IconButton label="+" onPress={props.onNew} hint="New note" />
      </View>
      <FlatList
        data={visible}
        numColumns={2}
        keyExtractor={(n) => n.uuid}
        contentContainerStyle={styles.grid}
        columnWrapperStyle={styles.gridRow}
        ListEmptyComponent={<Text style={[styles.muted, styles.empty]}>No notes yet.</Text>}
        renderItem={({ item }) => (
          <Pressable
            style={[styles.card, props.notes[props.current]?.uuid === item.uuid && styles.cardOpen]}
            onPress={() => props.onOpen(item.uuid)}
            onLongPress={() => props.onDelete(item)}
          >
            <Text style={styles.cardTitle} numberOfLines={1}>
              {item.title || "Untitled"}
            </Text>
            <Text style={styles.cardBody} numberOfLines={5}>
              {item.content.split("\n").slice(1).join("\n").trim()}
            </Text>
            <Text style={styles.cardMeta}>
              {relativeTime(item.updatedAt)}
              {item.dirty ? " · not synced" : ""}
            </Text>
          </Pressable>
        )}
      />
      <Text style={[styles.muted, styles.hint]}>Long-press a note to delete it</Text>
    </View>
  );
}

function IconButton({ label, onPress, hint }: { label: string; onPress: () => void; hint: string }) {
  return (
    <Pressable
      onPress={onPress}
      accessibilityLabel={hint}
      hitSlop={8}
      style={({ pressed }) => [styles.iconButton, pressed && styles.iconButtonPressed]}
    >
      <Text style={styles.iconText}>{label}</Text>
    </Pressable>
  );
}

const STATUS_COLOR: Record<SyncStatus, string> = {
  online: colors.ok,
  connecting: colors.warn,
  offline: colors.muted,
  disabled: colors.dot,
};

function StatusDot({ status }: { status: SyncStatus }) {
  return <View accessibilityLabel={`Sync: ${status}`} style={[styles.dot, { backgroundColor: STATUS_COLOR[status] }]} />;
}

function relativeTime(ms: number, now = Date.now()): string {
  const s = Math.round((now - ms) / 1000);
  if (s < 60) return "just now";
  const m = Math.round(s / 60);
  if (m < 60) return `${m} min ago`;
  const h = Math.round(m / 60);
  if (h < 24) return `${h} h ago`;
  return new Date(ms).toLocaleDateString();
}

const styles = StyleSheet.create({
  screen: { flex: 1, backgroundColor: colors.bg },
  header: {
    flexDirection: "row",
    alignItems: "center",
    paddingHorizontal: 8,
    height: 52,
    gap: 4,
  },
  headerMiddle: { flex: 1, flexDirection: "row", alignItems: "center", justifyContent: "center", gap: 8 },
  headerTitle: { flex: 1, textAlign: "center", fontSize: 16, fontWeight: "600", color: colors.ink },
  position: { fontSize: 14, color: colors.muted, fontVariant: ["tabular-nums"] },
  iconButton: { width: 40, height: 40, borderRadius: 20, alignItems: "center", justifyContent: "center" },
  iconButtonPressed: { backgroundColor: "rgba(0,0,0,0.06)" },
  iconText: { fontSize: 22, color: colors.ink, lineHeight: 26 },
  dot: { width: 8, height: 8, borderRadius: 4 },
  notice: { textAlign: "center", fontSize: 13, color: colors.muted, paddingBottom: 4 },
  editor: {
    flex: 1,
    paddingHorizontal: 20,
    paddingTop: 8,
    paddingBottom: 24,
    fontSize: 17,
    lineHeight: 25,
    color: colors.ink,
  },
  newPage: { flex: 1, alignItems: "center", justifyContent: "center" },
  muted: { color: colors.muted, fontSize: 14 },
  grid: { padding: 12, gap: 12 },
  gridRow: { gap: 12 },
  empty: { textAlign: "center", marginTop: 40 },
  hint: { textAlign: "center", fontSize: 12, paddingBottom: 16 },
  card: {
    flex: 1,
    minHeight: 130,
    backgroundColor: colors.paper,
    borderColor: colors.line,
    borderWidth: 1,
    borderRadius: 12,
    padding: 12,
    gap: 6,
  },
  cardOpen: { borderColor: colors.muted },
  cardTitle: { fontSize: 15, fontWeight: "600", color: colors.ink },
  cardBody: { flex: 1, fontSize: 13, lineHeight: 18, color: colors.muted },
  cardMeta: { fontSize: 11, color: colors.muted },
});
