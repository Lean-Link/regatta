/** One drawing call, with the fill colour that was set when it was made. */
export interface Stroke { op: string; args: unknown[]; fill: string }

const frames = new WeakMap<HTMLCanvasElement, Stroke[]>();
const pens = new WeakMap<HTMLCanvasElement, unknown>();

/** Stands in for a canvas's drawing context: it draws nothing and remembers the last frame. */
export function pen(canvas: HTMLCanvasElement): unknown {
  const known = pens.get(canvas);
  if (known) return known;
  const calls: Stroke[] = [];
  frames.set(canvas, calls);
  const made = new Proxy({} as Record<string, unknown>, {
    get(state, key: string) {
      if (key in state) return state[key];
      if (key === "measureText") return (text: string) => ({ width: text.length * 6 });
      return (...args: unknown[]) => {
        // Every frame starts by clearing the canvas.
        if (key === "clearRect") calls.length = 0;
        calls.push({ op: key, args, fill: String(state.fillStyle ?? "") });
      };
    },
    set(state, key: string, value) {
      state[key] = value;
      return true;
    },
  });
  pens.set(canvas, made);
  return made;
}

/** What the last frame of a canvas drew. */
export const drawn = (canvas: HTMLCanvasElement): Stroke[] => frames.get(canvas) ?? [];

/** Where the last frame wrote a text that begins like this: its x and y, or undefined. */
export function written(canvas: HTMLCanvasElement, text: string): { x: number; y: number } | undefined {
  const s = drawn(canvas).find((c) => c.op === "fillText" && String(c.args[0]).startsWith(text));
  return s && { x: s.args[1] as number, y: s.args[2] as number };
}
