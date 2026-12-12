/** Shiki-powered syntax highlighting for the SPA's code blocks.
 *
 * Lazy + code-split: the highlighter (and its grammars) only download when a
 * view actually mounts a `pre[data-code][data-lang]` block. We render themed
 * token spans inside our own `.code` container — shiki never owns the chrome
 * (background, border, copy button stay ours). Any failure keeps the escaped
 * plain-text fallback, so highlighting can never break a view. */

type Lang = "bash" | "html" | "json" | "yaml" | "toml" | "ts";

const THEME = "vitesse-dark";
const LANGS: Lang[] = ["bash", "html", "json", "yaml", "toml", "ts"];

type Highlighter = import("shiki").Highlighter;
let highlighter: Promise<Highlighter> | null = null;

async function getHighlighter(): Promise<Highlighter> {
  highlighter ??= import("shiki").then((shiki) =>
    shiki.createHighlighter({ themes: [THEME], langs: [...LANGS] }),
  );
  return highlighter;
}

function escapeHtml(text: string): string {
  return text
    .replace(/&/g, "&amp;")
    .replace(/</g, "&lt;")
    .replace(/>/g, "&gt;");
}

/** Shiki font-style bitmask → inline CSS (1 italic, 2 bold, 4 underline). */
function fontStyleCss(fontStyle: number | undefined): string {
  if (!fontStyle) return "";
  const css: string[] = [];
  if (fontStyle & 1) css.push("italic");
  if (fontStyle & 2) css.push("bold");
  if (fontStyle & 4) css.push("underline");
  return css.length ? `font-style:${css[0]};font-weight:${css[1] ?? ""};` : "";
}

/** Returns highlighted HTML (token spans, lines joined by newlines), or
 * `null` when the language is unknown / highlighting failed — callers keep
 * the plain escaped text in that case. */
export async function highlightLines(code: string, lang: string): Promise<string | null> {
  if (!LANGS.includes(lang as Lang)) return null;
  try {
    const hl = await getHighlighter();
    const { tokens, fg } = hl.codeToTokens(code.replace(/\n+$/, ""), {
      lang: lang as Lang,
      theme: THEME,
    });
    return tokens
      .map((line) =>
        line
          .map((tok) => {
            const color = `color:${tok.color ?? fg};`;
            const style = fontStyleCss(tok.fontStyle);
            return `<span style="${color}${style}">${escapeHtml(tok.content)}</span>`;
          })
          .join(""),
      )
      .join("\n");
  } catch {
    return null;
  }
}
