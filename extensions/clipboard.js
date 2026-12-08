export const meta = {
    api: 1,
    name: "clipboard",
    title: "Clipboard history",
    keyword: "cb",
    uses: ["clipboard-history"],
    wait_ms: 0,
};

const DAY = 86400;
const MAX_ROWS = 200;
// 1行目の文字数の上限(越えたら`…`)
const NAME_CHARS = 100;
const MONTHS = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
// 本体(Rust)の空白と同じ文字(UnicodeのWhite_Space)
const SPACES = new Set([0x09, 0x0a, 0x0b, 0x0c, 0x0d, 0x20, 0x85, 0xa0, 0x1680, 0x2000, 0x2001, 0x2002, 0x2003, 0x2004, 0x2005,
    0x2006, 0x2007, 0x2008, 0x2009, 0x200a, 0x2028, 0x2029, 0x202f, 0x205f, 0x3000]);
const isSpace = code => SPACES.has(code);

function trim(text) {
    let start = 0, end = text.length;
    while (start < end && isSpace(text.charCodeAt(start))) start++;
    while (end > start && isSpace(text.charCodeAt(end - 1))) end--;
    return text.slice(start, end);
}

function words(text) {
    const out = [];
    let word = "";
    for (let i = 0; i < text.length; i++) {
        if (isSpace(text.charCodeAt(i))) {
            if (word) out.push(word);
            word = "";
        } else {
            word += text[i];
        }
    }
    if (word) out.push(word);
    return out;
}

function civil(day) {
    const date = new Date(day * DAY * 1000);
    return [date.getUTCFullYear(), date.getUTCMonth() + 1, date.getUTCDate()];
}

// `just now`, `N min ago`, `N h ago`(同じ日), `yesterday`, 日付
function ago(now, at, offset) {
    const diff = Math.max(0, now - at);
    if (diff < 60) return "just now";
    if (diff < 3600) return `${Math.floor(diff / 60)} min ago`;
    const day = t => Math.floor((t + offset) / DAY);
    const today = day(now), then = day(at);
    if (then === today) return `${Math.floor(diff / 3600)} h ago`;
    if (then + 1 === today) return "yesterday";
    const [y, m, d] = civil(then);
    const [thisYear] = civil(today);
    return y === thisYear ? `${MONTHS[m - 1]} ${d}` : `${MONTHS[m - 1]} ${d}, ${y}`;
}

// 最初の空でない行(行の区切りは改行. 行末のCRは空白として除く). 長ければ省く.
function firstLine(text) {
    let line = "";
    for (const part of text.split("\n")) {
        line = trim(part);
        if (line) break;
    }
    const chars = Array.from(line);
    return chars.length > NAME_CHARS ? chars.slice(0, NAME_CHARS).join("") + "…" : line;
}

function lineCount(text) {
    const body = trim(text);
    return body === "" ? 0 : body.split("\n").length;
}

// パスの(名前, 親フォルダー)
function split(path) {
    let end = path.length;
    while (end > 0 && (path[end - 1] === "\\" || path[end - 1] === "/")) end--;
    const p = path.slice(0, end);
    const i = Math.max(p.lastIndexOf("\\"), p.lastIndexOf("/"));
    return i >= 0 ? [p.slice(i + 1), p.slice(0, i)] : [p, ""];
}

function row(entry, now, offset) {
    const when = ago(now, entry.at, offset);
    const item = {
        id: String(entry.id),
        tag: "paste",
        actions: [
            { title: "Paste", run: "paste" },
            { title: "Copy", run: "copy" },
            { title: "Delete from history", run: "remove" },
        ],
    };
    if (entry.files.length === 0) {
        const count = lineCount(entry.text);
        item.title = firstLine(entry.text);
        item.subtitle = `Text · ${when}` + (count > 1 ? ` · ${count} lines` : "");
        item.icon = "clipboard";
        return item;
    }
    const [name, parent] = split(entry.files[0]);
    item.title = entry.files.length > 1 ? `${name} +${entry.files.length - 1}` : name;
    item.subtitle = `${entry.available ? "File" : "Unavailable"} · ${when} · ${parent}`;
    item.icon = entry.available ? { file: entry.files[0] } : "clipboard";
    return item;
}

export function search(query, ctx) {
    const terms = words(query).map(word => word.toLowerCase());
    const clock = ctx.now();
    return ctx.clipboardHistory({ limit: MAX_ROWS })
        .filter(entry => {
            // 文字は本文, ファイルはパス
            const text = (entry.files.length ? entry.files.join("\n") : entry.text).toLowerCase();
            return terms.every(term => text.includes(term));
        })
        .slice(0, MAX_ROWS)
        .map(entry => row(entry, clock.time, clock.utcOffset));
}

export function paste(row) {
    return { clipboardHistory: { paste: Number(row.id) } };
}

export function copy(row) {
    return { clipboardHistory: { copy: Number(row.id) } };
}

export function remove(row) {
    return { clipboardHistory: { delete: Number(row.id) } };
}
