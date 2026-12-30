/** One help text. A command is written as [Tab > Command], exactly as the ribbon or the File page names it. */
export interface Topic { id: string; title: string; text: string[] }

export const TOPICS: Topic[] = [
  {
    id: "start", title: "Getting started",
    text: [
      "A plan is a list of tasks. Type a name in the first empty row of the Gantt Chart and press Enter; type how long it takes in the Duration column (2d, 4h, 1w). The bar on the right shows when the task happens.",
      "Set the day the plan begins with [Project > Project Information]. Tasks start on that day unless a link, a date you typed or a calendar says otherwise.",
      "Save with Ctrl+S. The file is a Regatta project (.regatta) or a Microsoft Project file (.mpp), whichever you opened; [File > Save As…] makes either. [File > Open…] also reads Microsoft Project XML.",
      "Not sure where a command is? Type its name in the box at the top right (Alt+Q) and press Enter.",
    ],
  },
  {
    id: "tasks", title: "Tasks, summary tasks and milestones",
    text: [
      "Add a row above the selected one with [Task > Task], or press Insert. Delete removes the selected rows.",
      "Make a task part of the one above it with [Task > Indent]; the task above becomes a summary task that spans its subtasks, adds up their work and cost, and cannot be given a duration of its own. [Task > Outdent] moves a task back out.",
      "[Task > Summary] puts a new summary task around the selected rows. [Task > Milestone] adds a task with no duration, drawn as a diamond: a point in time worth marking.",
      "Double-click a task, or use [Task > Information], for everything about it: dates, predecessors, resources, notes, constraints and custom fields.",
      "Outline numbers follow the outline. For codes of your own, such as A.1.b, define a mask with [Project > WBS].",
    ],
  },
  {
    id: "links", title: "Linking tasks",
    text: [
      "A link says that one task waits for another. Select two or more tasks and choose [Task > Link] (Ctrl+F2): each one then starts when the one before it finishes. [Task > Unlink] removes the links of the selected tasks.",
      "You can also drag from one bar to another in the chart, or type row numbers in the Predecessors column: 3 means after row 3 finishes; 3SS starts together with row 3; 3FF finishes together; 3SF finishes when row 3 starts. Add a wait or an overlap with + or -: 3FS+2d, 3SS-1d, 3FS+50%.",
      "A task can also wait for a task of another plan: see [Project > Links Between Projects].",
      "[Gantt Format > Task Path] colours what a selected task depends on and what depends on it.",
    ],
  },
  {
    id: "scheduling", title: "How dates are worked out",
    text: [
      "An automatically scheduled task starts as early as its links, its constraint and the working time allow. Change any of these and every task after it moves; nothing needs to be recalculated by hand ([Project > Calculate Project] or F9 does it on demand).",
      "A manually scheduled task stays where you put it. Switch with [Task > Manually Schedule] and [Task > Auto Schedule].",
      "Typing a start date gives an automatic task the constraint Start No Earlier Than; typing a finish gives Finish No Earlier Than. [Task > Information] has all eight constraint types and the deadline. A deadline never moves a task: it only shows a marker and a warning when the task ends after it.",
      "Tasks that cannot slip without moving the end of the plan are critical. The Gantt Format tab can show them in red, with their slack.",
      "When a date looks wrong, select the task and choose [Task > Inspect]: it says what holds the task where it is.",
    ],
  },
  {
    id: "calendars", title: "Working time and calendars",
    text: [
      "The project calendar says which days and hours count as working time. Change it with [Project > Change Working Time]: the working week, and exceptions such as holidays, also ones that repeat.",
      "A person can have a calendar of their own, and so can a task. A duration of 2d means two working days on the calendar that applies; 2ed means two days by the clock, weekends included.",
    ],
  },
  {
    id: "resources", title: "People, materials and costs",
    text: [
      "List who and what the plan needs in the Resource Sheet, or with [Resource > Add Resource]: people (work), things that are used up (material) and plain amounts of money (cost). Give each a rate.",
      "Put them on tasks with [Task > Assign Resources], or type names in the Resource Names column: Ana, Ben[50%], Paint[3 l].",
      "Work is duration times units. What happens when you change one of the three depends on the task type (fixed units, fixed work or fixed duration) and on whether it is effort-driven; both are set in [Task > Information].",
      "Cost comes from the rates, per-use costs, fixed costs of tasks and the amounts of cost resources. The Cost table and the reports show it.",
      "Task Usage and Resource Usage show the work day by day; there the work of one assignment can be spread unevenly or given overtime.",
    ],
  },
  {
    id: "leveling", title: "When someone has too much work",
    text: [
      "A person with more work than their units allow at some time is overallocated: shown in red in the Resource Sheet and with a marker beside the tasks concerned.",
      "[Resource > Level All] delays tasks, or splits them, until nobody has too much. [Resource > Clear Leveling] takes those delays away again. [Resource > Leveling Options] decides what leveling may do.",
      "[Resource > Team Planner] shows each person's tasks in a row; drag a task to someone else or to another day.",
    ],
  },
  {
    id: "tracking", title: "Baselines and progress",
    text: [
      "Before work begins, keep a copy of the planned dates, work and cost with [Project > Set Baseline]. The Tracking Gantt then draws the plan as it was beneath the plan as it is.",
      "Record progress by typing % Complete, or actual start, finish and work; [Task > Mark on Track] sets the selected tasks to where they should be on the status date. [Project > Update Project] does this for the whole plan, and can move unfinished work to after the status date.",
      "[Gantt Format > Slippage] draws how far each task has moved from its baseline. The earned value figures in the reports compare the work done with the work planned.",
    ],
  },
  {
    id: "views", title: "Views, tables, filters and groups",
    text: [
      "The View tab switches between the Gantt Chart, Tracking Gantt, Task Usage, Network Diagram, Calendar, Resource Sheet, Resource Usage, Team Planner and Reports.",
      "[View > Tables] changes which columns the sheet shows; add single columns with [Gantt Format > Choose Columns], and give a column its own title and alignment by right-clicking its heading.",
      "[View > Filter] shows only some tasks, [View > Highlight] marks them instead, [View > Group By] gathers tasks under headings, [View > Sort] orders them and [View > Outline] shows the plan down to a level.",
      "[View > Timeline] puts a summary strip above the view; [View > Details] shows the selected task as a form below it.",
      "Fields the program does not have can be added with [Project > Custom Fields]: text, numbers, dates, flags, costs and durations, with a formula or a list of allowed values.",
    ],
  },
  {
    id: "format", title: "Changing how the chart looks",
    text: [
      "[Gantt Format > Text Styles] sets font, size and colour for kinds of rows (critical, summary, milestone tasks and so on); the Font group of the Task tab changes just the selected cells.",
      "[Gantt Format > Bar Styles] chooses what is written beside, above, below and inside the bars. [Gantt Format > Layout] sets how links are drawn, the date format on bars and the bar height. [Gantt Format > Gridlines] changes the lines of the sheet and the chart.",
      "The Gantt Chart Style gallery recolours all bars at once. [Gantt Format > Drawing] adds arrows, boxes and text to the chart.",
      "Zoom the timescale with Ctrl+wheel or the slider at the bottom right.",
    ],
  },
  {
    id: "reports", title: "Reports",
    text: [
      "The Report tab has ready reports on the plan as a whole, on resources, costs and progress. [Report > New Report] makes one of your own from charts and tables: pick the fields, the chart type and how to group.",
      "[Report > Visual Reports] writes the plan's figures to a file that a spreadsheet opens, for pivot tables.",
      "[Report > Compare Projects] opens another version of the plan and shows, row by row, what differs.",
      "To print, use [File > Export]: a PDF or a picture of the Gantt chart.",
    ],
  },
  {
    id: "files", title: "Files, and working with Microsoft Project",
    text: [
      "Regatta keeps a plan in its own file type (.regatta). While you work, a safety copy is written every half minute; after a crash you are offered it when the program starts.",
      "[File > Open…] opens Microsoft Project files (.mpp) saved by Project 2010 or newer. Anything that this program cannot show is listed when the plan opens; it stays in the file. Ctrl+S saves to that same .mpp. The first time, the file as it was is kept beside it, with \"(before Regatta)\" in its name. If the file was changed by another program since you opened it, or is open in Microsoft Project, nothing is saved over it and you are told. In Windows Explorer the setup file adds Regatta to \"Open with\" for .mpp files; a double-click opens them with the same program as before.",
      "To exchange plans with somebody who has Microsoft Project, use [File > Save As…] and choose Microsoft Project (.mpp) as the type. A plan that came from an .mpp and is saved as .regatta keeps that whole file inside, also what you have deleted since, so that nothing is lost when you save it as .mpp again. What an .mpp has no place for is listed after saving; when something in the plan cannot be written, the program says what, and no file is changed. Microsoft Project XML, under [File > Export], is the other way. A file from Project 2007 or older, or one with a password, does not open here: save it again in a newer Microsoft Project, without the password, or as XML with File > Save As > XML Format.",
      "Tasks, links, calendars, resources, assignments, baselines, costs and custom fields travel both ways. What only Regatta has, such as drawings, reports and formatting, stays in the .regatta file.",
      "[File > Export] also writes CSV for spreadsheets and JSON for scripts.",
    ],
  },
  {
    id: "several", title: "Several plans, subprojects and a resource pool",
    text: [
      "Opening a file or starting a new plan does not close the plan you have: it opens beside it in a window of its own. [View > Switch Windows] lists all windows. [View > New Window] gives one plan a second window, for example with another view; what you change in one shows in the other.",
      "[Project > Subproject] puts another plan into this one as a single task that follows that plan's file. [Project > Insert as Copy] brings the other plan's tasks in as this plan's own instead.",
      "[Project > Links Between Projects] makes a task wait for a task in another plan's file. The other plan's dates are read again when this plan is opened and with [Project > Update Subprojects].",
      "When several plans use the same people, keep the people in one plan and share them with [Resource > Resource Pool]: each plan then sees how busy they are in the others.",
    ],
  },
  {
    id: "macros", title: "Macros: doing the same steps again",
    text: [
      "A macro is a list of steps the program has watched you do once. Choose Record Macro under [View > Macros], give it a name (a letter first, then letters, digits and underscores) and, if you like, a letter to run it with Ctrl. Then do the steps and press Stop Recording in the status bar.",
      "What changes the plan is recorded, and so is which view, table, filter, group and sort is shown. Opening, saving and exporting files, undo and redo are never part of a macro.",
      "With Row references set to Relative, rows are counted from the row that is selected: record on one task, then select another and run the macro there. With Absolute (ID) the macro always works on the same row numbers.",
      "Run a macro with its Ctrl key, or choose View Macros under [View > Macros], where you can also rename it, take out single steps or delete it. Whatever a macro did is one step to undo.",
      "A macro is kept in the plan's file (This Project) or on this computer for every plan (This Computer). Macros here are not Visual Basic: macros from Microsoft Project files are not read.",
    ],
  },
  {
    id: "keys", title: "Keyboard and mouse",
    text: [
      "Ctrl+Z undoes, Ctrl+Y redoes; every change can be undone. F2 edits a cell, Ctrl+D fills down, Alt+Shift+Right and Left indent and outdent, Ctrl+F2 links, Shift+F2 opens Task Information, F1 opens this help and Alt+Q the search box.",
      "In the chart, drag a bar to move a task, its right end to change the duration, and from one bar to another to link them.",
      "The whole list is under [View > Shortcuts].",
    ],
  },
];

/** A piece of a help text: words, or a command with the tab it is on. */
export type Piece = { text: string } | { tab: string; command: string };
/** Splits a paragraph at its [Tab > Command] marks. */
export function pieces(paragraph: string): Piece[] {
  const out: Piece[] = [];
  let at = 0;
  for (const m of paragraph.matchAll(/\[([^\]>]+) > ([^\]]+)\]/g)) {
    if (m.index > at) out.push({ text: paragraph.slice(at, m.index) });
    out.push({ tab: m[1], command: m[2] });
    at = m.index + m[0].length;
  }
  if (at < paragraph.length) out.push({ text: paragraph.slice(at) });
  return out;
}

/** The help texts that hold every word asked for, those with a word in the title first. */
export function search(text: string): Topic[] {
  const words = text.toLowerCase().split(/\s+/).filter(Boolean);
  if (!words.length) return TOPICS;
  const plain = (t: Topic) => `${t.title} ${t.text.join(" ")}`.toLowerCase();
  const inTitle = (t: Topic) => words.some((w) => t.title.toLowerCase().includes(w));
  return TOPICS.filter((t) => words.every((w) => plain(t).includes(w))).sort((a, b) => Number(inTitle(b)) - Number(inTitle(a)));
}
