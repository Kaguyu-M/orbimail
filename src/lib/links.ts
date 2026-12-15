/** Two last labels of a host ("www.banque.fr" → "banque.fr"), three for co.uk and the like. */
export function site(host: string): string {
  const p = host.toLowerCase().replace(/\.$/, "").split(".");
  const n = p.length > 2 && p[p.length - 1].length === 2 && /^(co|com|org|net|gouv|gov|ac|edu)$/.test(p[p.length - 2]) ? 3 : 2;
  return p.slice(-n).join(".");
}
/** Does the text of a link show another site than the one it opens? Gives the real host. */
export function deceives(text: string, url: string): string {
  const shown = text.trim().match(/^(?:https?:\/\/)?((?:[a-z0-9-]+\.)+[a-z]{2,})(?:[:/?#].*)?$/i)?.[1];
  if (!shown) return "";
  try {
    const u = new URL(url);
    if (!/^https?:$/.test(u.protocol)) return "";
    return site(u.hostname) === site(shown) ? "" : u.hostname;
  } catch {
    return "";
  }
}
