// Release signing. Installed copies only accept an update whose SHA256SUMS.txt carries a valid
// signature from the key pinned in src/updater.rs, so run this for every release.
//
//   node scripts/sign_release.mjs            hash target/dist/*Setup*.exe, write SHA256SUMS.txt + .sig
//   node scripts/sign_release.mjs --keygen   create a key pair (first time or rotation only)
//
// The private key stays outside the repository (FEROX_RELEASE_KEY, default ~/.ferox/release-ed25519.pem).
// Back it up offline: without it, installed copies can never auto-update again.
import { createHash, createPrivateKey, createPublicKey, generateKeyPairSync, sign, verify } from "node:crypto";
import { existsSync, mkdirSync, readdirSync, readFileSync, writeFileSync } from "node:fs";
import { homedir } from "node:os";
import { dirname, join, resolve } from "node:path";
import { fileURLToPath } from "node:url";

const root = resolve(dirname(fileURLToPath(import.meta.url)), "..");
const keyPath = process.env.FEROX_RELEASE_KEY || join(homedir(), ".ferox", "release-ed25519.pem");
const publicHex = (privateKey) =>
  createPublicKey(privateKey).export({ type: "spki", format: "der" }).subarray(-32).toString("hex");
const fail = (message) => {
  console.error(message);
  process.exit(1);
};

if (process.argv.includes("--keygen")) {
  if (existsSync(keyPath)) fail(`Refusing to overwrite the existing key: ${keyPath}`);
  const { privateKey } = generateKeyPairSync("ed25519");
  mkdirSync(dirname(keyPath), { recursive: true });
  writeFileSync(keyPath, privateKey.export({ type: "pkcs8", format: "pem" }), { mode: 0o600, flag: "wx" });
  console.log(`Private key: ${keyPath} (back it up offline, never commit it)`);
  console.log(`Public key for RELEASE_ED25519_PUBKEY_HEX in src/updater.rs:\n${publicHex(privateKey)}`);
  process.exit(0);
}

if (!existsSync(keyPath)) fail(`Release key not found: ${keyPath}`);
const privateKey = createPrivateKey(readFileSync(keyPath));
const pinned = /RELEASE_ED25519_PUBKEY_HEX: &str =\s*"([0-9a-f]{64})"/.exec(
  readFileSync(join(root, "src/updater.rs"), "utf8"),
)?.[1];
if (publicHex(privateKey) !== pinned) fail("This key does not match the one pinned in src/updater.rs");

const version = /^version = "(.+?)"/m.exec(readFileSync(join(root, "Cargo.toml"), "utf8"))[1];
const dist = join(root, "target", "dist");
const installers = existsSync(dist)
  ? readdirSync(dist).filter((n) => /setup.*\.exe$/i.test(n) && n.includes(`-${version}-`))
  : [];
if (installers.length !== 1) fail(`Expected one ${version} installer in ${dist}, found ${installers.length}`);

const sums = Buffer.from(
  installers
    .map((n) => `${createHash("sha256").update(readFileSync(join(dist, n))).digest("hex")}  ${n}\n`)
    .join(""),
);
const signature = sign(null, sums, privateKey);
if (!verify(null, sums, createPublicKey(privateKey), signature)) fail("Self-check of the signature failed");
writeFileSync(join(dist, "SHA256SUMS.txt"), sums);
writeFileSync(join(dist, "SHA256SUMS.txt.sig"), signature.toString("hex") + "\n");
console.log(`Signed ${installers[0]}. Upload the installer, SHA256SUMS.txt and SHA256SUMS.txt.sig together.`);
