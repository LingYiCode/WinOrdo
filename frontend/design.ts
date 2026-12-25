/** Convert the supported CSS variables into native typography, colors and motion.
 * Reject unsupported declarations so a misspelled unit never changes a layout silently.
 */
export const accents = ["azure", "iris", "lagoon", "berry"] as const;
const colors = [
  "bg", "surface", "nav", "text", "muted", "subtle", "line", "hover",
  "good", "warn", "bad", "violet",
] as const;
const fonts = ["font-ui", "font-cjk", "font-mono"] as const;
const pixels = [
  "body", "caption", "heading", "stat", "leading", "row-height", "row-dense",
  "reading-step", "radius-panel", "radius-control", "slide-distance",
] as const;
const timings = [
  "hover-time", "reveal-time", "settings-time", "selection-time", "page-time",
  "branch-time", "guide-time",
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
function appearance(base: Palette, light: Palette, dark: boolean) {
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
      primary_hover: mix(primary, 0x000000, 0.13),
      tint: mix(base.surface, accent, dark ? 0.15 : 0.09),
      highlight: mix(base.surface, accent, dark ? 0.24 : 0.16),
    };
    requireContrast(0xffffff, primary, key);
    requireContrast(0xffffff, states.primary_hover, key);
    for (const paper of [base.surface, base.bg, base.nav, base.hover, states.tint]) {
      requireContrast(accent, paper, key);
    }
    requireContrast(base.text, states.highlight, key);
    requireContrast(base.muted, states.tint, key);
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
  const palette = (mode: string) => {
    const block = rules.get('[data-theme="' + mode + '"]')!;
    return collect([...colors, ...accents], key => parseInt(read(block, key, /^#[\da-f]{6}$/i).slice(1), 16));
  };
  const light = palette("light"), dark = palette("dark");
  const families = collect(fonts, key => read(root, key, /^"[\w .-]+"$/));
  const sizes = collect(pixels, key => parseFloat(read(root, key, /^[1-9]\d?(?:\.\d+)?px$/)));
  const times = collect(timings, key => parseInt(read(root, key, /^[1-9]\d{0,2}ms$/), 10));
  const curve = read(root, "ease-out", /^cubic-bezier\([\d., ]+\)$/);
  const samples = easing(curve.slice(13, -1).split(",").map(s => s.trim() ? Number(s) : NaN));
  for (const block of rules.values()) {
    if (block.size) throw new Error("Unknown variable --" + block.keys().next().value);
  }
  if (sizes["row-dense"] < sizes.body + sizes.caption + 2 * sizes.leading + 2 ||
      sizes["row-height"] <= sizes["row-dense"]) throw new Error("Invalid row spacing");
  if (sizes.caption >= sizes.body || sizes.body >= sizes.heading || sizes.heading >= sizes.stat)
    throw new Error("Invalid typography scale");
  return { families, sizes, times, samples,
    themes: [appearance(light, light, false), appearance(dark, light, true)] };
}
