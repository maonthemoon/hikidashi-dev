//! AIに渡す操作スクリプトと拡張の仕様. 操作スクリプトは返事から読み取る.

use crate::router::RowKind;
use crate::scripts::{parse_header, Lang, Script};
use std::io;

const SPEC: &str = "Write one action script for Hikidashi, a Windows launcher. Return only one fenced code block containing the complete script.

Put these declarations in # comments within the first 30 lines:
# @hikidashi.title <title shown in the menu>
# @hikidashi.for <kind> [extensions ...]
# @hikidashi.file <filename>
Use exactly one @hikidashi.for line. The kind is file, folder, app, url, or text. Only file can have a space-separated extension list. Extensions ignore case and may start with a dot. Use a plain filename ending in .ps1 (PowerShell) or .py (Python). Do not use .bat, directories, or .. in the filename. Do not declare @hikidashi.keyword.

Use # @hikidashi.argument <name>[?] [options] for each user input (up to five). Add ? after the name for an optional input. If the first word of the name is folder, file, app, or url, it selects that row kind, ignoring case. Text after the kind is the display name. Any other name is a text input and may contain spaces.

For a row input, in=<place> limits the search to that location. Environment variables such as %USERPROFILE% are expanded. A place starting with ~/ or / is in WSL. For file only, add extensions such as .csv .xlsx. Quote option values containing spaces:
# @hikidashi.argument file Source report? in=\"C:\\My Docs\" .csv .xlsx
# @hikidashi.argument folder Destination in=~/projects
The selected result supplies its path or URL. Use the as typed row to pass the search text itself. WSL results supply Linux paths.

For a text input, choices= supplies comma-separated suggestions and list= names a list script or an extension's items keyword:
# @hikidashi.argument Format choices=pdf,csv
# @hikidashi.argument Team choices=\"Sales Dept,Design Dept\"
# @hikidashi.argument Contact? list=contacts
A list result supplies its value, or its title if it has no value.

The first positional argument is the selected row's value (the path, URL, or text). The following positional arguments are the user inputs in declaration order.

Use # @hikidashi.wait <start|none|output>. start launches the script and returns immediately without a notification. none closes the launcher immediately, waits in the background without a timeout, and notifies the user when the script finishes. The last output line can be included in that notification. If it is a path, clicking the notification opens it. output is the default. It waits up to 30 seconds and shows the output in the launcher. For Python, # @hikidashi.python <path> can select an interpreter. The default is py -3, with python as a fallback.

For example, to copy a file path to the clipboard:
```powershell
# @hikidashi.title Copy report path
# @hikidashi.for file pdf
# @hikidashi.file copy-report-path.ps1
# @hikidashi.wait start
param([string]$Path)
Set-Clipboard -Value $Path
```";

const EXTENSION_SPEC: &str = r#"Return one complete Hikidashi extension in a JavaScript code block. Start the file with `// file: <name>.js`. The user saves it in `{extensions_dir}` and tries it with `Test` in Settings.

Run `Hikidashi.exe --ext-test <file>` and fix failures until the report is OK with zero failed examples. Use `--online` for real requests.

Export const meta with `api: 1`, a keyword, and an optional title. Export search(query, ctx) for live results or items(ctx) for a list the launcher can search locally. If both are exported, items takes precedence. A search row has a title and optional id, subtitle, copy, url, fill, complete, and actions. The default copy is the title. An items row has a nonempty title and optional id, subtitle, words (search aliases), kind (file, folder, app, url, or text), value, and actions. Its default kind is text and its default value is the title. The default id for either kind of row is the empty string. On a search row with actions, Enter runs the first action when copy, url, and fill are omitted. On an items row with actions, Enter and clicking the row run the first action when kind is omitted.

### Row appearance and selection

Both row types accept these optional fields.

- `icon` is "calendar", "clipboard", "calc", or `{ file: "path" }` for the Windows icon of a file or application. Unknown names use the default icon and produce a warning.
- `tag` is a string or `{ text, warn? }`. It replaces the label on the right of the row. Use warn: true for the same accent color as the process list. The label is limited to 16 characters. An empty string hides it.
- `dim: true` dims the title and subtitle. `bold` and `subtitleBold` take arrays of `[start, end]` ranges, counted in Unicode code points from zero with the end excluded. Ranges are clipped to the text and overlapping ranges are merged. Items titles are bolded by the local matcher, which ignores bold.
- `enter: "none"` disables Enter on that row. The right-arrow menu still offers its actions.

In items, each entry in words is a string or `{ word, subtitle }`. If an alias with a subtitle wins the match, its subtitle is displayed and the first exact occurrence of word in it is bold. Use strings for aliases that keep the row's usual subtitle.

Both search and items can return an array or `{ rows, select?, top?, status? }`. Search shows up to 200 rows. Select and top are zero-based indices into the displayed list. Select defaults to the first row and null leaves all rows unselected. In items, select applies to an empty query. A nonempty query starts on the first match. Top sets the uppermost visible row and moves as needed to keep the selection visible. Indices beyond the end use the last row. Status is a line below the list, given as a string or `{ text, warn? }`. Use warn: true to show it in the warning color. Use a stable nonempty id to keep a manually selected search result when the same query is refreshed.

### Examples and list loading

In `meta.examples`, use input strings or `{ input, expect?, settings?, http?, services?, windows?, displays?, files?, action?, expectMessage?, detail? }`. In expect, a string checks for an exact title. A row object such as `{ title: "Write report", tag: "Due", dim: true }` checks only the fields it supplies. These objects can check id, title, subtitle, icon, tag, dim, bold, subtitleBold, enter, and items words. Items rows do not support `bold` or `expect.bold`; item title bolding is determined by the launcher's matcher. If an items expect object contains bold, Test reports that it is unsupported and does not compare that field. Use settings for test settings and secrets as strings. For network calls, include mock replies in http as `{ url, method?, status?, body? }`. You can use json in place of body. Match the URL without its query. Defaults are GET and 200. Use action to run an export on the first row and expectMessage to check for a substring in its message. Set detail: true to test detail on that row.

Use items for lists you can collect in advance, such as article titles, tasks, or people. The launcher filters these lists locally as the user types. Set `meta.itemsRefresh: "open"` to call items each time the user enters the list and show a loading row until that read finishes. Limit network requests in search to data that is unavailable locally.

Extension files named `kill.js`, `calendar.js`, and `clipboard.js` supply the built-in End a process, Calendar, and Clipboard history modes. The launcher opens each one using its `[prefix]` entry (`kill`, `calendar`, or `clipboard`) or the mode button and keeps its keyword out of extension keyword searches and help. To replace the bundled process list, use the lowercase executable filename as each row's id to preserve learned rankings. In these modes, the right-arrow menu omits the title copy. In `clipboard.js`, it also omits a first action titled Paste because Enter runs it.

The launcher loads a separate copy of the module for search, for detail, and for items and actions together. These three groups run independently and do not share top-level variables. When the user edits the query and starts another search in the same extension, the launcher cancels the running search.

Declare settings in meta.settings in display order. Each entry is { key, label?, secret?, required?, choices?, placeholder? }. Use only ASCII letters, digits, and underscores in key. The label defaults to the key. Use choices (an array of strings) for a dropdown or secret: true for a secret value. A field cannot be both. With required: true, the user must supply a nonempty value. Read string values from ctx.settings. It combines the user's extension options with decrypted secrets, which take precedence on matching keys. ctx.options contains only the options from the extension's config section. Never write secrets, request headers, or request or response bodies to logs or error messages. When including a URL in a diagnostic, omit its query.

Declare each allowed URL prefix in meta.net. Use HTTPS, or HTTP on localhost or 127.0.0.1 for local tools and tests. Use a full host and a trailing slash to constrain the prefix. Set `meta.clipboard` to `true` to read `ctx.clipboard`. Hikidashi asks for the user's permission on first use of an extension that declares clipboard or network access. meta.wait_ms delays calls to search until the user stops typing, in the range 0 to 2000 ms. It defaults to 100 ms when meta.net has any allowed prefix or any meta.run entry has typing: true. Otherwise it defaults to 0.

Declare launcher services in meta.uses as an array of names: "chatgpt", "clipboard-history", "calendar", "processes", "kill", or "windows". ChatGPT needs no permission. Clipboard history, Outlook calendar, the list of running programs, ending programs, and reading and arranging windows need permission. The launcher asks each time before ending programs.

The following service functions are synchronous and are available in search, items, detail, and actions. If you call one without declaring its service, it throws an Error such as `Add "clipboard-history" to meta.uses.`

- `ctx.now()` needs no declaration. It returns `{ time, utcOffset }`, where time is the current Unix time in seconds and utcOffset is the local time minus UTC in seconds. Add them to get local time for dates and relative times. Offline examples use the real clock with the PC's offset.

- `ctx.clipboardHistory({ limit? })` requires "clipboard-history". It returns `[{ id, available, text, files, at }]` newest first. id is a numeric history item ID that stays stable while the item is in the history. available is true for text and for file entries whose paths are still available. Text entries have an empty files array and file entries have an empty text string. at is a Unix timestamp in seconds. Images are omitted. limit defaults to 20 and is capped at 200.
- `ctx.calendarEvents({ from?, to? })` requires "calendar". Pass local dates as YYYY-MM-DD. The range starts at midnight on from and includes all of to. from defaults to today and to defaults to six days after from. Ranges longer than 31 days throw `calendarEvents: the range must be 31 days or less`. The result is `[{ id, subject, location, start, end, allDay }]` ordered by start. id is the Outlook entry ID and start and end use local YYYY-MM-DDTHH:MM. The launcher returns cached appointments and requests a refresh in the background when the cache is stale. It returns an empty array if Outlook is unavailable or has never returned appointments.
- `ctx.calendarStatus()` requires "calendar". It returns `{ readAt, reading, error }`. readAt is the last successful read time in Unix seconds, or 0. reading is true while a read is in progress, and error is the last read failure message or an empty string. When an Outlook read finishes, the launcher calls search again with the same input if the extension's search is open and the user is outside action input. A failed read is retried after the user reopens the extension's keyword or mode.
- `ctx.processes()` requires "processes". It returns `[{ pid, name, path, title, titles, description }]` using the processes shown by the built-in process list. name is the executable filename, path is its full path, titles lists visible top-level window titles, title is the first title, and description is the executable's file description. Missing strings are empty and missing titles is an empty array. Entries for explorer.exe also have `explorer: { action, folders }`, where action is "close", "kill", or "restart" and folders is the number of folder windows. explorer is null when there are no folder windows and the taskbar is responsive.
  In `kill.js`, Explorer's titles come from folder windows, and `windowOrder`, when present, gives the enumeration position of each title. Use it to preserve window order when grouping processes by executable.
- `ctx.windows()` requires "windows". It returns `[{ id, exe, title, x, y, w, h, state, display, document }]` in front-to-back order. The list includes minimized windows and excludes Hikidashi. Each id is a number for one call. exe is the full executable path. The bounds are the window's restored bounds in physical pixels. state is "normal", "max", or "min". display is the id of the display with the largest overlap with those bounds. document is null.
- `ctx.displays()` requires "windows". It returns `[{ id, x, y, w, h, work: { x, y, w, h }, scale, primary }]`. The bounds and work area use physical pixels. scale is a multiplier such as 1.25. The primary display has id 1. The other displays are ordered by x and then y.
- `ctx.data()` reads the extension's saved JSON value or returns null if there is no file. It needs no declaration. Offline examples return null.

In an offline example (including Test in Settings), set `services: { clipboardHistory?: [...], calendarEvents?: [...], calendarStatus?: {...}, processes?: [...] }` with records in the shapes above, including explorer for Explorer entries. Omitted clipboard IDs default to their positions starting at 1, and omitted available values default to true. The functions apply the clipboard limit and return all supplied calendar events for a valid range. Missing arrays default to empty and missing calendarStatus defaults to `{ readAt: 0, reading: false, error: "" }`. Declare the same meta.uses as for real data. The `--online` option uses this PC's services and reads the available calendar cache file. Clipboard history is always an empty array in `--online` tests.

Put window and display fixtures in `windows` and `displays` on the offline example itself. Both default to empty arrays. Use the same record shapes and declaration as for live data.

Declare programs in meta.run as an object keyed by command name. Use only ASCII letters, digits, underscores, and hyphens in the name. Each entry is { program, args?, typing? }. Use a program name found on PATH or an absolute path. Paths may contain environment variables such as %LOCALAPPDATA%. Use args as an array of strings, with an empty array as the default. A placeholder such as {name} can appear in an argument. Use ASCII letters, digits, and underscores inside the braces. Each substitution stays in its original argument. The launcher asks permission for the declared program and argument template. Set typing: true to allow the program to run inside search, items, and detail. It defaults to false. Use a script in the scripts folder for commands that need a shell or interpreter. Shells, interpreters, and other programs that can run arbitrary commands are rejected in meta.run. The launcher asks before it runs the script.

Call `ctx.run("name", { placeholder: value })` to wait for a declared program and get `{ code, stdout, stderr }`. The values are converted to strings. Supply a value for each placeholder and keep NUL characters out of the values. Check code for a nonzero exit status. The program runs directly with empty standard input and %USERPROFILE% as its working directory. Standard output and standard error are limited to 1 MiB each. A missing declaration, a missing value, a launch failure, or a timeout throws an Error. In an action, all declared programs can run.

Set `services.run` in each offline example to an object keyed by command name, such as `{ find: { code: 0, stdout: "result\r\n", stderr: "" } }`. Each of code, stdout, and stderr may be omitted and defaults to 0 or an empty string. Missing replies fail the example. With `--online`, programs declared with typing: true run on this PC and actions are skipped.

ctx.http({ method?, url, headers?, body? }) sends a synchronous request. The default method is GET. Headers are an object with string values and the body is a string. The URL must start with a declared prefix. Use only GET inside search, items, and detail. Do writes such as POST, PUT, and DELETE inside actions. Each call can send at most 20 requests. The response is { status, text }, where text is a UTF-8 string up to 4 MiB of response data. Check status yourself, since non-2xx responses do not throw. A transport failure throws an Error. A search has a 200 ms deadline, or 3000 ms for an extension with a nonempty meta.net or a meta.run entry with typing: true. Items and detail have 3000 ms and actions have 10000 ms. These deadlines include time spent in ctx.http and ctx.run.

Declare up to eight read-only locations in `meta.files`. Each key names a location using 1 to 32 lowercase ASCII letters, digits, underscores, or hyphens. Each value is `{ kind: "file" | "folder", label?, path? }`. The label defaults to the key. A path must be absolute, with a drive letter and a separator or a `\\server\share` prefix. Escape backslashes in JavaScript strings. If you omit path, the user chooses the file or folder.

Use `ctx.readText(name, relative?)` and `ctx.listFiles(name, relative?)` in items and actions. When reading a file location, omit relative or pass an empty string. For a folder location, use a path inside it with forward or backward slashes. The APIs reject absolute and drive-relative paths, a `..` segment, NUL, and paths longer than 260 characters. Pass no relative path to list the declared folder itself. The list contains at most 1000 immediate entries in name order, each with `{ name, kind, size }`. The size is in bytes for files and zero for folders. readText decodes up to 4 MB per file. It tries UTF-8, removes its BOM if present, and uses CP932 when the bytes are invalid UTF-8.

Both APIs throw `readText: use it in items or an action` in search and detail. A location with no path throws `readText: <label> is not set`. An undeclared name gives the same error with the name in place of the label. When a share is unreachable, the error is `readText: can't reach <\\server\share>`. A missing file gives `readText: can't find <filename>`, an oversized file gives `readText: <filename> is larger than 4 MB`, and other I/O errors use `readText: <OS error>`.

In an offline example, use `files: { name: "relative/path" }` to map declared names to fixture files or folders next to the extension file or below it. Offline Test reads only these fixtures, even when meta.files declares a path. A missing fixture fails the example with `<label> is not set; add files to the example`. With `--online`, Test uses the real locations.

Add actions: [{ title, run }] to a row to let the user choose an action. run names an exported function with arguments (row, ctx). Export detail(row, ctx) to show additional text. Both receive { id, title, subtitle, value, kind }. A search row passes its copy as value and "text" as kind. An action may return undefined or null for no message and no change, a string to show as a message, or { message?, refresh?, close? }. Use refresh: true to reload an items list or repeat the current search. Use close: true to close the launcher and show the message as a notification. Throw an Error with a user-facing message on failure. detail must return a string, capped at 4000 characters. An empty string means there is no detail.

An action result may include one of the following fields. The launcher acts after the function returns and ignores message and refresh for these results. Only kill accepts close. These fields have no effect in search, items, or detail.

- `{ chatgpt: "question" }` requires "chatgpt" in meta.uses. It hands the question to ChatGPT using the launcher's Send automatically setting. Test reports `would ask ChatGPT (N chars)`.
- `{ paste: "text" }` puts text on the clipboard and pastes it into the window that was active before the launcher opened. The text stays on the clipboard. Test reports `would paste N chars`.
- `{ kill: [pid, ...], close?: true }` requires "kill" in meta.uses. Use numeric PIDs from ctx.processes. The launcher verifies each PID, executable name, and process start time before acting, skips changed processes, and fails if no targets remain. One process with a visible window or a request targeting Explorer alone runs immediately. For multiple processes or one without a visible window, press Enter on the same row again to confirm. Editing the query, changing rows, or pressing Esc cancels confirmation. For Explorer, the launcher checks its current state and chooses whether to close folder windows, end their processes, or restart Explorer. With close: true, a successful kill closes the launcher without a status message or list refresh. If a target fails or close is omitted, the launcher stays open, shows the result, and refreshes the items list if the extension exports items. Test reports `would end N processes` using the number of IDs in the returned array.
- `{ open: "url" }` accepts URLs starting with https://, http://, or ms-settings:. The row's url field also supports ms-settings:. Test reports `would open URL` without the query.
- `{ system: "displayOff" }` turns off the display. `{ system: "lock" }` locks the workstation. Test reports `would run system displayOff` or `would run system lock`.
- `{ calendar: { open: "id" } }` requires "calendar" in meta.uses. Pass the id from ctx.calendarEvents to open the appointment in Outlook. Test reports `would open a calendar item`.
- `{ start: { run: "name", values: { placeholder: value } } }` starts a declared program in the background. The launcher shows a notification with the extension title when the program finishes. typing is optional for a program started this way. Test reports `would start "name"`.
- `{ clipboardHistory: { paste: id } }`, `{ clipboardHistory: { copy: id } }`, and `{ clipboardHistory: { delete: id } }` require "clipboard-history" in meta.uses. Use one operation and a numeric ID from ctx.clipboardHistory. Paste restores the item to the clipboard, closes the launcher, and pastes into the previous window. Paste skips missing local files. Copy restores the item to the clipboard and closes the launcher. Delete removes the item, leaves the launcher open, and reruns the current search. An ID that is no longer in the history fails with `That item is no longer in the clipboard history.` Test reports `would paste clipboard item ID`, `would copy clipboard item ID`, or `would delete clipboard item ID`.
- `{ arrange: [{ exe, document?, x, y, w, h, state?, open? }], name? }` requires "windows". Supply up to 100 entries with full executable paths, integer coordinates, and positive integer sizes in physical pixels. state defaults to "normal". Use "max" or "min" to maximize or minimize after assigning the restored bounds. Hikidashi fits off-screen bounds into the nearest display's work area. It matches executable paths without regard to case and moves the frontmost matching window. With `open: true` or a document, it opens the application or document, waits up to 20 seconds for a new matching window, and uses the frontmost matching window if no new one appears. Open URLs with Chrome or Edge, folders with Explorer, and files with their associated applications. When exe differs from the file's associated application, Hikidashi passes the file to exe instead. A standard Hikidashi process reports elevated applications as placement failures. The result uses name or the extension title. Test reports `arrange N windows`.

Return `{ data: value }` from an action to replace the value read by ctx.data(). The launcher writes the JSON value to `extensions/data/<extension filename without .js>.json` in the app data directory. The limit is 1 MiB of UTF-8 JSON. Use data alone, with message and refresh, or alongside one effect such as `{ data: value, arrange: [...] }`. The launcher writes data before starting the effect. Test reports `data saved (N bytes)` without writing the file.

Returning more than one of these fields fails with `Return only one of chatgpt, paste, kill, open, system, calendar, start, clipboardHistory.`. A missing service declaration fails with a message such as `Add "chatgpt" to meta.uses.`. Settings Test and offline `--ext-test` apply the same field and declaration checks and report the requested effect without performing it.

Parts table example. Use a CSV with a header and three unquoted columns for the part number, part name, and reading, in that order. To run the offline example, put a header and a row `R-101,Chip resistor,ていこう` in parts-example.csv next to parts.js. Enter copies the part number.
```javascript
// file: parts.js
export const meta = {
  api: 1, keyword: "pn", title: "Parts",
  files: { parts: { kind: "file", label: "Parts table" } },
  examples: [{ input: "", files: { parts: "parts-example.csv" },
    expect: ["Chip resistor"] }],
};
export function items(ctx) {
  return ctx.readText("parts").trim().split(/\r?\n/).slice(1).filter(Boolean)
    .map(line => {
      const [number, name, reading] = line.split(",");
      return { id: number, title: name, subtitle: number, words: [reading],
        kind: "text", value: number };
    });
}
```

Asana task list example. Replace the example API prefix with the API base URL and enter a project ID and token in settings.
```javascript
// file: tasks.js
const api = "https://example.com/asana/api/1.0/";
export const meta = {
  api: 1, keyword: "tasks", title: "Asana tasks", net: [api],
  settings: [
    { key: "token", label: "Asana token", secret: true, required: true },
    { key: "project", label: "Project ID", required: true },
  ],
  examples: [{ input: "", settings: { token: "test", project: "123" },
    http: [{ url: api + "projects/123/tasks", json: { data: [{ gid: "456", name: "Write report" }] } }],
    expect: ["Write report"] }],
};
function asana(ctx, path, method = "GET", data) {
  const req = { method, url: api + path, headers: { Authorization: "Bearer " + ctx.settings.token } };
  if (data !== undefined) {
    req.headers["Content-Type"] = "application/json";
    req.body = JSON.stringify({ data });
  }
  const result = ctx.http(req);
  if (result.status < 200 || result.status >= 300) throw new Error("Asana returned HTTP " + result.status);
  return JSON.parse(result.text).data;
}
export function items(ctx) {
  const project = encodeURIComponent(ctx.settings.project);
  return asana(ctx, "projects/" + project + "/tasks?opt_fields=name,completed").filter(task => !task.completed)
    .map(task => ({
      id: task.gid, title: task.name,
      actions: [{ title: "Complete task", run: "complete" }],
    }));
}
export function complete(row, ctx) {
  asana(ctx, "tasks/" + encodeURIComponent(row.id), "PUT", { completed: true });
  return { message: "Completed: " + row.title, refresh: true };
}
export function detail(row, ctx) {
  const task = asana(ctx, "tasks/" + encodeURIComponent(row.id) + "?opt_fields=notes");
  return task.notes || "";
}
```

Teams memo example. Use a workflow webhook that accepts a JSON object with a text field and posts its value to Teams. Replace the example prefix with the allowed webhook URL prefix.
```javascript
// file: memo.js
export const meta = {
  api: 1, keyword: "memo", title: "Teams memo", net: ["https://example.com/teams/"],
  settings: [{ key: "webhook", label: "Workflow URL", secret: true, required: true }],
  examples: [{ input: "Status update", expect: ["Send memo"], action: "send", expectMessage: "Sent",
    settings: { webhook: "https://example.com/teams/test" },
    http: [{ url: "https://example.com/teams/test", method: "POST" }] }],
};
export function search(query) {
  return query ? [{ title: "Send memo", subtitle: query, copy: query,
    actions: [{ title: "Send to Teams", run: "send" }] }] : [];
}
export function send(row, ctx) {
  const result = ctx.http({
    method: "POST", url: ctx.settings.webhook,
    headers: { "Content-Type": "application/json" },
    body: JSON.stringify({ text: row.value }),
  });
  if (result.status < 200 || result.status >= 300) throw new Error("Teams workflow returned HTTP " + result.status);
  return { message: "Sent", close: true };
}
```"#;

pub struct ExtensionRevision<'a> {
    pub filename: &'a str,
    pub source: &'a str,
    pub load_error: Option<&'a str>,
    pub test_report: Option<&'a str>,
}

pub fn extension_prompt(request: &str, revision: Option<ExtensionRevision<'_>>, extensions_dir: &str) -> String {
    use std::fmt::Write;

    let spec = EXTENSION_SPEC.replace("{extensions_dir}", extensions_dir);
    let mut prompt = format!("{spec}\n\nUser request:\n{request}");
    if let Some(revision) = revision {
        let _ = write!(prompt, "\n\nReturn the complete file with the same filename: {}.\n\nCurrent file:\n{}",
            revision.filename, revision.source);
        for (heading, text) in [("Load error", revision.load_error), ("Test report", revision.test_report)] {
            if let Some(text) = text {
                let _ = write!(prompt, "\n\n{heading}:\n{text}");
            }
        }
    }
    prompt
}

pub fn extension_agents(exe: &str, extensions_dir: &str) -> String {
    let spec = EXTENSION_SPEC.replace("{extensions_dir}", extensions_dir);
    let mut text = format!("<!-- Hikidashi writes this file. Your changes are replaced. -->\n\n{spec}\n\n## Testing\n\n\
        From Command Prompt, replace `<file>.js` with the file to test.\n\n```cmd\n\"{exe}\" --ext-test <file>.js\n```\n");
    if let Some(wsl) = crate::pathlike::to_wsl(exe.strip_prefix(r"\\?\").unwrap_or(exe)) {
        let wsl = wsl.replace('\\', "\\\\").replace('$', "\\$").replace('`', "\\`").replace('"', "\\\"");
        text.push_str(&format!("\nFrom WSL, use the mounted Windows drive.\n\n```sh\n\"{wsl}\" --ext-test <file>.js\n```\n"));
    }
    text.push_str("\nIn PowerShell, put `&` before the quoted executable path and append `| Out-String` to wait for the output.\n\n\
        Add `--online` to send real requests with this PC's settings and secrets. Add `--json` for a machine-readable report.\n");
    text
}

fn fence_info(line: &str) -> Option<(usize, &str)> {
    let trimmed = line.trim();
    let count = trimmed.chars().take_while(|c| *c == '`').count();
    (count >= 3).then_some((count, &trimmed[count..]))
}

pub fn prompt(kind: RowKind, ext: &[String], request: &str) -> String {
    let ext = if ext.is_empty() { "(none)".into() } else { ext.join(" ") };
    format!("{SPEC}\n\nKind: {}\nExtensions: {ext}\nUser request:\n{request}", kind.as_str())
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct AiScript {
    pub title: String,
    pub kind: RowKind,
    pub file_name: String,
    pub text: String,
}

pub fn parse_ai_script(text: &str) -> Option<AiScript> {
    let lines = text.split_inclusive('\n').collect::<Vec<_>>();
    let mut offsets = Vec::with_capacity(lines.len() + 1);
    offsets.push(0);
    for line in &lines { offsets.push(offsets.last().copied().unwrap() + line.len()); }
    let first = lines.iter().enumerate().find_map(|(i, line)| fence_info(line).map(|(n, rest)| (i, n, rest)));
    let last = lines.iter().enumerate().rev().find_map(|(i, line)| fence_info(line).map(|(n, rest)| (i, n, rest)));
    let source = match (first, last) {
        // A fence following a declaration is part of an unfenced script body.
        (Some((open, ticks, language)), Some((close, close_ticks, closing)))
            if !text[..offsets[open]].contains("@hikidashi.title")
                && open < close && close_ticks >= ticks && closing.trim().is_empty()
                && (!language.trim().is_empty() || text[..offsets[open]].trim().is_empty()) =>
        {
            &text[offsets[open + 1]..offsets[close]]
        }
        _ => text,
    }.trim_matches(['\n', '\r']);
    let header = parse_header(source);
    let file_name = header.file?;
    name_parts(&file_name)?;
    let script = Script::from_source(&file_name, source).ok()?;
    Some(AiScript { title: header.title?, kind: script.action_target?.kind, file_name, text: source.to_string() })
}

fn name_parts(file_name: &str) -> Option<(&str, &str)> {
    let (stem, ext) = file_name.rsplit_once('.')?;
    if file_name.contains("..")
        || file_name.contains(['\\', '/', ':', '<', '>', '"', '|', '?', '*'])
        || file_name.chars().any(char::is_control)
        || stem.trim().is_empty()
        || !matches!(Lang::of(file_name), Some(Lang::PowerShell | Lang::Python))
    {
        return None;
    }
    let device_name = file_name.split('.').next()?.trim_end().to_ascii_uppercase();
    if matches!(device_name.as_str(), "CON" | "PRN" | "AUX" | "NUL" | "CONIN$" | "CONOUT$")
        || ["COM", "LPT"].iter().any(|prefix| {
            device_name.strip_prefix(prefix).is_some_and(|digit| {
                matches!(digit, "1" | "2" | "3" | "4" | "5" | "6" | "7" | "8" | "9" | "¹" | "²" | "³")
            })
        })
    {
        return None;
    }
    Some((stem, ext))
}

/// 名前が使われていれば番号を付ける. 試す側で, 上書きせずにファイルを作る.
pub fn with_available_file_name<T>(name: &str, mut create: impl FnMut(&str) -> io::Result<T>) -> io::Result<(String, T)> {
    let (stem, ext) = name_parts(name).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "Invalid script filename"))?;
    let mut candidate = name.to_string();
    let mut suffix = 2u64;
    loop {
        match create(&candidate) {
            Ok(value) => return Ok((candidate, value)),
            Err(err) if err.kind() == io::ErrorKind::AlreadyExists => {
                candidate = format!("{stem}-{suffix}.{ext}");
                suffix += 1;
            }
            Err(err) => return Err(err),
        }
    }
}

/// Windows PowerShell 5.1でUTF-8として読めるように, `.ps1`だけBOMを付ける.
pub fn file_bytes(file_name: &str, text: &str) -> Vec<u8> {
    let text = text.trim_start_matches('\u{feff}');
    let mut bytes = Vec::with_capacity(text.len() + 3);
    if Lang::of(file_name) == Some(Lang::PowerShell) {
        bytes.extend_from_slice(b"\xef\xbb\xbf");
    }
    bytes.extend_from_slice(text.as_bytes());
    bytes
}

#[cfg(test)]
mod tests {
    use super::*;

    const SCRIPT: &str = "# @hikidashi.title Show path\n# @hikidashi.for file s2p\n# @hikidashi.file show-path.ps1\nparam([string]$Path)\nWrite-Output $Path";
    const EXTENSIONS_DIR: &str = r"%APPDATA%\Hikidashi\extensions";

    #[test]
    fn prompt_includes_short_spec_kind_extensions_and_user_request() {
        let request = "ファイルの名前を表示して";
        let text = prompt(RowKind::File, &["s2p".into(), "csv".into()], request);
        assert!(SPEC.chars().count() <= 3000);
        assert!(text.ends_with(&format!("Kind: file\nExtensions: s2p csv\nUser request:\n{request}")));
    }

    #[test]
    fn extension_prompt_recommends_local_lists_and_describes_network_search_delay() {
        let text = extension_prompt("Find articles in my space", None, EXTENSIONS_DIR);
        assert!(text.contains("Use items for lists you can collect in advance"));
        assert!(text.contains("filters these lists locally"));
        let network_settings = text.lines().find(|line| line.contains("meta.wait_ms")).unwrap();
        assert!(network_settings.contains("defaults to 100 ms when meta.net"));
    }

    #[test]
    fn extension_prompt_documents_the_file_api_examples_and_permission() {
        let text = extension_prompt("Find tasks", None, EXTENSIONS_DIR);
        for required in ["api: 1", "meta.examples", "expect: [", "http: [", "--ext-test", "--online", "// file:",
            "meta.clipboard", "meta.net", "asks for the user's permission on first use",
            "meta.files", "ctx.readText", "ctx.listFiles", "use it in items or an action"] {
            assert!(text.contains(required), "missing {required}");
        }
    }

    #[test]
    fn extension_prompt_creates_or_revises_the_selected_file() {
        let request = "Include completed tasks";
        let fresh = extension_prompt(request, None, EXTENSIONS_DIR);
        assert!(fresh.ends_with(request));
        let source = "export function search() {\n  return [;\n}";
        let error = "tasks.js:2:11  SyntaxError: unexpected token";
        let report = "tasks.js: FAILED\n1 error";
        let revision = extension_prompt(request, Some(ExtensionRevision {
            filename: "tasks.js", source, load_error: Some(error), test_report: Some(report),
        }), EXTENSIONS_DIR);
        assert!(revision.starts_with(&fresh));
        assert!(revision.contains("Return the complete file with the same filename: tasks.js."));
        assert!(revision.contains(&format!("Current file:\n{source}")));
        assert!(revision.contains(&format!("Load error:\n{error}")));
        assert!(revision.contains(&format!("Test report:\n{report}")));
        let no_diagnostics = extension_prompt(request, Some(ExtensionRevision {
            filename: "tasks.js", source, load_error: None, test_report: None,
        }), EXTENSIONS_DIR);
        assert!(no_diagnostics.ends_with(source));
    }

    #[test]
    fn extension_agents_quotes_windows_and_wsl_executable_paths() {
        let text = extension_agents(r"C:\Program Files\Hikidashi\Hikidashi.exe", EXTENSIONS_DIR);
        assert_eq!(text.lines().next(), Some("<!-- Hikidashi writes this file. Your changes are replaced. -->"));
        assert!(text.contains(r#""C:\Program Files\Hikidashi\Hikidashi.exe" --ext-test <file>.js"#));
        assert!(text.contains(r#""/mnt/c/Program Files/Hikidashi/Hikidashi.exe" --ext-test <file>.js"#));
        assert!(text.contains("| Out-String"));
    }

    #[test]
    fn extension_spec_uses_the_preview_directory_in_both_outputs() {
        let dir = r"%APPDATA%\Hikidashi-v1\extensions";
        let prompt = extension_prompt("Find tasks", None, dir);
        let agents = extension_agents(r"C:\Preview\Hikidashi.exe", dir);
        for text in [prompt, agents] {
            assert!(text.contains(&format!("`{dir}`")));
            assert!(!text.contains(EXTENSIONS_DIR));
        }
    }

    #[test]
    fn reads_ai_script_with_or_without_fences() {
        let fenced = format!("\r\n```powershell\r\n{}\r\n```\r\n", SCRIPT.replace('\n', "\r\n"));
        let parsed = parse_ai_script(&fenced).unwrap();
        assert_eq!(parsed.title, "Show path");
        assert_eq!(parsed.kind, RowKind::File);
        assert_eq!(parsed.file_name, "show-path.ps1");
        assert_eq!(parsed.text, SCRIPT.replace('\n', "\r\n"));
        assert_eq!(parse_ai_script(SCRIPT).unwrap().text, SCRIPT);
        let with_prose = format!("Here is the script.\n\n```powershell\n{SCRIPT}\n```\n\nSave it in the scripts folder.");
        assert_eq!(parse_ai_script(&with_prose).unwrap().text, SCRIPT);
        assert!(parse_ai_script(&SCRIPT.replace("show-path.ps1", "script.py")).is_some());
    }

    #[test]
    fn preserves_fence_lines_inside_script_bodies() {
        let body = "# @hikidashi.title Render markdown\n# @hikidashi.for text\n# @hikidashi.file render.py\nvalue = \"\"\"\n```\nmarkdown\n```\n\"\"\"";
        assert_eq!(parse_ai_script(body).unwrap().text, body);
        let wrapped = format!("````python\n{body}\n````");
        assert_eq!(parse_ai_script(&wrapped).unwrap().text, body);
    }

    #[test]
    fn ai_script_requires_declarations_and_a_plain_script_filename() {
        for missing in ["title", "for", "file"] {
            assert!(parse_ai_script(&SCRIPT.replace(&format!("@hikidashi.{missing} "), "")).is_none());
        }
        for filename in ["foo..bar.ps1", "../run.ps1", r"dir\run.py", "dir/run.py", "C:run.py", "run.bat"] {
            assert!(parse_ai_script(&SCRIPT.replace("show-path.ps1", filename)).is_none(), "{filename}");
        }
        for filename in ["NUL.py", "con.ps1", "AUX.py", "PRN.ps1", "COM1.py", "lpt9.ps1"] {
            assert!(parse_ai_script(&SCRIPT.replace("show-path.ps1", filename)).is_none(), "{filename}");
        }
        for filename in ["COM0.py", "COM10.py", "normal.py"] {
            assert!(parse_ai_script(&SCRIPT.replace("show-path.ps1", filename)).is_some(), "{filename}");
        }
    }

    #[test]
    fn save_name_skips_collisions_and_rejects_unsafe_names() {
        let mut tried = vec![];
        let (name, ()) = with_available_file_name("show.path.PS1", |name| {
            tried.push(name.to_string());
            if tried.len() < 3 { Err(io::ErrorKind::AlreadyExists.into()) } else { Ok(()) }
        }).unwrap();
        assert_eq!(tried, ["show.path.PS1", "show.path-2.PS1", "show.path-3.PS1"]);
        assert_eq!(name, "show.path-3.PS1");
        assert_eq!(with_available_file_name("script.py", |_| Ok(())).unwrap().0, "script.py");
        for name in ["foo..bar.ps1", "../run.ps1", "CON .py", "COM¹.ps1", "CONOUT$.py"] {
            let result = with_available_file_name::<()>(name, |_| panic!("must reject {name} before creating a file"));
            assert_eq!(result.unwrap_err().kind(), io::ErrorKind::InvalidInput);
        }
        assert_eq!(with_available_file_name::<()>("script.py", |_| Err(io::ErrorKind::PermissionDenied.into())).unwrap_err().kind(), io::ErrorKind::PermissionDenied);
    }

    #[test]
    fn only_powershell_is_saved_with_one_utf8_bom() {
        let body = "# 日本語\r\n";
        for text in [body.to_string(), format!("\u{feff}{body}")] {
            assert_eq!(file_bytes("script.PS1", &text), format!("\u{feff}{body}").as_bytes());
            assert_eq!(file_bytes("script.py", &text), body.as_bytes());
        }
    }

    #[test]
    fn ignores_scripts_that_cannot_be_loaded_as_actions() {
        for declaration in ["# @hikidashi.keyword show", "# @hikidashi.wait invalid"] {
            assert!(parse_ai_script(&format!("{SCRIPT}\n{declaration}")).is_none());
        }
    }
}
