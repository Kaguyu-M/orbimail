import { expect, it } from "vitest";
import { parseAddrs, speaksOfFile, validAddr } from "./addrs";

it("splits pasted recipients", () => {
  expect(parseAddrs('Paul <p@x.fr>, "Durand, Marie" <m@x.fr>; z@y.fr')).toEqual(["Paul <p@x.fr>", '"Durand, Marie" <m@x.fr>', "z@y.fr"]);
  expect(parseAddrs("a@b.c d@e.f\ng@h.i")).toEqual(["a@b.c", "d@e.f", "g@h.i"]);
  expect(validAddr("Paul <p@x.fr>")).toBe("p@x.fr");
  expect(validAddr("Paul")).toBeNull();
});
it("notices a forgotten attachment", () => {
  expect(speaksOfFile("Vous trouverez ci-joint le devis")).toBe(true);
  expect(speaksOfFile("Please find the attached file")).toBe(true);
  expect(speaksOfFile("Je te rejoins demain")).toBe(false);
});
