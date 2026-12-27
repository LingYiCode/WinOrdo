/** Convert the supported CSS variables into native layout, typography, colors and motion.
 * Reject unsupported declarations so a misspelled unit never changes a layout silently.
 */
export const accents = ["azure", "iris", "lagoon", "berry"] as const;
const colors = [
  "bg", "surface", "nav", "text", "muted", "subtle", "line", "hover",
  "good", "warn", "bad", "violet",
] as const;
const fonts = ["font-ui", "font-cjk", "font-mono"] as const;
const pixels = [
  "body", "caption", "annotation", "heading", "stat", "leading", "row-height", "row-dense",
  "single-row-height", "single-row-dense", "single-row-font-size",
  "quick-row-height", "quick-leading", "reading-step",
  "radius-panel", "radius-control", "control-height", "control-font-size",
  "button-icon-size", "button-padding-x", "button-gap", "icon-button-width",
  "pill-height", "pill-gap", "pill-padding-x", "pill-dot-size",
  "title-bar-height", "search-height", "nav-height", "nav-gap", "nav-compact-gap", "nav-label-gap", "nav-icon-size",
  "nav-stacked-padding-x", "nav-indicator-width", "nav-indicator-height",
  "page-gap", "page-short-gap", "page-padding-x", "page-compact-padding-x",
  "page-padding-top", "page-short-padding-top", "page-padding-bottom", "slide-distance",
] as const;
const breakpoints = [
  "nav-stacked-below", "nav-stacked-below-en", "compact-below", "compact-below-en",
  "wide-from", "short-below",
] as const;
const timings = [
  "hover-time", "reveal-time", "settings-time", "selection-time", "page-time",
  "branch-time", "guide-time", "nav-travel-min-time", "nav-travel-max-time",
] as const;

type Palette = Record<(typeof colors)[number] | (typeof accents)[number], number>;
type Block = Map<string, string>;

function parse(css: string) {
  const rules = new Map<string, Block>();
  const remainder = css.replace(/\/\*[\s\S]*?\*\//g, "").replace(
    /(:root|\[data-theme="(?:light|dark)"\])\s*\{([^{}]*)\}/g,
    (_, selector: string, body: string) => {
      if (rules.has(selector)) throw new Error("Duplicate " + selector);
      const block: Block = new Map();
      for (const declaration of body.split(";")) {
        if (!declaration.trim()) continue;
        const pair = /^--([a-z-]+)\s*:\s*([^:]+)$/.exec(declaration.trim());
        if (!pair || block.has(pair[1])) throw new Error("Invalid declaration " + declaration);
        block.set(pair[1], pair[2].trim());
      }
      rules.set(selector, block);
      return "";
    },
  );
  if (remainder.trim() || rules.size !== 3) throw new Error("Expected :root, light and dark blocks");
  return rules;
}

function read(block: Block, key: string, pattern: RegExp): string {
  const value = block.get(key);
  if (!value || !pattern.test(value)) throw new Error("Invalid --" + key + " value " + value);
  block.delete(key);
  return value;
}

function collect<K extends string, V>(keys: readonly K[], value: (k: K) => V) {
  return Object.fromEntries(keys.map(k => [k, value(k)])) as Record<K, V>;
}

// Keep decimal CSS sums stable at exact fit boundaries (12.3 + 6.4 + 2 = 20.7).
function sumPx(...parts: number[]) {
  return Number(parts.reduce((a, b) => a + b, 0).toFixed(6));
}

function dimensions(root: Block) {
  const px = collect(pixels, key => parseFloat(read(root, key, /^[1-9]\d?(?:\.\d+)?px$/)));
  const bounds = collect(breakpoints, key => parseInt(read(root, key, /^[1-9]\d{2,3}px$/), 10));
  if (px.annotation > px.caption || px.caption >= px.body || px.body >= px.heading || px.heading >= px.stat)
    throw new Error("Invalid typography scale");
  if (px["row-dense"] < sumPx(px.body, px.caption, 2 * px.leading, 2) ||
      px["row-height"] <= px["row-dense"]) throw new Error("Invalid row spacing");
  const graphText = sumPx(Math.max(px["single-row-font-size"], px.annotation), px.leading);
  if (px["single-row-dense"] < Math.max(graphText, 7) ||
      px["single-row-height"] <= px["single-row-dense"]) throw new Error("Invalid single row spacing");
  const captionHeight = sumPx(px.caption, px.leading);
  const quickText = sumPx(px.body, px.annotation, 2 * px["quick-leading"]);
  if (px["quick-row-height"] < Math.max(quickText, captionHeight, 19))
    throw new Error("The --quick-row-height must fit the title and alias");

  // Text and icon share the same line inside the two 1px borders.
  const iconWidth = sumPx(px["button-icon-size"], 2);
  const minHeight = Math.max(sumPx(px["control-font-size"], px.leading, 2), iconWidth);
  if (px["control-height"] < minHeight || px["icon-button-width"] < iconWidth)
    throw new Error("Button content exceeds --control-height or --icon-button-width");
  if (px["pill-height"] < Math.max(captionHeight, px["pill-dot-size"]) ||
      px["pill-height"] >= px["row-dense"]) throw new Error("Invalid --pill-height for a compact row");

  // GPUI's medium input is 2rem tall, inside a search field with two borders.
  if (px["search-height"] < Math.max(34, sumPx(2 * px.body, 2)))
    throw new Error("The --search-height must fit the native input");
  if (px["title-bar-height"] < sumPx(Math.max(px["search-height"], px["control-height"]), 1))
    throw new Error("The --title-bar-height must fit the search field and buttons");
  // The indicator sits below a centred tab, above a 1px bottom border.
  if (px["nav-icon-size"] > px["control-height"] ||
      px["nav-height"] < sumPx(px["control-height"], 2 * px["nav-indicator-height"], 1))
    throw new Error("Navigation content exceeds --control-height or --nav-height");
  if (px["nav-indicator-width"] > sumPx(px["nav-icon-size"], 2 * px["nav-stacked-padding-x"]))
    throw new Error("The --nav-indicator-width exceeds the padded icon width in stacked navigation");
  if (px["nav-compact-gap"] > px["nav-gap"] || px["page-short-gap"] > px["page-gap"] ||
      px["page-compact-padding-x"] > px["page-padding-x"] ||
      px["page-short-padding-top"] > px["page-padding-top"])
    throw new Error("Compact spacing exceeds regular spacing");
  for (const suffix of ["", "-en"] as const) {
    const compact = bounds[`compact-below${suffix}`];
    if (bounds[`nav-stacked-below${suffix}`] >= compact || compact >= bounds["wide-from"])
      throw new Error(`Expected --nav-stacked-below${suffix} < --compact-below${suffix} < --wide-from`);
  }
  return {
    ...px, ...bounds,
    "control-min-height": minHeight,
    // Reserve space for a footer action and the top border even during onboarding.
    "footer-height": sumPx(Math.max(32, px["control-height"]), 1),
  };
}

function percentage(block: Block, key: string): number {
  return parseFloat(read(block, key, /^(?:100|[1-9]?\d(?:\.\d+)?)%$/)) / 100;
}

const channels = (n: number) => [(n >> 16) & 255, (n >> 8) & 255, n & 255];

function mix(base: number, tint: number, amount: number): number {
  const rgb = channels(tint);
  return channels(base).reduce((n, x, i) => (n << 8) + Math.round(x + (rgb[i] - x) * amount), 0);
}

export function contrast(a: number, b: number): number {
  const luminance = (color: number) => channels(color).reduce((sum, v, i) => {
    const s = v / 255;
    return sum + [0.2126, 0.7152, 0.0722][i] *
      (s <= 0.04045 ? s / 12.92 : ((s + 0.055) / 1.055) ** 2.4);
  }, 0);
  const l = luminance(a), r = luminance(b);
  return (Math.max(l, r) + 0.05) / (Math.min(l, r) + 0.05);
}

function requireContrast(ink: number, paper: number, name: string) {
  if (contrast(ink, paper) < 4.5) throw new Error("Insufficient text contrast for " + name);
}

// The command ink and selected surface follow the chosen accent. Status colors stay stable.
function appearance(base: Palette, light: Palette, mixRatio: {
  tint: number; highlight: number; shade: number; badge: number;
}) {
  for (const key of ["text", "muted", "subtle", "good", "bad", "warn", "violet"] as const) {
    for (const paper of [base.surface, base.bg, base.nav, base.hover]) {
      requireContrast(base[key], paper, key);
    }
  }
  const choices = collect(accents, key => {
    const accent = base[key];
    const primary = light[key];
    const states = {
      accent, primary,
      primary_hover: mix(primary, 0x000000, mixRatio.shade),
      tint: mix(base.surface, accent, mixRatio.tint),
      highlight: mix(base.surface, accent, mixRatio.highlight),
    };
    requireContrast(0xffffff, primary, key);
    requireContrast(0xffffff, states.primary_hover, key);
    for (const paper of [base.surface, base.bg, base.nav, base.hover, states.tint]) {
      requireContrast(accent, paper, key);
    }
    // A hovered selected button uses accent ink on the search highlight color.
    requireContrast(accent, states.highlight, key + " on --highlight-strength");
    requireContrast(base.text, states.highlight, key);
    // Hovering the selected calendar day keeps the run count visible.
    for (const role of ["bad", "muted"] as const) {
      requireContrast(base[role], states.highlight, role + " calendar count on " + key);
    }
    // A badge is transparent. Its second layer of color must not wash out
    // the status text on a selected row or while the pointer crosses it.
    for (const role of ["muted", "subtle", "good", "bad", "warn", "violet", key] as const) {
      for (const paper of [base.surface, base.hover, states.tint]) {
        requireContrast(base[role], mix(paper, base[role], mixRatio.badge),
          role + " badge on " + key + " with --badge-strength");
      }
    }
    return states;
  });
  return { palette: collect(colors, key => base[key]), choices };
}

// CSS time is the x coordinate. Invert x before sampling y once at build time.
export function easing(points: number[]): number[] {
  if (points.length !== 4 || points.some(n => !Number.isFinite(n) || n < 0 || n > 1))
    throw new Error("Invalid cubic-bezier control points");
  const [x1, y1, x2, y2] = points;
  const cubic = (t: number, p: number, q: number) =>
    3 * t * (1 - t) * ((1 - t) * p + t * q) + t ** 3;
  return Array.from({ length: 65 }, (_, i) => {
    let lo = 0, hi = 1;
    for (let j = 0; j < 20; j++) {
      const t = (lo + hi) / 2;
      if (cubic(t, x1, x2) < i / 64) lo = t;
      else hi = t;
    }
    return Math.round(65535 * cubic((lo + hi) / 2, y1, y2));
  });
}

export function compile(css: string) {
  const rules = parse(css);
  const root = rules.get(":root")!;
  const shade = percentage(root, "primary-hover-shade");
  const badge = percentage(root, "badge-strength");
  const palette = (mode: string) => {
    const block = rules.get('[data-theme="' + mode + '"]')!;
    const tint = percentage(block, "tint-strength");
    const highlight = percentage(block, "highlight-strength");
    if (tint >= highlight) throw new Error("Expected --tint-strength < --highlight-strength in " + mode);
    const base = collect([...colors, ...accents], key => parseInt(read(block, key, /^#[\da-f]{6}$/i).slice(1), 16));
    return { base, mixRatio: { tint, highlight, shade, badge } };
  };
  const light = palette("light"), dark = palette("dark");
  const families = collect(fonts, key => read(root, key, /^"[\w .-]+"$/));
  const sizes = { ...dimensions(root), "badge-strength": badge };
  const times = collect(timings, key => parseInt(read(root, key, /^[1-9]\d{0,2}ms$/), 10));
  if (times["nav-travel-min-time"] > times["nav-travel-max-time"])
    throw new Error("Expected --nav-travel-min-time <= --nav-travel-max-time");
  const curve = read(root, "ease-out", /^cubic-bezier\([\d., ]+\)$/);
  const samples = easing(curve.slice(13, -1).split(",").map(s => s.trim() ? Number(s) : NaN));
  for (const block of rules.values()) {
    if (block.size) throw new Error("Unknown variable --" + block.keys().next().value);
  }
  return { families, sizes, times, samples,
    themes: [light, dark].map(mode => appearance(mode.base, light.base, mode.mixRatio)) };
}
