use crate::{array_len, is_absolute_program_path, string_field};
use hikidashi_core::window_layout::{has_url_scheme, is_program_document, Rect};
use rquickjs::{Exception, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum WindowState {
    Normal,
    Max,
    Min,
}

impl WindowState {
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Normal => "normal",
            Self::Max => "max",
            Self::Min => "min",
        }
    }
}

pub struct Window {
    pub exe: String,
    pub title: String,
    pub bounds: Rect,
    pub state: WindowState,
    pub display: usize,
    pub document: Option<String>,
}

pub struct Display {
    pub id: usize,
    pub bounds: Rect,
    pub work: Rect,
    pub scale: f64,
    pub primary: bool,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Arrangement {
    pub name: String,
    pub windows: Vec<WindowPlacement>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WindowPlacement {
    pub exe: String,
    pub document: Option<String>,
    pub bounds: Rect,
    pub state: WindowState,
    pub open: bool,
}

pub(super) fn read_arrangement(name: String, value: &Value<'_>) -> rquickjs::Result<Arrangement> {
    let error = |message: &str| Exception::throw_message(value.ctx(), message);
    let array = value.as_array().ok_or_else(|| error("arrange must be an array."))?;
    let len = array_len(array)?;
    if len > 100 {
        return Err(error("arrange may contain at most 100 windows."));
    }
    let mut windows = Vec::with_capacity(len);
    for i in 0..len {
        let item: Value = array.get(i)?;
        let invalid = |field: &str| error(&format!("Invalid arrange[{i}].{field}"));
        let obj = item.as_object().filter(|_| !item.is_array() && !item.is_function() && !item.is_promise())
            .ok_or_else(|| error(&format!("arrange[{i}] must be an object.")))?;
        let exe = string_field(obj, "exe")?
            .filter(|exe| is_absolute_program_path(exe) && !exe.chars().any(char::is_control))
            .ok_or_else(|| invalid("exe (expected a full executable path)"))?;
        let document = string_field(obj, "document")?;
        if document.as_ref().is_some_and(|doc| doc.is_empty() || doc.contains('\0')) {
            return Err(invalid("document (expected a file, folder, or URL)"));
        }
        if document.as_deref().is_some_and(|doc| !has_url_scheme(doc) && is_program_document(doc)) {
            return Err(error("Document is a program"));
        }
        let coordinate = |key, min| {
            obj.get::<_, Value>(key)?.as_number()
                .filter(|n| n.fract() == 0.0 && (f64::from(min)..=f64::from(i32::MAX)).contains(n))
                .map(|n| n as i32).ok_or_else(|| invalid(key))
        };
        let bounds = Rect {
            x: coordinate("x", i32::MIN)?, y: coordinate("y", i32::MIN)?,
            w: coordinate("w", 1)?, h: coordinate("h", 1)?,
        };
        let state = match string_field(obj, "state")?.as_deref() {
            Some("max") => WindowState::Max,
            Some("min") => WindowState::Min,
            _ => WindowState::Normal,
        };
        let open: Value = obj.get("open")?;
        let open = if open.is_undefined() { false } else { open.as_bool().ok_or_else(|| invalid("open"))? };
        windows.push(WindowPlacement { exe, document, bounds, state, open });
    }
    Ok(Arrangement { name, windows })
}
