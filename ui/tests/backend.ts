import type { View } from "../src/types";
import fixture from "./fixture.json";

type Args = Record<string, unknown>;

/** Stands in for the backend: it answers from the fixture and remembers what it was asked. */
export const backend = {
  calls: [] as { cmd: string; args: Args; plan?: number }[],
  /** The next command fails with this message. */
  fail: null as string | null,
  state: structuredClone(fixture.state) as unknown as View,
  team: structuredClone(fixture.team),
  /** What the Inspector is told about the task it asks for. */
  inspection: null as unknown,
  /** What "taskPath" answers. */
  path: null as unknown,
  /** Added to the answer of every command that gives the plan back. */
  answer: {} as Args,
  /** The file the person chooses when asked for a resource pool. */
  picked: null as string | null,
  /** The plan "planOf" says has the file open. */
  planOf: null as number | null,
  /** The file the person chooses when asked for a plan to open or compare, and what is in it. */
  opened: null as string | null,
  /** The file the person chooses when asked where to save. */
  saved: null as string | null,
  /** The kinds of file that the last question where to save offered. */
  kinds: "" as string | string[],
  other: null as View | null,
  /** The tasks "subprojectTasks" answers with. */
  outside: [] as unknown[],
  reset() {
    this.outside = [];
    this.picked = null;
    this.planOf = null;
    this.opened = null;
    this.saved = null;
    this.other = null;
    this.calls = [];
    this.inspection = null;
    this.path = null;
    this.fail = null;
    this.answer = {};
    this.state = structuredClone(fixture.state) as unknown as View;
    this.team = structuredClone(fixture.team);
  },
  async call(cmd: string, args: Args, plan = 1): Promise<unknown> {
    this.calls.push({ cmd, args, plan });
    if (this.fail !== null) {
      const message = this.fail;
      this.fail = null;
      throw message;
    }
    switch (cmd) {
      case "team": return this.team;
      case "inspect": return this.inspection;
      case "taskPath": return this.path;
      case "peek": return this.other;
      case "planOf": return { plan: this.planOf };
      case "closePlan": return { open: 1 };
      case "subprojectPath": return { path: this.state.tasks.find((t) => t.uid === args.uid)?.subproject?.path };
      case "subprojectTasks": return { path: "C:/plans/Kitchen.regatta", tasks: this.outside };
      case "templates": return [{ id: "house", name: "House", about: "A small building job." }];
      case "exportReportData": return { path: args.path, rows: 7 };
      // The figures of the built-in reports: an empty plan's, enough to draw them.
      case "reports": return {
        status: "2026-01-05T08:00:00", start: "2026-01-05T08:00:00", finish: "2026-01-05T08:00:00", percentComplete: 0, work: 0, actualWork: 0,
        cost: 0, actualCost: 0, remainingCost: 0, hasBaseline: false, evmByTask: [], curve: [], burndown: [], costByPhase: [],
        evm: { task: 0, bac: 0, pv: 0, ev: 0, ac: 0, sv: 0, cv: 0, spi: 0, cpi: 0, eac: 0, vac: 0, tcpi: 0 },
        resources: [], overallocated: [], milestones: [], late: [],
      };
      case "usage": return fixture.usage;
      case "formulaHelp": return { task: ["Name", "Duration", "Finish", "Deadline"], resource: ["Name", "Standard Rate"], functions: ["IIf", "Left"] };
      case "recovery": return null;
      case "autosave": return { saved: false };
      default: return { ...this.state, full: true, ...this.answer };
    }
  },
  /** The arguments of every call of one command, in order. */
  sent(cmd: string): Args[] {
    return this.calls.filter((c) => c.cmd === cmd).map((c) => c.args);
  },
};

/** What `src/api.ts` offers, for `vi.mock`. */
export const api = {
  inDesktop: false,
  call: (cmd: string, args: Args = {}, plan = 1) => backend.call(cmd, args, plan),
  startupFile: async () => null,
  pickOpen: async () => backend.opened,
  pickPool: async () => backend.picked,
  pickSave: async (kinds: string | string[], title: string) => (backend.kinds = kinds, backend.saved ? `${backend.saved}/${title}.csv` : null),
};
