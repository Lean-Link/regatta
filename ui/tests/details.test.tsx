import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, describe, expect, it } from "vitest";
import { App } from "../src/App";
import { get, setUi } from "../src/store";
import { backend } from "./backend";

async function start() {
  render(<App />);
  await screen.findByText("12 tasks");
}
const settle = () => act(async () => {});
const button = (name: string) => screen.getAllByRole("button", { name })[0];
/** Marks tasks of the fixture plan as chosen for the timeline. */
const choose = (...uids: number[]) => {
  for (const t of backend.state.tasks) if (uids.includes(t.uid)) t.timeline = true;
};
const fields = () => backend.sent("setFields");

beforeEach(() => setUi({
  view: "gantt", tab: "Task", ribbon: true, file: false, sel: [], row: 0, col: 2, zoom: 5, dialog: null,
  menu: null, toast: null, filter: "all", columnFilters: {}, group: "none", sort: "id", timeline: true, details: false,
  inspect: false,
}));

describe("the timeline", () => {
  const names = () => within(screen.getByRole("region", { name: "Timeline" })).getAllByRole("button")
    .map((b) => (b.getAttribute("title") ?? "").split(":")[0]);

  it("shows the top-level tasks and the milestones while no task is chosen", async () => {
    await start();
    expect(names()).toEqual(["Design", "Build", "Inspect", "Order parts", "Write manual", "Train users", "Handover"]);
  });

  it("shows only the chosen tasks once one is chosen, whatever their level", async () => {
    choose(9, 12);
    await start();
    expect(names()).toEqual(["Wiring", "Handover"]);
  });

  it("leaves a chosen task out while it is inactive", async () => {
    choose(9, 12);
    backend.state.tasks.find((t) => t.uid === 9)!.active = false;
    await start();
    expect(names()).toEqual(["Handover"]);
  });

  it("gets the selected tasks from Add to Timeline, and is shown if it was hidden", async () => {
    await start();
    expect(button("Add to Timeline")).toHaveProperty("disabled", true);
    setUi({ sel: [9, 8], timeline: false });
    await settle();
    expect(screen.queryByRole("region", { name: "Timeline" })).toBeNull();
    fireEvent.click(button("Add to Timeline"));
    await settle();
    expect(fields()).toEqual([{ uids: [8, 9], fields: { timeline: true } }]);
    expect(get().ui.timeline).toBe(true);
  });

  it("gives them back with the same button when all of them are on it", async () => {
    choose(8, 9);
    await start();
    setUi({ sel: [8] });
    await settle();
    expect(screen.queryByRole("button", { name: "Add to Timeline" })).toBeNull();
    expect(button("Remove from Timeline").getAttribute("aria-pressed")).toBe("true");
    // One that is not on it yet: the button adds again.
    setUi({ sel: [8, 10] });
    await settle();
    expect(button("Add to Timeline")).toBeDefined();
    setUi({ sel: [8, 9] });
    await settle();
    fireEvent.click(button("Remove from Timeline"));
    await settle();
    expect(fields()).toEqual([{ uids: [8, 9], fields: { timeline: false } }]);
  });

  it("can be set in Task Information", async () => {
    await start();
    setUi({ sel: [8] });
    fireEvent.keyDown(window, { key: "F2", shiftKey: true });
    const dialog = await screen.findByRole("dialog", { name: "Task Information" });
    fireEvent.click(within(dialog).getByRole("checkbox", { name: "Display on timeline" }));
    fireEvent.click(within(dialog).getByRole("button", { name: "OK" }));
    await settle();
    expect(fields()).toEqual([{ uids: [8], fields: { timeline: true } }]);
  });
});

describe("the Details pane", () => {
  const pane = () => screen.getByRole("region", { name: "Details" });
  /** A field of the pane by its name; date fields and fields with suggestions have other roles than text. */
  const boxes = (name: string) => [...pane().querySelectorAll<HTMLInputElement>(`input[aria-label="${name}"]`)];
  const box = (name: string, at = 0) => boxes(name)[at];
  const type = async (el: HTMLElement, text: string) => {
    fireEvent.change(el, { target: { value: text } });
    fireEvent.blur(el);
    await settle();
  };
  async function open(uid?: number) {
    await start();
    fireEvent.click(button("Details"));
    if (uid !== undefined) setUi({ sel: [uid] });
    await settle();
  }

  it("opens under the chart from the Task tab, stays for the next start, and closes", async () => {
    await start();
    expect(screen.queryByRole("region", { name: "Details" })).toBeNull();
    fireEvent.click(button("Details"));
    expect(pane().textContent).toContain("Select a task");
    expect(JSON.parse(localStorage.getItem("ui")!).details).toBe(true);
    expect(button("Details").getAttribute("aria-pressed")).toBe("true");
    // The View tab has the same switch.
    fireEvent.click(screen.getByRole("tab", { name: "View" }));
    expect(button("Details").getAttribute("aria-pressed")).toBe("true");
    fireEvent.click(within(pane()).getByRole("button", { name: "Hide the Details pane" }));
    expect(screen.queryByRole("region", { name: "Details" })).toBeNull();
    // It belongs to the chart: in another view the switch is off.
    fireEvent.click(button("Calendar"));
    expect(button("Details")).toHaveProperty("disabled", true);
  });

  it("shows the selected task with its resources and predecessors", async () => {
    await open(10);
    expect(pane().textContent).toContain("Details: 7. Paint");
    expect(box("Name").value).toBe("Paint");
    expect(box("Start").value).toBe(backend.state.tasks.find((t) => t.uid === 10)!.calc.start.slice(0, 10));
    expect(boxes("Resource").map((p) => p.value)).toEqual(["Carla", "Primer", ""]);
    expect(box("Units", 1).value).toBe("3");
    const links = within(pane()).getAllByRole("combobox", { name: "Predecessor" }) as HTMLSelectElement[];
    expect(links.map((l) => l.value)).toEqual(["5", ""]);
    expect(links[0].selectedOptions[0].textContent).toBe("5. Frame");
  });

  it("changes a field when it is left, and nothing when nothing was typed", async () => {
    await open(10);
    fireEvent.blur(box("Name"));
    await settle();
    expect(fields()).toEqual([]);
    await type(box("Name"), "Paint the walls");
    await type(box("Duration"), "4d");
    await type(box("Finish"), "2026-02-02");
    await type(box("% Complete"), "50");
    fireEvent.click(within(pane()).getByRole("checkbox", { name: "Manually Scheduled" }));
    fireEvent.change(within(pane()).getByRole("combobox", { name: "Task type" }), { target: { value: "fixedWork" } });
    await settle();
    expect(fields().map((f) => f.fields)).toEqual([
      { name: "Paint the walls" }, { duration: "4d" }, { finish: "2026-02-02" }, { percentComplete: "50" },
      { mode: "manual" }, { taskType: "fixedWork" },
    ]);
    expect(fields().every((f) => JSON.stringify(f.uids) === "[10]")).toBe(true);
  });

  it("takes Enter as leaving the field and Escape as taking it back", async () => {
    await open(10);
    fireEvent.change(box("Name"), { target: { value: "Other" } });
    fireEvent.keyDown(box("Name"), { key: "Escape" });
    expect(box("Name").value).toBe("Paint");
    fireEvent.change(box("Name"), { target: { value: "Varnish" } });
    fireEvent.keyDown(box("Name"), { key: "Enter" });
    fireEvent.blur(box("Name"));
    await settle();
    expect(fields()).toEqual([{ uids: [10], fields: { name: "Varnish" } }]);
  });

  it("puts back what was there when the change is refused", async () => {
    await open(10);
    backend.fail = "'soon' is not a valid duration";
    await type(box("Duration"), "soon");
    expect((await screen.findByRole("alert")).textContent).toBe("'soon' is not a valid duration.");
    expect(box("Duration").value).toBe("3 days");
  });

  it("adds, changes and removes resources and predecessors", async () => {
    await open(10);
    await type(box("Resource", 2), "Ann");
    await type(box("Units", 0), "50%");
    fireEvent.click(within(pane()).getByRole("button", { name: "Remove Primer" }));
    const links = within(pane()).getAllByRole("combobox", { name: "Predecessor" });
    fireEvent.change(within(pane()).getAllByRole("combobox", { name: "Link type" })[0], { target: { value: "SS" } });
    await type(box("Lag"), "2d");
    fireEvent.change(links[1], { target: { value: "2" } });
    fireEvent.click(within(pane()).getByRole("button", { name: "Remove predecessor 5" }));
    await settle();
    expect(fields().map((f) => f.fields)).toEqual([
      { resourceNames: "Carla,Primer[3],Ann" }, { resourceNames: "Carla[50%],Primer[3]" }, { resourceNames: "Carla" },
      { predecessors: "5SS" }, { predecessors: "5FS+2d" }, { predecessors: "5FS,2FS" }, { predecessors: "" },
    ]);
  });

  it("keeps what a summary task works out for itself closed", async () => {
    await open(7);
    expect(box("Duration").disabled).toBe(true);
    expect(box("Finish").disabled).toBe(true);
    expect(box("Start").disabled).toBe(false);
    expect(boxes("Resource")).toEqual([]);
  });

  it("goes to the task before and the task after", async () => {
    await open(4);
    expect(within(pane()).getByRole("button", { name: "Previous" })).toHaveProperty("disabled", true);
    fireEvent.click(within(pane()).getByRole("button", { name: "Next" }));
    expect(get().ui.sel).toEqual([5]);
    expect(box("Name").value).toBe("Sketches");
    fireEvent.click(within(pane()).getByRole("button", { name: "Previous" }));
    expect(get().ui.sel).toEqual([4]);
    setUi({ sel: [15] });
    await settle();
    expect(within(pane()).getByRole("button", { name: "Next" })).toHaveProperty("disabled", true);
    // With nothing selected, Next begins at the top.
    setUi({ sel: [] });
    await settle();
    fireEvent.click(within(pane()).getByRole("button", { name: "Next" }));
    expect(get().ui.sel).toEqual([4]);
  });
});

describe("the Inspector", () => {
  const pane = () => screen.getByRole("complementary", { name: "Task Inspector" });
  const link = { predecessor: 8, kind: "FS", lag: { value: 960, kind: "working", unit: "day" } };
  const inspection = {
    uid: 9, id: 9, name: "Wiring", summary: false, mode: "manual", start: "2026-01-05T08:00:00", finish: "2026-01-06T17:00:00",
    problems: [
      { kind: "links", allowed: "2026-01-09T08:00:00", manual: true, later: 1920 },
      { kind: "overallocated", resources: ["Ana"] },
    ],
    repairs: ["respectLinks", "autoSchedule", "reschedule", "teamPlanner"],
    factors: [{ kind: "manual", date: "2026-01-05T08:00:00" }],
    others: [{ task: 8, id: 8, name: "Framing", link }],
  };

  it("opens beside the sheet from the Task tab, asks about the selected task, and closes", async () => {
    await start();
    expect(screen.queryByRole("complementary", { name: "Task Inspector" })).toBeNull();
    fireEvent.click(button("Inspect"));
    expect(pane().textContent).toContain("Select a task");
    expect(JSON.parse(localStorage.getItem("ui")!).inspect).toBe(true);
    expect(button("Inspect").getAttribute("aria-pressed")).toBe("true");
    backend.inspection = inspection;
    setUi({ sel: [9] });
    await settle();
    expect(backend.sent("inspect")).toEqual([{ uid: 9 }]);
    const text = pane().textContent!;
    expect(text).toContain("9. Wiring");
    expect(text).toContain("Manually scheduled");
    expect(text).toContain("The task may need to start 4 days later: its predecessors allow Fri 09-01-26 08:00.");
    expect(text).toContain("Ana has too much work while this task runs.");
    expect(text).toContain("Its start was set by hand");
    expect(text).toContain("Finish-to-Start (FS), 2 days lag");
    fireEvent.click(within(pane()).getByRole("button", { name: "Close the Inspector" }));
    expect(screen.queryByRole("complementary", { name: "Task Inspector" })).toBeNull();
  });

  it("offers the repairs, and goes to a predecessor when it is clicked", async () => {
    backend.inspection = inspection;
    await start();
    setUi({ sel: [9], inspect: true });
    await settle();
    const press = async (name: string) => {
      fireEvent.click(within(pane()).getByRole("button", { name }));
      await settle();
    };
    await press("Respect Links");
    expect(backend.sent("respectLinks")).toEqual([{ tasks: [9] }]);
    await press("Auto Schedule");
    expect(fields()).toEqual([{ uids: [9], fields: { mode: "auto" } }]);
    await press("Reschedule Task");
    expect(backend.sent("reschedule")).toEqual([{ uid: 9 }]);
    // Every change asks again: the pane shows the plan as it is now.
    expect(backend.sent("inspect").length).toBeGreaterThan(1);
    await press("8. Framing");
    expect(get().ui.sel).toEqual([8]);
    setUi({ sel: [9] });
    await settle();
    await press("Team Planner");
    expect(get().ui.view).toBe("teamPlanner");
  });

  it("tells what decides an automatically scheduled task", async () => {
    backend.inspection = {
      ...inspection, mode: "auto", problems: [], repairs: [], others: [],
      factors: [
        { kind: "predecessors", links: [{ task: 8, id: 8, name: "Framing", link: { ...link, lag: { value: 0, kind: "working", unit: "day" } } }] },
        { kind: "calendar", from: "2026-01-09T17:00:00", source: "resource", names: ["Ana"] },
        { kind: "summary", summary: { task: 2, id: 2, name: "Build" }, link: { task: 8, id: 8, name: "Framing", link } },
        { kind: "leveling", delay: 2880, people: [{ name: "Ana", delay: 480 }] },
        { kind: "constraint", constraint: "SNET", date: "2026-01-12T08:00:00" },
      ],
    };
    await start();
    setUi({ sel: [9], inspect: true });
    await settle();
    const text = within(pane()).getByRole("list", { name: "Factors affecting the task" }).textContent!;
    expect(text).toContain("Predecessor task8. FramingFinish-to-Start (FS)");
    expect(text).toContain("CalendarResource: AnaNo working time from Fri 09-01-26 17:00 until the start.");
    expect(text).toContain("Summary task2. BuildIts link holds this task too: 8. Framing, Finish-to-Start (FS), 2 days lag");
    expect(text).toContain("The task waits 2 edays");
    expect(text).toContain("Ana begins 1 day after the task does.");
    expect(text).toContain("Start No Earlier Than");
    expect(within(pane()).queryByRole("region", { name: "Problems" })).toBeNull();
    // A task set by hand that is in place can still be handed back to its links.
    backend.inspection = { ...inspection, problems: [], repairs: ["autoSchedule"] };
    setUi({ sel: [8] });
    await settle();
    setUi({ sel: [9] });
    await settle();
    expect(within(pane()).getByRole("region", { name: "Options" }).textContent).toBe("OptionsAuto Schedule");
  });

  it("has Respect Links on the Task tab for manually scheduled tasks", async () => {
    backend.state.tasks.find((t) => t.uid === 9)!.mode = "manual";
    await start();
    expect(button("Respect Links")).toHaveProperty("disabled", true);
    setUi({ sel: [8] });
    await settle();
    expect(button("Respect Links")).toHaveProperty("disabled", true);
    setUi({ sel: [8, 9] });
    await settle();
    fireEvent.click(button("Respect Links"));
    await settle();
    expect(backend.sent("respectLinks")).toEqual([{ tasks: [8, 9] }]);
  });
});
