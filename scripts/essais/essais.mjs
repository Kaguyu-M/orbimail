// npm run essais                 code, serveurs de test, puis parcours dans l'application sous Windows
// npm run essais -- linux        parcours dans le vrai paquet .deb, sur les VM de .essais.json
// npm run essais -- tout         les deux
//   --sans-code                  passe les tests du code ; --garder : laisse le paquet installé sur les VM
// Résultats : essais-resultats/resume.md et une capture par étape. Rien ne touche l'Orbimail installé.
//
// .essais.json (non publié) : { "vms": [{ "nom": "Ubuntu", "hote": "compte@adresse" }] }
// Mot de passe des VM : variable ORBIMAIL_VM_PW, demandé sinon. Il n'est jamais écrit.
import { spawn, spawnSync } from "node:child_process";
import fs from "node:fs";
import net from "node:net";
import os from "node:os";
import path from "node:path";
import { fileURLToPath } from "node:url";
import { devtools, poll, webdriver } from "./pilote.mjs";
import { STEPS, THEMES } from "./parcours.mjs";

const ROOT = path.resolve(path.dirname(fileURLToPath(import.meta.url)), "../..");
const OUT = path.join(ROOT, "essais-resultats");
const DISTRO = "Debian";
const args = process.argv.slice(2);
const known = ["windows", "linux", "tout", "--sans-code", "--garder"];
const bad = args.find((a) => !known.includes(a));
if (bad) throw new Error(`option inconnue : ${bad} (possibles : ${known.join(", ")})`);
const target = args.find((a) => !a.startsWith("--")) ?? "windows";
const WINDOWS = target !== "linux";
const LINUX = target !== "windows";

const results = [];
const note = (where, step, t0, error = "") => {
  const s = ((Date.now() - t0) / 1000).toFixed(1);
  results.push({ where, step, s, error });
  console.log(`${error ? "  ÉCHEC" : "  ok   "} ${step} (${s} s)${error ? `\n         ${error}` : ""}`);
};
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));

const unix = (p) => p.replace(/^([A-Z]):/i, (_, d) => `/mnt/${d.toLowerCase()}`).replace(/\\/g, "/");
const wslArgs = (user, rest) => ["-d", DISTRO, ...(user ? ["-u", user] : []), "--", "bash", "-l", ...rest];
const script = (name) => unix(path.join(ROOT, "scripts", name));
function wsl(user, rest, opt = {}) {
  const r = spawnSync("wsl", wslArgs(user, rest), { encoding: "utf8", maxBuffer: 1 << 28, ...opt });
  if (r.status !== 0) throw new Error(`${path.basename(rest[0])} ${rest[1] ?? ""} : ${(r.stderr || r.stdout || String(r.error ?? "")).trim().split("\n").slice(-4).join(" | ")}`);
  return r.stdout.trim();
}
const servers = (...a) => wsl("root", [script("serveurs-test/lancer.sh"), ...a]);

/** A command of the project; its output is shown only when it fails. */
function tool(where, step, cmd, cwd = ROOT, env = {}) {
  const t0 = Date.now();
  const r = spawnSync(cmd, { cwd, shell: true, encoding: "utf8", maxBuffer: 1 << 28, env: { ...process.env, ...env } });
  if (r.status !== 0) {
    const file = path.join(OUT, `${step.replace(/[^\p{L}\d]+/gu, "-")}.log`);
    fs.writeFileSync(file, `${r.stdout}\n${r.stderr}`);
    note(where, step, t0, `voir ${file}`);
    return false;
  }
  note(where, step, t0);
  return true;
}

/** Plays every journey in both styles. open() returns a driver on a fresh start of the same data. */
async function play(where, host, open) {
  for (const [theme, label] of THEMES) {
    const name = `${where}, ${label}`;
    console.log(`\n${name}`);
    const mark = `e${Date.now().toString(36)}`;
    let d;
    const t0 = Date.now();
    try {
      servers();
      wsl("root", ["-c", `python3 '${script("serveurs-test/courriers.py")}'`]);
      d = await open();
    } catch (e) {
      note(name, "Ouvrir l'application", t0, e.message);
      continue;
    }
    const t = {
      theme,
      host,
      mark,
      pause: sleep,
      eval: (js) => d.eval(js),
      reopen: async () => {
        await d.close();
        d = await open();
      },
      server: (what, dir, re) => poll(`${what}, sur le serveur`, () => wsl("root", ["-c", `grep -rlE '${re}' '/tmp/orbimail-test/${dir}'`]), 30000),
    };
    const dir = path.join(OUT, name.replace(/[^\p{L}\d]+/gu, "-"));
    fs.mkdirSync(dir, { recursive: true });
    let stop = false;
    for (const [i, [step, run]] of STEPS.entries()) {
      const last = i === STEPS.length - 1;
      // without an account nothing else can work, but what was saved must still be removed
      if (stop && !last) continue;
      const t1 = Date.now();
      let error = "";
      try {
        await run(t);
        const errs = await d.eval("const l = window.__errs; window.__errs = []; return l;");
        if (errs?.length) error = `erreur dans l'interface : ${errs[0]}`;
      } catch (e) {
        error = e.message;
        if (i < 3) stop = true;
      }
      await d.shot(path.join(dir, `${String(i + 1).padStart(2, "0")}.png`)).catch(() => {});
      note(name, step, t1, error);
      // a window left open by a failure must not break the next steps
      if (error) await d.eval(`for (let i = 0; i < 4 && one(".modal"); i++) { (all(".modal button").find((b) => /^(Annuler|Fermer)/.test(text(b))) ?? one(".modal button"))?.click(); await wait(300); }`).catch(() => {});
    }
    await Promise.resolve(d.close()).catch(() => {});
  }
}

const freePort = () =>
  new Promise((r) => {
    const s = net.createServer().listen(0, "127.0.0.1", () => {
      const { port } = s.address();
      s.close(() => r(port));
    });
  });

async function windows() {
  const exe = path.join(ROOT, "src-tauri/target/debug/orbimail.exe");
  console.log("\nConstruction de la copie d'essai…");
  if (!tool("Windows", "Construire l'application", "npm run tauri build -- --debug --no-bundle")) return;
  const tmp = fs.mkdtempSync(path.join(os.tmpdir(), "orbimail-essais-"));
  const port = await freePort();
  let child;
  const ids = new Set();
  const stop = async () => {
    if (!child || child.exitCode !== null) return void (child = null);
    const gone = new Promise((r) => child.once("exit", r));
    child.kill();
    await gone;
    child = null;
    await sleep(1500); // WebView2 releases its folder a little later
  };
  const open = async () => {
    await stop();
    const log = fs.openSync(path.join(OUT, "windows.log"), "a");
    child = spawn(exe, [], {
      stdio: ["ignore", log, log],
      env: {
        ...process.env,
        ORBIMAIL_CONFIG_DIR: path.join(tmp, "donnees"),
        ORBIMAIL_THUNDERBIRD_DIR: path.join(ROOT, "scripts/essais/thunderbird"),
        ORBIMAIL_LOG: "info",
        WEBVIEW2_USER_DATA_FOLDER: path.join(tmp, "web"),
        WEBVIEW2_ADDITIONAL_BROWSER_ARGUMENTS: `--remote-debugging-port=${port}`,
      },
    });
    fs.closeSync(log);
    const d = await devtools(port);
    for (const a of (await d.eval(`return (await inv("boot")).accounts.map((a) => a.id)`)) ?? []) ids.add(a);
    return { ...d, close: async () => (await d.close(), await stop()) };
  };
  try {
    await play("Windows", "localhost", open);
  } finally {
    await stop();
    // normally removed by the last step: this only matters after a crash
    const key = path.join(tmp, "donnees/orbimail.cle");
    if (fs.existsSync(key)) ids.add(`copie-${fs.readFileSync(key, "utf8").trim()}`);
    for (const id of ids) spawnSync("cmdkey", [`/delete:${id}.orbimail`]);
    fs.rmSync(tmp, { recursive: true, force: true, maxRetries: 10, retryDelay: 500 });
  }
}

async function password() {
  if (process.env.ORBIMAIL_VM_PW) return process.env.ORBIMAIL_VM_PW;
  if (!process.stdin.isTTY) throw new Error("mot de passe des VM : définir ORBIMAIL_VM_PW");
  process.stdout.write("Mot de passe du compte des VM de test (non affiché) : ");
  process.stdin.setRawMode(true);
  let p = "";
  for await (const c of process.stdin) {
    const s = c.toString();
    if (s === "\u0003") process.exit(1);
    if (/[\r\n]/.test(s)) break;
    p = s === "\u007f" || s === "\b" ? p.slice(0, -1) : p + s;
  }
  process.stdin.setRawMode(false);
  process.stdin.pause();
  console.log();
  return p;
}

async function linux(vms, pw) {
  const env = { ...process.env, SSHPASS: pw, WSLENV: `${process.env.WSLENV ? `${process.env.WSLENV}:` : ""}SSHPASS` };
  const vm = (...a) => wsl("", [script("essais/vm.sh"), ...a], { env });
  console.log("\nFabrication du paquet Linux…");
  const t0 = Date.now();
  let deb;
  try {
    deb = wsl("", [script("essais/paquet.sh")]).split("\n").at(-1);
    note("Linux", "Construire le paquet .deb", t0);
  } catch (e) {
    return note("Linux", "Construire le paquet .deb", t0, e.message);
  }
  for (const { nom, hote } of vms) {
    const t1 = Date.now();
    try {
      const system = vm("installer", hote, deb).split("\n").at(-1);
      note(nom, `Installer le paquet (${system})`, t1);
    } catch (e) {
      note(nom, "Installer le paquet", t1, e.message);
      continue;
    }
    const port = await freePort();
    let journal = "";
    const tunnel = spawn("wsl", wslArgs("", [script("essais/vm.sh"), "ouvrir", hote, String(port)]), { env });
    tunnel.stdout.on("data", (b) => (journal += b));
    tunnel.stderr.on("data", (b) => (journal += b));
    const end = new Promise((r) => tunnel.once("exit", r));
    try {
      await play(nom, "127.0.0.1", () => webdriver(port, "/usr/bin/orbimail"));
    } finally {
      tunnel.stdin.end();
      await Promise.race([end, sleep(15000)]);
      tunnel.kill();
      fs.writeFileSync(path.join(OUT, `${nom}.log`), journal);
      const t2 = Date.now();
      if (!args.includes("--garder"))
        try {
          vm("retirer", hote);
          note(nom, "Désinstaller le paquet", t2);
        } catch (e) {
          note(nom, "Désinstaller le paquet", t2, e.message);
        }
    }
  }
}

if (process.platform !== "win32") throw new Error("à lancer sous Windows, avec WSL (Debian)");
let vms = [];
let pw = "";
if (LINUX) {
  const f = path.join(ROOT, ".essais.json");
  if (!fs.existsSync(f)) throw new Error(`${f} absent : y indiquer les VM de test (voir l'en-tête de scripts/essais/essais.mjs)`);
  vms = JSON.parse(fs.readFileSync(f, "utf8")).vms;
  pw = await password();
}
fs.rmSync(OUT, { recursive: true, force: true });
fs.mkdirSync(OUT, { recursive: true });
const begin = Date.now();
try {
  if (WINDOWS && !args.includes("--sans-code")) {
    console.log("Code");
    tool("Code", "Contrôle Svelte et TypeScript", "npm run check");
    tool("Code", "Traductions", "npm run i18n");
    tool("Code", "Tests de l'interface", "npm test");
    if (tool("Code", "Construire l'interface", "npm run build")) {
      servers();
      tool("Code", "Tests du moteur et des vrais protocoles", "cargo test --locked && cargo test --locked --test serveurs -- --ignored --test-threads=1", path.join(ROOT, "src-tauri"), { ORBIMAIL_TEST_HOST: "localhost" });
    }
  }
  if (WINDOWS) await windows();
  if (LINUX) await linux(vms, pw);
} finally {
  try {
    servers("stop");
  } catch (e) {
    console.log(`serveurs de test : ${e.message}`);
  }
}

const failed = results.filter((r) => r.error);
const md = [`# Essais d'Orbimail`, "", `${new Date().toLocaleString("fr-FR")} — ${results.length - failed.length} réussis, ${failed.length} échoués, ${Math.round((Date.now() - begin) / 60000)} min`, ""];
for (const w of new Set(results.map((r) => r.where))) {
  md.push(`## ${w}`, "", "| Essai | Résultat | Durée |", "|---|---|---|");
  for (const r of results.filter((x) => x.where === w)) md.push(`| ${r.step} | ${r.error ? `**échec** : ${r.error.replace(/\||\n/g, " ")}` : "réussi"} | ${r.s} s |`);
  md.push("");
}
fs.writeFileSync(path.join(OUT, "resume.md"), md.join("\n"));
console.log(`\n${results.length - failed.length} réussis, ${failed.length} échoués. Captures et résumé : ${OUT}`);
process.exit(failed.length ? 1 : 0);
