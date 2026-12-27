import { spawnSync } from "node:child_process";
import { watchFile } from "node:fs";

function build() {
  // A fresh process reloads design.ts even after syntax errors or module edits.
  const child = spawnSync(process.execPath, ["build.js"], { cwd: import.meta.dirname, stdio: "inherit" });
  if (child.error) throw child.error;
  if (child.status !== 0) console.error("Style build failed. Waiting for the next edit.");
}

// Poll only the inputs. This also catches file replacements on Windows mounts in WSL.
let pending;
for (const file of ["theme.css", "design.ts", "build.js", "publish.js"]) {
  watchFile(new URL(file, import.meta.url), { interval: 250 }, () => {
    clearTimeout(pending);
    pending = setTimeout(build, 75);
  });
}
console.log("Watching native styles. Press Ctrl+C to stop.");
build();
