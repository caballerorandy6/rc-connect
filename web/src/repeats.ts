/** Lo mismo varias veces seguidas se cuenta una sola vez, con cuántas fueron. Se queda la primera de cada racha. */
export function mergeRepeats<T>(items: T[], same: (a: T, b: T) => boolean): { item: T; count: number }[] {
  const runs: { item: T; count: number }[] = [];
  for (const item of items) {
    const last = runs.at(-1);
    if (last && same(last.item, item)) last.count += 1;
    else runs.push({ item, count: 1 });
  }
  return runs;
}
