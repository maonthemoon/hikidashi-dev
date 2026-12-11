const primary = { id: 1, w: 1280, h: 800, primary: true, work: { x: 0, y: 0, w: 1280, h: 760 } };
const secondary = { id: 2, w: 1920, h: 1080, primary: false, work: { x: 1280, y: 0, w: 1920, h: 1040 } };
const notes = { exe: "C:\\Windows\\notepad.exe", app: "Notepad", document: "C:\\Notes\\agenda.txt",
    display: 1, x: 80, y: 40, w: 600, h: 550, state: "normal" };
const folder = { exe: "C:\\Windows\\explorer.exe", app: "File Explorer", document: "C:\\Notes",
    display: 2, x: 1000, y: 480, w: 840, h: 500, state: "max" };
const exampleData = { workspaces: [
    { name: "測定の日", saved: Date.UTC(2026, 11, 4, 12) / 1000, displays: [primary],
        windows: [{ ...notes, document: null }] },
    { name: "午後の会議", saved: Date.UTC(2026, 11, 9, 12) / 1000, displays: [primary, secondary],
        windows: [notes, folder] },
] };
const exampleWindows = [
    notes, { ...folder, x: folder.x + secondary.work.x },
    { ...notes, state: "min" },
];

export const meta = {
    api: 1,
    name: "workspace",
    title: "Workspaces",
    keyword: "ws",
    uses: ["windows"],
    wait_ms: 0,
    examples: [
        { input: "", data: exampleData, detail: true, expect: [
            { title: "午後の会議", subtitle: "2 windows · 2 displays · saved 12/9", icon: "window", tag: "workspace" },
            { title: "測定の日", subtitle: "1 windows · 1 display · saved 12/4" },
            { title: "Save current layout…", enter: "none" },
        ] },
        { input: "測定", data: exampleData, windows: exampleWindows, displays: [primary, secondary],
            expect: ["Save current layout as “測定”", "測定の日"] },
        { input: "朝の仕事", data: exampleData, windows: exampleWindows, displays: [primary, secondary],
            expect: [{ title: "Save current layout as “朝の仕事”", subtitle: "2 windows on 2 displays: Notepad, File Explorer" }],
            action: "save", expectMessage: "Saved 朝の仕事 · 2 windows" },
        { input: "午後の会議", data: exampleData, windows: exampleWindows, displays: [primary, secondary],
            expect: ["Replace “午後の会議”", "午後の会議"], action: "save", expectMessage: "Saved 午後の会議 · 2 windows" },
        { input: "", data: exampleData, displays: [primary], action: "restore", expectArrange: [
            { exe: notes.exe, document: notes.document, open: true, x: 80, y: 40, w: 600, h: 550, state: "normal" },
            { exe: folder.exe, document: folder.document, open: true, x: 440, y: 260, w: 840, h: 500, state: "max" },
        ] },
        { input: "many", data: exampleData, windows: Array.from({ length: 101 }, (_, i) => ({ ...notes, title: "Window " + i })),
            displays: [primary], action: "save", expectMessage: "Saved many · 100 windows" },
    ],
};

function savedWorkspaces(ctx) {
    return ctx.data()?.workspaces ?? [];
}

function activeWindows(ctx, documents) {
    return ctx.windows({ documents }).filter(window => window.state !== "min");
}

function displayCount(count) {
    return count + (count === 1 ? " display" : " displays");
}

function savedDate(time, utcOffset) {
    const date = new Date((time + utcOffset) * 1000);
    return date.getUTCMonth() + 1 + "/" + date.getUTCDate();
}

function entry(workspace, utcOffset) {
    const { name, displays, windows, saved } = workspace;
    return {
        id: "workspace:" + name,
        title: name,
        subtitle: windows.length + " windows · " + displayCount(displays.length) + " · saved " + savedDate(saved, utcOffset),
        icon: "window",
        tag: "workspace",
        hint: "Restore workspace",
        actions: [
            { title: "Restore workspace", run: "restore" },
            { title: "Delete workspace", run: "remove", confirm: "Press Enter again to delete" },
        ],
    };
}

export function search(query, ctx) {
    const name = query.trim();
    const workspaces = savedWorkspaces(ctx);
    const needle = name.toLowerCase();
    const { utcOffset } = ctx.now();
    const rows = workspaces.filter(workspace => workspace.name.toLowerCase().includes(needle))
        .sort((a, b) => (b.name === name) - (a.name === name) || b.saved - a.saved)
        .map(workspace => entry(workspace, utcOffset));
    if (!name) {
        rows.push({
            id: "save",
            title: "Save current layout…",
            subtitle: "Type a name after ws to save the windows that are open now",
            icon: "add",
            tag: "",
            enter: "none",
        });
        return rows;
    }

    const windows = activeWindows(ctx, false);
    const displays = new Set(windows.map(window => window.display));
    const apps = Array.from(new Set(windows.map(window => window.app)));
    const names = apps.slice(0, 5).join(", ") + (apps.length > 5 ? ", …" : "");
    const count = windows.length + " windows on " + displayCount(displays.size);
    rows.unshift({
        id: "save:" + name,
        title: workspaces.some(workspace => workspace.name === name) ?
            "Replace “" + name + "”" : "Save current layout as “" + name + "”",
        subtitle: names ? count + ": " + names : count,
        icon: "add",
        tag: "",
        hint: "Save current layout…",
        actions: [{ title: "Save current layout…", run: "save" }],
    });
    return rows;
}

export function save(row, ctx) {
    const name = row.id.slice("save:".length);
    const windows = activeWindows(ctx, true);
    const savedWindows = windows.slice(0, ctx.maxArrangeWindows);
    const ids = new Set(savedWindows.map(window => window.display));
    const screens = ctx.displays().filter(display => ids.has(display.id));
    const byId = new Map(screens.map(display => [display.id, display]));
    if (screens.length !== ids.size) return { message: "Could not identify a display" };

    const workspace = {
        name, saved: ctx.now().time,
        displays: screens.map(({ id, w, h }) => ({ id, w, h })),
        windows: savedWindows.map(({ exe, app, document, display, x, y, w, h, state }) => {
            const work = byId.get(display).work;
            return { exe, app, document, display, x: x - work.x, y: y - work.y, w, h, state };
        }),
    };
    const workspaces = [workspace, ...savedWorkspaces(ctx).filter(saved => saved.name !== name)];
    return { data: { workspaces }, message: "Saved " + name + " · " + savedWindows.length + " windows", refresh: true };
}

function documentName(document) {
    if (/^[a-z][a-z\d+.-]*:\/\//i.test(document) && !/^[a-z]:/i.test(document)) {
        return document.replace(/^[^:]+:\/\//, "");
    }
    return document.replace(/[\\/]+$/, "").split(/[\\/]/).pop();
}

export function detail(row, ctx) {
    const workspace = savedWorkspaces(ctx).find(workspace => "workspace:" + workspace.name === row.id);
    if (!workspace) return "";
    return [
        ...workspace.windows.map(({ app, document }) => document ? app + "  " + documentName(document) : app),
        "Opens the apps, files, folders and pages, and puts each window back.",
    ].join("\n");
}

export function restore(row, ctx) {
    const workspace = savedWorkspaces(ctx).find(workspace => "workspace:" + workspace.name === row.id);
    if (!workspace) return { message: "This workspace is no longer saved", refresh: true };
    const displays = ctx.displays();
    const arrange = [];
    for (const { exe, document, display, x, y, w, h, state } of workspace.windows) {
        const bounds = ctx.workspaceBounds({
            relative: { x, y, w, h },
            saved: workspace.displays.find(saved => saved.id === display),
            displays,
        });
        if (!bounds) return { message: "Could not identify a display" };
        arrange.push({ exe, document, ...bounds, state, open: true });
    }
    return { name: workspace.name, arrange };
}

export function remove(row, ctx) {
    const workspaces = savedWorkspaces(ctx).filter(workspace => "workspace:" + workspace.name !== row.id);
    return { data: { workspaces }, message: "Deleted " + row.title, refresh: true };
}
