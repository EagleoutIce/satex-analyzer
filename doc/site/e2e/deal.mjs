// Which scenarios a part of `--shard K/N` runs: longest first, each to the part with the least so far.
// A pure function of its arguments, so that parts on different machines agree.

export function median(times) {
  const known = Object.values(times).sort((a, b) => a - b);
  return known[known.length >> 1] ?? 1;
}

/** What a scenario takes. One without a time counts as the median. */
export function cost(times) {
  const middle = median(times);
  return (name) => times[name] ?? middle;
}

/** `names` in `parts` lists, each in the order of `names`. */
export function deal(names, times, parts) {
  const takes = cost(times);
  const load = Array(parts).fill(0), part = new Map();
  for (const n of [...names].sort((a, b) => takes(b) - takes(a) || (a < b ? -1 : 1))) {
    const k = load.indexOf(Math.min(...load));
    load[k] += takes(n);
    part.set(n, k);
  }
  return load.map((_, k) => names.filter((n) => part.get(n) === k));
}
