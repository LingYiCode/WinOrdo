import { test } from "node:test";
import assert from "node:assert/strict";
import { readFileSync } from "node:fs";
import { accents, compile, contrast, easing } from "./design.ts";

const css = readFileSync(new URL("theme.css", import.meta.url), "utf8");

test("all accent choices retain readable selected text in both themes", () => {
  assert.equal(contrast(0, 0xffffff), 21);
  for (const { choices, palette } of compile(css).themes) {
    for (const name of accents) {
      const { primary, tint, highlight, accent } = choices[name];
      assert.ok(contrast(0xffffff, primary) >= 4.5);
      assert.ok(contrast(accent, tint) >= 4.5);
      assert.ok(contrast(palette.text, highlight) >= 4.5);
      assert.ok(contrast(palette.muted, tint) >= 4.5);
    }
  }
});

test("accessibility and layout regressions stop native style generation", () => {
  assert.throws(() => compile(css.replace(/--text: #\w+;/, "--text: #ffffff;")), /contrast/);
  assert.throws(() => compile(css.replace(/--hover: #\w+;/, "--hover: #111111;")), /contrast/);
  assert.throws(() => compile(css.replace(/--row-dense: \d+px;/, "--row-dense: 22px;")), /spacing/);
  assert.throws(() => compile(css.replace("px;", "em;")), /Invalid/);
  assert.throws(() => compile(css.replace(":root {", ":root { --foo: 20;")), /Unknown/);
  assert.throws(() => compile(css.replace(":root {", ":root { --stat: 20px;")), /declaration/);
});

test("the page curve is continuous, bounded and tracks CSS time", () => {
  const { samples } = compile(css);
  assert.equal(samples[0], 0);
  assert.equal(samples.at(-1), 65535);
  assert.ok(samples.every((y, i) => !i || y >= samples[i - 1]));
  assert.ok(samples[32] > 0.8 * 65535);
  easing([0.2, 0.2, 0.7, 0.7]).forEach((v, i) =>
    assert.ok(Math.abs(v / 65535 - i / 64) < 0.00002));
  assert.throws(() => easing([0, 2, 0, 1]), /cubic-bezier/);
});

test("typography and interaction durations come from CSS in native units", () => {
  const { sizes, times } = compile(css
    .replace(/--reading-step: [\d.]+px;/, "--reading-step: 2.5px;")
    .replace(/--branch-time: \d+ms;/, "--branch-time: 215ms;"));
  assert.equal(sizes["reading-step"], 2.5);
  assert.equal(times["branch-time"], 215);
  assert.throws(() => compile(css.replace(/--stat: \d+px;/, "--stat: 10px;")), /scale/);
  assert.throws(() => compile(css.replace(/--guide-time: \d+ms;/, "--guide-time: 0.3s;")), /Invalid/);
});
