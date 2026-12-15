import { expect, it } from "vitest";
import { columns } from "./layout";

it("puts overlapping events side by side", () => {
  const l = columns([{ a: 9, b: 11 }, { a: 10, b: 12 }, { a: 11, b: 13 }, { a: 14, b: 15 }]);
  expect(l.map((x) => [x.a, x.col, x.n])).toEqual([[9, 0, 2], [10, 1, 2], [11, 0, 2], [14, 0, 1]]);
});
