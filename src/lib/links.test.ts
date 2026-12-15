import { expect, it } from "vitest";
import { deceives, site } from "./links";

it("compares the site shown and the site opened", () => {
  expect(deceives("www.mabanque.fr", "https://mabanque.fr.evil.ru/login")).toBe("mabanque.fr.evil.ru");
  expect(deceives("https://mabanque.fr/compte", "http://espace.mabanque.fr/x")).toBe("");
  expect(deceives("Cliquez ici", "https://evil.ru")).toBe("");
  expect(deceives("marie@exemple.fr", "mailto:marie@exemple.fr")).toBe("");
  expect(site("www.bbc.co.uk")).toBe("bbc.co.uk");
});
