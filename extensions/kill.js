export const meta = {
    api: 1,
    name: "kill",
    title: "End a process",
    keyword: "k",
    uses: ["processes", "kill"],
    itemsRefresh: "open",
    wait_ms: 0,
};

function compare(a, b) {
    // Rustの文字列比較と同じようにUnicodeのコードポイント順で比べる.
    const left = Array.from(a.toLowerCase(), c => c.codePointAt(0));
    const right = Array.from(b.toLowerCase(), c => c.codePointAt(0));
    const different = left.findIndex((point, i) => point !== right[i]);
    if (different >= 0 && different < right.length) return left[different] - right[different];
    return left.length - right.length;
}

function processRow(group, titles) {
    const { exe, pids } = group;
    const count = pids.length;
    const prefix = exe + (count > 1 ? ` ×${count}` : "") + " · ";
    const extra = titles.length > 2 ? ` +${titles.length - 2}` : "";
    const subtitle = (first = 0) => titles.length === 0 ? prefix + "No window"
        : prefix + titles[first] + (titles.length > 1 ? `, ${titles[first === 0 ? 1 : 0]}` : "") + extra;
    return {
        subtitle: subtitle(),
        words: [exe, ...titles.map((title, index) => ({ word: title, subtitle: subtitle(index) }))],
        tag: { text: count > 1 ? `kill ${count}` : "kill", warn: true },
    };
}

function explorerRow(exe, { action, folders }, titles) {
    const captions = {
        close: `Closes ${folders} folder ${folders === 1 ? "window" : "windows"} · desktop and taskbar stay`,
        kill: "Not responding · ends folder windows only · desktop and taskbar stay",
        restart: "Not responding · restarts Explorer · desktop and taskbar disappear for a few seconds",
    };
    return { subtitle: captions[action], words: [exe, ...titles], tag: { text: action, warn: true } };
}

export function items(ctx) {
    const groups = new Map();
    for (const process of ctx.processes()) {
        const key = process.name.toLowerCase();
        if (key === "explorer.exe" && !process.explorer) continue;
        if (!groups.has(key)) {
            groups.set(key, { exe: key === "explorer.exe" ? key : process.name, path: "", description: "",
                windows: [], pids: [], explorer: process.explorer });
        }
        const group = groups.get(key);
        if (!group.path && process.path) {
            group.path = process.path;
            group.description = process.description;
        }
        group.pids.push(process.pid);
        process.titles.forEach((title, i) => {
            group.windows.push({ title, order: process.windowOrder?.[i] ?? group.windows.length });
        });
    }
    const rows = Array.from(groups, ([id, group]) => {
        const titles = group.windows.sort((a, b) => a.order - b.order).map(window => window.title);
        const row = group.explorer ? explorerRow(group.exe, group.explorer, titles) : processRow(group, titles);
        return {
            ...row, id, title: group.description.trim() ? group.description : group.exe,
            value: group.pids.join(","),
            icon: { file: group.path },
            actions: [{ title: "End", run: "end" }],
        };
    });
    rows.sort((a, b) => (a.words.length === 1) - (b.words.length === 1)
        || compare(a.title, b.title) || compare(a.id, b.id));
    return { rows, select: null };
}

export function end(row) {
    return { kill: row.value.split(",").map(Number), close: true };
}
