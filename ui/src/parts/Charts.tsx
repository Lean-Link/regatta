import { useEffect, useRef, useState, type ReactNode } from "react";
import { day, ms } from "../format";

export function useWidth(): [React.RefObject<HTMLDivElement | null>, number] {
  const ref = useRef<HTMLDivElement>(null);
  const [w, setW] = useState(0);
  useEffect(() => {
    const seen = new ResizeObserver(() => setW(ref.current?.clientWidth ?? 0));
    seen.observe(ref.current!);
    return () => seen.disconnect();
  }, []);
  return [ref, w];
}

function ticks(max: number): number[] {
  if (max <= 0) return [0, 1];
  const raw = max / 4;
  const p = 10 ** Math.floor(Math.log10(raw));
  const step = [1, 2, 2.5, 5, 10].map((m) => m * p).find((s) => s >= raw)!;
  return Array.from({ length: Math.ceil(max / step - 1e-9) + 1 }, (_, i) => i * step);
}

/** A chart in a frame, which can show its numbers as a table instead. */
export function Card({ title, note, table, children, wide, tools }: {
  title: string; note?: string; table?: () => { head: string[]; rows: string[][] }; children: ReactNode; wide?: boolean;
  /** More buttons beside the title. */
  tools?: ReactNode;
}) {
  const [numbers, setNumbers] = useState(false);
  const t = numbers ? table?.() : undefined;
  return (
    <section aria-label={title} className={`min-w-0 rounded-md border border-line bg-panel p-4 ${wide ? "col-span-full" : ""}`}>
      <div className="mb-3 flex items-start gap-2">
        <div className="grow"><h2 className="text-sm font-semibold">{title}</h2>{note && <p className="text-soft">{note}</p>}</div>
        {table && <button type="button" className="rounded px-2 py-0.5 text-accent hover:bg-hover" onClick={() => setNumbers(!numbers)}>{numbers ? "Chart" : "Table"}</button>}
        {tools}
      </div>
      {t ? (
        <div className="max-h-72 overflow-auto">
          <table className="tbl">
            <thead><tr>{t.head.map((h, i) => <th key={h} className={i ? "num" : ""}>{h}</th>)}</tr></thead>
            <tbody>{t.rows.map((r, i) => <tr key={i}>{r.map((v, k) => <td key={k} className={k ? "num" : ""}>{v}</td>)}</tr>)}</tbody>
          </table>
        </div>
      ) : children}
    </section>
  );
}

export function Legend({ items }: { items: { name: string; color: string; line?: boolean; dashed?: boolean }[] }) {
  return (
    <ul className="mb-2 flex flex-wrap gap-x-4 gap-y-1">
      {items.map((s) => (
        <li key={s.name} className="flex items-center gap-1.5">
          {s.line ? <span className="w-4 border-t-2" style={{ borderColor: s.color, borderStyle: s.dashed ? "dashed" : "solid" }} />
            : <span className="h-2.5 w-2.5 rounded-sm" style={{ background: s.color }} />}
          {s.name}
        </li>
      ))}
    </ul>
  );
}

export interface Series { name: string; color: string; values: (number | null)[] }

/** Lines over dates, with a crosshair that reads out every series. */
export function Lines({ dates, series, format, status, height = 230, shape = "line" }: {
  dates: string[]; series: Series[]; format: (n: number) => string; status?: string; height?: number;
  /** Drawn as lines, as areas down to the axis, or as columns side by side. */
  shape?: "line" | "area" | "column";
}) {
  const [ref, w] = useWidth();
  const [at, setAt] = useState<number | null>(null);
  const x = dates.map(ms);
  const [L, R, T, B] = [48, 14, 16, 22];
  const [a, b] = [x[0] ?? 0, Math.max((x[0] ?? 0) + 1, x[x.length - 1] ?? 1)];
  const marks = ticks(Math.max(0, ...series.flatMap((s) => s.values.map((v) => v ?? 0))));
  const top = marks[marks.length - 1];
  // Columns need room for half a group at either end.
  const room = shape === "column" ? Math.min(40, (w - L - R) / Math.max(1, x.length) / 2) : 0;
  const px = (t: number) => L + room + ((t - a) / (b - a)) * (w - L - R - 2 * room);
  const py = (v: number) => T + (1 - v / top) * (height - T - B);
  const thick = Math.max(2, Math.min(18, ((w - L - R - 2 * room) / Math.max(1, x.length - 1)) * 0.8 / series.length));
  const every = Math.max(1, Math.ceil(5 / Math.max(1, (w - L - R) / 90)));
  const labels = [0, 0.25, 0.5, 0.75, 1].filter((_, i) => i % every === 0).map((k) => a + k * (b - a));
  const s0 = status ? ms(status) : null;
  return (
    <div ref={ref} className="relative">
      <Legend items={series.map((s) => ({ ...s, line: true }))} />
      {w > 0 && (
        <svg width={w} height={height} role="img" aria-label={`${series.map((s) => s.name).join(", ")} over time`}
          onPointerLeave={() => setAt(null)}
          onPointerMove={(e) => {
            const t = a + ((e.clientX - e.currentTarget.getBoundingClientRect().left - L) / (w - L - R)) * (b - a);
            let best = 0;
            x.forEach((v, i) => {
              if (Math.abs(v - t) < Math.abs(x[best] - t)) best = i;
            });
            setAt(best);
          }}>
          <rect width={w} height={height} fill="transparent" />
          {marks.map((v) => (
            <g key={v}>
              <line x1={L} x2={w - R} y1={py(v)} y2={py(v)} stroke="var(--line)" />
              <text x={L - 6} y={py(v) + 4} textAnchor="end" fontSize="11" fill="var(--soft)">{format(v)}</text>
            </g>
          ))}
          {labels.map((t, i) => (
            <text key={t} x={px(t)} y={height - 5} fontSize="11" fill="var(--soft)" textAnchor={i === 0 ? "start" : t === b ? "end" : "middle"}>{day(t).slice(4)}</text>
          ))}
          {s0 !== null && s0 >= a && s0 <= b && (
            <g>
              <line x1={px(s0)} x2={px(s0)} y1={T} y2={height - B} stroke="var(--soft)" strokeWidth="1.5" strokeDasharray="6 4" />
              <text x={px(s0) + (px(s0) > w - 90 ? -5 : 5)} y={T - 4} textAnchor={px(s0) > w - 90 ? "end" : "start"} fontSize="11" fill="var(--soft)">Status date</text>
            </g>
          )}
          {series.map((s) => {
            const pts = s.values.flatMap((v, i) => (v === null ? [] : [[px(x[i]), py(v)] as const]));
            const last = pts[pts.length - 1];
            if (shape === "column") {
              const k = series.indexOf(s) - series.length / 2;
              return (
                <g key={s.name}>
                  {pts.map((p, i) => <rect key={i} x={p[0] + k * thick} y={p[1]} width={Math.max(1, thick - 1)} height={Math.max(0, height - B - p[1])} fill={s.color} />)}
                </g>
              );
            }
            return (
              <g key={s.name}>
                {shape === "area" && last && (
                  <path d={`M${pts[0][0].toFixed(1)} ${height - B}${pts.map((p) => `L${p[0].toFixed(1)} ${p[1].toFixed(1)}`).join("")}L${last[0].toFixed(1)} ${height - B}Z`} fill={s.color} opacity="0.25" />
                )}
                <path d={pts.map((p, i) => `${i ? "L" : "M"}${p[0].toFixed(1)} ${p[1].toFixed(1)}`).join("")} fill="none" stroke={s.color} strokeWidth="2" strokeLinejoin="round" strokeLinecap="round" />
                {last && <circle cx={last[0]} cy={last[1]} r="4" fill={s.color} stroke="var(--panel)" strokeWidth="2" />}
              </g>
            );
          })}
          {at !== null && (
            <g pointerEvents="none">
              <line x1={px(x[at])} x2={px(x[at])} y1={T} y2={height - B} stroke="var(--ink)" strokeWidth="1" opacity="0.5" />
              {series.map((s) => s.values[at] != null && <circle key={s.name} cx={px(x[at])} cy={py(s.values[at]!)} r="4.500" fill={s.color} stroke="var(--panel)" strokeWidth="2" />)}
            </g>
          )}
        </svg>
      )}
      {at !== null && w > 0 && (
        <div className="pointer-events-none absolute top-8 z-10 rounded border border-line bg-panel px-2.5 py-1.5 whitespace-nowrap shadow-lg"
          style={px(x[at]) > w / 2 ? { right: w - px(x[at]) + 12 } : { left: px(x[at]) + 12 }}>
          <div className="mb-0.5 text-soft">{day(dates[at])}</div>
          {series.map((s) => s.values[at] != null && (
            <div key={s.name} className="flex items-center gap-2"><span className="w-3 border-t-2" style={{ borderColor: s.color }} /><strong>{format(s.values[at]!)}</strong> {s.name}</div>
          ))}
        </div>
      )}
    </div>
  );
}

/** Horizontal bars, one group per name. */
export function Bars({ rows, series, format }: {
  rows: { name: string; values: number[]; more?: string }[]; series: { name: string; color: string }[]; format: (n: number) => string;
}) {
  const [ref, w] = useWidth();
  const [at, setAt] = useState<number | null>(null);
  const thick = series.length > 1 ? 11 : 16;
  const group = series.length * (thick + 2) + 14;
  const L = Math.min(170, w * 0.34), R = 64;
  const max = Math.max(1e-9, ...rows.flatMap((r) => r.values));
  return (
    <div ref={ref} className="relative">
      {series.length > 1 && <Legend items={series} />}
      {w > 0 && (
        <svg width={w} height={rows.length * group} role="img" aria-label={series.map((s) => s.name).join(", ")} onPointerLeave={() => setAt(null)}>
          {rows.map((r, i) => (
            <g key={i} transform={`translate(0 ${i * group})`} onPointerEnter={() => setAt(i)}>
              <rect width={w} height={group} fill={at === i ? "var(--raised)" : "transparent"} />
              <foreignObject width={L - 8} height={group}><div className="flex h-full items-center justify-end text-right leading-tight"><span className="line-clamp-2">{r.name}</span></div></foreignObject>
              {r.values.map((v, k) => {
                const len = Math.max(v > 0 ? 2 : 0, (v / max) * (w - L - R));
                const y = 7 + k * (thick + 2);
                const c = Math.min(4, len / 2);
                return (
                  <g key={k}>
                    <path d={`M${L} ${y}h${len - c}a${c} ${c} 0 0 1 ${c} ${c}v${thick - 2 * c}a${c} ${c} 0 0 1 ${-c} ${c}h${c - len}z`} fill={series[k].color} />
                    {(k === 0 || series.length < 3) && <text x={L + len + 6} y={y + thick / 2 + 4} fontSize="11" fill="var(--soft)">{format(v)}</text>}
                  </g>
                );
              })}
              <line x1={L} x2={L} y1={0} y2={group} stroke="var(--line)" />
            </g>
          ))}
        </svg>
      )}
      {at !== null && rows[at] && (
        <div className="pointer-events-none absolute right-2 z-10 rounded border border-line bg-panel px-2.5 py-1.5 shadow-lg" style={{ top: Math.max(0, at * group - 8) }}>
          <div className="text-soft">{rows[at].name}</div>
          {series.map((s, k) => <div key={s.name} className="flex items-center gap-2"><span className="h-2 w-2 rounded-sm" style={{ background: s.color }} /><strong>{format(rows[at].values[k])}</strong> {s.name}</div>)}
          {rows[at].more && <div>{rows[at].more}</div>}
        </div>
      )}
    </div>
  );
}

export function Tile({ label, value, note, bad }: { label: string; value: string; note?: string; bad?: boolean }) {
  return (
    <div className="rounded-md border border-line bg-panel px-4 py-3">
      <div className="text-soft">{label}</div>
      <div className="mt-0.5 text-2xl font-semibold">{value}</div>
      {note && <div className={bad ? "text-bad" : "text-soft"}>{note}</div>}
    </div>
  );
}

/** A line for each series over named points, such as tasks or groups, in their order. */
export function Points({ rows, series, format, height = 240 }: {
  rows: { name: string; values: number[] }[]; series: { name: string; color: string }[]; format: (n: number) => string; height?: number;
}) {
  const [ref, w] = useWidth();
  const L = 56, R = 16, T = 8, B = 44;
  const marks = ticks(Math.max(0, ...rows.flatMap((r) => r.values)));
  const top = marks[marks.length - 1] || 1;
  const x = (i: number) => (rows.length < 2 ? (L + w - R) / 2 : L + (i * (w - L - R)) / (rows.length - 1));
  const y = (v: number) => T + (1 - v / top) * (height - T - B);
  // No more names under the line than there is room for.
  const every = Math.max(1, Math.ceil(rows.length / Math.max(1, Math.floor((w - L - R) / 70))));
  return (
    <div ref={ref}>
      {series.length > 1 && <Legend items={series.map((s) => ({ ...s, line: true }))} />}
      {w > 0 && (
        <svg width={w} height={height} role="img" aria-label={`Line chart: ${series.map((s) => s.name).join(", ")}`}>
          {marks.map((m) => (
            <g key={m}>
              <line x1={L} x2={w - R} y1={y(m)} y2={y(m)} stroke="var(--line)" />
              <text x={L - 6} y={y(m) + 4} textAnchor="end" fontSize="11" fill="var(--soft)">{format(m)}</text>
            </g>
          ))}
          {rows.map((r, i) => i % every === 0 && (
            <text key={i} x={x(i)} y={height - B + 16} textAnchor="middle" fontSize="11" fill="var(--soft)">{r.name.length > 12 ? `${r.name.slice(0, 11)}…` : r.name}</text>
          ))}
          {series.map((s, k) => (
            <g key={s.name}>
              <polyline fill="none" stroke={s.color} strokeWidth="2" points={rows.map((r, i) => `${x(i)},${y(r.values[k])}`).join(" ")} />
              {rows.map((r, i) => <circle key={i} cx={x(i)} cy={y(r.values[k])} r="3" fill={s.color}><title>{`${r.name}, ${s.name}: ${format(r.values[k])}`}</title></circle>)}
            </g>
          ))}
        </svg>
      )}
    </div>
  );
}

/** The most slices a pie has; the smallest of more are put together as Other. */
const SLICES = 8;
/** A pie of one number: each row's share of the whole. */
export function Pie({ rows, colors, format, name }: {
  rows: { name: string; value: number }[]; colors: string[]; format: (n: number) => string; name: string;
}) {
  const sorted = rows.filter((r) => r.value > 0).sort((a, b) => b.value - a.value);
  const slices = sorted.length > SLICES
    ? [...sorted.slice(0, SLICES - 1), { name: "Other", value: sorted.slice(SLICES - 1).reduce((n, r) => n + r.value, 0) }]
    : sorted;
  const total = slices.reduce((n, r) => n + r.value, 0);
  if (!total) return <p className="py-8 text-center text-soft">Nothing above zero to share out.</p>;
  const R = 90, C = 100;
  let turned = 0;
  const arcs = slices.map((s, i) => {
    const [a0, a1] = [turned, (turned += (s.value / total) * 2 * Math.PI)];
    const at = (a: number) => `${C + R * Math.sin(a)} ${C - R * Math.cos(a)}`;
    // A single slice is the whole circle, which one arc cannot draw.
    const d = slices.length === 1 ? `M${C} ${C - R}A${R} ${R} 0 1 1 ${C - 0.01} ${C - R}Z` : `M${C} ${C}L${at(a0)}A${R} ${R} 0 ${a1 - a0 > Math.PI ? 1 : 0} 1 ${at(a1)}Z`;
    return <path key={i} d={d} fill={colors[i % colors.length]} stroke="var(--panel)" strokeWidth="1.5"><title>{`${s.name}: ${format(s.value)}`}</title></path>;
  });
  return (
    <div className="flex flex-wrap items-center gap-6">
      <svg width={2 * C} height={2 * C} role="img" aria-label={`Pie chart: ${name}`}>{arcs}</svg>
      <ul className="flex flex-col gap-1">
        {slices.map((s, i) => (
          <li key={i} className="flex items-center gap-2">
            <span className="h-2.5 w-2.5 shrink-0 rounded-sm" style={{ background: colors[i % colors.length] }} />
            <span>{s.name}</span><span className="text-soft">{format(s.value)}, {Math.round((s.value / total) * 100)}%</span>
          </li>
        ))}
      </ul>
    </div>
  );
}
