//! 拡張が扱う画面座標と, 配置先の窓の選び方.

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Deserialize, serde::Serialize)]
pub struct Rect {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
}

impl Rect {
    /// 複数の画面にまたがる窓も, 全体が画面に収まっていれば動かす必要はない.
    pub fn covered_by(self, screens: &[Self]) -> bool {
        let left = i64::from(self.x);
        let right = left + i64::from(self.w);
        let top = i64::from(self.y);
        let bottom = top + i64::from(self.h);
        let mut screens = screens.to_vec();
        screens.sort_by_key(|screen| screen.y);
        let mut edges = vec![left, right];
        for screen in &screens {
            let x = i64::from(screen.x);
            edges.extend([x, x + i64::from(screen.w)].map(|edge| edge.clamp(left, right)));
        }
        edges.sort_unstable();
        edges.dedup();
        edges.windows(2).all(|strip| {
            let mut y = top;
            for screen in &screens {
                let sx = i64::from(screen.x);
                let sy = i64::from(screen.y);
                if sx <= strip[0] && sx + i64::from(screen.w) >= strip[1] && sy <= y {
                    y = y.max(sy + i64::from(screen.h));
                }
            }
            y >= bottom
        })
    }

    pub fn fit_in(self, work: Self) -> Self {
        fn fit(start: i32, size: i32, work_start: i32, work_size: i32) -> (i32, i32) {
            let size = size.min(work_size);
            (start.clamp(work_start, work_start.saturating_add(work_size - size)), size)
        }
        let (x, w) = fit(self.x, self.w, work.x, work.w);
        let (y, h) = fit(self.y, self.h, work.y, work.h);
        Self { x, y, w, h }
    }

    pub fn display_order(self, primary: bool) -> (bool, i32, i32) {
        (!primary, self.x, self.y)
    }
}

#[derive(serde::Deserialize)]
pub struct SavedDisplay {
    pub id: usize,
    pub w: i32,
    pub h: i32,
}

#[derive(serde::Deserialize)]
pub struct CurrentDisplay {
    #[serde(flatten)]
    pub size: SavedDisplay,
    pub work: Rect,
    pub primary: bool,
}

/// 保存時の作業領域からの差を, 現在の画面の座標に戻す.
pub fn workspace_bounds(relative: Rect, saved: Option<&SavedDisplay>, displays: &[CurrentDisplay]) -> Option<Rect> {
    let usable = |display: &&CurrentDisplay| display.work.w > 0 && display.work.h > 0;
    let matching = saved.and_then(|saved| {
        displays.iter().filter(usable)
            .filter(|display| display.size.w == saved.w && display.size.h == saved.h)
            .find(|display| display.size.id == saved.id)
            .or_else(|| displays.iter().filter(usable)
                .find(|display| display.size.w == saved.w && display.size.h == saved.h))
    });
    let display = matching.or_else(|| displays.iter().filter(usable).find(|display| display.primary))?;
    let work = display.work;
    let bounds = Rect { x: work.x.saturating_add(relative.x), y: work.y.saturating_add(relative.y), ..relative };
    Some(if matching.is_some() { bounds } else { bounds.fit_in(work) })
}

pub fn front_window<'a, T>(
    windows: &'a [T],
    before: &[isize],
    identity: impl Fn(&T) -> (isize, &str),
    matches_exe: impl Fn(&str) -> bool,
) -> Option<&'a T> {
    windows.iter().find(|window| {
        let (id, exe) = identity(window);
        !before.contains(&id) && matches_exe(exe)
    })
}

pub fn has_url_scheme(document: &str) -> bool {
    let Some((scheme, address)) = document.split_once(':') else { return false };
    let mut chars = scheme.bytes();
    chars.next().is_some_and(|first| first.is_ascii_alphabetic())
        && chars.all(|b| b.is_ascii_alphanumeric() || matches!(b, b'+' | b'-' | b'.'))
        && !address.is_empty()
}

pub fn is_program_document(document: &str) -> bool {
    let extension = std::path::Path::new(document)
        .extension().and_then(|value| value.to_str()).unwrap_or("");
    ["exe", "com", "bat", "cmd", "ps1", "vbs", "vbe", "js", "jse", "wsf", "wsh", "msc", "msi", "msp", "scr", "lnk", "url", "pif", "cpl", "hta", "reg", "application", "appref-ms"]
        .iter().any(|item| extension.eq_ignore_ascii_case(item))
}

pub fn is_exe_path(exe: &str) -> bool {
    std::path::Path::new(exe).extension().is_some_and(|ext| ext.eq_ignore_ascii_case("exe"))
}

/// ワークスペースの再現でファイルを開くとき, 保存したexeにファイルを渡して開くか(X56).
/// 既定のアプリと同じなら関連付けで開く. 既定のアプリが分からないときも関連付けに任せる.
pub fn opens_with_saved_exe(saved_exe: &str, default_exe: Option<&str>) -> bool {
    let normalize = |path: &str| path.replace('/', "\\").to_lowercase();
    default_exe.is_some_and(|default| normalize(default) != normalize(saved_exe))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_file_opened_by_another_app_than_the_default_uses_the_saved_exe() {
        let acrobat = r"C:\Program Files\Adobe\Acrobat DC\Acrobat\Acrobat.exe";
        let edge = r"C:\Program Files (x86)\Microsoft\Edge\Application\msedge.exe";
        assert!(opens_with_saved_exe(acrobat, Some(edge)));
        assert!(!opens_with_saved_exe(r"C:\Windows\System32\notepad.exe", Some(r"c:/windows/system32/NOTEPAD.EXE")));
        assert!(!opens_with_saved_exe(acrobat, None));
    }

    #[test]
    fn workspace_uses_the_matching_display_and_its_current_work_origin() {
        let saved = SavedDisplay { id: 2, w: 1920, h: 1080 };
        let work = Rect { x: -1920, y: 32, w: 1920, h: 1048 };
        let current = CurrentDisplay { size: SavedDisplay { id: 3, ..saved }, work, primary: false };
        let relative = Rect { x: 160, y: 90, w: 900, h: 600 };
        assert_eq!(workspace_bounds(relative, Some(&saved), &[current]),
            Some(Rect { x: -1760, y: 122, ..relative }));
    }

    #[test]
    fn workspace_moves_windows_from_a_missing_display_into_primary_work_area() {
        let saved = SavedDisplay { id: 2, w: 1920, h: 1080 };
        let current = [CurrentDisplay {
            size: SavedDisplay { id: 1, w: 1280, h: 800 },
            work: Rect { x: 48, y: 16, w: 1232, h: 744 }, primary: true,
        }];
        let relative = Rect { x: 900, y: 300, w: 600, h: 500 };
        assert_eq!(workspace_bounds(relative, Some(&saved), &current),
            Some(Rect { x: 680, y: 260, ..relative }));
        let oversized = Rect { w: 1600, h: 900, ..relative };
        assert_eq!(workspace_bounds(oversized, Some(&saved), &current), Some(current[0].work));
    }

    #[test]
    fn only_a_new_window_of_the_requested_executable_is_selected() {
        let windows = [(12, "other.exe"), (5, "app.exe"), (20, "APP.exe"), (11, "app.exe")];
        let select = |before: &[isize]| {
            front_window(&windows, before, |window| (window.0, window.1), |exe| {
                exe.eq_ignore_ascii_case("app.exe")
            }).map(|window| window.0)
        };
        assert_eq!(select(&[5, 9]), Some(20));
        assert_eq!(select(&[]), Some(5));
        assert_eq!(select(&[5, 20, 11]), None);
    }

    #[test]
    fn fits_outside_coordinates_and_oversized_windows_into_a_negative_origin_work_area() {
        let work = Rect { x: -1920, y: 32, w: 1920, h: 1048 };
        let inside = Rect { x: -1500, y: 100, w: 900, h: 600 };
        assert_eq!(inside.fit_in(work), inside);
        let outside = Rect { x: i32::MAX, y: -900, w: 600, h: 1400 };
        assert_eq!(outside.fit_in(work), Rect { x: -600, y: 32, w: 600, h: 1048 });
    }

    #[test]
    fn preserves_windows_spanning_adjacent_displays_but_detects_a_gap() {
        let left = Rect { x: -1920, y: 0, w: 1920, h: 1080 };
        let right = Rect { x: 0, y: 0, w: 1920, h: 1080 };
        let across = Rect { x: -400, y: 250, w: 800, h: 400 };
        assert!(across.covered_by(&[left, right]));
        assert!(!across.covered_by(&[left, Rect { y: 500, ..right }]));
        assert!(!Rect { x: i32::MAX, ..across }.covered_by(&[left, right]));
    }

    #[test]
    fn recognizes_web_and_browser_internal_urls_and_rejects_relative_paths() {
        assert!(has_url_scheme("HTTPS://example.com"));
        assert!(has_url_scheme("chrome://settings"));
        assert!(has_url_scheme("about:blank"));
        assert!(!has_url_scheme("notes/report.txt"));
        assert!(!has_url_scheme("https:"));
    }

    #[test]
    fn blocks_program_documents_and_requires_exe_for_launches() {
        for path in ["C:\\x.exe", "C:\\x.PS1", "C:\\x.appref-ms"] { assert!(is_program_document(path)); }
        assert!(!is_program_document("C:\\x.txt"));
        assert!(is_exe_path("C:\\Apps\\app.EXE"));
        assert!(!is_exe_path("C:\\Apps\\app.cmd"));
    }
}
