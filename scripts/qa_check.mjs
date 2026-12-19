import fs from "node:fs";
import path from "node:path";
import vm from "node:vm";
import { execFileSync } from "node:child_process";

const ROOT = process.cwd();
const UI_DIR = path.join(ROOT, "ui");
const SCRIPTS_DIR = path.join(ROOT, "src", "scripts");

const failures = [];
const passed = [];

function ok(name, detail = "") {
  passed.push({ name, detail });
}

function fail(name, errors) {
  failures.push({ name, errors: Array.isArray(errors) ? errors : [errors] });
}

function readUtf8(relPath) {
  return fs.readFileSync(path.join(ROOT, relPath), "utf8");
}

function listFiles(dir, extFilter) {
  if (!fs.existsSync(dir)) return [];
  return fs
    .readdirSync(dir)
    .filter((f) => !extFilter || extFilter.some((ext) => f.endsWith(ext)))
    .sort();
}

// 1. CSS Custom Properties Audit
function checkCssVariables() {
  const styles = readUtf8("ui/styles.css");
  const defined = new Set();

  for (const m of styles.matchAll(/(--[A-Za-z0-9_-]+)\s*:/g)) {
    defined.add(m[1]);
  }
  for (const f of listFiles(UI_DIR, [".js", ".html"])) {
    const src = readUtf8(path.join("ui", f));
    for (const m of src.matchAll(/setProperty\(\s*['"](--[A-Za-z0-9_-]+)['"]/g)) {
      defined.add(m[1]);
    }
  }

  function extractVarCalls(text) {
    const calls = [];
    let idx = 0;
    while ((idx = text.indexOf("var(", idx)) !== -1) {
      let depth = 1;
      let i = idx + 4;
      while (i < text.length && depth > 0) {
        if (text[i] === "(") depth++;
        else if (text[i] === ")") depth--;
        i++;
      }
      if (depth === 0) {
        calls.push({ expr: text.slice(idx, i), offset: idx });
      }
      idx += 4;
    }
    return calls;
  }

  function splitTopLevelComma(inner) {
    let depth = 0;
    for (let i = 0; i < inner.length; i++) {
      if (inner[i] === "(") depth++;
      else if (inner[i] === ")") depth--;
      else if (inner[i] === "," && depth === 0) {
        return [inner.slice(0, i).trim(), inner.slice(i + 1).trim()];
      }
    }
    return [inner.trim(), null];
  }

  function resolvesCleanly(varCallExpr) {
    const inner = varCallExpr.slice(4, -1);
    const [varName, fallback] = splitTopLevelComma(inner);
    if (!varName.startsWith("--") || varName.includes("${")) return true;
    if (defined.has(varName)) return true;
    if (fallback === null || fallback === "") return false;
    if (fallback.startsWith("var(") && fallback.endsWith(")")) {
      return resolvesCleanly(fallback);
    }
    // Literal fallback (e.g. #fff or 1px) exists
    return true;
  }

  const bad = [];
  const targets = ["ui/styles.css", ...listFiles(UI_DIR, [".js", ".html"]).map((f) => `ui/${f}`)];
  for (const rel of targets) {
    const text = readUtf8(rel);
    for (const { expr, offset } of extractVarCalls(text)) {
      if (!resolvesCleanly(expr)) {
        const line = text.slice(0, offset).split("\n").length;
        bad.push(`${rel}:${line} undefined CSS variable in ${expr}`);
      }
    }
  }

  if (bad.length > 0) fail("CSS Custom Properties Audit", bad);
  else ok("CSS Custom Properties Audit", `${defined.size} variables verified`);
}

// 2. HTML [hidden] Attribute Protection Audit
function checkHiddenRule() {
  const styles = readUtf8("ui/styles.css");
  const hasRule = /\[hidden\]\s*\{[^}]*display\s*:\s*none\s*!important\s*;?/is.test(styles);
  if (!hasRule) {
    fail("HTML [hidden] Protection Audit", "ui/styles.css must define `[hidden] { display: none !important; }`");
  } else {
    ok("HTML [hidden] Protection Audit");
  }
}

// 3. UI Asset Embedding Completeness
function checkUiAssetsEmbedding() {
  const uiAssetsRs = readUtf8("src/ui_assets.rs");
  const embedded = new Set();
  for (const m of uiAssetsRs.matchAll(/\(\s*"([^"]+)"\s*,\s*include_str!\(\s*"\.\.\/ui\/([^"]+)"\s*\)\s*\)/g)) {
    if (m[1] === m[2]) embedded.add(m[1]);
  }
  const actual = listFiles(UI_DIR, [".html", ".js", ".css"]);
  const missing = actual.filter((f) => !embedded.has(f));
  if (missing.length > 0) {
    fail("UI Asset Embedding Audit", missing.map((f) => `ui/${f} is missing from UI_FILES in src/ui_assets.rs`));
  } else {
    ok("UI Asset Embedding Audit", `${actual.length} ui assets embedded`);
  }
}

// 4. JS Syntax & CI Bundle Integrity
function checkJsAndBundles() {
  const jsRelPaths = [
    ...listFiles(SCRIPTS_DIR, [".js"]).map((f) => path.join("src", "scripts", f)),
    ...listFiles(UI_DIR, [".js"]).map((f) => path.join("ui", f)),
  ];
  const errors = [];
  for (const rel of jsRelPaths) {
    try {
      execFileSync("node", ["--check", path.join(ROOT, rel)], { stdio: "pipe" });
    } catch (err) {
      errors.push(`${rel}: ${err.stderr?.toString().trim() || err.message}`);
    }
  }

  const bundles = [
    ["shell", ["ui/shared.js", "ui/shell.js", "ui/shell_sidebar.js"]],
    ["popup", ["ui/shared.js", "ui/popup_panels.js", "ui/popup.js"]],
    ["pages", ["ui/shared.js", "ui/pages.js", "ui/pages_passwords.js", "ui/pages_settings.js"]],
  ];
  for (const [name, files] of bundles) {
    try {
      const code = files.map((f) => readUtf8(f)).join("\n;\n");
      new vm.Script(code, { filename: name });
    } catch (err) {
      errors.push(`bundle(${name}): ${err.message}`);
    }
  }

  if (errors.length > 0) fail("JS Syntax & Bundle Check", errors);
  else ok("JS Syntax & Bundle Check", `${jsRelPaths.length} scripts + ${bundles.length} bundles`);
}

// 5. i18n Key Parity Audit
function checkI18nParity() {
  const shared = readUtf8("ui/shared.js");

  function extractLangBlock(lang) {
    const startRe = new RegExp(`\\b${lang}\\s*:\\s*\\{`);
    const match = startRe.exec(shared);
    if (!match) return null;
    let i = match.index + match[0].length;
    let depth = 1;
    let inStr = null;
    while (i < shared.length && depth > 0) {
      const ch = shared[i];
      if (inStr) {
        if (ch === "\\") { i += 2; continue; }
        if (ch === inStr) inStr = null;
      } else {
        if (ch === '"' || ch === "'" || ch === "`") inStr = ch;
        else if (ch === "{") depth++;
        else if (ch === "}") depth--;
      }
      i++;
    }
    return shared.slice(match.index + match[0].length, i - 1);
  }

  function extractKeys(block) {
    const keys = new Set();
    if (!block) return keys;
    for (const line of block.split("\n")) {
      const m = /^\s*([A-Za-z0-9_]+)\s*:/.exec(line);
      if (m) keys.add(m[1]);
    }
    return keys;
  }

  const viKeys = extractKeys(extractLangBlock("vi"));
  const enKeys = extractKeys(extractLangBlock("en"));
  const errors = [];

  for (const k of viKeys) {
    if (!enKeys.has(k)) errors.push(`i18n key "${k}" exists in vi but missing in en (ui/shared.js)`);
  }
  for (const k of enKeys) {
    if (!viKeys.has(k)) errors.push(`i18n key "${k}" exists in en but missing in vi (ui/shared.js)`);
  }

  for (const f of listFiles(UI_DIR, [".js"])) {
    const rel = `ui/${f}`;
    const src = readUtf8(rel);
    const patterns = [
      /\bt\(\s*["']([A-Za-z0-9_]+)["']\s*(?:,|\))/g,
      /\bFEROX_T\(\s*[^,)]+,\s*["']([A-Za-z0-9_]+)["']\s*(?:,|\))/g,
    ];
    for (const re of patterns) {
      for (const m of src.matchAll(re)) {
        const key = m[1];
        if (!viKeys.has(key) || !enKeys.has(key)) {
          const line = src.slice(0, m.index).split("\n").length;
          errors.push(`${rel}:${line} uses unknown i18n key "${key}"`);
        }
      }
    }
  }

  if (errors.length > 0) fail("i18n Key Parity Audit", errors);
  else ok("i18n Key Parity Audit", `${viKeys.size} vi / ${enKeys.size} en keys matched`);
}

// 6. IPC Command & HostEvent Parity Audit
function checkIpcParity() {
  const ipcRs = readUtf8("src/ipc.rs");

  function extractEnumVariants(enumName) {
    const re = new RegExp(`pub enum ${enumName}\\s*\\{`);
    const m = re.exec(ipcRs);
    if (!m) return new Set();
    let i = m.index + m[0].length;
    let depth = 1;
    while (i < ipcRs.length && depth > 0) {
      if (ipcRs[i] === "{") depth++;
      else if (ipcRs[i] === "}") depth--;
      i++;
    }
    const body = ipcRs.slice(m.index + m[0].length, i - 1);
    const variants = new Set();
    let innerDepth = 0;
    for (const rawLine of body.split("\n")) {
      const line = rawLine.replace(/\/\/.*$/, "").trim();
      if (!line) continue;
      if (innerDepth === 0 && !line.startsWith("#[")) {
        const vmMatch = /^([A-Z][A-Za-z0-9_]*)/.exec(line);
        if (vmMatch) variants.add(vmMatch[1]);
      }
      for (const ch of line) {
        if (ch === "{") innerDepth++;
        else if (ch === "}") innerDepth = Math.max(0, innerDepth - 1);
      }
    }
    return variants;
  }

  const uiCmds = extractEnumVariants("UiCommand");
  const hostEvents = extractEnumVariants("HostEvent");
  const errors = [];

  for (const f of listFiles(UI_DIR, [".js"])) {
    const rel = `ui/${f}`;
    const src = readUtf8(rel);
    for (const m of src.matchAll(/\bsend\(\s*["']([A-Z][A-Za-z0-9_]*)["']/g)) {
      if (!uiCmds.has(m[1])) {
        const line = src.slice(0, m.index).split("\n").length;
        errors.push(`${rel}:${line} calls send("${m[1]}") which is not in UiCommand`);
      }
    }
    for (const m of src.matchAll(/\bmsg\.type\s*===?\s*["']([A-Z][A-Za-z0-9_]*)["']/g)) {
      if (!hostEvents.has(m[1])) {
        const line = src.slice(0, m.index).split("\n").length;
        errors.push(`${rel}:${line} checks msg.type === "${m[1]}" which is not in HostEvent`);
      }
    }
  }

  if (errors.length > 0) fail("IPC Command & HostEvent Audit", errors);
  else ok("IPC Command & HostEvent Audit", `${uiCmds.size} UiCommand / ${hostEvents.size} HostEvent`);
}

// 7. Shell DOM ID Audit
function checkShellDomIds() {
  const html = readUtf8("ui/shell.html");
  const shellJs = readUtf8("ui/shell.js");
  const htmlIds = new Set([...html.matchAll(/\bid=["']([^"']+)["']/g)].map((m) => m[1]));
  const errors = [];

  for (const m of shellJs.matchAll(/\bel\(\s*["']([^"']+)["']\s*\)/g)) {
    if (!htmlIds.has(m[1])) {
      const line = shellJs.slice(0, m.index).split("\n").length;
      errors.push(`ui/shell.js:${line} references el("${m[1]}") missing from ui/shell.html`);
    }
  }

  if (errors.length > 0) fail("Shell DOM ID Audit", errors);
  else ok("Shell DOM ID Audit", `${htmlIds.size} IDs in shell.html`);
}

checkCssVariables();
checkHiddenRule();
checkUiAssetsEmbedding();
checkJsAndBundles();
checkI18nParity();
checkIpcParity();
checkShellDomIds();

for (const item of passed) {
  console.log(`[PASS] ${item.name}${item.detail ? ` (${item.detail})` : ""}`);
}
if (failures.length > 0) {
  console.error("");
  for (const item of failures) {
    console.error(`[FAIL] ${item.name}:`);
    for (const err of item.errors) {
      console.error(`  - ${err}`);
    }
  }
  process.exit(1);
}
console.log(`\nAll ${passed.length} Ferox QA static checks passed.`);
