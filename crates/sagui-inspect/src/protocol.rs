//! What the application and the inspector say to each other: one JSON value on each line.

use serde::{Deserialize, Serialize};

/// Both sides must have the same one.
pub const VERSION: u32 = 1;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Request {
    pub id: u64,
    /// The window it is about. The first one, or the one in front, if not given.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub window: Option<usize>,
    /// The connection it came through. Whoever listens says it, not the inspector.
    #[serde(default)]
    pub from: u64,
    #[serde(flatten)]
    pub op: Op,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "op", rename_all = "snake_case")]
pub enum Op {
    /// The first message of a connection.
    Hello {
        token: String,
        version: u32,
        /// This inspector only looks. Whatever changes something is refused from then on.
        #[serde(default)]
        look: bool,
    },
    /// The connection is over. Said by whoever listens.
    Bye,
    Status,
    Tree {
        #[serde(default)]
        under: Option<String>,
        /// All widgets, not only those that mean something to a user.
        #[serde(default)]
        full: bool,
    },
    Show {
        target: String,
    },
    Problems,
    /// Makes a widget the selected one, for every inspector of the application.
    Select {
        target: Option<String>,
    },
    /// The next click in the application selects what is under it.
    Pick {
        on: bool,
    },
    /// Outlines a widget without selecting it.
    Highlight {
        target: Option<String>,
    },
    Act {
        #[serde(default)]
        target: Option<String>,
        action: Action,
    },
    /// What is different since the last `Act` began.
    Changes,
    Shot {
        #[serde(default)]
        target: Option<String>,
        /// Outlines the problems.
        #[serde(default)]
        mark: bool,
        /// Without scrolling the widget into view.
        #[serde(default)]
        still: bool,
    },
    Resize {
        width: f64,
        height: f64,
    },
    Maximize,
    /// Shows the application in light or dark. `None` is its own choice.
    Theme {
        dark: Option<bool>,
        /// Also when this inspector is gone. If not, the application is then as before.
        #[serde(default)]
        keep: bool,
    },
    Performance,
    /// Brings the window to the front.
    Raise,
}

impl Op {
    /// Whether it leaves the application as it is.
    pub fn only_looks(&self) -> bool {
        match self {
            Self::Hello { .. }
            | Self::Status
            | Self::Tree { .. }
            | Self::Show { .. }
            | Self::Problems
            | Self::Changes
            | Self::Performance => true,
            Self::Shot { target, still, .. } => target.is_none() || *still,
            _ => false,
        }
    }

    /// The widget it is about.
    pub fn target(&self) -> Option<&str> {
        match self {
            Self::Show { target } => Some(target),
            Self::Tree { under: target, .. }
            | Self::Select { target }
            | Self::Highlight { target }
            | Self::Act { target, .. }
            | Self::Shot { target, .. } => target.as_deref(),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(tag = "do", rename_all = "snake_case")]
pub enum Action {
    Click,
    DoubleClick,
    RightClick,
    Hover,
    Focus,
    /// Types into what has the focus, or into the target.
    Type {
        text: String,
    },
    /// Replaces the text of a field.
    Fill {
        text: String,
    },
    /// Keys such as `Ctrl+S`, `Tab` or `Down`.
    Press {
        keys: String,
    },
    /// Turns the wheel: positive `dy` shows what is further down.
    Scroll {
        dx: f64,
        dy: f64,
    },
    Drag {
        to: String,
    },
    Reveal,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Answer {
    pub id: u64,
    #[serde(flatten)]
    pub reply: Reply,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "reply", rename_all = "snake_case")]
pub enum Reply {
    Done,
    /// Says what went wrong and what to try.
    Error {
        message: String,
    },
    Status(Status),
    Tree {
        items: Vec<Item>,
    },
    Details(Box<Details>),
    Problems {
        problems: Vec<Problem>,
    },
    Changes {
        changes: Vec<String>,
    },
    Picture(Picture),
    Performance(Performance),
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Status {
    pub app: String,
    pub pid: u32,
    /// Counts frames, so that an inspector knows when to look again.
    pub revision: u64,
    pub selected: Option<String>,
    pub selected_window: usize,
    pub picking: bool,
    pub windows: Vec<WindowInfo>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct WindowInfo {
    pub title: String,
    pub width: f64,
    pub height: f64,
    pub scale: f64,
    pub dark: bool,
    pub focused: bool,
    #[serde(default)]
    pub maximized: bool,
    #[serde(default)]
    pub minimized: bool,
    pub renderer: String,
}

/// One widget, or one row or cell that a widget draws itself.
#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Item {
    /// Such as `#12`, to be given as a target.
    pub id: String,
    pub depth: usize,
    /// What it is to a user: `button`, `input`, `row`.
    pub kind: String,
    pub name: String,
    /// `disabled`, `focused`, `checked`, `error: ..` and so on.
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub state: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub value: Option<String>,
    /// Left, top, right, bottom in the window.
    pub bounds: [f64; 4],
    /// `src/settings.rs:42`
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    /// The type of the widget.
    pub widget: String,
}

impl Item {
    /// One line without the id, such as `input "Name" = "Ada" (focused)`.
    pub fn line(&self) -> String {
        let mut line = self.kind.clone();
        if !self.name.is_empty() {
            line += &format!(" {:?}", self.name);
        }
        if let Some(value) = &self.value {
            line += &format!(" = {value:?}");
        }
        if !self.state.is_empty() {
            line += &format!(" ({})", self.state.join(", "));
        }
        line
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Details {
    pub item: Item,
    /// Facts to show, in order: a heading, then names and values.
    pub sections: Vec<(String, Vec<(String, String)>)>,
    /// From the window down to the widget, with ids.
    pub path: Vec<(String, String)>,
    pub problems: Vec<Problem>,
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Problem {
    /// `cut_off`, `outside`, `overflow`, `unnamed`, `small`, `covered`, `unreachable`,
    /// `empty`, `contrast` or `same_key`.
    pub kind: String,
    /// Empty for `same_key`, which is about the rows of a widget and not a place.
    pub target: String,
    /// The widget in words.
    pub widget: String,
    /// What is wrong, with numbers.
    pub what: String,
    pub fix: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub source: Option<String>,
    pub bounds: [f64; 4],
}

#[derive(Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Picture {
    pub width: u32,
    pub height: u32,
    pub scale: f64,
    /// Base64.
    pub png: String,
    /// Set if the window's renderer cannot be read and another one drew this.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub note: Option<String>,
}

impl std::fmt::Debug for Picture {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        write!(f, "Picture({}x{})", self.width, self.height)
    }
}

impl Picture {
    pub fn bytes(&self) -> Result<Vec<u8>, String> {
        use base64::Engine;
        base64::engine::general_purpose::STANDARD
            .decode(&self.png)
            .map_err(|e| e.to_string())
    }
}

#[derive(Debug, Clone, Default, PartialEq, Serialize, Deserialize)]
pub struct Performance {
    pub frames: u64,
    pub fps: f64,
    pub frame_ms: f64,
    pub p95_ms: f64,
    pub tick_ms: f64,
    pub layout_ms: f64,
    pub paint_ms: f64,
    pub render_ms: f64,
    pub present_ms: f64,
    pub widgets: usize,
    pub commands: usize,
    pub texts: usize,
    pub overflowing: u32,
}

/// Written by an application that can be inspected, for inspectors to find.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Card {
    pub version: u32,
    pub app: String,
    pub pid: u32,
    pub port: u16,
    pub token: String,
    pub started: u64,
    /// Where the application was started, which its source lines are often relative to.
    #[serde(default)]
    pub dir: String,
    /// The Android device it runs on. There is no port then: each inspector has adb open
    /// one for as long as it is connected.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub device: Option<Device>,
}

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct Device {
    /// As `adb devices` lists it.
    pub serial: String,
    /// The process id on the device.
    pub pid: u32,
}

/// The first message of a page in a browser, to the bridge that `sagui-inspect web` starts.
///
/// Both know a key, and neither sends it: each proves with an HMAC over two random words,
/// one from either side, that it knows it. Whatever else listens at that port learns
/// nothing, and a page that was not opened by the inspector gets no answer.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PageHello {
    pub version: u32,
    /// Which key: that of a link, or of a page that was connected before.
    pub key: String,
    pub nonce: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct BridgeProof {
    pub nonce: String,
    pub proof: String,
}

/// After it the bridge says [`WELCOME`], and the page answers [`Request`]s like any
/// application.
#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct PageProof {
    pub proof: String,
    /// The title of the application.
    pub app: String,
}

pub const WELCOME: &str = "welcome";

/// The name of the socket of an application on an Android device, before its process id.
pub const DEVICE_SOCKET: &str = "sagui-inspect-";

/// Where an application on Android looks for tokens, in its private folder: a file for each
/// inspector. No backup takes this part of it.
pub const DEVICE_TOKENS: &str = "no_backup/sagui-inspect";

/// What the address of a page carries after `#`, before the port, the name of a
/// key and the key, with dots between them.
pub const PAGE_KEY: &str = "sagui-inspect=";

/// The id of the last line of a tree that is not whole.
pub const MORE: &str = "#more";

static ELSEWHERE: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

/// Keeps the cards of this process in another folder, so that what a test starts is not in
/// the list of a developer who works at the same time.
#[doc(hidden)]
pub fn keep_cards_in(dir: std::path::PathBuf) {
    let _ = ELSEWHERE.set(dir);
}

/// Where the cards are.
pub fn cards_dir() -> std::path::PathBuf {
    if let Some(dir) = ELSEWHERE.get() {
        return dir.clone();
    }
    let base = if cfg!(windows) {
        std::env::var_os("LOCALAPPDATA")
    } else {
        std::env::var_os("XDG_RUNTIME_DIR").or_else(|| std::env::var_os("HOME"))
    };
    let base = base.map_or_else(std::env::temp_dir, std::path::PathBuf::from);
    base.join(if cfg!(windows) {
        "sagui-inspect"
    } else {
        ".sagui-inspect"
    })
}
