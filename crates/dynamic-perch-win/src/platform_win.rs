//! Windows native event loop, GDI+ layered-window renderer, system tray, hotkeys,
//! Start Menu search, GSMTC media poller, WASAPI/media keys, drives, tasks, and screenshot capture.

use std::cell::RefCell;
use std::ffi::c_void;
use std::path::PathBuf;
use std::process::Command;
use std::sync::mpsc::Receiver;
use std::time::{Duration, Instant};

use chrono::Local;
use dynamic_perch_core::bridge_proto::{BridgeCallDirection, BridgeEnvelope, CompanionHub};
use dynamic_perch_core::config::{Config, Rgba, Shape, ThemePreset, data_dir, load_config};
use dynamic_perch_core::layout::RectF;

use crate::agent_ipc;
use crate::call::CallSignal;
use crate::draw::{Align, DrawCmd, DrawList, TextStyle};
use crate::events::{DriveInfo, EventSender, MediaState, NotifEntry, ProcEntry, RecentCall, SearchApp, WinAppEvent};
use crate::hit::Action;
use crate::state::WinIslandState;
use crate::updater;
use crate::win32_ffi::*;

const FRAME_W: i32 = 760;
const FRAME_H: i32 = 340;
const TIMER_FRAME: usize = 1;
const TIMER_1S: usize = 2;
const TIMER_POLL: usize = 3;

const ID_TRAY_LIQUID: usize = 1001;
const ID_TRAY_CYBER: usize = 1002;
const ID_TRAY_CRIMSON: usize = 1003;
const ID_TRAY_SHAPE: usize = 1004;
const ID_TRAY_PAUSE: usize = 1005;
const ID_TRAY_UPDATE: usize = 1006;
const ID_TRAY_QUIT: usize = 1007;

struct RuntimeBox {
    hwnd: HWND,
    state: WinIslandState,
    rx: Receiver<WinAppEvent>,
    hub: CompanionHub,
    last_frame: Instant,
}

thread_local! {
    static RT: RefCell<Option<RuntimeBox>> = const { RefCell::new(None) };
}

fn argb(c: Rgba) -> u32 {
    ((c.3 as u32) << 24) | ((c.0 as u32) << 16) | ((c.1 as u32) << 8) | (c.2 as u32)
}

pub fn run() {
    let mut gdip_token: usize = 0;
    let startup_input = GdiplusStartupInput {
        GdiplusVersion: 1,
        DebugEventCallback: std::ptr::null(),
        SuppressBackgroundThread: 0,
        SuppressExternalCodecs: 0,
    };
    unsafe {
        let _ = GdiplusStartup(&mut gdip_token, &startup_input, std::ptr::null_mut());
    }

    let (cfg, _) = load_config();
    let (tx, rx) = EventSender::new();
    let hub = CompanionHub::new_with_token(cfg.phone_bridge.companion_token.clone());

    start_companion_server(
        hub.clone(),
        tx.clone(),
        cfg.phone_bridge.companion_port,
        cfg.phone_bridge.allow_remote_clipboard,
    );
    let tx_agent = tx.clone();
    agent_ipc::start_server(move |req| {
        tx_agent.send(WinAppEvent::AgentRequest(req));
    });
    if cfg.general.updates {
        updater::check_for_update(tx.clone(), cfg.general.auto_install_updates);
    }

    spawn_initial_polls(tx.clone(), cfg.weather_place.clone());

    let state = WinIslandState::new(cfg, tx, hub.clone());

    unsafe {
        let hinst = GetModuleHandleW(std::ptr::null());
        let cls_name = to_wide("DynamicPerchWinClass");
        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as UINT,
            style: 0,
            lpfnWndProc: wnd_proc,
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: LoadIconW(0, 32512 as *const u16),
            hCursor: LoadCursorW(0, 32512 as *const u16),
            hbrBackground: 0,
            lpszMenuName: std::ptr::null(),
            lpszClassName: cls_name.as_ptr(),
            hIconSm: 0,
        };
        RegisterClassExW(&wc);

        let screen_w = GetSystemMetrics(SM_CXSCREEN).max(FRAME_W);
        let x = (screen_w - FRAME_W) / 2;
        let title = to_wide("Dynamic Perch");
        let hwnd = CreateWindowExW(
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            cls_name.as_ptr(),
            title.as_ptr(),
            WS_POPUP | WS_VISIBLE,
            x,
            0,
            FRAME_W,
            FRAME_H,
            0,
            0,
            hinst,
            std::ptr::null_mut(),
        );

        RT.with(|cell| {
            *cell.borrow_mut() = Some(RuntimeBox {
                hwnd,
                state,
                rx,
                hub,
                last_frame: Instant::now(),
            });
        });

        add_tray_icon(hwnd);
        AddClipboardFormatListener(hwnd);
        RegisterHotKey(hwnd, 1, MOD_ALT, VK_SPACE);
        RegisterHotKey(hwnd, 2, MOD_CONTROL, VK_SNAPSHOT);
        SetTimer(hwnd, TIMER_FRAME, 16, std::ptr::null());
        SetTimer(hwnd, TIMER_1S, 1000, std::ptr::null());
        SetTimer(hwnd, TIMER_POLL, 4000, std::ptr::null());
        ShowWindow(hwnd, SW_SHOWNOACTIVATE);
        render_window(hwnd);

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, 0, 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }

        remove_tray_icon(hwnd);
        if gdip_token != 0 {
            GdiplusShutdown(gdip_token);
        }
    }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: UINT, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_TIMER => {
            let mut need_draw = false;
            let mut quit_for_update = false;
            let mut tx_for_poll: Option<(EventSender, String, CompanionHub)> = None;
            RT.with(|cell| {
                let mut guard = cell.borrow_mut();
                if let Some(rt) = guard.as_mut() {
                    while let Ok(ev) = rt.rx.try_recv() {
                        match ev {
                            WinAppEvent::TriggerScreenshot => {
                                capture_screen_to_disk(&rt.state.tx);
                            }
                            WinAppEvent::UpdateInstalled { relaunch_path, .. } => {
                                updater::spawn_self_replace_and_relaunch(&relaunch_path);
                                quit_for_update = true;
                            }
                            other => rt.state.handle_event(other),
                        }
                        need_draw = true;
                    }
                    if wparam == TIMER_FRAME {
                        let dt = rt.last_frame.elapsed().as_secs_f32();
                        rt.last_frame = Instant::now();
                        if rt.state.step_animation(dt) {
                            need_draw = true;
                        }
                    } else if wparam == TIMER_1S {
                        let tx = rt.state.tx.clone();
                        if rt.state.panels.tick_1s(&tx) || !rt.state.expanded {
                            need_draw = true;
                        }
                    } else if wparam == TIMER_POLL {
                        tx_for_poll = Some((rt.state.tx.clone(), rt.state.panels.weather_place.clone(), rt.hub.clone()));
                    }
                }
            });
            if quit_for_update {
                unsafe { PostQuitMessage(0); }
                return 0;
            }
            if let Some((tx, _place, hub)) = tx_for_poll {
                tx.send(WinAppEvent::Companions(hub.connected_devices()));
                poll_system_async(tx);
            }
            if need_draw {
                render_window(hwnd);
            }
            0
        }
        WM_MOUSEMOVE => {
            let x = (lparam & 0xFFFF) as i16 as f32;
            let y = ((lparam >> 16) & 0xFFFF) as i16 as f32;
            RT.with(|cell| {
                if let Some(rt) = cell.borrow_mut().as_mut() {
                    if !rt.state.pointer_inside {
                        rt.state.pointer_inside = true;
                        rt.state.hover_leave_at = None;
                        if !rt.state.expanded {
                            rt.state.hover_enter_at = Some(Instant::now());
                        }
                        let mut tme = TRACKMOUSEEVENT {
                            cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as DWORD,
                            dwFlags: TME_LEAVE,
                            hwndTrack: hwnd,
                            dwHoverTime: 0,
                        };
                        unsafe { TrackMouseEvent(&mut tme); }
                    }
                    rt.state.hover = Some((x, y));
                }
            });
            render_window(hwnd);
            0
        }
        WM_MOUSELEAVE => {
            RT.with(|cell| {
                if let Some(rt) = cell.borrow_mut().as_mut() {
                    rt.state.pointer_inside = false;
                    rt.state.hover = None;
                    rt.state.hover_enter_at = None;
                    if rt.state.expanded {
                        rt.state.hover_leave_at = Some(Instant::now());
                    }
                }
            });
            render_window(hwnd);
            0
        }
        WM_LBUTTONUP => {
            let x = (lparam & 0xFFFF) as i16 as f32;
            let y = ((lparam >> 16) & 0xFFFF) as i16 as f32;
            let mut local_act: Option<Action> = None;
            RT.with(|cell| {
                if let Some(rt) = cell.borrow_mut().as_mut() {
                    if let Some(hr) = crate::hit::hit_test(&rt.state.hits, x, y).cloned() {
                        local_act = Some(hr.action.clone());
                    }
                    rt.state.handle_click(x, y);
                }
            });
            if let Some(act) = local_act {
                execute_win_side_effect(act);
            }
            render_window(hwnd);
            0
        }
        WM_RBUTTONUP => {
            unsafe { show_tray_menu(hwnd); }
            0
        }
        WM_CHAR | WM_KEYDOWN => {
            let handled = RT.with(|cell| {
                if let Some(rt) = cell.borrow_mut().as_mut() {
                    if msg == WM_KEYDOWN {
                        if wparam == VK_BACK {
                            return rt.state.handle_key(None, true, false);
                        }
                        if wparam == VK_RETURN {
                            return rt.state.handle_key(None, false, true);
                        }
                        if wparam == VK_ESCAPE {
                            rt.state.set_expanded(false);
                            return true;
                        }
                    } else if let Some(ch) = char::from_u32(wparam as u32) {
                        return rt.state.handle_key(Some(ch), false, false);
                    }
                }
                false
            });
            if handled {
                render_window(hwnd);
            }
            0
        }
        WM_HOTKEY => {
            RT.with(|cell| {
                if let Some(rt) = cell.borrow_mut().as_mut() {
                    if wparam == 1 {
                        rt.state.handle_event(WinAppEvent::OpenSearch);
                    } else if wparam == 2 {
                        capture_screen_to_disk(&rt.state.tx);
                    }
                }
            });
            render_window(hwnd);
            0
        }
        WM_CLIPBOARDUPDATE => {
            if let Some(txt) = read_clipboard_text() {
                RT.with(|cell| {
                    if let Some(rt) = cell.borrow_mut().as_mut() {
                        rt.state.handle_event(WinAppEvent::ClipboardText(txt));
                    }
                });
            }
            0
        }
        WM_APP_TRAY => {
            let event = (lparam & 0xFFFF) as UINT;
            if event == WM_RBUTTONUP || event == WM_LBUTTONUP {
                unsafe { show_tray_menu(hwnd); }
            }
            0
        }
        WM_COMMAND => {
            let id = wparam & 0xFFFF;
            match id {
                ID_TRAY_LIQUID => RT.with(|c| if let Some(r) = c.borrow_mut().as_mut() { r.state.set_theme_preset(ThemePreset::LiquidGlass); }),
                ID_TRAY_CYBER => RT.with(|c| if let Some(r) = c.borrow_mut().as_mut() { r.state.set_theme_preset(ThemePreset::Cyberpunk); }),
                ID_TRAY_CRIMSON => RT.with(|c| if let Some(r) = c.borrow_mut().as_mut() { r.state.set_theme_preset(ThemePreset::Crimson); }),
                ID_TRAY_SHAPE => RT.with(|c| if let Some(r) = c.borrow_mut().as_mut() {
                    let next = if r.state.cfg.island.shape == Shape::Hanging { Shape::Floating } else { Shape::Hanging };
                    r.state.set_shape(next);
                }),
                ID_TRAY_PAUSE => RT.with(|c| if let Some(r) = c.borrow_mut().as_mut() { r.state.handle_event(WinAppEvent::TogglePause); }),
                ID_TRAY_UPDATE => RT.with(|c| if let Some(r) = c.borrow_mut().as_mut() {
                    updater::check_for_update_with_feedback(r.state.tx.clone(), r.state.cfg.general.auto_install_updates, true);
                }),
                ID_TRAY_QUIT => unsafe { PostQuitMessage(0); },
                _ => {}
            }
            render_window(hwnd);
            0
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0); }
            0
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

fn execute_win_side_effect(action: Action) {
    unsafe {
        match action {
            Action::MusicPlayPause => tap_vk(VK_MEDIA_PLAY_PAUSE),
            Action::MusicPrev => tap_vk(VK_MEDIA_PREV_TRACK),
            Action::MusicNext => tap_vk(VK_MEDIA_NEXT_TRACK),
            Action::MusicToggleMute | Action::CtlToggleMute => tap_vk(VK_VOLUME_MUTE),
            Action::CtlVolUp => tap_vk(VK_VOLUME_UP),
            Action::CtlVolDown => tap_vk(VK_VOLUME_DOWN),
            Action::TaskKill(pid) => {
                if pid > 4 {
                    let expected_name = RT.with(|c| {
                        c.borrow()
                            .as_ref()
                            .and_then(|rt| rt.state.panels.procs.iter().find(|p| p.pid == pid).map(|p| p.name.clone()))
                    });
                    let h = OpenProcess(PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
                    if h != 0 {
                        let mut exe_buf = [0u16; 512];
                        let mut sz = exe_buf.len() as DWORD;
                        let name_ok = if let Some(exp) = expected_name {
                            if QueryFullProcessImageNameW(h, 0, exe_buf.as_mut_ptr(), &mut sz) != 0 && sz > 0 {
                                let full = String::from_utf16_lossy(&exe_buf[..sz as usize]);
                                let base = full.rsplit(['\\', '/']).next().unwrap_or("");
                                base.eq_ignore_ascii_case(&exp)
                            } else {
                                false
                            }
                        } else {
                            false
                        };
                        if name_ok {
                            TerminateProcess(h, 1);
                        }
                        CloseHandle(h);
                    }
                }
            }
            Action::ClipCopy(idx) => {
                RT.with(|c| {
                    if let Some(rt) = c.borrow().as_ref() {
                        if let Some(txt) = rt.state.panels.clipboard.get(idx) {
                            write_clipboard_text(txt);
                        }
                    }
                });
            }
            Action::CompanionSendClipboard => {
                if let Some(txt) = read_clipboard_text() {
                    RT.with(|c| {
                        if let Some(rt) = c.borrow().as_ref() {
                            let _ = rt.hub.send_to("", &BridgeEnvelope::ClipboardSync { device_id: "windows".into(), text: txt });
                        }
                    });
                }
            }
            Action::ToolScreenshotFull => {
                RT.with(|c| {
                    if let Some(rt) = c.borrow().as_ref() {
                        capture_screen_to_disk(&rt.state.tx);
                    }
                });
            }
            _ => {}
        }
    }
}

unsafe fn tap_vk(vk: u8) {
    keybd_event(vk, 0, 0, 0);
    keybd_event(vk, 0, KEYEVENTF_KEYUP, 0);
}

fn render_window(hwnd: HWND) {
    let dl: Option<DrawList> = RT.with(|cell| {
        cell.borrow_mut().as_mut().map(|rt| rt.state.build_draw_list(FRAME_W as f32))
    });
    let Some(dl) = dl else { return };

    unsafe {
        let screen_dc = GetDC(0);
        let mem_dc = CreateCompatibleDC(screen_dc);
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as DWORD,
                biWidth: FRAME_W,
                biHeight: -FRAME_H,
                biPlanes: 1,
                biBitCount: 32,
                biCompression: 0,
                biSizeImage: 0,
                biXPelsPerMeter: 0,
                biYPelsPerMeter: 0,
                biClrUsed: 0,
                biClrImportant: 0,
            },
            bmiColors: [0],
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        let dib = CreateDIBSection(mem_dc, &bmi, 0, &mut bits, 0, 0);
        let old = SelectObject(mem_dc, dib);

        let mut gfx: *mut c_void = std::ptr::null_mut();
        if GdipCreateFromHDC(mem_dc, &mut gfx) == 0 && !gfx.is_null() {
            GdipSetSmoothingMode(gfx, 4); // AntiAlias
            GdipSetTextRenderingHint(gfx, 4); // AntiAliasGridFit
            GdipGraphicsClear(gfx, 0);
            paint_draw_list(gfx, &dl);
            GdipDeleteGraphics(gfx);
        }

        let screen_w = GetSystemMetrics(SM_CXSCREEN).max(FRAME_W);
        let dst_pt = POINT { x: (screen_w - FRAME_W) / 2, y: 0 };
        let src_pt = POINT { x: 0, y: 0 };
        let sz = SIZE { cx: FRAME_W, cy: FRAME_H };
        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER,
            BlendFlags: 0,
            SourceConstantAlpha: 255,
            AlphaFormat: AC_SRC_ALPHA,
        };
        UpdateLayeredWindow(hwnd, screen_dc, &dst_pt, &sz, mem_dc, &src_pt, 0, &blend, ULW_ALPHA);

        SelectObject(mem_dc, old);
        DeleteObject(dib);
        DeleteDC(mem_dc);
        ReleaseDC(0, screen_dc);
    }
}

unsafe fn paint_draw_list(gfx: *mut c_void, dl: &DrawList) {
    for cmd in &dl.cmds {
        match cmd {
            DrawCmd::IslandShell { rect, radius, shape, shoulder, theme } => {
                paint_shell(gfx, *rect, *radius, *shape, *shoulder, theme);
            }
            DrawCmd::FillRound { rect, radius, color, cyber } => {
                let mut path = std::ptr::null_mut();
                if GdipCreatePath(0, &mut path) == 0 {
                    build_round_path(path, *rect, *radius, *cyber);
                    let mut brush = std::ptr::null_mut();
                    if GdipCreateSolidFill(argb(*color), &mut brush) == 0 {
                        GdipFillPath(gfx, brush, path);
                        GdipDeleteBrush(brush);
                    }
                    GdipDeletePath(path);
                }
            }
            DrawCmd::StrokeRound { rect, radius, color, width, cyber } => {
                let mut path = std::ptr::null_mut();
                if GdipCreatePath(0, &mut path) == 0 {
                    build_round_path(path, *rect, *radius, *cyber);
                    let mut pen = std::ptr::null_mut();
                    if GdipCreatePen1(argb(*color), *width, 2, &mut pen) == 0 {
                        GdipDrawPath(gfx, pen, path);
                        GdipDeletePen(pen);
                    }
                    GdipDeletePath(path);
                }
            }
            DrawCmd::Line { x1, y1, x2, y2, color, width } => {
                let mut pen = std::ptr::null_mut();
                if GdipCreatePen1(argb(*color), *width, 2, &mut pen) == 0 {
                    GdipDrawLine(gfx, pen, *x1, *y1, *x2, *y2);
                    GdipDeletePen(pen);
                }
            }
            DrawCmd::Text { rect, text, style } => {
                paint_text(gfx, *rect, text, *style);
            }
        }
    }
}

unsafe fn build_round_path(path: *mut c_void, r: RectF, radius: f32, cyber: bool) {
    if cyber {
        let cut = (radius * 0.75).clamp(2.0, 10.0).min(r.w / 2.5).min(r.h / 2.5);
        GdipAddPathLine(path, r.x + cut, r.y, r.x + r.w, r.y);
        GdipAddPathLine(path, r.x + r.w, r.y, r.x + r.w, r.y + r.h - cut);
        GdipAddPathLine(path, r.x + r.w, r.y + r.h - cut, r.x + r.w - cut, r.y + r.h);
        GdipAddPathLine(path, r.x + r.w - cut, r.y + r.h, r.x, r.y + r.h);
        GdipAddPathLine(path, r.x, r.y + r.h, r.x, r.y + cut);
        GdipClosePathFigure(path);
        return;
    }
    let rad = radius.min(r.w / 2.0).min(r.h / 2.0).max(0.5);
    let d = rad * 2.0;
    GdipAddPathArc(path, r.x + r.w - d, r.y, d, d, -90.0, 90.0);
    GdipAddPathArc(path, r.x + r.w - d, r.y + r.h - d, d, d, 0.0, 90.0);
    GdipAddPathArc(path, r.x, r.y + r.h - d, d, d, 90.0, 90.0);
    GdipAddPathArc(path, r.x, r.y, d, d, 180.0, 90.0);
    GdipClosePathFigure(path);
}

unsafe fn paint_shell(
    gfx: *mut c_void,
    r: RectF,
    radius: f32,
    shape: Shape,
    shoulder: f32,
    theme: &dynamic_perch_core::config::Theme,
) {
    let mut path = std::ptr::null_mut();
    if GdipCreatePath(0, &mut path) != 0 {
        return;
    }
    if shape == Shape::Hanging && shoulder > 0.5 {
        let s = shoulder;
        if theme.preset == ThemePreset::Cyberpunk {
            let cut = (radius * 0.7).clamp(6.0, 14.0).min((r.w - 2.0 * s) / 3.0).min(r.h / 2.0);
            GdipAddPathLine(path, r.x, r.y, r.x + s, r.y + s * 0.7);
            GdipAddPathLine(path, r.x + s, r.y + s * 0.7, r.x + s, r.y + r.h - cut);
            GdipAddPathLine(path, r.x + s, r.y + r.h - cut, r.x + s + cut, r.y + r.h);
            GdipAddPathLine(path, r.x + s + cut, r.y + r.h, r.x + r.w - s - cut, r.y + r.h);
            GdipAddPathLine(path, r.x + r.w - s - cut, r.y + r.h, r.x + r.w - s, r.y + r.h - cut);
            GdipAddPathLine(path, r.x + r.w - s, r.y + r.h - cut, r.x + r.w - s, r.y + s * 0.7);
            GdipAddPathLine(path, r.x + r.w - s, r.y + s * 0.7, r.x + r.w, r.y);
            GdipClosePathFigure(path);
        } else {
            let rad = radius.min((r.w - 2.0 * s) / 2.0).min(r.h).max(0.5);
            let d = rad * 2.0;
            GdipAddPathBezier(path, r.x, r.y, r.x + s * 0.55, r.y, r.x + s, r.y + s * 0.45, r.x + s, r.y + s);
            GdipAddPathLine(path, r.x + s, r.y + s, r.x + s, r.y + r.h - rad);
            GdipAddPathArc(path, r.x + s, r.y + r.h - d, d, d, 180.0, -90.0);
            GdipAddPathLine(path, r.x + s + rad, r.y + r.h, r.x + r.w - s - rad, r.y + r.h);
            GdipAddPathArc(path, r.x + r.w - s - d, r.y + r.h - d, d, d, 90.0, -90.0);
            GdipAddPathLine(path, r.x + r.w - s, r.y + r.h - rad, r.x + r.w - s, r.y + s);
            GdipAddPathBezier(path, r.x + r.w - s, r.y + s, r.x + r.w - s, r.y + s * 0.45, r.x + r.w - s * 0.55, r.y, r.x + r.w, r.y);
            GdipClosePathFigure(path);
        }
    } else {
        build_round_path(path, r, radius, theme.preset == ThemePreset::Cyberpunk);
    }

    let mut bg_brush = std::ptr::null_mut();
    if GdipCreateSolidFill(argb(theme.bg), &mut bg_brush) == 0 {
        GdipFillPath(gfx, bg_brush, path);
        GdipDeleteBrush(bg_brush);
    }

    if theme.preset == ThemePreset::LiquidGlass {
        let p1 = GpPointF { x: r.x, y: r.y };
        let p2 = GpPointF { x: r.x, y: r.y + r.h };
        let mut grad = std::ptr::null_mut();
        if GdipCreateLineBrush(&p1, &p2, 0x38FF_FFFF, 0x187D_C7FF, 0, &mut grad) == 0 {
            GdipFillPath(gfx, grad, path);
            GdipDeleteBrush(grad);
        }
    }

    let mut pen = std::ptr::null_mut();
    if GdipCreatePen1(argb(theme.border), 1.25, 2, &mut pen) == 0 {
        GdipDrawPath(gfx, pen, path);
        GdipDeletePen(pen);
    }
    GdipDeletePath(path);

    if theme.preset == ThemePreset::Cyberpunk && r.h >= 20.0 {
        let bx = r.x + shoulder + 18.0;
        let bw = (r.w - 2.0 * (shoulder + 18.0)).max(24.0);
        let mut cpen = std::ptr::null_mut();
        if GdipCreatePen1(argb(theme.ok), 2.0, 2, &mut cpen) == 0 {
            GdipDrawLine(gfx, cpen, bx, r.y + r.h - 1.5, bx + bw, r.y + r.h - 1.5);
            GdipDeletePen(cpen);
        }
    }
}

unsafe fn paint_text(gfx: *mut c_void, r: RectF, text: &str, style: TextStyle) {
    let mut fam = std::ptr::null_mut();
    if style.mono {
        GdipGetGenericFontFamilyMonospace(&mut fam);
    } else {
        let wname = to_wide("Segoe UI");
        if GdipCreateFontFamilyFromName(wname.as_ptr(), std::ptr::null_mut(), &mut fam) != 0 || fam.is_null() {
            GdipGetGenericFontFamilySansSerif(&mut fam);
        }
    }
    if fam.is_null() {
        return;
    }
    let mut font = std::ptr::null_mut();
    let fstyle = if style.bold { 1 } else { 0 };
    if GdipCreateFont(fam, style.size, fstyle, 2, &mut font) == 0 && !font.is_null() {
        let mut fmt = std::ptr::null_mut();
        if GdipCreateStringFormat(0, 0, &mut fmt) == 0 && !fmt.is_null() {
            let align = match style.align {
                Align::Left => 0,
                Align::Center => 1,
                Align::Right => 2,
            };
            GdipSetStringFormatAlign(fmt, align);
            GdipSetStringFormatLineAlign(fmt, 1);
            if style.ellipsis {
                GdipSetStringFormatTrimming(fmt, 3); // StringTrimmingEllipsisCharacter
            }
            let mut brush = std::ptr::null_mut();
            if GdipCreateSolidFill(argb(style.color), &mut brush) == 0 {
                let wtxt = to_wide(text);
                let gr = GpRectF { x: r.x, y: r.y, width: r.w, height: r.h };
                GdipDrawString(gfx, wtxt.as_ptr(), (wtxt.len() - 1) as i32, font, &gr, fmt, brush);
                GdipDeleteBrush(brush);
            }
            GdipDeleteStringFormat(fmt);
        }
        GdipDeleteFont(font);
    }
    GdipDeleteFontFamily(fam);
}

unsafe fn add_tray_icon(hwnd: HWND) {
    let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as DWORD;
    nid.hWnd = hwnd;
    nid.uID = 1;
    nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
    nid.uCallbackMessage = WM_APP_TRAY;
    nid.hIcon = LoadIconW(0, 32512 as *const u16);
    for (i, ch) in "Dynamic Perch (Right-click for Themes & Settings)".encode_utf16().take(127).enumerate() {
        nid.szTip[i] = ch;
    }
    Shell_NotifyIconW(NIM_ADD, &nid);
}

unsafe fn remove_tray_icon(hwnd: HWND) {
    let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
    nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as DWORD;
    nid.hWnd = hwnd;
    nid.uID = 1;
    Shell_NotifyIconW(NIM_DELETE, &nid);
}

unsafe fn show_tray_menu(hwnd: HWND) {
    let menu = CreatePopupMenu();
    let entries = [
        (ID_TRAY_LIQUID, "Theme: Liquid Glass"),
        (ID_TRAY_CYBER, "Theme: Cyberpunk 2077"),
        (ID_TRAY_CRIMSON, "Theme: Crimson"),
    ];
    for (id, lbl) in entries {
        let w = to_wide(lbl);
        AppendMenuW(menu, MF_STRING, id, w.as_ptr());
    }
    AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
    for (id, lbl) in [
        (ID_TRAY_SHAPE, "Toggle Hanging / Floating Shape"),
        (ID_TRAY_PAUSE, "Pause / Resume Notch"),
        (ID_TRAY_UPDATE, "Check for Updates"),
        (ID_TRAY_QUIT, "Quit Dynamic Perch"),
    ] {
        let w = to_wide(lbl);
        AppendMenuW(menu, MF_STRING, id, w.as_ptr());
    }
    let mut pt = POINT::default();
    GetCursorPos(&mut pt);
    SetForegroundWindow(hwnd);
    TrackPopupMenu(menu, 0, pt.x, pt.y, 0, hwnd, std::ptr::null());
    DestroyMenu(menu);
}

fn read_clipboard_text() -> Option<String> {
    unsafe {
        if OpenClipboard(0) == 0 {
            return None;
        }
        let h = GetClipboardData(CF_UNICODETEXT);
        let mut out = None;
        if h != 0 {
            let ptr = GlobalLock(h) as *const u16;
            if !ptr.is_null() {
                let mut len = 0usize;
                while *ptr.add(len) != 0 && len < 65536 {
                    len += 1;
                }
                out = Some(String::from_utf16_lossy(std::slice::from_raw_parts(ptr, len)));
                GlobalUnlock(h);
            }
        }
        CloseClipboard();
        out
    }
}

fn write_clipboard_text(text: &str) {
    unsafe {
        if OpenClipboard(0) == 0 {
            return;
        }
        EmptyClipboard();
        let w = to_wide(text);
        let h = GlobalAlloc(GMEM_MOVEABLE, w.len() * 2);
        if h != 0 {
            let ptr = GlobalLock(h) as *mut u16;
            if !ptr.is_null() {
                std::ptr::copy_nonoverlapping(w.as_ptr(), ptr, w.len());
                GlobalUnlock(h);
                SetClipboardData(CF_UNICODETEXT, h);
            }
        }
        CloseClipboard();
    }
}

fn capture_screen_to_disk(tx: &EventSender) {
    let dir = data_dir().join("screenshots");
    let _ = std::fs::create_dir_all(&dir);
    let ts = Local::now().format("%Y%m%d_%H%M%S");
    let path = dir.join(format!("shot_{ts}.png"));
    let ps = "Add-Type -AssemblyName System.Windows.Forms,System.Drawing; $b=[System.Windows.Forms.Screen]::PrimaryScreen.Bounds; $bmp=New-Object System.Drawing.Bitmap($b.Width,$b.Height); $g=[System.Drawing.Graphics]::FromImage($bmp); $g.CopyFromScreen($b.Location,[System.Drawing.Point]::Empty,$b.Size); $bmp.Save($env:DP_SHOT_PATH);";
    let tx = tx.clone();
    std::thread::spawn(move || {
        let ok = Command::new("powershell")
            .args(["-NoProfile", "-Command", ps])
            .env("DP_SHOT_PATH", &path)
            .status()
            .is_ok_and(|s| s.success());
        tx.send(WinAppEvent::StatusToast(if ok { "Screenshot saved".into() } else { "Screenshot failed".into() }));
    });
}

pub fn shell_open_url(url: &str) {
    if !dynamic_perch_core::config::is_safe_http_url(url) {
        return;
    }
    let op = to_wide("open");
    let target = to_wide(url.trim());
    unsafe {
        ShellExecuteW(0, op.as_ptr(), target.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOW);
    }
}

pub fn shell_open_path(path: &str) {
    let p = std::path::Path::new(path);
    if !p.exists() {
        return;
    }
    let op = to_wide("open");
    let target = to_wide(path);
    unsafe {
        ShellExecuteW(0, op.as_ptr(), target.as_ptr(), std::ptr::null(), std::ptr::null(), SW_SHOW);
    }
}

fn spawn_initial_polls(tx: EventSender, weather_place: String) {
    let tx1 = tx.clone();
    std::thread::spawn(move || {
        tx1.send(WinAppEvent::SearchApps(scan_start_menu_apps()));
        tx1.send(WinAppEvent::Drives(query_windows_drives()));
        tx1.send(WinAppEvent::Processes(query_windows_procs()));
        tx1.send(WinAppEvent::Weather(crate::panels::query_open_meteo(&weather_place)));
    });
    poll_system_async(tx);
}

fn poll_system_async(tx: EventSender) {
    std::thread::spawn(move || {
        tx.send(WinAppEvent::Drives(query_windows_drives()));
        tx.send(WinAppEvent::Processes(query_windows_procs()));
        if let Some(m) = query_gsmtc_media() {
            tx.send(WinAppEvent::Media(Some(m)));
        }
    });
}

fn query_windows_drives() -> Vec<DriveInfo> {
    let mut buf = [0u16; 512];
    let len = unsafe { GetLogicalDriveStringsW(buf.len() as DWORD, buf.as_mut_ptr()) } as usize;
    let mut out = Vec::new();
    let mut start = 0usize;
    while start < len {
        let end = buf[start..].iter().position(|&c| c == 0).unwrap_or(0) + start;
        if end == start {
            break;
        }
        let drive_u16 = &buf[start..=end];
        let mut avail = 0u64;
        let mut total = 0u64;
        let mut free = 0u64;
        if unsafe { GetDiskFreeSpaceExW(drive_u16.as_ptr(), &mut avail, &mut total, &mut free) } != 0 && total > 0 {
            let gb = 1_073_741_824.0;
            let mount = String::from_utf16_lossy(&buf[start..end]);
            out.push(DriveInfo {
                mount,
                used_gb: (total.saturating_sub(free)) as f64 / gb,
                total_gb: total as f64 / gb,
            });
        }
        start = end + 1;
    }
    out
}

fn query_windows_procs() -> Vec<ProcEntry> {
    let mut out = Vec::new();
    unsafe {
        let snap = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snap == -1 || snap == 0 {
            return out;
        }
        let mut pe: PROCESSENTRY32W = std::mem::zeroed();
        pe.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as DWORD;
        if Process32FirstW(snap, &mut pe) != 0 {
            loop {
                let len = pe.szExeFile.iter().position(|&c| c == 0).unwrap_or(pe.szExeFile.len());
                let name = String::from_utf16_lossy(&pe.szExeFile[..len]);
                if !name.is_empty() && pe.th32ProcessID > 4 {
                    out.push(ProcEntry { pid: pe.th32ProcessID, name });
                }
                if Process32NextW(snap, &mut pe) == 0 {
                    break;
                }
            }
        }
        CloseHandle(snap);
    }
    out.into_iter().take(12).collect()
}

fn scan_start_menu_apps() -> Vec<SearchApp> {
    let mut dirs = Vec::new();
    if let Some(p) = std::env::var_os("APPDATA") {
        dirs.push(PathBuf::from(p).join("Microsoft\\Windows\\Start Menu\\Programs"));
    }
    if let Some(p) = std::env::var_os("PROGRAMDATA") {
        dirs.push(PathBuf::from(p).join("Microsoft\\Windows\\Start Menu\\Programs"));
    }
    let mut apps = Vec::new();
    for dir in dirs {
        collect_lnk_recursive(&dir, &mut apps, 0);
    }
    apps.sort_by(|a, b| a.name.cmp(&b.name));
    apps
}

fn collect_lnk_recursive(dir: &PathBuf, out: &mut Vec<SearchApp>, depth: usize) {
    if depth > 4 || out.len() > 250 {
        return;
    }
    let Ok(rd) = std::fs::read_dir(dir) else { return };
    for entry in rd.flatten() {
        let p = entry.path();
        if p.is_dir() {
            collect_lnk_recursive(&p, out, depth + 1);
        } else if p.extension().is_some_and(|e| e.eq_ignore_ascii_case("lnk") || e.eq_ignore_ascii_case("url")) {
            if let Some(stem) = p.file_stem().and_then(|s| s.to_str()) {
                out.push(SearchApp {
                    name: stem.to_string(),
                    path: p.display().to_string(),
                });
            }
        }
    }
}

fn query_gsmtc_media() -> Option<MediaState> {
    let script = r#"
try {
  [Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager, Windows.Media.Control, ContentType=WindowsRuntime] | Out-Null
  $mgr = [Windows.Media.Control.GlobalSystemMediaTransportControlsSessionManager]::RequestAsync().GetAwaiter().GetResult()
  $s = $mgr.GetCurrentSession()
  if ($s) {
    $p = $s.TryGetMediaPropertiesAsync().GetAwaiter().GetResult()
    $pb = $s.GetPlaybackInfo()
    $playing = ($pb.PlaybackStatus -eq 'Playing')
    @{ app = $s.SourceAppUserModelId; title = $p.Title; artist = $p.Artist; playing = $playing } | ConvertTo-Json -Compress
  }
} catch {}
"#;
    let out = Command::new("powershell")
        .args(["-NoProfile", "-WindowStyle", "Hidden", "-Command", script])
        .output()
        .ok()?;
    if !out.status.success() {
        return None;
    }
    let txt = String::from_utf8_lossy(&out.stdout);
    let v: serde_json::Value = serde_json::from_str(txt.trim()).ok()?;
    Some(MediaState {
        app: v["app"].as_str().unwrap_or("").to_string(),
        title: v["title"].as_str().unwrap_or("").to_string(),
        artist: v["artist"].as_str().unwrap_or("").to_string(),
        playing: v["playing"].as_bool().unwrap_or(false),
    })
}

fn start_companion_server(hub: CompanionHub, tx: EventSender, port: u16, allow_remote_clipboard: bool) {
    let hub_c = hub.clone();
    hub.start_listener(port, move |peer_id, env| match env {
        BridgeEnvelope::Hello { .. } => {
            tx.send(WinAppEvent::Companions(hub_c.connected_devices()));
        }
        BridgeEnvelope::CallState {
            device_id,
            device_name,
            state,
            caller_name,
            number,
            notif_id,
        } => {
            let dev = if device_id.is_empty() { peer_id.to_string() } else { device_id };
            match state.as_str() {
                "ringing" => tx.send(WinAppEvent::CallSignal(CallSignal::Incoming {
                    device_id: dev,
                    device_name,
                    contact_name: caller_name,
                    number,
                    notif_id,
                })),
                "offhook" => tx.send(WinAppEvent::CallSignal(CallSignal::BecameActive {
                    device_id: dev,
                    device_name,
                    contact_name: caller_name,
                    number,
                    notif_id,
                })),
                "missed" => tx.send(WinAppEvent::CallSignal(CallSignal::Ended {
                    device_id: dev,
                    reason: crate::call::EndReason::Missed,
                })),
                _ => tx.send(WinAppEvent::CallSignal(CallSignal::Ended {
                    device_id: dev,
                    reason: crate::call::EndReason::RemoteHangup,
                })),
            }
        }
        BridgeEnvelope::RecentCallsSync { calls, .. } => {
            let mapped = calls
                .into_iter()
                .map(|c| RecentCall {
                    name: c.name,
                    number: c.number,
                    direction: c.direction,
                    timestamp: c.timestamp,
                    device_id: if c.device_id.is_empty() { peer_id.to_string() } else { c.device_id },
                })
                .collect();
            tx.send(WinAppEvent::RecentCallsSynced(mapped));
        }
        BridgeEnvelope::NotificationPosted { app, title, body, timestamp, .. } => {
            let summary = if title.is_empty() { app.clone() } else { title };
            tx.send(WinAppEvent::NotificationNew(NotifEntry {
                id: timestamp.max(1) as u64,
                app,
                summary,
                body,
                time: Local::now().format("%I:%M %p").to_string(),
            }));
        }
        BridgeEnvelope::ClipboardSync { text, .. } => {
            if allow_remote_clipboard && !text.is_empty() && text.len() <= 64 * 1024 {
                write_clipboard_text(&text);
                tx.send(WinAppEvent::ClipboardText(text));
            }
        }
        _ => {}
    });
}
