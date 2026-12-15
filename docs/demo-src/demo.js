// 動くデモ. <div class="demo" data-scenes="all"></div>に6つの場面(タブ付き)を,
// data-scenes="calc"のように場面の名前(app, romaji, path, chat, long, calc)を書くと, その場面だけを繰り返す.
(() => {
  // ---------- アイコン(架空の形. 本物のアプリのアイコンは使わない) ----------
  const C = { clay: "#d97757", sky: "#6a9bcc", olive: "#788c5d", fig: "#c46686", sand: "#e3c59a", gray: "#9a9890", ink: "#3d3d3a" };
  const ICONS = {
    app: (color, ch) => `<svg viewBox="0 0 28 28" aria-hidden="true"><rect x="1" y="1" width="26" height="26" rx="6" fill="${C[color]}"/><text x="14" y="19" text-anchor="middle" font-size="14" font-weight="700" fill="#fff" font-family="Noto Sans JP, sans-serif">${ch}</text></svg>`,
    doc: (color) => `<svg viewBox="0 0 28 28" aria-hidden="true"><rect x="5" y="2" width="19" height="24" rx="3" fill="#fff" stroke="#d1cfc5"/><rect x="2" y="13" width="14" height="10" rx="2" fill="${C[color]}"/><path d="M18 8h3M18 12h3M18 16h3" stroke="#d1cfc5"/></svg>`,
    folder: () => `<svg viewBox="0 0 28 28" aria-hidden="true"><rect x="2" y="6" width="11" height="6" rx="2" fill="#d9b06c"/><rect x="2" y="9" width="24" height="16" rx="3" fill="${C.sand}"/></svg>`,
    chat: () => `<svg viewBox="0 0 28 28" aria-hidden="true"><rect x="2.8" y="4.8" width="22.4" height="15.4" rx="5.5" fill="none" stroke="currentColor" stroke-width="1.6"/><path d="M8 20v6l6-6z" fill="currentColor"/><circle cx="9.8" cy="12.8" r="1.3" fill="currentColor"/><circle cx="14.8" cy="12.8" r="1.3" fill="currentColor"/><circle cx="19.8" cy="12.8" r="1.3" fill="currentColor"/></svg>`,
    gear: () => `<svg viewBox="0 0 28 28" aria-hidden="true"><circle cx="14" cy="14" r="4" fill="none" stroke="currentColor" stroke-width="1.6"/><path d="M14 3.5v3.2M14 21.3v3.2M3.5 14h3.2M21.3 14h3.2M6.6 6.6l2.2 2.2M19.2 19.2l2.2 2.2M6.6 21.4l2.2-2.2M19.2 8.8l2.2-2.2" stroke="currentColor" stroke-width="1.6" stroke-linecap="round"/></svg>`,
    globe: () => `<svg viewBox="0 0 28 28" aria-hidden="true"><circle cx="14" cy="14" r="10.4" fill="none" stroke="currentColor" stroke-width="1.6"/><ellipse cx="14" cy="14" rx="4.6" ry="10.4" fill="none" stroke="currentColor" stroke-width="1.4"/><path d="M4 14h20M5.6 8.6h16.8M5.6 19.4h16.8" fill="none" stroke="currentColor" stroke-width="1.2"/></svg>`,
    calc: () => `<svg viewBox="0 0 28 28" aria-hidden="true"><rect x="4.8" y="2.8" width="18.4" height="22.4" rx="4" fill="none" stroke="currentColor" stroke-width="1.6"/><rect x="8" y="6" width="12" height="5" fill="currentColor"/><g fill="currentColor"><rect x="8" y="14" width="2.6" height="2.6"/><rect x="12.6" y="14" width="2.6" height="2.6"/><rect x="17.2" y="14" width="2.6" height="2.6"/><rect x="8" y="19" width="2.6" height="2.6"/><rect x="12.6" y="19" width="2.6" height="2.6"/><rect x="17.2" y="19" width="2.6" height="2.6"/></g></svg>`,
  };
  const icon = (spec) => { const [k, ...a] = spec.split(":"); return ICONS[k](...a); };

  // ---------- 行 ----------
  const DOCS = "C:\\Users\\me\\Documents";
  const row = (iconSpec, name, sub, tag, bold = []) => ({ icon: iconSpec, name, sub, tag, bold });
  // 飛び飛びの文字の一致(前から順に拾う). Hikidashiの並び順はもっと賢いが, デモにはこれで足りる
  const fuzzy = (q, name) => {
    const out = []; let j = 0; const n = name.toLowerCase();
    for (const ch of q.toLowerCase()) { j = n.indexOf(ch, j); if (j < 0) return null; out.push(j++); }
    return out;
  };
  const esc = (s) => s.replace(/[&<>"]/g, (c) => ({ "&": "&amp;", "<": "&lt;", ">": "&gt;", '"': "&quot;" })[c]);

  // ---------- 場面(台本) ----------
  const APPS = [
    row("app:clay:P", "PowerPoint", "App", "app"),
    row("app:sky:A", "Power Automate", "App", "app"),
    row("app:ink:S", "PowerShell", "App", "app"),
    row("doc:clay", "提案_PowerPoint用テンプレート.potx", DOCS + "\\テンプレート", "file"),
  ];
  // 並びはHikidashiと同じ(crates/coreのsearch_simに同じファイルを入れて確かめた. 2026-12-05)
  const kai = [
    row("folder", "会議", DOCS, "folder", [0]),
    row("doc:olive", "開発計画.xlsx", DOCS + "\\プロジェクトA", "file", [0]),
    row("doc:clay", "会議資料_11月.pptx", DOCS + "\\プロジェクトA", "file", [0]),
    row("gear", "Recovery", "回復 · Windows settings", "setting"),
    row("gear", "Display", "解像度 · Windows settings", "setting"),
  ];
  const kaigi = [
    row("doc:clay", "会議資料_11月.pptx", DOCS + "\\プロジェクトA", "file", [0, 1]),
    row("folder", "会議", DOCS, "folder", [0, 1]),
    row("doc:sky", "定例会議_議事録.docx", DOCS + "\\会議", "file", [2, 3]),
  ];
  // 一致がないときの行(v1. X25): 打った文字を渡す先が, 設定の順(初めはChatGPT, Google)に並ぶ
  const chatRows = (q) => [row("chat", q, "Ask ChatGPT", "ChatGPT"), row("globe", q, "Search Google", "Google")];
  const calc = (v, note) => row("calc", v, note, "copy");

  // MIPI(K111). 帯の行だけが出て, 下の帯に Enter の説明(Copy SSC + 23 bits)
  const MIPI_W = [{ icon: "", band: [["SSC", "10", "ssc"], ["SA", "0110", "sa"], ["CMD", "010", "cmd"], ["ADDR", "11100", "addr"], ["P", "1", "p"], ["DATA", "00111000", "data"], ["P", "0", "p"], ["B", "0", "b"]], hint: "Copy SSC + 23 bits", actions: true }];

  // 計算のモードに入ったときの例(Hikidashiでは7行. デモは5行)
  const CALC_NONE = [];

  const ALL = [
    {
      id: "romaji",
      tab: "ローマ字で日本語",
      caption: "<strong>日本語入力を切り替えずに, 日本語のファイルを探す.</strong> <code>kaigi</code>で「会議」. 打ちかけの<code>kai</code>から, 会, 開なども広げて探します. <kbd>↓</kbd>で選んで<kbd>Enter</kbd>で開きます.",
      steps: [{ type: "kaigi", rows: (q) => (q.length < 3 ? [] : q === "kai" ? kai : kaigi) }, { key: "↓", select: 1 }, { key: "↓", select: 2 }, { key: "Enter" }, { open: { kind: "word", file: "定例会議_議事録.docx", doc: "minutes" } }],
    },
    {
      id: "path",
      tab: "パスを貼る",
      caption: "<strong>受け取ったパスを, 貼ってそのまま開く.</strong> 引用符付きでも, <code>/mnt/c/...</code>や<code>%APPDATA%\\...</code>の形でも開けます.",
      steps: [{ key: "Ctrl+V" }, { paste: '"' + DOCS + '\\報告書.docx"', rows: [row("doc:sky", "報告書.docx", DOCS, "file")] }, { wait: 900 }, { key: "Enter" }, { open: { kind: "word", file: "報告書.docx", doc: "report" } }],
    },
    {
      id: "chat",
      tab: "ChatGPTに聞く",
      caption: "<strong>見つからなければ, そのままChatGPTへ.</strong> 一致がなければ, <kbd>Enter</kbd>で, 打った文を入れたChatGPTが出ます(打っている間に裏で読み込んでおきます). 送るのは自分の<kbd>Enter</kbd>. Googleは<kbd>Ctrl</kbd>+<kbd>Alt</kbd>+<kbd>Enter</kbd>.",
      steps: [{ key: "半角/全角" }, { ime: [["Dohertyと", "Dohertyと"], ["ETの", "ETの"], ["ちがいは", "違いは"]], rows: (q) => (q.length < 3 ? [] : chatRows(q)) }, { key: "Enter" }, { open: { kind: "chat", q: "DohertyとETの違いは", draft: true } }, { key: "Enter" }, { open: { kind: "chat", q: "DohertyとETの違いは" } }],
    },
    {
      id: "long",
      tab: "長い質問",
      caption: "<strong>続きの長い質問は, 整えて見ながら書く.</strong> <code>c </code>か<kbd>Shift</kbd>+<kbd>Enter</kbd>で書くウィンドウ. Markdownの印は隠れて, 見出しや箇条書きの形で見えます(書いている行の<code>**</code>などは薄く残します).",
      steps: [{ type: "c", rows: () => [] }, { key: "Space" }, { compose: ["## PAの方式の選び方", "**端末用**のPAで, 平均出力の効率を上げたいです.", "- バックオフは`8dB`", "- DohertyとET, どちらが向いていますか?"] }, { key: "Enter" }, { open: { kind: "chat", long: true, draft: true } }, { key: "Enter" }, { open: { kind: "chat", long: true } }],
    },
    {
      id: "app",
      tab: "アプリ",
      caption: "<strong>飛び飛びの文字で探す.</strong> <code>pwpt</code>でPowerPoint. 前に開いたものは上に出ます.",
      steps: [{ type: "pwpt", rows: (q) => APPS.filter((r) => q.length >= 2 || r.tag === "app").map((r) => ({ ...r, bold: fuzzy(q, r.name) })).filter((r) => r.bold) }, { key: "Enter" }, { open: { kind: "ppt" } }],
    },
    {
      id: "calc",
      tab: "計算",
      caption: "<strong>計算のモードで, 進数もRFも.</strong> <code>=</code>と空白で計算のモード. 16進数, dBm, VSWR, 共振. MIPI RFFEは値をビットの並びの順に打つと, 欄ごとに色を分けたビット列. <kbd>Enter</kbd>で結果をコピーします.",
      steps: [
        { type: "=", short: true, rows: () => [] }, { mode: "calc", rows: [] },
        { type: "0x1F", rows: (q) => (q === "0x1F" ? [calc("31", "dec"), calc("0001 1111", "bin")] : CALC_NONE) }, { clear: true },
        { type: "10dBm", rows: (q) => (q === "10dBm" ? [calc("10 mW", "Power"), calc("1 V", "Peak voltage at Z0 = 50 Ω · Vrms 707.1 mV · Vpp 2 V")] : CALC_NONE) }, { clear: true },
        { type: "vswr 1.5", rows: (q) => (q === "vswr 1.5" ? [calc("13.98 dB", "Return loss"), calc("0.200", "|Γ| reflection coefficient"), calc("4.00 %", "Reflected power"), calc("0.1773 dB", "Mismatch loss")] : CALC_NONE) }, { clear: true },
        { type: "10nH 2.4G", rows: (q) => (q === "10nH 2.4G" ? [calc("0.4398 pF", "Capacitance C = 1/(ω²L) for resonance")] : CALC_NONE) }, { clear: true },
        { type: "mipi 6 w 1C 38", fast: true, rows: (q) => (q === "mipi 6 w 1C 38" ? MIPI_W : CALC_NONE) }, { key: "Enter" },
      ],
    },
  ];

  // ---------- 1つのデモ ----------
  function start(root, SCENES) {
  // ---------- 描く ----------
  root.innerHTML = `<div class="demo-tabs" role="tablist" aria-label="デモの場面"></div><div class="desk" aria-live="off"><div class="opened" hidden></div><div class="win" hidden></div><div class="keycap" hidden></div><span class="desk__note">ブラウザーで再現したデモです</span></div><p class="demo-caption"></p>`;
  const desk = root.querySelector(".desk");
  const win = desk.querySelector(".win");
  const opened = desk.querySelector(".opened");
  const keycap = desk.querySelector(".keycap");
  const tabs = root.querySelector(".demo-tabs");
  const caption = root.querySelector(".demo-caption");

  const nameHtml = (name, bold) => [...name].map((c, i) => (bold && bold.includes(i) ? `<b>${esc(c)}</b>` : esc(c))).join("");
  const selOf = (rows) => Math.max(0, rows.findIndex((r) => r.sel));
  const bandHtml = (band) => `<span class="band">${band.map(([l, b, k]) => `<span class="seg seg--${k}"><small>${esc(l)}</small>${esc(b)}</span>`).join("")}</span>`;
  const rowsHtml = (rows) => { const sel = selOf(rows); return rows.map((r, i) => (r.band
    ? `<li class="row row--band${i === sel ? " is-sel" : ""}">${bandHtml(r.band)}</li>`
    : `<li class="row${i === sel ? " is-sel" : ""}"><span class="icon">${icon(r.icon)}</span><span>` +
    `<div class="row__name">${nameHtml(r.name, r.bold)}</div>${r.sub ? `<div class="row__sub">${esc(r.sub)}</div>` : ""}</span>` +
    `<span class="row__tag">${esc(r.tag)}</span></li>`)).join(""); };
  // 下の帯(Hikidashiのhelp::shortcut_hintsと同じ)
  function hints(text, rows, chip) {
    const r = rows[selOf(rows)];
    if (r && r.band) return [["Enter", r.hint], ...(r.actions ? [["→", "Actions"]] : [])];
    if (chip === "calc") return [["Enter", "Copy"], ["Ctrl+S", "Save"]];
    if (chip) return [];
    if (!text) return [["?", "Help"], ["↑", "History"]];
    if (!r) return [];
    return [["Enter", r.tag === "ChatGPT" ? "Ask ChatGPT" : "Open"], ["→", "Actions"], ["Tab", "Complete"]];
  }
  const CHIPS = { calc: ["calc", "="] };
  const PLACEHOLDER = { "": "Search apps, files, bookmarks, or paste a path", calc: "Calculate: 0x1F, 10dBm, (12+3)*4, mipi" };

  function showLauncher(text, rows, glow, chip, comp) {
    win.className = "win";
    const [cname, cpre] = CHIPS[chip] || [chip, ""];
    const hs = comp ? [] : hints(text, rows, chip);
    const ph = text || comp ? "" : PLACEHOLDER[chip || ""] || "";
    // 空のときは, カーソルが先で薄い案内文があと(Hikidashiと同じ)
    win.innerHTML = `<div class="win__input${glow ? " is-glow" : ""}">` + (chip ? `<span class="win__chip">${esc(cname)}${cpre ? ` <span class="win__pre">${esc(cpre)}</span>` : ""}</span>` : `<span class="win__chip is-all">All<i aria-hidden="true">▾</i></span>`) +
      (text || comp ? `<span class="win__text">${esc(text)}${comp ? `<u>${esc(comp)}</u>` : ""}</span><span class="caret" aria-hidden="true"></span>` : `<span class="caret" aria-hidden="true"></span>` + (ph ? `<span class="win__placeholder">${esc(ph)}</span>` : "")) +
      `</div><ul class="win__rows">${rowsHtml(rows)}</ul>` +
      (hs.length ? `<div class="win__status">${hs.map(([k, l]) => `<span><b>${esc(k)}</b> ${esc(l)}</span>`).join(" · ")}</div>` : "");
    win.hidden = false;
    if (glow) requestAnimationFrame(() => requestAnimationFrame(() => win.querySelector(".win__input")?.classList.remove("is-glow")));
  }

  // Markdownの1行. 書いている行は印をそのまま(薄く)見せ, 書き終えた行は印を隠して整える(Hikidashiと同じ)
  function mdLine(line, active) {
    if (active) {
      // 行頭の印(## と - )は書き終えたら整え, 文中の印(** と `)は書いている間は薄く見せる(Hikidashiと同じ)
      let cls = "", body = line;
      if (line.startsWith("## ") && line.length > 3) { cls = "h2"; body = line.slice(3); }
      else if (line.startsWith("- ") && line.length > 2) { cls = "li"; body = line.slice(2); }
      const html = esc(body).replace(/(\*\*|`)/g, '<span class="mark">$1</span>');
      return `<p class="${cls}">${html}<span class="caret" aria-hidden="true"></span></p>`;
    }
    let cls = "", body = line;
    if (line.startsWith("## ")) { cls = "h2"; body = line.slice(3); }
    else if (line.startsWith("- ")) { cls = "li"; body = line.slice(2); }
    const html = esc(body).replace(/\*\*(.+?)\*\*/g, "<strong>$1</strong>").replace(/`(.+?)`/g, "<code>$1</code>");
    return `<p class="${cls}">${html}</p>`;
  }
  function showCompose(lines, current) {
    const n = lines.join("\n").replace(/\*\*|`|^## |^- /gm, "").length + current.length;
    win.className = "win";
    win.innerHTML = `<div class="compose__band"><span class="win__chip">ChatGPT</span><span class="keys">Enter  Open ChatGPT     Shift+Enter  New line     Esc  Close</span></div>` +
      `<div class="compose__body">${lines.map((l) => mdLine(l, false)).join("")}${mdLine(current, true)}</div>` +
      `<div class="compose__status"><span>Ctrl+↑  Earlier questions</span><span>${n} chars</span></div>`;
    win.hidden = false;
  }

  // 開いた先の窓. 実際のアプリやブラウザーの形に寄せた架空の画面(ロゴは描かない)
  const CTL = `<span class="ap-title__ctl"><span>&#x2500;</span><span>&#x25A2;</span><span>&#x2715;</span></span>`;
  const titleBar = (tile, color, name) => `<div class="ap-title"><span class="ap-tile" style="background:${color}">${tile}</span><span class="ap-title__name">${esc(name)}</span>${CTL}</div>`;
  const ribbon = (tabs) => `<div class="ap-tabs">${tabs.map((t, i) => `<span class="${i === 0 ? "is-file" : i === 1 ? "is-cur" : ""}">${t}</span>`).join("")}</div>` +
    `<div class="ap-ribbon"><i></i><i></i><b></b><i class="w"></i><i class="w" style="width:34px"></i><b></b><i></i><i></i><i></i><i></i><b></b><i></i><i></i><i></i><b></b><i style="width:46px"></i><i style="width:46px"></i></div>`;
  const DOCS_TEXT = {
    minutes: `<h4>定例会議 議事録</h4><p class="r">2026年11月20日(金) 10:00〜11:00 · 会議室B</p>` +
      `<p class="h">出席</p><p>開発チーム 5名</p>` +
      `<p class="h">1. 先週の課題</p><p>試作基板の電源ノイズは, フィルターの定数を変えて対策済み. 再測定の結果は次回に報告する.</p>` +
      `<p class="h">2. 日程</p><p>評価用の試作は12月第2週に届く予定. 受け入れの確認は届いた週のうちに行う.</p>` +
      `<p class="h">3. 次回</p><p>11月27日(金) 10:00〜</p>`,
    report: `<h4>報告書</h4><p class="r">2026年11月18日</p>` +
      `<p class="h">件名</p><p>試作基板の評価結果について</p>` +
      `<p class="h">1. 目的</p><p>試作した基板について, 電源の安定性と通信の品質を確かめる.</p>` +
      `<p class="h">2. 結果</p><p>電源の変動は規定の範囲に収まった. 通信のエラーは, 1万回の送受信で0回だった.</p>` +
      `<p class="h">3. 今後</p><p>温度を変えた評価を12月に行う.</p>`,
  };
  const OFFICE_TABS = { word: ["ファイル", "ホーム", "挿入", "描画", "デザイン", "レイアウト", "参考資料", "差し込み文書", "校閲", "表示"] };

  function openedHtml(o) {
    if (o.kind === "word") {
      return `<div style="display:contents;--ap-color:var(--app-word)">` + titleBar("W", "var(--app-word)", o.file + " - Word") + ribbon(OFFICE_TABS.word) +
        `<div class="ap-canvas"><div class="ap-paper">${DOCS_TEXT[o.doc]}</div></div>` +
        `<div class="ap-status"><span>1/1 ページ  ·  日本語</span><span>100%</span></div></div>`;
    }
    if (o.kind === "ppt") {
      const thumbs = [["新しいプレゼンテーション", ""], ["ツアーを開始", "ツアー"], ["シンプル", "タイトル"], ["ビジネス", "タイトル"]];
      const recent = [["会議資料_11月.pptx", "ドキュメント » プロジェクトA", "昨日"], ["提案_PowerPoint用テンプレート.potx", "ドキュメント » テンプレート", "11月12日"], ["製品紹介_2026.pptx", "ドキュメント", "10月30日"]];
      return `<div style="display:contents;--ap-color:var(--app-ppt)">` + titleBar("P", "var(--app-ppt)", "PowerPoint") +
        `<div class="ap-start"><div class="ap-nav"><span class="is-cur">ホーム</span><span>新規</span><span>開く</span></div><div class="ap-main">` +
        `<h4>こんにちは</h4><div class="ap-thumbs">${thumbs.map(([n, t]) => `<div class="ap-thumb"><div>${t}</div><span>${n}</span></div>`).join("")}</div>` +
        `<div class="ap-cap">最近使ったアイテム</div><div class="ap-list">${recent.map(([n, p, d]) => `<div><span class="ap-tile" style="background:var(--app-ppt)">P</span><span>${esc(n)}<br><small>${esc(p)}</small></span><small>${d}</small></div>`).join("")}</div>` +
        `</div></div></div>`;
    }
    // ChatGPT(ブラウザー)
    // 裏で開いておいたChatGPTに文を貼るので, アドレス欄は chatgpt.com だけ(K108)
    const q = o.long ? "## PAの方式の選び方 **端末用**のPAで, 平均出力の効率を上げたいです. - バックオフは`8dB` - DohertyとET, どちらが向いていますか?" : o.q;
    const url = "chatgpt.com";
    const user = o.long
      ? `<div class="ap-user"><div class="h">PAの方式の選び方</div><strong>端末用</strong>のPAで, 平均出力の効率を上げたいです.<ul><li>バックオフは<code>8dB</code></li><li>DohertyとET, どちらが向いていますか?</li></ul></div>`
      : `<div class="ap-user">${esc(o.q)}</div>`;
    const bot = o.long
      ? `<div class="ap-bot"><p>低い出力まで効率を上げたいなら<strong>ET</strong>, 電源側を簡単にしたいなら<strong>Doherty</strong>が候補です.</p><p>ETは信号の帯域が広いほど, 電源側の効率が課題になります.</p><div class="ap-dots"><i></i><i></i><i></i></div></div>`
      : `<div class="ap-bot"><p>Dohertyは負荷変調で, ETは電源電圧を包絡線に合わせて, バックオフの効率を上げます.</p></div>`;
    return `<div class="ap-btabs"><div class="ap-btab"><i></i>ChatGPT</div><div class="ap-bplus">+</div><span style="flex:1"></span>${CTL.replace("ap-title__ctl", "ap-title__ctl")}</div>` +
      `<div class="ap-addr"><span>&#x2190;</span><span>&#x2192;</span><span>&#x21BB;</span><div class="ap-addr__box"><b>${esc(url)}</b></div></div>` +
      // draft: 出した直後. 文は入力欄に貼ったままで, 送るのは使う人のEnter(K105, K108)
      (o.draft
        ? `<div class="ap-chat"><div class="ap-chat__flow"></div><div class="ap-ask" style="color:var(--app-text);display:block;line-height:38px;white-space:nowrap;overflow:hidden;text-overflow:ellipsis">${esc(q)}</div></div>`
        : `<div class="ap-chat"><div class="ap-chat__flow">${user}${bot}</div><div class="ap-ask">Ask anything</div></div>`);
  }
  function showOpened(o) {
    opened.innerHTML = openedHtml(o);
    opened.hidden = false;
  }

  // ---------- 再生 ----------
  const reduce = matchMedia("(prefers-reduced-motion: reduce)").matches;
  let run = 0, current = 0, seen = false;
  class Stop extends Error {}
  const wait = (ms, id) => new Promise((ok, ng) => setTimeout(() => (id === run ? ok() : ng(new Stop())), reduce ? 0 : ms));

  async function press(label, id) {
    keycap.textContent = label;
    keycap.hidden = false;
    await wait(260, id);
    keycap.classList.add("is-down");
    await wait(140, id);
    keycap.classList.remove("is-down");
  }

  async function play(k, id) {
    const sc = SCENES[k];
    root.dataset.scene = sc.id;
    caption.innerHTML = sc.caption;
    [...tabs.children].forEach((t, i) => t.setAttribute("aria-selected", String(i === k)));
    opened.hidden = true; win.hidden = true; keycap.hidden = true;
    await wait(500, id);
    await press("Alt+Space", id);
    showLauncher("", [], false);
    await wait(450, id);
    keycap.hidden = true;
    let text = "", rows = [], chip = "";
    for (const st of sc.steps) {
      if (st.type) {
        const chunks = [...st.type];
        for (const ch of chunks) {
          text += ch;
          rows = st.rows(text);
          showLauncher(text, rows, true, chip);
          await wait(st.fast ? 55 : 150, id);
        }
        await wait(st.short ? 250 : 1400, id);
      } else if (st.ime) {
        // 日本語入力. 読みを打つ間は下線を付け, 変換して決める
        for (const [kana, done] of st.ime) {
          for (let i = 1; i <= kana.length; i++) {
            showLauncher(text, st.rows(text + kana.slice(0, i)), true, chip, kana.slice(0, i));
            await wait(80, id);
          }
          await wait(180, id);
          text += done;
          rows = st.rows(text);
          showLauncher(text, rows, true, chip);
          await wait(160, id);
        }
        await wait(1400, id);
      } else if (st.mode) {
        await press("Space", id);
        keycap.hidden = true;
        chip = st.mode; text = ""; rows = st.rows;
        showLauncher(text, rows, true, chip);
        await wait(1100, id);
      } else if (st.paste) {
        text = st.paste; rows = st.rows;
        showLauncher(text, rows, true, chip);
        keycap.hidden = true;
      } else if (st.clear) {
        await press("Ctrl+A", id);
        keycap.hidden = true;
        text = ""; rows = [];
      } else if (st.wait) {
        await wait(st.wait, id);
      } else if (st.key === "Space") {
        await press("Space", id);
        keycap.hidden = true;
        showCompose([], "");
        await wait(500, id);
      } else if (st.compose) {
        const done = [];
        for (let li = 0; li < st.compose.length; li++) {
          const line = st.compose[li];
          for (let i = 1; i <= line.length; i++) {
            showCompose(done, line.slice(0, i));
            await wait(line.length > 14 ? 55 : 80, id);
          }
          await wait(500, id);
          if (li + 1 < st.compose.length) {
            await press("Shift+Enter", id);
            keycap.hidden = true;
            done.push(line);
            showCompose(done, "");
            await wait(250, id);
          } else {
            done.push(line);
          }
        }
        showCompose(done.slice(0, -1), done[done.length - 1]);
        await wait(1200, id);
      } else if (st.select !== undefined) {
        await press(st.key, id);
        keycap.hidden = true;
        rows = rows.map((r, i) => ({ ...r, sel: i === st.select }));
        showLauncher(text, rows, false, chip);
        await wait(700, id);
      } else if (st.key) {
        await press(st.key, id);
        if (st.key === "Enter") { win.hidden = true; }
        keycap.hidden = true;
      } else if (st.open) {
        await wait(350, id);
        showOpened(st.open);
        await wait(2400, id);
      }
    }
    await wait(900, id);
  }

  async function loop(start) {
    const id = ++run;
    try {
      for (let k = start; ; k = (k + 1) % SCENES.length) {
        current = k;
        await play(k, id);
        if (reduce) return;
      }
    } catch (e) {
      if (!(e instanceof Stop)) throw e;
    }
  }

  SCENES.forEach((sc, i) => {
    const b = document.createElement("button");
    b.type = "button"; b.className = "demo-tab"; b.setAttribute("role", "tab"); b.textContent = sc.tab;
    b.addEventListener("click", () => loop(i));
    tabs.append(b);
  });
  if (SCENES.length < 2) tabs.hidden = true;
  // 見えている間だけ動かす(1ページにいくつも置くため)
  const io = new IntersectionObserver((es) => {
    const on = es[es.length - 1].isIntersecting;
    if (on && !seen) { seen = true; loop(current); }
    else if (!on && seen) { seen = false; run++; }
  });
  io.observe(desk);
  }

  document.querySelectorAll(".demo").forEach((root) => {
    const want = (root.dataset.scenes || "all").split(" ");
    start(root, ALL.filter((sc) => want[0] === "all" || want.includes(sc.id)));
  });
})();
