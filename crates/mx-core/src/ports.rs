use std::future::Future;
use std::pin::Pin;

use serde_json::Value;

use crate::text::Time;

pub type BoxFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

#[derive(Debug, Clone, PartialEq, Eq, Default)]
pub struct CommandOutput {
    pub code: i32,
    pub stdout: String,
    pub stderr: String,
}

impl CommandOutput {
    pub fn ok(&self) -> bool {
        self.code == 0
    }

    pub fn spawn_failure(message: impl Into<String>) -> Self {
        CommandOutput {
            code: -1,
            stdout: String::new(),
            stderr: message.into(),
        }
    }
}

pub trait CommandRunner: Send + Sync {
    fn run(&self, command: String, cwd: Option<String>) -> BoxFuture<'_, CommandOutput>;
}

pub trait Clock: Send + Sync {
    fn now(&self) -> Time;
}

pub struct SystemClock;

impl Clock for SystemClock {
    fn now(&self) -> Time {
        chrono::Local::now()
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TermKey {
    Up,
    Down,
    Left,
    Right,
    Enter,
    Escape,
    Tab,
    Space,
    Backspace,
    Text(String),
}

impl TermKey {
    pub const NAMED: [TermKey; 9] = [
        TermKey::Up,
        TermKey::Down,
        TermKey::Left,
        TermKey::Right,
        TermKey::Enter,
        TermKey::Escape,
        TermKey::Tab,
        TermKey::Space,
        TermKey::Backspace,
    ];

    pub fn name(&self) -> Option<&'static str> {
        Some(match self {
            TermKey::Up => "up",
            TermKey::Down => "down",
            TermKey::Left => "left",
            TermKey::Right => "right",
            TermKey::Enter => "enter",
            TermKey::Escape => "escape",
            TermKey::Tab => "tab",
            TermKey::Space => "space",
            TermKey::Backspace => "backspace",
            TermKey::Text(_) => return None,
        })
    }

    pub fn by_name(name: &str) -> Option<TermKey> {
        TermKey::NAMED.into_iter().find(|k| k.name() == Some(name))
    }
}

pub trait TermInput {
    fn asks_trust(&self) -> bool;
    fn prompt_suggestion(&self) -> Option<String>;
    fn enter(&mut self);
    fn send_keys(&mut self, keys: Vec<TermKey>) -> BoxFuture<'static, ()>;
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TermText {
    pub text: String,
    pub cursor: (u16, u16),
    pub rows: u16,
    pub cols: u16,
}

/// The visible screen with its colors, for a mirror elsewhere: each line in SGR
/// escapes (it starts and ends plain), the cursor, and the modes a keyboard
/// needs to encode keys for the program on it.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TermScreen {
    pub lines: Vec<String>,
    pub cursor: (u16, u16),
    pub cursor_visible: bool,
    pub app_cursor: bool,
    pub bracketed_paste: bool,
    pub rows: u16,
    pub cols: u16,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ShellMark {
    PromptStart,
    CommandStart,
    OutputStart,
    Finished(Option<i32>),
}

#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct TermOutput {
    pub text: String,
    pub from: u64,
    pub end: u64,
    pub marks: Vec<(u64, ShellMark)>,
    pub ever_marked: bool,
    pub exited: Option<Option<i32>>,
    pub version: u64,
}

pub trait OutputTap: Send + Sync {
    fn end(&self) -> u64;
    fn read(&self, from: u64) -> TermOutput;
    fn changed(&self, version: u64) -> BoxFuture<'static, ()>;
}

pub trait Term: TermInput + Send {
    fn start_shell(&mut self, cwd: &str);
    fn start_command(&mut self, command: &str, cwd: &str, display: Option<&str>);
    fn park(&mut self);
    fn remark(&mut self, text: &str);
    fn kill(&mut self) -> BoxFuture<'static, ()>;
    fn hang_up(&mut self);
    fn keep_alive(&mut self) {}
    fn slept_away(&self) -> bool {
        false
    }
    fn relaunch(&mut self, command: &str, cwd: &str);
    fn submit(&mut self, text: &str);
    fn pid(&self) -> Option<u32>;
    fn runs_bash_tool(&self) -> bool {
        false
    }
    fn runs_command(&self) -> bool {
        false
    }
    fn exited(&self) -> bool;
    fn exit_code(&self) -> Option<i32>;
    fn read_text(&self, _scrollback: usize) -> TermText {
        TermText::default()
    }
    fn read_screen(&self) -> TermScreen {
        TermScreen::default()
    }
    /// Bytes straight to the program, as if typed: no paste brackets, no Enter.
    fn write_raw(&mut self, _bytes: &[u8]) {}
    fn output(&self) -> Option<std::sync::Arc<dyn OutputTap>> {
        None
    }
}

pub trait TermFactory: Send + Sync {
    fn create(&self, tab_id: &str) -> Box<dyn Term>;
    fn adopt(&self, _tab_id: &str) -> Option<Box<dyn Term>> {
        None
    }
    fn keeps_sessions(&self) -> bool {
        false
    }
}

pub trait Notifier: Send + Sync {
    fn alert(&self, title: &str, body: &str);
    fn alert_with_image(&self, title: &str, body: &str, image: &str) {
        let _ = image;
        self.alert(title, body);
    }
    fn badge(&self, label: Option<&str>);
    fn open_link(&self, url: &str);
    fn quick_look(&self, path: &str);
    fn reveal(&self, path: &str);
    fn choose_markdown(&self, start_in: Option<&str>) -> BoxFuture<'static, Option<String>>;
}

pub trait PluginBus: Send + Sync {
    fn emit(&self, event: &str, data: Value, activations: &[&str], permission: Option<&str>);
    fn view_closed(&self, plugin_id: &str, view_id: &str);
}

pub trait HookServer: Send + Sync {
    fn port(&self) -> u16;
    fn mcp_config_for(&self, tab_id: &str) -> String;
    fn settings_for(&self, tab_id: &str, cwd: &str) -> String;
}
