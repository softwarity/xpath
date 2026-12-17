/** Within this fraction of the fastest, a time is on par with it. */
const PAR = 0.05;

/** A duration such as "141 ns", "2.6 µs" or "1.86 ms", in nanoseconds. */
function nanos(text: string): number {
  const m = /([\d.,]+)\s*(ns|µs|ms|s)\b/.exec(text);
  if (!m || text.includes('wrong')) {
    return Number.POSITIVE_INFINITY;
  }
  const scale: Record<string, number> = { ns: 1, 'µs': 1e3, ms: 1e6, s: 1e9 };
  return parseFloat(m[1].replace(',', '')) * scale[m[2]];
}

/**
 * Which of `times` are the fastest: the fastest, and those within 5 % of
 * it, on par within the spread of the runs. A wrong result never is.
 */
export function fastest(times: readonly string[]): boolean[] {
  const ns = times.map(nanos);
  const best = Math.min(...ns);
  return ns.map((t) => Number.isFinite(t) && t <= best * (1 + PAR));
}

/** A size such as "17 MB" or "640 KB", in bytes. */
function bytes(text: string): number {
  const m = /([\d.,]+)\s*(B|KB|MB|GB)\b/.exec(text);
  if (!m) {
    return Number.POSITIVE_INFINITY;
  }
  const scale: Record<string, number> = { B: 1, KB: 1024, MB: 1 << 20, GB: 1 << 30 };
  return parseFloat(m[1].replace(',', '')) * scale[m[2]];
}

/** Which of `sizes` are the smallest, within 5 %. */
export function smallest(sizes: readonly string[]): boolean[] {
  const b = sizes.map(bytes);
  const best = Math.min(...b);
  return b.map((x) => Number.isFinite(x) && x <= best * (1 + PAR));
}
