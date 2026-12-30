// Starts headless Chrome on a temporary profile. When the script exits, for any reason,
// Chrome is stopped and the profile removed. Without --user-data-dir Chrome leaves
// scoped_dir* folders under ~/.config and ~/.cache, hundreds of MB each.
// CHROME (default google-chrome) and CHROME_FLAGS (extra flags, space-separated) choose
// the browser.
import { spawn } from "node:child_process";
import { mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import path from "node:path";

export function startChrome(args) {
  const profile = mkdtempSync(path.join(tmpdir(), "chrome-"));
  const flags = (process.env.CHROME_FLAGS ?? "").split(" ").filter(Boolean);
  // Its own process group, so the renderer and GPU processes can be stopped with it.
  const chrome = spawn(process.env.CHROME ?? "google-chrome", [
    "--headless=new", "--no-sandbox", `--user-data-dir=${profile}`,
    // A new profile must not stop to ask for the desktop keyring or run first-run setup.
    "--password-store=basic", "--use-mock-keychain", "--no-first-run", "--no-default-browser-check",
    ...args, ...flags, "about:blank",
  ], { stdio: "ignore", detached: true });
  const stop = () => {
    if (!chrome.pid) return;
    try {
      process.kill(-chrome.pid, "SIGKILL");
    } catch {} // already gone
  };
  process.on("exit", () => {
    stop();
    // Retries cover a process that is still writing as it dies.
    rmSync(profile, { recursive: true, force: true, maxRetries: 10, retryDelay: 100 });
  });
  // A detached child does not get the terminal's Ctrl-C, and a signal skips "exit".
  for (const [signal, code] of [["SIGHUP", 129], ["SIGINT", 130], ["SIGTERM", 143]]) {
    process.on(signal, () => process.exit(code));
  }
  return { stop };
}
