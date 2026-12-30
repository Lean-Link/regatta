/** The pictures of graphical indicators: a shape in a colour. They are drawn here, not taken from anywhere. */
const COLORS: Record<string, string> = { green: "#3fa34d", yellow: "#e0b400", red: "#d64545", blue: "#3b82f6", grey: "#8a8f98" };
const SHAPES: [string, string][] = [["circle", "circle"], ["square", "square"], ["flag", "flag"]];
/** Every picture with its name, such as `circle-red` and "Red circle". */
export const IMAGES: [string, string][] = [
  ...SHAPES.flatMap(([shape, word]) => Object.keys(COLORS).map((c): [string, string] => [`${shape}-${c}`, `${c[0].toUpperCase()}${c.slice(1)} ${word}`])),
  ["check-green", "Green check mark"], ["cross-red", "Red cross"], ["warn-yellow", "Yellow warning"],
];
export const imageName = (image: string) => IMAGES.find((i) => i[0] === image)?.[1] ?? image;

/** One picture; `text` is what the field holds, read out and shown when the pointer rests on it. */
export function Indicator({ image, text, size = 14 }: { image: string; text?: string; size?: number }) {
  const [shape, color] = image.split("-");
  const fill = COLORS[color] ?? COLORS.grey;
  const line = { fill: "none", stroke: fill, strokeWidth: 2.4, strokeLinecap: "round" as const, strokeLinejoin: "round" as const };
  return (
    <svg width={size} height={size} viewBox="0 0 14 14" role="img" aria-label={text === undefined ? imageName(image) : `${imageName(image)}: ${text}`} className="shrink-0">
      {text !== undefined && <title>{text}</title>}
      {shape === "circle" && <circle cx="7" cy="7" r="5.5" fill={fill} />}
      {shape === "square" && <rect x="1.5" y="1.5" width="11" height="11" rx="1.5" fill={fill} />}
      {shape === "flag" && <><path d="M3 1.5v11" {...line} strokeWidth={1.6} /><path d="M3.8 2h8l-2.4 3 2.4 3h-8z" fill={fill} /></>}
      {shape === "check" && <path d="M2.5 7.5l3 3 6-7" {...line} />}
      {shape === "cross" && <path d="M3 3l8 8M11 3l-8 8" {...line} />}
      {shape === "warn" && <><path d="M7 1.5l6 11H1z" fill={fill} /><path d="M7 5.5v3.2M7 10.6v.2" fill="none" stroke="#1b1f24" strokeWidth="1.4" strokeLinecap="round" /></>}
    </svg>
  );
}
