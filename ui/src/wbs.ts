/** The WBS code mask of a plan (see core-model `wbs.rs`). */
export interface WbsLevel { sequence: "numbers" | "upper" | "lower" | "characters"; length: number; separator: string }
export interface WbsCode { prefix: string; levels: WbsLevel[] }

/** The ways a level counts, under Microsoft Project's names, and the signs between levels. */
export const SEQUENCES: [WbsLevel["sequence"], string][] = [
  ["numbers", "Numbers (ordered)"], ["upper", "Uppercase Letters (ordered)"], ["lower", "Lowercase Letters (ordered)"], ["characters", "Characters (unordered)"],
];
export const SEPARATORS = [".", "-", "+", "/"];
export const MOST_LEVELS = 10;

/** The part of a code for the nth task of a level. */
function part(l: WbsLevel, n: number): string {
  const letters = (first: number) => {
    let out = "";
    if (!l.length) for (let k = Math.max(1, n); k > 0; k = Math.floor((k - 1) / 26)) out = String.fromCharCode(first + ((k - 1) % 26)) + out;
    else for (let k = Math.max(1, n) - 1, i = 0; i < l.length; i++, k = Math.floor(k / 26)) out = String.fromCharCode(first + (k % 26)) + out;
    return out;
  };
  if (l.sequence === "upper") return letters(65);
  if (l.sequence === "lower") return letters(97);
  if (l.sequence === "characters") return "*".repeat(Math.max(1, l.length));
  return String(n).padStart(l.length, "0");
}
/** The code the mask makes for a place in the outline (the task's number among its sisters at each level, top first). */
export function code(mask: WbsCode, place: number[]): string {
  let out = mask.prefix;
  place.forEach((n, i) => {
    if (i > 0) out += mask.levels[i - 1]?.separator ?? ".";
    out += mask.levels[i] ? part(mask.levels[i], n) : String(n);
  });
  return out;
}
/** Code preview: the code of the first task at the mask's deepest level. */
export const preview = (mask: WbsCode) => code(mask, mask.levels.map(() => 1));
