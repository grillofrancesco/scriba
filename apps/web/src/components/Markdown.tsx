import type { ReactNode } from "react";

// Tiny renderer for the Markdown subset Scriba supports:
// headings, bold, italic, strikethrough, inline code, links, bullet/ordered
// lists, checkboxes, quotes, horizontal rules (---) and fenced code blocks. No HTML passthrough.

type Block =
  | { kind: "heading"; level: number; text: string }
  | { kind: "quote"; lines: string[] }
  | { kind: "code"; lang: string; lines: string[] }
  | { kind: "list"; ordered: boolean; items: { text: string; checked: boolean | null; indent: number }[] }
  | { kind: "para"; lines: string[] }
  | { kind: "rule" }
  | { kind: "blank" };

const RULE_RE = /^\s*-{3,}\s*$/;
const LIST_RE = /^(\s*)([-*+]|\d+[.)])\s+(.*)$/;
// tasks are `[] text` / `[x] text`, without a bullet
const TASK_RE = /^(\s*)\[(x|X)?\](?:\s+(.*))?$/;

const indentOf = (ws: string) => Math.floor(ws.replace(/\t/g, "  ").length / 2);

function parseBlocks(src: string): Block[] {
  const lines = src.replace(/\r\n?/g, "\n").split("\n");
  const blocks: Block[] = [];
  let i = 0;
  while (i < lines.length) {
    const line = lines[i];
    const fence = line.match(/^\s*```(\S*)/);
    if (fence) {
      const body: string[] = [];
      i++;
      while (i < lines.length && !/^\s*```/.test(lines[i])) body.push(lines[i++]);
      i++; // closing fence
      blocks.push({ kind: "code", lang: fence[1], lines: body });
      continue;
    }
    if (RULE_RE.test(line)) {
      blocks.push({ kind: "rule" });
      i++;
      continue;
    }
    const h = line.match(/^(#{1,6})\s+(.*)$/);
    if (h) {
      blocks.push({ kind: "heading", level: h[1].length, text: h[2] });
      i++;
      continue;
    }
    if (/^\s*>/.test(line)) {
      const body: string[] = [];
      while (i < lines.length && /^\s*>/.test(lines[i])) body.push(lines[i++].replace(/^\s*>\s?/, ""));
      blocks.push({ kind: "quote", lines: body });
      continue;
    }
    if (TASK_RE.test(line)) {
      const items: { text: string; checked: boolean | null; indent: number }[] = [];
      while (i < lines.length) {
        const m = lines[i].match(TASK_RE);
        if (!m) break;
        items.push({ text: m[3] ?? "", checked: !!m[2], indent: indentOf(m[1]) });
        i++;
      }
      blocks.push({ kind: "list", ordered: false, items });
      continue;
    }
    const li = line.match(LIST_RE);
    if (li) {
      const ordered = /\d/.test(li[2]);
      const items: { text: string; checked: boolean | null; indent: number }[] = [];
      while (i < lines.length) {
        const m = lines[i].match(LIST_RE);
        if (!m || /\d/.test(m[2]) !== ordered) break;
        items.push({ text: m[3], checked: null, indent: indentOf(m[1]) });
        i++;
      }
      blocks.push({ kind: "list", ordered, items });
      continue;
    }
    if (line.trim() === "") {
      blocks.push({ kind: "blank" });
      i++;
      continue;
    }
    const body: string[] = [];
    while (
      i < lines.length &&
      lines[i].trim() !== "" &&
      !/^(#{1,6})\s|^\s*>|^\s*```/.test(lines[i]) &&
      !LIST_RE.test(lines[i]) &&
      !TASK_RE.test(lines[i]) &&
      !RULE_RE.test(lines[i])
    ) {
      body.push(lines[i++]);
    }
    blocks.push({ kind: "para", lines: body });
  }
  return blocks;
}

// bold is `*x*`, italic `_x_` (not inside words, so snake_case stays plain);
// doubled `**` / `__` are plain text
const INLINE_RE =
  /(`[^`]+`)|((?<!\*)\*[^*\s][^*]*\*(?!\*))|(~~[^~]+~~)|((?<![\p{L}\p{N}_])_[^_\s][^_]*_(?![\p{L}\p{N}_]))|(\[[^\]]+\]\([^)\s]+\))/u;

function safeHref(href: string) {
  return /^(https?:|mailto:)/i.test(href) ? href : undefined;
}

export function inline(text: string, keyPrefix = "i"): ReactNode[] {
  const out: ReactNode[] = [];
  let rest = text;
  let k = 0;
  while (rest.length) {
    const m = rest.match(INLINE_RE);
    if (!m || m.index === undefined) {
      out.push(rest);
      break;
    }
    if (m.index > 0) out.push(rest.slice(0, m.index));
    const tok = m[0];
    const key = `${keyPrefix}-${k++}`;
    if (m[1]) out.push(<code key={key}>{tok.slice(1, -1)}</code>);
    else if (m[2]) out.push(<strong key={key}>{inline(tok.slice(1, -1), key)}</strong>);
    else if (m[3]) out.push(<del key={key}>{inline(tok.slice(2, -2), key)}</del>);
    else if (m[4]) out.push(<em key={key}>{inline(tok.slice(1, -1), key)}</em>);
    else if (m[5]) {
      const lm = tok.match(/^\[([^\]]+)\]\(([^)\s]+)\)$/)!;
      out.push(
        <a key={key} href={safeHref(lm[2])} target="_blank" rel="noreferrer">
          {inline(lm[1], key)}
        </a>,
      );
    }
    rest = rest.slice(m.index + tok.length);
  }
  return out;
}

export function Markdown({ source }: { source: string }) {
  const blocks = parseBlocks(source);
  return (
    <div className="md">
      {blocks.map((b, i) => {
        switch (b.kind) {
          case "heading": {
            const Tag = `h${Math.min(b.level, 3)}` as "h1" | "h2" | "h3";
            return <Tag key={i}>{inline(b.text, `h${i}`)}</Tag>;
          }
          case "quote":
            return <blockquote key={i}>{b.lines.map((l, j) => <p key={j}>{inline(l, `q${i}${j}`)}</p>)}</blockquote>;
          case "code":
            return (
              <pre key={i}>
                <code>{b.lines.join("\n")}</code>
              </pre>
            );
          case "list": {
            const Tag = b.ordered ? "ol" : "ul";
            return (
              <Tag key={i} className={b.items.some((it) => it.checked !== null) ? "tasks" : undefined}>
                {b.items.map((it, j) => (
                  <li key={j} style={{ marginLeft: it.indent * 18 }} className={it.checked ? "done" : undefined}>
                    {it.checked !== null ? <input type="checkbox" checked={it.checked} readOnly /> : null}
                    {inline(it.text, `l${i}${j}`)}
                  </li>
                ))}
              </Tag>
            );
          }
          case "para":
            return (
              <p key={i}>
                {b.lines.map((l, j) => (
                  <span key={j}>
                    {j > 0 ? <br /> : null}
                    {inline(l, `p${i}${j}`)}
                  </span>
                ))}
              </p>
            );
          case "rule":
            return <hr key={i} />;
          case "blank":
            return null;
        }
      })}
    </div>
  );
}
