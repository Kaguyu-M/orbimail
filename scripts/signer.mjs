// Signs the list of hashes of a publication (release.yml): writes <file>.sig, read by updater.rs.
// The private key comes from the environment; it must match the public key of the application.
import crypto from "node:crypto";
import fs from "node:fs";

const file = process.argv[2];
const built = /const SIGNING_KEY: &str = "([^"]*)"/.exec(fs.readFileSync(new URL("../src-tauri/src/updater.rs", import.meta.url), "utf8"))?.[1];
const secret = process.env.UPDATE_SIGNING_KEY?.trim();
if (!built && !secret) {
  console.log("::warning::publication non signée : aucune clé de signature n'est en place");
  process.exit(0);
}
if (!secret) {
  console.log("::error::secret UPDATE_SIGNING_KEY absent");
  process.exit(1);
}
const key = crypto.createPrivateKey({ key: Buffer.from(secret, "base64"), format: "der", type: "pkcs8" });
const pub = crypto.createPublicKey(key).export({ format: "der", type: "spki" }).subarray(-32).toString("base64");
if (pub !== built) {
  console.log(`::error::la clé publique de l'application (${built}) ne correspond pas au secret (${pub})`);
  process.exit(1);
}
fs.writeFileSync(`${file}.sig`, crypto.sign(null, fs.readFileSync(file), key).toString("base64") + "\n");
console.log("signé, clé publique :", pub);
