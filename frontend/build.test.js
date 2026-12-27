import assert from "node:assert/strict";
import { spawn, spawnSync } from "node:child_process";
import { once } from "node:events";
import {
  copyFileSync, existsSync, mkdtempSync, readFileSync, renameSync, rmSync, statSync,
  utimesSync, writeFileSync,
} from "node:fs";
import { tmpdir } from "node:os";
import { join } from "node:path";
import { test } from "node:test";
import { setTimeout as delay } from "node:timers/promises";
import { publish } from "./publish.js";

function fixture(t) {
  const cwd = mkdtempSync(join(tmpdir(), "winordo styles-"));
  t.after(() => rmSync(cwd, { recursive: true, force: true, maxRetries: 3 }));
  for (const file of ["package.json", "build.js", "publish.js", "watch.js", "design.ts", "theme.css"])
    copyFileSync(new URL(file, import.meta.url), join(cwd, file));
  const target = join(cwd, "generated.rs");
  const source = join(cwd, "theme.css");
  const css = readFileSync(source, "utf8");
  const output = () => readFileSync(target, "utf8");
  const build = (...args) => spawnSync(process.execPath, ["build.js", ...args], { cwd, encoding: "utf8" });
  return { cwd, source, target, css, output, build };
}

test("Windows file locks delay publication without disturbing the last good module", async t => {
  const { target, output } = fixture(t);
  const temporary = target + ".tmp";
  writeFileSync(target, "old");
  const locks = ["EPERM", "EBUSY", "EACCES"];
  const waits = [];
  await publish(temporary, target, "new", {
    platform: "win32",
    wait: ms => waits.push(ms),
    replace(from, to) {
      assert.equal(output(), "old");
      assert.equal(readFileSync(from, "utf8"), "new");
      if (locks.length) throw Object.assign(new Error("locked"), { code: locks.shift() });
      renameSync(from, to);
    },
  });
  assert.deepEqual(waits, [10, 20, 40]);
  assert.equal(output(), "new");
  assert.ok(!existsSync(temporary));
});

test("publication bounds Windows retries, propagates other errors and cleans only its own file", async t => {
  const { target, output } = fixture(t);
  const temporary = target + ".tmp";
  writeFileSync(target, "old");
  for (const [platform, code, limit] of [["win32", "EPERM", 6], ["win32", "EINVAL", 1], ["linux", "EPERM", 1]]) {
    const failure = Object.assign(new Error(code), { code });
    let attempts = 0;
    await assert.rejects(publish(temporary, target, "new", {
      platform,
      wait: () => {},
      replace() {
        assert.ok(++attempts <= limit);
        throw failure;
      },
    }), error => error === failure);
    assert.equal(attempts, limit);
    assert.equal(output(), "old");
    assert.ok(!existsSync(temporary));
  }
  writeFileSync(temporary, "another writer");
  await assert.rejects(publish(temporary, target, "new"), { code: "EEXIST" });
  assert.equal(readFileSync(temporary, "utf8"), "another writer");
  assert.equal(output(), "old");
});

test("checking missing or stale styles never creates or repairs the output", t => {
  const { target, build, output } = fixture(t);
  assert.equal(build("--check").status, 1);
  assert.ok(!existsSync(target));
  writeFileSync(target, "outdated");
  assert.match(build("--check").stderr, /Native styles are stale/);
  assert.equal(output(), "outdated");
});

test("equivalent CSS and CRLF preserve the generated module and its timestamp", t => {
  const { target, source, css, output, build } = fixture(t);
  assert.equal(build().status, 0);
  const crlf = output().replaceAll("\n", "\r\n");
  writeFileSync(target, crlf);
  utimesSync(target, 1000000000, 1000000000);
  const modified = statSync(target).mtimeMs;
  writeFileSync(source, css + "\n/* no visual change */");
  assert.equal(build().status, 0);
  assert.equal(build("--check").status, 0);
  assert.equal(output(), crlf);
  assert.equal(statSync(target).mtimeMs, modified);
});

test("watch keeps the last good module and reloads replaced CSS and TypeScript", async t => {
  const { cwd, source, target, css, output } = fixture(t);
  const watcher = spawn(process.execPath, ["watch.js"], { cwd, stdio: ["ignore", "ignore", "pipe"] });
  const closed = once(watcher, "close");
  let errors = "";
  watcher.stderr.on("data", data => { errors += data; });
  async function until(condition) {
    for (let i = 0; i < 200; i++) {
      assert.equal(watcher.exitCode, null, errors);
      if (condition()) return;
      await delay(50);
    }
    assert.fail("Watcher did not rebuild in time. " + errors);
  }
  function replace(file, text) {
    writeFileSync(file + ".tmp", text);
    renameSync(file + ".tmp", file);
  }
  try {
    await until(() => existsSync(target));
    const initial = output();
    replace(source, "invalid CSS");
    await until(() => errors.includes("Style build failed"));
    assert.equal(output(), initial);
    replace(source, css.replace(/--branch-time:\s*\d+ms;/, "--branch-time: 219ms;"));
    await until(() => output().includes("BRANCH_TIME: u64 = 219;"));
    copyFileSync(join(cwd, "design.ts"), join(cwd, "base.ts"));
    replace(join(cwd, "design.ts"), `
      import { compile as base } from "./base.ts";
      export const compile = (css: string) => base(css.replace("--branch-time: 219ms", "--branch-time: 220ms"));
    `);
    await until(() => output().includes("BRANCH_TIME: u64 = 220;"));
  } finally {
    watcher.kill();
    await closed;
  }
});
