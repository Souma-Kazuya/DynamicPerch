pub mod ai;
pub mod calendar;
pub mod clipboard;
pub mod controls;
pub mod kdeconnect;
pub mod music;
pub mod notes;
pub mod search;
pub mod shelf;
pub mod taskmgr;
pub mod tools;
pub mod widgets;

use gtk4::gdk;

use crate::config::{Config, Rgba};
use crate::events::{AppEvent, EventSender};
use crate::layout::RectF;
use crate::ui::hit::{Action, HitRegion};
use crate::ui::painter::Painter;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum PanelId {
    Music,
    Search,
    Ai,
    Calendar,
    Notes,
    Shelf,
    Widgets,
    Tools,
    TaskMgr,
    Clipboard,
    Controls,
    KdeConnect,
}

impl PanelId {
    pub fn from_config_name(s: &str) -> Option<PanelId> {
        match s.to_ascii_lowercase().as_str() {
            "music" => Some(PanelId::Music),
            "search" => Some(PanelId::Search),
            "ai" => Some(PanelId::Ai),
            "calendar" => Some(PanelId::Calendar),
            "notes" => Some(PanelId::Notes),
            "shelf" => Some(PanelId::Shelf),
            "widgets" => Some(PanelId::Widgets),
            "tools" => Some(PanelId::Tools),
            "taskmgr" => Some(PanelId::TaskMgr),
            "clipboard" => Some(PanelId::Clipboard),
            "controls" => Some(PanelId::Controls),
            "kdeconnect" => Some(PanelId::KdeConnect),
            _ => None,
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            PanelId::Music => "Music",
            PanelId::Search => "Search",
            PanelId::Ai => "AI",
            PanelId::Calendar => "Calendar",
            PanelId::Notes => "Notes",
            PanelId::Shelf => "Shelf",
            PanelId::Widgets => "Widgets",
            PanelId::Tools => "Tools",
            PanelId::TaskMgr => "Tasks",
            PanelId::Clipboard => "Clipboard",
            PanelId::Controls => "Controls",
            PanelId::KdeConnect => "KDE Connect",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            PanelId::Music => "♫",
            PanelId::Search => "⌕",
            PanelId::Ai => "✦",
            PanelId::Calendar => "◫",
            PanelId::Notes => "✎",
            PanelId::Shelf => "▤",
            PanelId::Widgets => "◷",
            PanelId::Tools => "✂",
            PanelId::TaskMgr => "◈",
            PanelId::Clipboard => "❐",
            PanelId::Controls => "⚙",
            PanelId::KdeConnect => "⇄",
        }
    }
}

pub fn panel_order(names: &[String]) -> Vec<PanelId> {
    let mut out = Vec::new();
    for id in names.iter().filter_map(|n| PanelId::from_config_name(n)) {
        if !out.contains(&id) {
            out.push(id);
        }
    }
    if out.is_empty() {
        out.push(PanelId::Music);
    }
    out
}

pub struct Ctx<'a> {
    pub cfg: &'a Config,
    pub tx: &'a EventSender,
    pub hover: Option<(f32, f32)>,
}

pub struct StripIndicator {
    pub text: String,
    pub color: Rgba,
}

pub trait Panel {
    fn id(&self) -> PanelId;
    fn on_open(&mut self, ctx: &mut Ctx);
    fn on_close(&mut self, _ctx: &mut Ctx) {}
    fn draw(&mut self, p: &mut Painter, area: RectF, hits: &mut Vec<HitRegion>, ctx: &Ctx);
    fn on_action(&mut self, a: &Action, ctx: &mut Ctx) -> bool;
    fn on_event(&mut self, _e: &AppEvent, _ctx: &mut Ctx) -> bool {
        false
    }
    fn on_key(&mut self, _key: gdk::Key, _ch: Option<char>, _ctx: &mut Ctx) -> bool {
        false
    }
    fn on_wheel(&mut self, _dy: f64) -> bool {
        false
    }
    fn holds_open(&self) -> bool {
        false
    }
    fn strip_indicator(&self) -> Option<StripIndicator> {
        None
    }
    fn tick_1s(&mut self) -> bool {
        false
    }
    fn on_files_dropped(&mut self, _paths: Vec<std::path::PathBuf>, _ctx: &mut Ctx) -> bool {
        false
    }
}

pub fn make_panel(id: PanelId, cfg: &Config) -> Box<dyn Panel> {
    match id {
        PanelId::Music => Box::new(music::MusicPanel::new()),
        PanelId::Search => Box::new(search::SearchPanel::new()),
        PanelId::Ai => Box::new(ai::AiPanel::new()),
        PanelId::Calendar => Box::new(calendar::CalendarPanel::new()),
        PanelId::Notes => Box::new(notes::NotesPanel::new()),
        PanelId::Shelf => Box::new(shelf::ShelfPanel::new()),
        PanelId::Widgets => Box::new(widgets::WidgetsPanel::new(&cfg.weather_place)),
        PanelId::Tools => Box::new(tools::ToolsPanel::new()),
        PanelId::TaskMgr => Box::new(taskmgr::TaskMgrPanel::new()),
        PanelId::Clipboard => Box::new(clipboard::ClipboardPanel::new()),
        PanelId::Controls => Box::new(controls::ControlsPanel::new()),
        PanelId::KdeConnect => Box::new(kdeconnect::KdeConnectPanel::new()),
    }
}
