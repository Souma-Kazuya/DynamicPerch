//! Clickable regions and hit-testing for the Windows notch UI.

use dynamic_perch_core::layout::RectF;

#[derive(Clone, Copy, PartialEq, Eq, Debug, Hash)]
pub enum WinPanelId {
    Music,
    Search,
    Ai,
    Calendar,
    Notes,
    Widgets,
    Calls,
    Tools,
    TaskMgr,
    Clipboard,
    Notifications,
    Controls,
    Companion,
}

impl WinPanelId {
    pub const ALL: [WinPanelId; 13] = [
        WinPanelId::Music,
        WinPanelId::Search,
        WinPanelId::Ai,
        WinPanelId::Calendar,
        WinPanelId::Notes,
        WinPanelId::Widgets,
        WinPanelId::Calls,
        WinPanelId::Tools,
        WinPanelId::TaskMgr,
        WinPanelId::Clipboard,
        WinPanelId::Notifications,
        WinPanelId::Controls,
        WinPanelId::Companion,
    ];

    pub fn config_name(self) -> &'static str {
        match self {
            Self::Music => "music",
            Self::Search => "search",
            Self::Ai => "ai",
            Self::Calendar => "calendar",
            Self::Notes => "notes",
            Self::Widgets => "widgets",
            Self::Calls => "calls",
            Self::Tools => "tools",
            Self::TaskMgr => "taskmgr",
            Self::Clipboard => "clipboard",
            Self::Notifications => "notifications",
            Self::Controls => "controls",
            Self::Companion => "kdeconnect",
        }
    }

    pub fn from_config_name(s: &str) -> Option<Self> {
        match s.to_ascii_lowercase().as_str() {
            "music" => Some(Self::Music),
            "search" => Some(Self::Search),
            "ai" => Some(Self::Ai),
            "calendar" => Some(Self::Calendar),
            "notes" => Some(Self::Notes),
            "widgets" => Some(Self::Widgets),
            "calls" => Some(Self::Calls),
            "tools" => Some(Self::Tools),
            "taskmgr" => Some(Self::TaskMgr),
            "clipboard" => Some(Self::Clipboard),
            "notifications" => Some(Self::Notifications),
            "controls" => Some(Self::Controls),
            "kdeconnect" | "companion" => Some(Self::Companion),
            _ => None,
        }
    }

    pub fn title(self) -> &'static str {
        match self {
            Self::Music => "Music",
            Self::Search => "Search",
            Self::Ai => "AI",
            Self::Calendar => "Calendar",
            Self::Notes => "Notes",
            Self::Widgets => "Widgets",
            Self::Calls => "Recent Calls",
            Self::Tools => "Tools",
            Self::TaskMgr => "Task Manager",
            Self::Clipboard => "Clipboard",
            Self::Notifications => "Notifications",
            Self::Controls => "Quick Controls",
            Self::Companion => "Phone Bridge",
        }
    }

    pub fn icon(self) -> &'static str {
        match self {
            Self::Music => "♫",
            Self::Search => "⌕",
            Self::Ai => "✦",
            Self::Calendar => "◫",
            Self::Notes => "✎",
            Self::Widgets => "◷",
            Self::Calls => "☎",
            Self::Tools => "✂",
            Self::TaskMgr => "◈",
            Self::Clipboard => "❐",
            Self::Notifications => "🔔",
            Self::Controls => "⚙",
            Self::Companion => "⇄",
        }
    }
}

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    SelectTab(WinPanelId),
    OpenUpdate,
    AgentChoice(usize),
    // Music
    MusicPrev,
    MusicPlayPause,
    MusicNext,
    MusicToggleMute,
    // Search
    SearchLaunch(usize),
    SearchWeb,
    // AI
    OpenAi(usize),
    // Calendar & Reminders
    CalPrevMonth,
    CalNextMonth,
    CalSelectDay(u32),
    CalDeleteReminder(usize),
    // Notes
    NotesClear,
    // Widgets
    WidgetRefreshWeather,
    WidgetTimerToggle,
    WidgetTimerReset,
    WidgetTimerPreset(u64),
    // Calls & Quick Dial
    CallsDial(usize),
    CallsDialInput,
    CallsSync,
    CallsRemove(usize),
    CallsClear,
    // Tools
    ToolScreenshotFull,
    // TaskMgr
    TaskKill(u32),
    // Clipboard
    ClipCopy(usize),
    ClipClear,
    // Notifications
    NotifDismiss(u64),
    NotifClearAll,
    // Controls
    CtlVolDown,
    CtlVolUp,
    CtlToggleMute,
    CtlToggleNightLight,
    // Phone Companion
    CompanionRefresh,
    CompanionRing,
    CompanionSendClipboard,
    CompanionClearNotifications,
    // Call Banner
    CallPickUp,
    CallHangUp,
    CallDismiss,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HitRegion {
    pub rect: RectF,
    pub action: Action,
}

pub fn hit_test(regions: &[HitRegion], x: f32, y: f32) -> Option<&HitRegion> {
    regions.iter().rev().find(|r| r.rect.contains(x, y))
}
