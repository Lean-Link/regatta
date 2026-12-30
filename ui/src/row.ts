/** The height of a row of every sheet and chart, in pixels. It grows with the largest text the plan writes its
 *  rows in, for all rows alike, so the sheet and the chart beside it stay in step. */
export let ROW = 26;
const USUAL = 26;

/** Row heights read from Microsoft Project (2026-12-24) for a row with text of 11, 20, 24 and 36 points. */
const READ: [number, number][] = [[11, 27], [20, 42], [24, 51], [36, 75]];

/** The height a row needs for text of a size in points: Microsoft Project's heights where they were read, and
 *  a straight line between and beyond them. */
export function heightFor(points: number): number {
  let i = READ.findIndex(([p]) => points <= p);
  if (i < 0) i = READ.length - 1;
  const [[p0, h0], [p1, h1]] = [READ[Math.max(i - 1, 0)], READ[Math.max(i, 1)]];
  return Math.max(USUAL, Math.round(h0 + ((points - p0) * (h1 - h0)) / (p1 - p0)));
}

/** Sets the row height from the sizes a plan uses: in its text styles for rows and in the cells formatted by hand. */
/** `lines` is how many lines of text a row holds: more than one when a column wraps its text. */
export function fitRows(doc: { properties: { styles?: { text?: Record<string, { size?: number | null }> } }; tasks: { formats?: Record<string, { size?: number | null }> }[] } | null, lines = 1): number {
  let size = 0;
  for (const [item, s] of Object.entries(doc?.properties.styles?.text ?? {})) {
    // The text beside the bars is not in the rows.
    if (!item.startsWith("bar")) size = Math.max(size, s.size ?? 0);
  }
  for (const t of doc?.tasks ?? []) for (const f of Object.values(t.formats ?? {})) size = Math.max(size, f.size ?? 0);
  const one = size ? heightFor(size) : USUAL;
  // Each further line adds the height of the text itself, without the room above and below.
  ROW = one + (Math.max(1, lines) - 1) * Math.round(one * 0.62);
  return ROW;
}
