export const meta = {
    api: 1,
    name: "calendar",
    title: "Calendar",
    keyword: "cal",
    uses: ["calendar"],
    wait_ms: 0,
};

const DAY = 86400;
// 何も打っていないときに出す過去の日数と, 打ったときに探す前後の日数
const LIST_PAST_DAYS = 7;
const SEARCH_DAYS = 14;
const MAX_ROWS = 200;
const VISIBLE_ROWS = 8;
const WEEKDAYS = ["Sun", "Mon", "Tue", "Wed", "Thu", "Fri", "Sat"];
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

const dayOf = seconds => Math.floor(seconds / DAY);
const pad = (n, width = 2) => String(n).padStart(width, "0");

// 英字は小文字に, 全角の英数字と記号は半角にそろえる.
function lower(text) {
    let out = "";
    for (const c of text) {
        let point = c.codePointAt(0);
        if (point >= 0xff01 && point <= 0xff5e) point -= 0xfee0;
        out += String.fromCodePoint(String.fromCodePoint(point).toLowerCase().codePointAt(0));
    }
    return out;
}

// Unicodeのコードポイントの順で比べる.
function compare(a, b) {
    const left = Array.from(a, c => c.codePointAt(0));
    const right = Array.from(b, c => c.codePointAt(0));
    for (let i = 0; i < Math.min(left.length, right.length); i++) {
        if (left[i] !== right[i]) return left[i] - right[i];
    }
    return left.length - right.length;
}

// 同じ日を何度も年月日にするので, 1回の検索の中で覚えておく.
const civilDays = new Map();

function civil(day) {
    let parts = civilDays.get(day);
    if (!parts) {
        const date = new Date(day * DAY * 1000);
        parts = [date.getUTCFullYear(), date.getUTCMonth() + 1, date.getUTCDate()];
        civilDays.set(day, parts);
    }
    return parts;
}

function isoDate(day) {
    const [y, m, d] = civil(day);
    return `${pad(y, 4)}-${pad(m)}-${pad(d)}`;
}

// `YYYY-MM-DDTHH:MM`(現地時間)を, 現地時間をUTCとみなした秒にする.
function seconds(iso) {
    const n = (start, end) => Number(iso.slice(start, end));
    return Date.UTC(n(0, 4), n(5, 7) - 1, n(8, 10), n(11, 13), n(14, 16)) / 1000;
}

const weekday = day => WEEKDAYS[((day + 4) % 7 + 7) % 7];

function dateLabel(day) {
    const [, m, d] = civil(day);
    return `${m}/${d} (${weekday(day)})`;
}

// Yesterday, Today, Tomorrow. それ以外は過去なら`Mon 11/30`, 先なら`12/4 (Fri)`
function dayLabel(start, today) {
    const day = dayOf(start);
    if (day === today) return "Today";
    if (day === today + 1) return "Tomorrow";
    if (day === today - 1) return "Yesterday";
    if (day < today) {
        const [, m, d] = civil(day);
        return `${weekday(day)} ${m}/${d}`;
    }
    return dateLabel(day);
}

function hm(t) {
    const s = ((t % DAY) + DAY) % DAY;
    return `${Math.floor(s / 3600)}:${pad(Math.floor((s % 3600) / 60))}`;
}

// 60分までは`30 min`, それより長ければ`1 h 30 min`, `2 h`
function duration(secs) {
    const min = Math.trunc(secs / 60);
    if (min <= 0) return null;
    if (min <= 60) return `${min} min`;
    const h = Math.floor(min / 60), m = min % 60;
    return m === 0 ? `${h} h` : `${h} h ${m} min`;
}

function firstLine(e) {
    const when = e.allDay ? "All day" : hm(e.startAt);
    const subject = trim(e.subject);
    return subject ? `${when} ${subject}` : when;
}

function secondLine(e, today) {
    const parts = [dayLabel(e.startAt, today)];
    const location = trim(e.location);
    if (location) parts.push(location);
    if (!e.allDay) {
        const length = duration(e.endAt - e.startAt);
        if (length) parts.push(length);
    }
    return parts.join(" · ");
}

// コピーする1行: `11/28 (Fri) 10:00-11:00 定例 @ 会議室A`
function copyLine(e) {
    const when = e.allDay ? "All day" : `${hm(e.startAt)}-${hm(e.endAt)}`;
    let text = `${dateLabel(dayOf(e.startAt))} ${when}`;
    const subject = trim(e.subject);
    if (subject) text += ` ${subject}`;
    const location = trim(e.location);
    if (location) text += ` @ ${location}`;
    return text;
}

// 範囲は終端を含まない. 長さが0の予定は始まりの時刻で決める.
const overlaps = (e, from, to) => e.startAt < to && (e.endAt > from || e.startAt >= from);

function note(title, subtitle = "", warn = false) {
    return { title, subtitle, icon: "calendar", tag: { text: "", warn }, enter: "none" };
}

// 読んだ時刻: 今日なら`09:05`, それ以外は`12/1 09:05`
function readTime(readAt, offset, today) {
    const local = readAt + offset;
    const s = ((local % DAY) + DAY) % DAY;
    const time = `${pad(Math.floor(s / 3600))}:${pad(Math.floor((s % 3600) / 60))}`;
    if (dayOf(local) === today) return time;
    const [, m, d] = civil(dayOf(local));
    return `${m}/${d} ${time}`;
}

function row(e, now, today) {
    const item = {
        // 繰り返しの予定はどの回も同じIDなので, 始まりも入れて回を区別する.
        id: `${e.start} ${e.id}`,
        title: firstLine(e),
        subtitle: secondLine(e, today),
        icon: "calendar",
        tag: "Outlook",
        copies: [{ label: "Copy", copy: copyLine(e) }],
        actions: [{ title: "Open in Outlook", run: "open" }],
    };
    if (e.endAt < now) item.dim = true;
    return item;
}

export function search(query, ctx) {
    civilDays.clear();
    const clock = ctx.now();
    const now = clock.time + clock.utcOffset;
    const today = dayOf(now);
    const status = ctx.calendarStatus();
    // 読んだ範囲(今日の14日前から14日後まで)を全部もらい, 空欄のときはここから絞る.
    const events = ctx.calendarEvents({ from: isoDate(today - SEARCH_DAYS), to: isoDate(today + SEARCH_DAYS) })
        .map(e => ({ ...e, startAt: seconds(e.start), endAt: seconds(e.end) }));
    if (events.length === 0 && (status.reading || status.error)) {
        const only = status.reading ? note("Reading Outlook…") : note("Outlook is not available", status.error, true);
        return { rows: [only], select: 0, top: 0 };
    }
    const terms = words(query).map(lower);
    const from = (today - (terms.length ? SEARCH_DAYS : LIST_PAST_DAYS)) * DAY;
    const to = (today + SEARCH_DAYS + 1) * DAY;
    const shown = events
        .filter(e => overlaps(e, from, to))
        .filter(e => {
            if (terms.length === 0) return true;
            const text = lower(`${e.subject}\n${e.location}`);
            return terms.every(term => text.includes(term));
        })
        .sort((a, b) => a.startAt - b.startAt || compare(a.subject, b.subject))
        .slice(0, MAX_ROWS);
    let statusLine;
    if (events.length > 0 && status.reading) {
        statusLine = "Updating from Outlook…";
    } else if (events.length > 0 && status.error) {
        statusLine = { text: `Could not read Outlook · showing appointments read at ${readTime(status.readAt, clock.utcOffset, today)}`, warn: true };
    }
    if (terms.length) {
        return { rows: shown.map(e => row(e, now, today)), status: statusLine };
    }
    if (shown.length === 0) {
        return { rows: [note("No appointments in the past 7 days or the next 14 days")], select: 0, top: 0, status: statusLine };
    }
    // まだ終わっていない最初の予定を選び(全部終わっていれば最後), 今日の予定から見せる.
    const ongoing = shown.findIndex(e => e.endAt >= now);
    const select = ongoing >= 0 ? ongoing : shown.length - 1;
    const todayIndex = shown.findIndex(e => e.startAt >= today * DAY);
    let top = todayIndex >= 0 ? todayIndex : select;
    if (select < top) top = select;
    else if (select >= top + VISIBLE_ROWS) top = select + 1 - VISIBLE_ROWS;
    return { rows: shown.map(e => row(e, now, today)), select, top, status: statusLine };
}

export function open(row) {
    return { calendar: { open: row.id.slice(row.id.indexOf(" ") + 1) } };
}
