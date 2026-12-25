// End-to-end checks against a real WebView2 engine, for behaviour unit tests cannot see.
// Needs Windows, network access and a debug build (`cargo build`); release builds ignore FEROX_SMOKE_*.
// Runs in a temporary profile, but close any other `--dev` window first.
import { execFileSync, spawn } from "node:child_process";
import { existsSync, mkdtempSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const PORT = 9377;
const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const exe = join(root, "target", "debug", "ferox-browser.exe");
const dataDir = mkdtempSync(join(tmpdir(), "ferox-smoke-"));
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
const powershell = (script) =>
  execFileSync("powershell.exe", ["-NoProfile", "-Command", script], { encoding: "utf8" }).trim();

async function waitFor(what, seconds, probe) {
  const end = Date.now() + seconds * 1000;
  let last;
  while (Date.now() < end) {
    try {
      const value = await probe();
      if (value) return value;
    } catch (err) {
      last = err;
    }
    await sleep(500);
  }
  throw new Error(`Timed out waiting for ${what}${last ? `: ${last.message}` : ""}`);
}

const targets = async () => (await fetch(`http://127.0.0.1:${PORT}/json`)).json();
const findTarget = async (type, text) =>
  (await targets()).find((t) => t.type === type && t.url.includes(text));

async function evaluate(target, expression) {
  const ws = new WebSocket(target.webSocketDebuggerUrl);
  try {
    return await new Promise((ok, fail) => {
      setTimeout(() => fail(new Error("evaluate timed out")), 20000).unref();
      ws.onerror = () => fail(new Error("devtools socket error"));
      ws.onopen = () =>
        ws.send(
          JSON.stringify({
            id: 1,
            method: "Runtime.evaluate",
            params: { expression, awaitPromise: true, returnByValue: true },
          }),
        );
      ws.onmessage = (e) => {
        const { id, result } = JSON.parse(e.data);
        if (id !== 1) return;
        if (result.exceptionDetails) fail(new Error(JSON.stringify(result.exceptionDetails)));
        else ok(result.result.value);
      };
    });
  } finally {
    ws.close();
  }
}

// The engine process of this run only, recognised by its temporary profile folder.
const enginePids = () => {
  const out = powershell(
    `Get-CimInstance Win32_Process -Filter "Name='msedgewebview2.exe'" | ` +
      `Where-Object { $_.CommandLine -like '*${dataDir}*' -and $_.CommandLine -notlike '*--type=*' } | ` +
      `ForEach-Object { "$($_.ProcessId) $($_.ParentProcessId)" }`,
  );
  return out ? out.split(/\r?\n/).map((l) => l.split(" ").map(Number)) : [];
};
const stop = (pid) => {
  try {
    process.kill(pid);
  } catch {
    // Already gone.
  }
};

const AD = "https://pagead2.googlesyndication.com/pagead/js/adsbygoogle.js";
const loads = (url) => `fetch(${JSON.stringify(url)} + "?n=" + Math.random()).then((r) => r.ok, () => false)`;
let failed = 0;
const check = (name, ok, detail = "") => {
  if (!ok) failed += 1;
  console.log(`[${ok ? "PASS" : "FAIL"}] ${name}${detail ? ` (${detail})` : ""}`);
};

if (!existsSync(exe)) throw new Error("Run `cargo build` first");
const env = { ...process.env, FEROX_SMOKE_DIR: dataDir, FEROX_SMOKE_PORT: String(PORT) };
const app = spawn(exe, ["--dev", "https://example.com/"], { env, stdio: "ignore" });
try {
  const page = await waitFor("first tab", 45, () => findTarget("page", "example.com"));
  const ready = Date.now();
  await waitFor("page load", 15, () => evaluate(page, "document.readyState === 'complete'"));

  check("Normal requests load", await evaluate(page, loads("https://cdn.jsdelivr.net/npm/jquery@3.7.1/package.json")));
  check("Ad blocked in page", !(await evaluate(page, loads(AD))));
  check(
    "Ad blocked in shared worker",
    (await evaluate(
      page,
      `new Promise((done) => {
        const src = 'onconnect = (e) => { ' + ${JSON.stringify(loads(AD))} + '.then((v) => e.ports[0].postMessage(v)); }';
        const w = new SharedWorker(URL.createObjectURL(new Blob([src])));
        w.port.onmessage = (e) => done(e.data);
        setTimeout(() => done("timeout"), 10000);
      })`,
    )) === false,
  );
  await evaluate(
    page,
    `new Promise((done) => {
      const f = document.createElement("iframe");
      f.src = "https://www.openstreetmap.org/export/embed.html?bbox=105.8,21.0,105.9,21.1";
      f.onload = done;
      document.body.append(f);
    }).then(() => true)`,
  );
  const frame = await waitFor("cross-origin iframe", 15, () => findTarget("iframe", "openstreetmap.org"));
  check("Frame's own resources load", await evaluate(frame, "location.host === 'www.openstreetmap.org' && document.styleSheets.length > 0"));
  check("Ad blocked in cross-origin iframe", !(await evaluate(frame, loads(AD))));

  const drm = `navigator.requestMediaKeySystemAccess("com.widevine.alpha", [{ initDataTypes: ["cenc"],
    videoCapabilities: [{ contentType: 'video/mp4; codecs="avc1.42E01E"' }] }]).then(() => true, () => false)`;
  check("Widevine DRM available", await waitFor("Widevine", 40, () => evaluate(page, drm)).catch(() => false));

  // Ferox asks before restarting when the engine dies within 20 s of launch.
  await sleep(Math.max(0, 22000 - (Date.now() - ready)));
  const [[enginePid, hostPid]] = enginePids();
  stop(enginePid);
  const revived = await waitFor("restart after engine crash", 40, async () => {
    const [entry] = enginePids();
    return entry && entry[1] !== hostPid && (await findTarget("page", "example.com"));
  }).catch(() => null);
  check("Restarts and reopens tabs after an engine crash", Boolean(revived));
} catch (err) {
  check("Smoke test completed", false, err.message);
} finally {
  const pids = new Set([app.pid, ...enginePids().map(([, host]) => host)]);
  pids.forEach(stop);
  await sleep(2500);
  try {
    // The vault of the throwaway profile left a key in the TPM.
    const { DatabaseSync } = await import("node:sqlite");
    const db = new DatabaseSync(join(dataDir, "ferox.db"));
    const row = db.prepare("SELECT value FROM settings WHERE key = 'vault_dek_v1'").get();
    db.close();
    const key = row && JSON.parse(row.value).tpm_key_name;
    if (key) execFileSync("certutil", ["-user", "-csp", "Microsoft Platform Crypto Provider", "-delkey", key], { stdio: "ignore" });
  } catch (err) {
    console.log(`Note: TPM key cleanup skipped (${err.message})`);
  }
  rmSync(dataDir, { recursive: true, force: true, maxRetries: 10, retryDelay: 500 });
}
console.log(failed ? `\n${failed} smoke check(s) failed.` : "\nAll smoke checks passed.");
process.exit(failed ? 1 : 0);
