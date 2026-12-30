import { act, fireEvent, render, screen, waitFor, within } from "@testing-library/react";
import { beforeEach, describe, expect, it } from "vitest";
import { App } from "../src/App";
import { pieces, search, TOPICS } from "../src/help";
import { commands } from "../src/parts/TellMe";
import { get, setUi } from "../src/store";

async function start() {
  render(<App />);
  await screen.findByText("12 tasks");
}
beforeEach(() => {
  setUi({ view: "gantt", tab: "Task", ribbon: true, file: false, sel: [], dialog: null, menu: null, toast: null, compare: null });
});

describe("help", () => {
  it("has a Help tab, as Microsoft Project has, with Help, the shortcuts and About", async () => {
    await start();
    const tabs = within(screen.getByRole("tablist", { name: "Ribbon" })).getAllByRole("tab").map((t) => t.textContent);
    expect(tabs).toEqual(["Task", "Resource", "Report", "Project", "View", "Gantt Format", "Help"]);
    fireEvent.click(screen.getByRole("tab", { name: "Help" }));
    const group = within(screen.getByRole("group", { name: "Help" }));
    expect(group.getAllByRole("button").map((b) => b.textContent)).toEqual(["Help", "Keyboard Shortcuts", "About"]);
    fireEvent.click(group.getByRole("button", { name: "Keyboard Shortcuts" }));
    expect(screen.getByRole("dialog", { name: "Keyboard and Mouse" })).toBeTruthy();
    act(() => setUi({ dialog: null }));
    fireEvent.click(group.getByRole("button", { name: "About" }));
    const about = within(screen.getByRole("dialog", { name: "About Regatta" }));
    expect(about.getByText(/^Regatta \d+\.\d+\.\d+$/)).toBeTruthy();
    expect(about.getByText(/not made by, endorsed by or connected with Microsoft/)).toBeTruthy();
    expect(about.getByText(/mpp-reader, copyright XB Software, under the GNU Lesser General Public License/)).toBeTruthy();
    // The licences of this program and of all that is in it, whole.
    fireEvent.click(about.getByRole("button", { name: "Show the licences" }));
    const licences = within(screen.getByRole("dialog", { name: "Licences" }));
    const which = licences.getByRole("combobox", { name: "Licence of" }) as HTMLSelectElement;
    const text = () => licences.getByLabelText("Text of the licence").textContent;
    const says: Record<string, RegExp[]> = {
      "Regatta: MIT": [/Permission is hereby granted, free of charge/],
      "Regatta: Apache 2.0": [/Apache License\s+Version 2\.0/],
      "Libraries of others: what they ask for": [/mpp-reader/, /Mozilla Public License/],
      "Libraries of others: all of them, with their licences": [/mpp-reader 0\.2\.0: LGPL-3\.0-or-later/, /react-dom/, /tauri/],
      "mpp-reader: LGPL 3": [/GNU LESSER GENERAL PUBLIC LICENSE\s+Version 3, 29 June 2007/, /for the\s+Library\.\s*$/],
      "mpp-reader: GPL 3, which the LGPL adds to": [/GNU GENERAL PUBLIC LICENSE\s+Version 3, 29 June 2007/, /END OF TERMS AND CONDITIONS/],
    };
    expect([...which.options].map((o) => o.text)).toEqual(Object.keys(says));
    for (const [name, all] of Object.entries(says)) {
      fireEvent.change(which, { target: { value: [...which.options].find((o) => o.text === name)!.value } });
      for (const x of all) await waitFor(() => expect(text()).toMatch(x));
    }
  });

  it("opens with F1, lists the topics, shows the chosen one and narrows the list by what is typed", async () => {
    await start();
    fireEvent.keyDown(window, { key: "F1" });
    const dialog = within(await screen.findByRole("dialog", { name: "Help" }));
    const topics = () => within(dialog.getByRole("listbox", { name: "Help topics" })).queryAllByRole("option").map((o) => o.textContent);
    expect(topics()).toEqual(TOPICS.map((t) => t.title));
    // The first topic shows.
    expect(dialog.getByRole("article", { name: "Getting started" })).toBeTruthy();
    fireEvent.click(dialog.getByRole("option", { name: "Linking tasks" }));
    expect(within(dialog.getByRole("article", { name: "Linking tasks" })).getByText(/3SS starts together with row 3/)).toBeTruthy();
    // Every word typed has to be in the text; a topic with a word in its title comes first.
    fireEvent.change(dialog.getByRole("searchbox", { name: "Search help" }), { target: { value: "baseline" } });
    expect(topics()[0]).toBe("Baselines and progress");
    expect(topics().length).toBeLessThan(TOPICS.length);
    expect(dialog.getByRole("article", { name: "Baselines and progress" })).toBeTruthy();
    fireEvent.change(dialog.getByRole("searchbox", { name: "Search help" }), { target: { value: "zebra crossing" } });
    expect(topics()).toEqual([]);
    expect(dialog.getByText("No help text holds that.")).toBeTruthy();
  });

  it("leads from a command named in a text to the tab it is on", async () => {
    await start();
    act(() => setUi({ dialog: { kind: "help", search: "subproject" } }));
    const dialog = within(await screen.findByRole("dialog", { name: "Help" }));
    expect(dialog.getByRole<HTMLInputElement>("searchbox", { name: "Search help" }).value).toBe("subproject");
    fireEvent.click(dialog.getByRole("button", { name: "Project > Insert as Copy" }));
    expect(screen.queryByRole("dialog")).toBeNull();
    expect(get().ui.tab).toBe("Project");
    act(() => setUi({ dialog: { kind: "help", search: "exchange" } }));
    fireEvent.click(within(await screen.findByRole("dialog", { name: "Help" })).getAllByRole("button", { name: "File > Export" })[0]);
    expect(get().ui.file).toBe(true);
  });

  it("offers the help texts on what was typed in the search box, under the commands", async () => {
    await start();
    const box = screen.getByRole("combobox", { name: "Search commands" });
    fireEvent.focus(box);
    fireEvent.change(box, { target: { value: "baseline" } });
    const list = within(await screen.findByRole("listbox", { name: "Commands" }));
    const all = () => list.getAllByRole("option").map((o) => o.textContent);
    await waitFor(() => expect(all().length).toBeGreaterThan(1));
    expect(all().at(-1)).toBe('Search the help for "baseline"');
    fireEvent.mouseDown(list.getByRole("option", { name: 'Search the help for "baseline"' }));
    fireEvent.click(list.getByRole("option", { name: 'Search the help for "baseline"' }));
    const dialog = within(await screen.findByRole("dialog", { name: "Help" }));
    expect(dialog.getByRole("article", { name: "Baselines and progress" })).toBeTruthy();
  });

  it("names only commands that exist, where they are", async () => {
    await start();
    fireEvent.focus(screen.getByRole("combobox", { name: "Search commands" }));
    await waitFor(() => expect(commands().length).toBeGreaterThan(50));
    const known = commands();
    const plain = (s: string) => s.replace("…", "").trim();
    const missing: string[] = [];
    for (const topic of TOPICS) {
      for (const piece of topic.text.flatMap(pieces)) {
        if ("text" in piece) continue;
        // A command, or a menu of the ribbon: its entries say where they are, ending in the menu's name.
        const onTab = (c: { where: string }) => c.where === piece.tab || c.where.startsWith(`${piece.tab} >`);
        const there = known.some((c) => onTab(c) && (plain(c.name) === plain(piece.command) || c.where.endsWith(`> ${piece.command}`)));
        if (!there) missing.push(`${topic.id}: ${piece.tab} > ${piece.command}`);
      }
    }
    expect(missing).toEqual([]);
    // Each topic has a title of its own and something to say.
    expect(new Set(TOPICS.map((t) => t.id)).size).toBe(TOPICS.length);
    expect(TOPICS.every((t) => t.text.length > 0)).toBe(true);
    expect(search("").length).toBe(TOPICS.length);
    expect(pieces("Use [Task > Link] now.")).toEqual([{ text: "Use " }, { tab: "Task", command: "Link" }, { text: " now." }]);
  });
});
