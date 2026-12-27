import { open, rename, rm } from "node:fs/promises";
import { setTimeout as delay } from "node:timers/promises";

// A Windows reader may briefly prevent replacing the last good module.
// Keep it in place and retry only the final atomic rename.
export async function publish(temporary, target, contents, {
  platform = process.platform, replace = rename, wait = delay,
} = {}) {
  // An exclusive open must succeed before we own anything to clean up.
  const file = await open(temporary, "wx");
  try {
    await file.writeFile(contents).finally(() => file.close());
    for (let retry = 0; ; retry++) {
      try {
        await replace(temporary, target);
        return;
      } catch (error) {
        if (platform !== "win32" || retry >= 5 ||
            !["EPERM", "EBUSY", "EACCES"].includes(error.code)) throw error;
        await wait(10 * 2 ** retry);
      }
    }
  } catch (error) {
    await rm(temporary, { force: true });
    throw error;
  }
}
