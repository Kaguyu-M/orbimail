// Creates the key that signs the publications: the private half goes straight into the secret
// UPDATE_SIGNING_KEY of the GitHub repository (through stdin: never on the disk, in an argument or
// on the screen), the public half into updater.rs. To run once, then commit updater.rs.
// Running it again changes the key: the versions already installed will refuse the next updates.
import { spawnSync } from "node:child_process";
import crypto from "node:crypto";
import fs from "node:fs";

const REPO = "Kaguyu-M/orbimail";
const rs = new URL("../src-tauri/src/updater.rs", import.meta.url);
const src = fs.readFileSync(rs, "utf8");
const line = /const SIGNING_KEY: &str = "([^"]*)"/;
const old = line.exec(src);
if (!old) throw new Error("SIGNING_KEY introuvable dans updater.rs");
if (old[1] && !process.argv.includes("--remplacer")) throw new Error("une clé existe déjà (--remplacer pour en changer)");

const { privateKey, publicKey } = crypto.generateKeyPairSync("ed25519");
const r = spawnSync("gh", ["secret", "set", "UPDATE_SIGNING_KEY", "-R", REPO], {
  input: privateKey.export({ format: "der", type: "pkcs8" }).toString("base64"),
  stdio: ["pipe", "inherit", "inherit"],
});
if (r.status !== 0) throw new Error("secret non enregistré : rien n'a été changé");
const pub = publicKey.export({ format: "der", type: "spki" }).subarray(-32).toString("base64");
fs.writeFileSync(rs, src.replace(line, `const SIGNING_KEY: &str = "${pub}"`));
console.log("clé publique écrite dans updater.rs :", pub);
