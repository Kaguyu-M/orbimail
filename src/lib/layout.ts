/** Events that overlap share the width: column of each one and number of columns of its group. */
export function columns<T extends { a: number; b: number }>(list: T[]): (T & { col: number; n: number })[] {
  const l = [...list].sort((x, y) => x.a - y.a || y.b - x.b).map((x) => ({ ...x, col: 0, n: 1 }));
  let group: typeof l = [];
  let end = -1;
  const close = () => {
    const n = Math.max(0, ...group.map((x) => x.col)) + 1;
    group.forEach((x) => (x.n = n));
    group = [];
  };
  for (const x of l) {
    if (x.a >= end) close();
    const busy = new Set(group.filter((y) => y.b > x.a).map((y) => y.col));
    while (busy.has(x.col)) x.col++;
    group.push(x);
    end = Math.max(end, x.b);
  }
  close();
  return l;
}
