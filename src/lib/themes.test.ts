import { expect, it } from "vitest";
import { UI_THEMES, otherForm, themeOf } from "./themes";

it("has every classic theme in the modern form, with the same palette", () => {
  const classic = UI_THEMES.filter((t) => !t.modern);
  expect(classic).toHaveLength(7);
  for (const c of classic) {
    const m = themeOf(otherForm(c.id));
    expect([m.modern, m.skin, m.dark]).toEqual([true, c.skin, c.dark]);
    expect(otherForm(m.id)).toBe(c.id);
  }
});

it("keeps the themes saved by earlier versions", () => {
  expect(["modern", "modern-light", "modern-dark"].map((id) => [themeOf(id).skin, themeOf(id).dark])).toEqual([["violet", null], ["violet", false], ["violet", true]]);
  expect(otherForm("modern-dark")).toBe("dark");
  expect(themeOf("inconnu").id).toBe("system");
});
