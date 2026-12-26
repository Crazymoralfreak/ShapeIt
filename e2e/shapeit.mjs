// Starts a portable copy of ShapeIt in `serve` mode, in English, with its
// own empty settings, and gives the address it prints.
import { spawn } from "node:child_process";
import { copyFileSync, cpSync, mkdirSync, mkdtempSync, rmSync, writeFileSync } from "node:fs";
import { tmpdir } from "node:os";
import { basename, join } from "node:path";

export const binary =
  process.env.SHAPEIT_BIN ||
  join(import.meta.dirname, "..", "target", "debug", process.platform === "win32" ? "shapeit.exe" : "shapeit");

export async function startServe() {
  const dir = mkdtempSync(join(tmpdir(), "shapeit-e2e-"));
  const exe = join(dir, basename(binary));
  copyFileSync(binary, exe);
  // The assets go next to the program, as in a portable archive.
  cpSync(join(import.meta.dirname, "..", "assets"), join(dir, "assets"), { recursive: true });
  writeFileSync(join(dir, "portable"), "");
  mkdirSync(join(dir, "data", "config"), { recursive: true });
  writeFileSync(join(dir, "data", "config", "settings.toml"), 'language = "en"\n');
  const child = spawn(exe, ["serve"], { cwd: dir, stdio: ["ignore", "pipe", "pipe"] });
  const url = await new Promise((resolve, reject) => {
    let out = "";
    const timer = setTimeout(() => reject(new Error(`serve gave no address:\n${out}`)), 90_000);
    const read = (chunk) => {
      out += chunk;
      const found = out.match(/http:\/\/127\.0\.0\.1:\d+\/\?s=[0-9a-f]+/);
      if (found) {
        clearTimeout(timer);
        resolve(found[0]);
      }
    };
    child.stdout.on("data", read);
    child.stderr.on("data", read);
    child.on("exit", (code) => reject(new Error(`serve exited with ${code}:\n${out}`)));
  });
  return {
    url,
    stop() {
      child.kill();
      try { rmSync(dir, { recursive: true, force: true }); } catch { /* still closing */ }
    },
  };
}
