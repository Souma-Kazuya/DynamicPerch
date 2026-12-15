//! Clickable regions recorded while drawing, and hit testing (pure).

use crate::layout::RectF;
use crate::panels::PanelId;

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    SelectTab(PanelId),
    OpenUpdate,
    AgentChoice(usize),
    // Drop overlay choices
    DropKeepShelf,
    DropConvert,
    DropSendPhone,
    DropCancel,
    // Music
    MusicPrev,
    MusicPlayPause,
    MusicNext,
    MusicSeek(f32),
    MusicVolume(f32),
    MusicToggleMute,
    MusicToggleLyrics,
    // Search
    SearchLaunch(usize),
    SearchOpenFolder(usize),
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
    // Shelf
    ShelfToggleMode,
    ShelfOpen(usize),
    ShelfRemove(usize),
    ShelfClear,
    // Widgets
    WidgetRefreshWeather,
    WidgetEditLocation,
    WidgetTimerToggle,
    WidgetTimerReset,
    WidgetTimerPreset(u64),
    // Recent Calls & Quick Dial
    CallsDial(usize),
    CallsDialInput,
    CallsSync,
    CallsRemove(usize),
    CallsClear,
    // Tools
    ToolScreenshotRegion,
    ToolScreenshotFull,
    ToolPickConvert,
    ToolConvertTo(usize),
    // TaskMgr
    TaskSortCpu,
    TaskSortMem,
    TaskKill(i32),
    // Screen Time
    ScreenTimeClear,
    ScreenTimeRange,
    // Clipboard
    ClipCopy(usize),
    ClipPin(usize),
    ClipClear,
    // Notifications
    NotifDismiss(u64),
    NotifClearAll,
    // Controls
    CtlPage(usize),
    CtlVolume(f32),
    CtlToggleMute,
    CtlToggleMicMute,
    CtlBrightness(f32),
    CtlToggleWifi,
    CtlWifiSubpage,
    CtlConnectWifi(usize),
    CtlToggleBt,
    CtlBtSubpage,
    CtlConnectBt(usize),
    CtlToggleNightLight,
    CtlToggleDnd,
    CtlBack,
    // KDE Connect
    KdeRefresh,
    KdeSelectDevice(usize),
    KdeRing,
    KdePing,
    KdeSendClipboard,
    KdeBrowseFiles,
    KdeToggleSmsMode,
    KdeSendInput,
    KdeClearNotifications,
    KdeMirrorScreen,
    // Call controls
    CallPickUp,
    CallHangUp,
    CallDismiss,
}

#[derive(Clone, Debug, PartialEq)]
pub struct HitRegion {
    pub rect: RectF,
    pub action: Action,
    pub drag: bool,
}

pub fn drag_action(base: &Action, f: f32) -> Action {
    let f = f.clamp(0.0, 1.0);
    match base {
        Action::MusicSeek(_) => Action::MusicSeek(f),
        Action::MusicVolume(_) => Action::MusicVolume(f),
        Action::CtlVolume(_) => Action::CtlVolume(f),
        Action::CtlBrightness(_) => Action::CtlBrightness(f),
        other => other.clone(),
    }
}

pub fn hit_test(regions: &[HitRegion], x: f32, y: f32) -> Option<&HitRegion> {
    regions.iter().rev().find(|r| r.rect.contains(x, y))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hit_test_topmost_wins() {
        let regions = vec![
            HitRegion { rect: RectF::new(0.0, 0.0, 20.0, 20.0), action: Action::MusicPrev, drag: false },
            HitRegion { rect: RectF::new(10.0, 0.0, 20.0, 20.0), action: Action::MusicNext, drag: false },
        ];
        assert_eq!(hit_test(&regions, 15.0, 5.0).unwrap().action, Action::MusicNext);
        assert_eq!(hit_test(&regions, 5.0, 5.0).unwrap().action, Action::MusicPrev);
        assert!(hit_test(&regions, 50.0, 5.0).is_none());
    }

    #[test]
    fn hit_test_call_actions() {
        let regions = vec![
            HitRegion { rect: RectF::new(250.0, 14.0, 74.0, 32.0), action: Action::CallPickUp, drag: false },
            HitRegion { rect: RectF::new(330.0, 14.0, 74.0, 32.0), action: Action::CallHangUp, drag: false },
            HitRegion { rect: RectF::new(408.0, 18.0, 22.0, 22.0), action: Action::CallDismiss, drag: false },
        ];
        assert_eq!(hit_test(&regions, 280.0, 25.0).unwrap().action, Action::CallPickUp);
        assert_eq!(hit_test(&regions, 360.0, 25.0).unwrap().action, Action::CallHangUp);
        assert_eq!(hit_test(&regions, 415.0, 25.0).unwrap().action, Action::CallDismiss);
        assert!(hit_test(&regions, 100.0, 25.0).is_none());
    }
}
