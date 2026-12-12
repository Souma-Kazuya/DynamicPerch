//! Clickable regions recorded while drawing, and hit testing (pure).

use crate::layout::RectF;
use crate::panels::PanelId;

#[derive(Clone, Debug, PartialEq)]
pub enum Action {
    SelectTab(PanelId),
    // Music
    MusicPrev,
    MusicPlayPause,
    MusicNext,
    MusicSeek(f32),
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
    // Shelf
    ShelfOpen(usize),
    ShelfRemove(usize),
    ShelfClear,
    // Widgets
    WidgetRefreshWeather,
    WidgetEditLocation,
    WidgetTimerToggle,
    WidgetTimerReset,
    WidgetTimerPreset(u64),
    // Tools
    ToolScreenshotRegion,
    ToolScreenshotFull,
    // TaskMgr
    TaskSortCpu,
    TaskSortMem,
    TaskKill(i32),
    // Clipboard
    ClipCopy(usize),
    ClipPin(usize),
    ClipClear,
    // Controls
    CtlVolume(f32),
    CtlToggleMute,
    CtlBrightness(f32),
    CtlToggleWifi,
    CtlToggleBt,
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
}
