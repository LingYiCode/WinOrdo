import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { accents, compile, contrast, easing } from "./design.ts";

const css = readFileSync(new URL("theme.css", import.meta.url), "utf8");

// Override shared and light properties without depending on CSS block order.
function withValues(values) {
  const pending = new Set(Object.keys(values));
  const result = css.replace(/(?::root|\[data-theme="light"\])\s*\{[^{}]*\}/g, block =>
    block.replace(/(--([a-z-]+)\s*:\s*)[^;}]+/g, (original, prefix, key) =>
      pending.delete(key) ? prefix + values[key] : original));
  assert.deepEqual([...pending], [], "Missing CSS properties");
  return result;
}

const textMetrics = {
  body: "14px", caption: "12px", annotation: "11px", leading: "7px",
  "row-height": "56px", "row-dense": "46px", "single-row-height": "44px",
  "single-row-dense": "36px", "single-row-font-size": "13px", "pill-height": "23px",
};

test("all accent choices retain readable selected text in both themes", () => {
  assert.equal(contrast(0, 0xffffff), 21);
  for (const { choices, palette } of compile(css).themes) {
    for (const name of accents) {
      const { primary, primary_hover, tint, highlight, accent } = choices[name];
      assert.ok(contrast(0xffffff, primary) >= 4.5);
      assert.ok(contrast(0xffffff, primary_hover) >= 4.5);
      assert.ok(contrast(accent, tint) >= 4.5);
      assert.ok(contrast(accent, highlight) >= 4.5);
      assert.ok(contrast(palette.text, highlight) >= 4.5);
      assert.ok(contrast(palette.muted, tint) >= 4.5);
    }
  }
});

test("calendar run counts remain readable when hovering the selected day", () => {
  for (const { palette, choices } of compile(css).themes) {
    for (const { highlight } of Object.values(choices)) {
      assert.ok(contrast(palette.bad, highlight) >= 4.5);
      assert.ok(contrast(palette.muted, highlight) >= 4.5);
    }
  }
  const previous = css.replace(/(\[data-theme="dark"\][^}]*--bad:\s*)#[\da-f]+/i, "$1#ff92a4");
  assert.throws(() => compile(previous), /bad calendar count on lagoon/);
});

test("status labels stay legible on tinted rows in all color schemes", () => {
  const { sizes, themes } = compile(css);
  for (const { palette, choices } of themes) {
    for (const { tint } of Object.values(choices)) {
      for (const key of ["muted", "subtle", "good", "bad", "warn", "violet"]) {
        assert.ok(contrast(palette[key], tint) >= 4.5);
      }
    }
  }
  assert.ok(sizes["badge-strength"] > 0);
  assert.throws(() => compile(withValues({ "badge-strength": "45%" })), /contrast.*badge/);
  assert.throws(() => compile(withValues({ "badge-strength": "5px" })), /Invalid --badge-strength/);
});

test("button and footer measurements fit both the icon and the label", () => {
  const controls = {
    ...textMetrics,
    "control-height": "35.5px", "button-icon-size": "24px", "control-font-size": "14px",
    "icon-button-width": "33px", "title-bar-height": "50px", "search-height": "34px",
    "nav-height": "53px", "nav-indicator-height": "3px",
  };
  const { sizes } = compile(withValues(controls));
  assert.equal(sizes["control-min-height"], 26);
  assert.equal(sizes["footer-height"], 36.5);
  const normal = compile(withValues({ ...controls, "control-font-size": "16px", "button-icon-size": "15px" }));
  assert.equal(normal.sizes["control-min-height"], 25);
  for (const [name, value, error] of [
    ["control-height", "20px", /control-height/],
    ["icon-button-width", "16px", /icon-button-width/],
    ["search-height", "28px", /search-height/],
    ["search-height", "56px", /title-bar-height/],
    ["title-bar-height", "35.5px", /title-bar-height/],
    ["body", "18px", /search-height/],
  ]) assert.throws(() => compile(withValues({ ...controls, [name]: value })), error);
});

test("fractional text fits the exact available height including borders", () => {
  const fractional = {
    ...textMetrics, leading: "6.4px", "row-dense": "46.5px", stat: "31.5px",
    "button-icon-size": "15px", "control-font-size": "12.3px", "control-height": "20.7px",
    "nav-icon-size": "18px", "nav-stacked-padding-x": "8px", "nav-indicator-width": "26px",
  };
  const { sizes } = compile(withValues(fractional));
  assert.equal(sizes["control-min-height"], 20.7);
  assert.equal(sizes["footer-height"], 33);
  assert.throws(() => compile(withValues({ ...fractional, "control-height": "20.69px" })), /control-height/);
});

test("compact lists and quick jump have room for labels and status pills", () => {
  assert.throws(() => compile(withValues({ "pill-height": "1px" })), /pill-height/);
  assert.throws(() => compile(withValues({ "pill-height": "23px", "pill-dot-size": "24px" })), /pill-height/);
  assert.throws(() => compile(withValues({
    ...textMetrics, "single-row-font-size": "9px", "single-row-dense": "16px",
  })), /single row/);
  assert.throws(() => compile(withValues({ "quick-row-height": "32px", "quick-leading": "12px" })), /quick-row-height/);
});

test("compact spacing and stacked navigation thresholds are validated per language", () => {
  const layout = {
    "nav-stacked-below": "760px", "nav-stacked-below-en": "875px",
    "compact-below": "970px", "compact-below-en": "1100px", "wide-from": "1150px",
    "page-gap": "20px", "page-short-gap": "12px", "page-padding-x": "24px",
    "page-compact-padding-x": "13.5px", "nav-travel-min-time": "120ms", "nav-travel-max-time": "120ms",
  };
  const { sizes, times } = compile(withValues(layout));
  assert.equal(sizes["nav-stacked-below"], 760);
  assert.equal(sizes["nav-stacked-below-en"], 875);
  assert.equal(sizes["compact-below-en"], 1100);
  assert.equal(sizes["page-compact-padding-x"], 13.5);
  assert.equal(times["nav-travel-min-time"], 120);
  for (const [name, value, error] of [
    ["nav-height", "1px", /nav-height/],
    ["nav-indicator-width", "99px", /nav-indicator-width/],
    ["nav-stacked-below", "1200px", /nav-stacked-below/],
    ["compact-below-en", "800px", /compact-below-en/],
    ["wide-from", "950px", /wide-from/],
    ["short-below", "700em", /short-below/],
    ["page-short-gap", "25px", /Compact spacing/],
    ["nav-travel-max-time", "90ms", /nav-travel-min-time/],
  ]) assert.throws(() => compile(withValues({ ...layout, [name]: value })), error);
});

test("theme blends are independent and preserve contrast on selected controls", () => {
  const [day, night] = compile(withValues({ "tint-strength": "5%", "highlight-strength": "10%" })).themes;
  const [changed, unchanged] = compile(withValues({
    "tint-strength": "7.5%", "highlight-strength": "13%",
  })).themes;
  assert.notEqual(changed.choices.azure.tint, day.choices.azure.tint);
  assert.notEqual(changed.choices.azure.highlight, day.choices.azure.highlight);
  assert.deepEqual(unchanged, night);
  const unshaded = compile(withValues({ "primary-hover-shade": "0%" })).themes;
  for (const mode of unshaded) {
    const { primary, primary_hover } = mode.choices.azure;
    assert.equal(primary_hover, primary);
  }
  assert.throws(() => compile(withValues({ "tint-strength": "101%" })), /Invalid --tint-strength/);
  assert.throws(() => compile(withValues({ "tint-strength": "25%", "highlight-strength": "25%" })), /tint-strength </);
  assert.throws(() => compile(withValues({ "highlight-strength": "100%" })), /contrast.*highlight-strength/);
});

test("accessibility and layout regressions stop native style generation", () => {
  assert.throws(() => compile(withValues({ text: "#ffffff", surface: "#ffffff" })), /contrast/);
  assert.throws(() => compile(withValues({ hover: "#111111", text: "#111111" })), /contrast/);
  assert.throws(() => compile(withValues({ "row-dense": "1px" })), /spacing/);
  assert.throws(() => compile(withValues({ caption: "1em" })), /Invalid/);
  assert.throws(() => compile(css.replace(":root {", ":root { --foo: 20;")), /Unknown/);
  assert.throws(() => compile(css.replace(":root {", ":root { --stat: 20px;")), /declaration/);
});

test("the page curve is continuous, bounded and tracks CSS time", () => {
  const { samples } = compile(css);
  assert.equal(samples[0], 0);
  assert.equal(samples.at(-1), 65535);
  assert.ok(samples.every((y, i) => !i || y >= samples[i - 1]));
  assert.ok(easing([0.22, 0.68, 0.24, 1])[32] > 0.8 * 65535);
  easing([0.2, 0.2, 0.7, 0.7]).forEach((v, i) =>
    assert.ok(Math.abs(v / 65535 - i / 64) < 0.00002));
  assert.throws(() => easing([0, 2, 0, 1]), /cubic-bezier/);
});

test("typography and interaction durations come from CSS in native units", () => {
  const { sizes, times } = compile(withValues({ "reading-step": "2.5px", "branch-time": "215ms" }));
  assert.equal(sizes["reading-step"], 2.5);
  assert.equal(times["branch-time"], 215);
  assert.throws(() => compile(withValues({ stat: "1px" })), /scale/);
  assert.throws(() => compile(withValues({ "guide-time": "0.3s" })), /Invalid/);
});
