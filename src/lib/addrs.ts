/** The bare address of "Name <a@b.c>" or "a@b.c"; null when it is not one. */
export function validAddr(s: string): string | null {
  const a = (s.match(/<([^<>]+)>\s*$/)?.[1] ?? s).trim();
  return /^[^\s@<>",;]+@[^\s@<>",;]+$/.test(a) ? a : null;
}
/** Splits "Paul <p@x.fr>, "Durand, Marie" <m@x.fr>; z@y.fr": a comma inside quotes or before the address is kept. */
export function parseAddrs(s: string): string[] {
  const out: string[] = [];
  let cur = "";
  let quote = false;
  let angle = false;
  for (const c of s) {
    if (c === '"') quote = !quote;
    if (c === "<") angle = true;
    if (c === ">") angle = false;
    if (!quote && !angle && (c === "," || c === ";" || c === "\n" || c === "\t")) {
      if (cur.trim()) out.push(cur.trim());
      cur = "";
    } else if (c !== "\r") cur += c;
  }
  if (cur.trim()) out.push(cur.trim());
  // "a@b.c d@e.f": several addresses separated by blanks
  return out.flatMap((x) => (!/[<"]/.test(x) && x.split(/\s+/).every((y) => validAddr(y)) ? x.split(/\s+/) : [x]));
}
/** Round picture of a person without a photo: letters and colour of a name. */
export const initials = (s: string) => s.replace(/[^\p{L}\p{N} ]/gu, "").split(/\s+/).filter(Boolean).slice(0, 2).map((w) => w[0].toUpperCase()).join("") || "?";
export const hue = (s: string) => [...s].reduce((h, c) => (h * 31 + c.charCodeAt(0)) % 360, 7);
/** Does the text announce an attachment? */
export const speaksOfFile = (text: string) => /\b(ci-joint|pi[èe]ces? jointes?|en pj|joins? (?:le|la|les|un|une|mon|ma|votre)|attached|attachments?|enclosed)\b/i.test(text);
