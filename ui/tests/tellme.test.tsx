import { act, fireEvent, render, screen, within } from "@testing-library/react";
import { beforeEach, describe, expect, it } from "vitest";
import { App } from "../src/App";
import { matches, type Found } from "../src/parts/TellMe";
import { get, setUi } from "../src/store";
import { backend } from "./backend";

const settle = () => act(async () => {});
async function ask(text: string) {
  const box = screen.getByRole<HTMLInputElement>("combobox", { name: "Search commands" });
  fireEvent.focus(box);
  fireEvent.change(box, { target: { value: text } });
  await settle();
  return box;
}
/** The commands found; the entry that leads to the help texts stands after them. */
const found = () => within(screen.getByRole("listbox", { name: "Commands" })).queryAllByRole("option").map((o) => o.textContent).filter((t) => !t?.startsWith("Search the help for"));
async function start() {
  render(<App />);
  await screen.findByText("12 tasks");
}

beforeEach(() => setUi({ view: "gantt", tab: "Task", ribbon: true, file: false, sel: [], dialog: null, menu: null, toast: null, compare: null, filePage: null }));

describe("command search", () => {
  it("ranks a name that begins with the text first, and needs every word", () => {
    const c = (name: string, where: string, off = false): Found => ({ name, where, tip: "", off, run: () => {} });
    const all = [c("Set Baseline…", "Project > Schedule > Set Baseline"), c("Baseline", "Gantt Format > Bar Styles"), c("Clear Baseline…", "Project > Schedule > Set Baseline", true), c("Layout", "Gantt Format > Format")];
    expect(matches(all, "base").map((x) => x.name)).toEqual(["Baseline", "Set Baseline…", "Clear Baseline…"]);
    expect(matches(all, "baseline project").map((x) => x.name)).toEqual(["Set Baseline…", "Clear Baseline…"]);
    expect(matches(all, "  ")).toEqual([]);
    expect(matches(all, "zebra")).toEqual([]);
  });

  it("finds commands of other tabs, inside menus too, and says where they are", async () => {
    await start();
    await ask("visual");
    expect(found()).toEqual(["Visual ReportsReport > Export"]);
    await ask("clear baseline");
    expect(found()).toEqual(["Clear Baseline…Project > Schedule > Set Baseline"]);
    await ask("slack");
    expect(found()[0]).toBe("SlackGantt Format > Bar Styles");
    await ask("qqqq");
    expect(found()).toEqual([]);
    expect(screen.getByText("No command is called that.")).toBeTruthy();
  });

  it("runs the chosen command with Enter or a click, and puts the box away", async () => {
    await start();
    const box = await ask("visual");
    fireEvent.keyDown(box, { key: "Enter" });
    await settle();
    expect(get().ui.dialog).toEqual({ kind: "visualReports" });
    expect(box.value).toBe("");
    expect(screen.queryByRole("listbox", { name: "Commands" })).toBeNull();
    setUi({ dialog: null });
    // A check box of another tab is switched by its name.
    expect(get().ui.critical).toBe(false);
    await ask("critical tasks");
    fireEvent.click(within(screen.getByRole("listbox", { name: "Commands" })).getAllByRole("option")[0]);
    await settle();
    expect(get().ui.critical).toBe(true);
    // The arrow keys move through the list.
    const again = await ask("baseline");
    const second = found()[1];
    fireEvent.keyDown(again, { key: "ArrowDown" });
    expect(within(screen.getByRole("listbox", { name: "Commands" })).getByRole("option", { selected: true }).textContent).toBe(second);
    fireEvent.keyDown(again, { key: "Escape" });
  });

  it("shows a command that cannot be used now as such and does not run it", async () => {
    await start();
    const box = await ask("open subproject");
    expect(found()).toEqual(["Open SubprojectProject > Insert (not available now)"]);
    fireEvent.keyDown(box, { key: "Enter" });
    await settle();
    expect(backend.sent("subprojectPath")).toEqual([]);
    expect(screen.getByRole("listbox", { name: "Commands" })).toBeTruthy();
  });

  it("offers suggestions while empty, and names the best match", async () => {
    await start();
    await ask("");
    const list = () => screen.getByRole("listbox", { name: "Commands" });
    expect(within(list()).getByText("Suggestions")).toBeTruthy();
    expect(found()).toEqual(["Critical TasksGantt Format > Bar Styles", "Change Working TimeProject > Properties", "Project InformationProject > Properties"]);
    await ask("set baseline");
    expect(within(list()).getByText("Best match")).toBeTruthy();
    expect(found()[0]).toBe("Set Baseline…Project > Schedule > Set Baseline");
    await ask("baseli");
    expect(within(list()).queryByText("Best match")).toBeNull();
    expect(within(list()).getByText("Commands")).toBeTruthy();
  });

  it("is reached with Alt+Q", async () => {
    await start();
    fireEvent.keyDown(window, { key: "q", altKey: true });
    expect(document.activeElement).toBe(screen.getByRole("combobox", { name: "Search commands" }));
  });

  it("finds the commands of the File page and runs them", async () => {
    await start();
    const option = (name: string) => within(screen.getByRole("listbox", { name: "Commands" })).getAllByRole("option").find((o) => o.textContent === name)!;
    // Saving under another name asks where, and saves there.
    backend.saved = "C:/plans";
    await ask("save as");
    expect(found()[0]).toBe("Save As…File");
    fireEvent.click(option("Save As…File"));
    await settle();
    expect(backend.sent("save")).toEqual([{ path: `C:/plans/${backend.state.properties.title}.csv` }]);
    expect(backend.kinds).toEqual(["regatta", "mpp"]);
    // An export of the Export page, found by what it is or by what it is for.
    await ask("spreadsheet");
    expect(found()).toContain("CSVFile > Export");
    await ask("project xml");
    fireEvent.click(option("Microsoft Project XMLFile > Export"));
    await settle();
    expect(backend.sent("export")).toMatchObject([{ kind: "xml" }]);
    // A page of the File page opens on that page.
    await ask("template");
    expect(found()).toEqual(["NewFile"]);
    fireEvent.click(option("NewFile"));
    await settle();
    const file = screen.getByRole("dialog", { name: "File" });
    expect(within(file).getByRole("heading", { name: "New", level: 1 })).toBeTruthy();
    expect(within(file).getByRole("button", { name: "New" }).getAttribute("aria-current")).toBe("true");
    // Going back forgets the page: File opens on Info again.
    fireEvent.click(within(file).getByRole("button", { name: "Back" }));
    await settle();
    expect(get().ui.filePage).toBeNull();
    // A name that is exactly the text is the best match, on the File page too.
    await ask("exit");
    expect(found()[0]).toBe("ExitFile");
    expect(within(screen.getByRole("listbox", { name: "Commands" })).getByText("Best match")).toBeTruthy();
  });
});
