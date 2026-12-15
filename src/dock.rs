//! Optional Glass Dock (`gtk4-layer-shell` bar) with pinned apps, file drop, and clock.

use std::cell::RefCell;
use std::path::PathBuf;
use std::process::Command;
use std::rc::Rc;

use chrono::Local;
use gtk4::prelude::*;
use gtk4::{gdk, gio, glib};
use gtk4_layer_shell::{Edge, KeyboardMode, Layer, LayerShell};

use crate::config::{Config, DockEdge, ThemePreset};
use crate::events::{AppEvent, EventSender};

#[derive(Clone)]
struct DockPin {
    name: String,
    exec: String,
    icon: String,
}

pub struct DockHandle {
    win: gtk4::ApplicationWindow,
    container: gtk4::Box,
    css: gtk4::CssProvider,
    cfg: Rc<RefCell<Config>>,
    tx: EventSender,
}

impl DockHandle {
    pub fn new(app: &gtk4::Application, cfg: Config, tx: EventSender) -> Self {
        let win = gtk4::ApplicationWindow::builder()
            .application(app)
            .title("Dynamic Perch Dock")
            .decorated(false)
            .resizable(false)
            .build();
        win.add_css_class("pixelperch-window");

        if gtk4_layer_shell::is_supported() {
            win.init_layer_shell();
            win.set_layer(Layer::Top);
            win.set_keyboard_mode(KeyboardMode::None);
        }

        let container = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
        container.add_css_class("dp-dock-bar");
        win.set_child(Some(&container));

        let css = gtk4::CssProvider::new();
        if let Some(display) = gdk::Display::default() {
            gtk4::style_context_add_provider_for_display(&display, &css, gtk4::STYLE_PROVIDER_PRIORITY_USER);
        }

        let h = Self {
            win,
            container,
            css,
            cfg: Rc::new(RefCell::new(cfg)),
            tx,
        };
        h.apply_config();
        h
    }

    pub fn update_config(&self, cfg: Config) {
        *self.cfg.borrow_mut() = cfg;
        self.apply_config();
    }

    fn apply_config(&self) {
        let cfg = self.cfg.borrow().clone();
        let t = &cfg.theme;
        let (r, g, b, a) = t.bg.rgba_f64();
        let (br, bg_c, bb, ba) = t.border.rgba_f64();
        let (ar, ag, ab, _) = t.accent.rgba_f64();
        let (tr, tg, tb, _) = t.text.rgba_f64();
        let radius = if t.preset == ThemePreset::Cyberpunk { 4 } else { 18 };
        let bg_css = if t.preset == ThemePreset::LiquidGlass {
            format!(
                "linear-gradient(180deg, rgba(255,255,255,0.20) 0%, rgba({},{},{},{:.2}) 45%, rgba({},{},{},{:.2}) 100%)",
                (r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8, a,
                (r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8, a,
            )
        } else {
            format!("rgba({},{},{},{:.2})", (r * 255.0) as u8, (g * 255.0) as u8, (b * 255.0) as u8, a)
        };
        self.css.load_from_string(&format!(
            ".dp-dock-bar {{ background: {bg_css}; border: 1px solid rgba({},{},{},{:.2}); border-radius: {radius}px; padding: 6px 12px; }} \
             .dp-dock-btn {{ background: transparent; border: none; border-radius: {}px; padding: 6px; color: rgb({},{},{}); }} \
             .dp-dock-btn:hover {{ background: rgba({},{},{},0.25); }}",
            (br * 255.0) as u8, (bg_c * 255.0) as u8, (bb * 255.0) as u8, ba,
            if t.preset == ThemePreset::Cyberpunk { 2 } else { 12 },
            (tr * 255.0) as u8, (tg * 255.0) as u8, (tb * 255.0) as u8,
            (ar * 255.0) as u8, (ag * 255.0) as u8, (ab * 255.0) as u8,
        ));
        if !cfg.dock.enabled {
            self.win.set_visible(false);
            return;
        }

        let vertical = matches!(cfg.dock.edge, DockEdge::Left | DockEdge::Right);
        self.container.set_orientation(if vertical {
            gtk4::Orientation::Vertical
        } else {
            gtk4::Orientation::Horizontal
        });

        if gtk4_layer_shell::is_supported() {
            for e in [Edge::Top, Edge::Bottom, Edge::Left, Edge::Right] {
                self.win.set_anchor(e, false);
                self.win.set_margin(e, 0);
            }
            let edge = match cfg.dock.edge {
                DockEdge::Bottom => Edge::Bottom,
                DockEdge::Top => Edge::Top,
                DockEdge::Left => Edge::Left,
                DockEdge::Right => Edge::Right,
            };
            self.win.set_anchor(edge, true);
            if cfg.dock.floating {
                self.win.set_margin(edge, 10);
            }
            self.win.set_exclusive_zone(0);
        }

        // Rebuild dock buttons
        while let Some(child) = self.container.first_child() {
            self.container.remove(&child);
        }

        for id in &cfg.dock.pins {
            if let Some(pin) = resolve_pin(id) {
                let btn = gtk4::Button::new();
                btn.add_css_class("dp-dock-btn");
                btn.set_tooltip_text(Some(&pin.name));
                let img = if !pin.icon.is_empty() {
                    gtk4::Image::from_icon_name(&pin.icon)
                } else {
                    gtk4::Image::from_icon_name("application-x-executable")
                };
                img.set_pixel_size(28);
                btn.set_child(Some(&img));

                let exec = pin.exec.clone();
                btn.connect_clicked(move |_| {
                    let _ = Command::new("sh").args(["-c", &format!("nohup {exec} >/dev/null 2>&1 &")]).spawn();
                });

                // Drop a file on a dock app to open it there
                let drop = gtk4::DropTarget::new(gio::File::static_type(), gdk::DragAction::COPY);
                let exec_d = pin.exec.clone();
                drop.connect_drop(move |_, val, _, _| {
                    if let Ok(file) = val.get::<gio::File>() {
                        if let Some(path) = file.path() {
                            let cmd = format!("nohup {exec_d} {:?} >/dev/null 2>&1 &", path);
                            let _ = Command::new("sh").args(["-c", &cmd]).spawn();
                            return true;
                        }
                    }
                    false
                });
                btn.add_controller(drop);
                self.container.append(&btn);
            }
        }

        if cfg.dock.show_clock {
            let sep = gtk4::Separator::new(if vertical {
                gtk4::Orientation::Horizontal
            } else {
                gtk4::Orientation::Vertical
            });
            self.container.append(&sep);
            let clk = gtk4::Label::new(Some(&Local::now().format("%-I:%M %p").to_string()));
            clk.set_margin_start(6);
            clk.set_margin_end(6);
            let clk_c = clk.clone();
            glib::timeout_add_local(std::time::Duration::from_secs(15), move || {
                clk_c.set_text(&Local::now().format("%-I:%M %p").to_string());
                glib::ControlFlow::Continue
            });
            self.container.append(&clk);
        }

        // Right-click menu on dock
        let rclick = gtk4::GestureClick::new();
        rclick.set_button(3);
        let tx = self.tx.clone();
        let cfg_r = self.cfg.clone();
        let cont = self.container.clone();
        rclick.connect_pressed(move |_, _, x, y| {
            let pop = gtk4::Popover::new();
            let b = gtk4::Box::new(gtk4::Orientation::Vertical, 4);
            let s_btn = gtk4::Button::with_label("Settings");
            let p_btn = gtk4::Button::with_label("Pause / Resume Notch");
            let h_btn = gtk4::Button::with_label("Hide Dock");
            let tx1 = tx.clone();
            let pop1 = pop.clone();
            s_btn.connect_clicked(move |_| { pop1.popdown(); tx1.send(AppEvent::OpenSettings); });
            let tx2 = tx.clone();
            let pop2 = pop.clone();
            p_btn.connect_clicked(move |_| { pop2.popdown(); tx2.send(AppEvent::TogglePause); });
            let tx3 = tx.clone();
            let cfg3 = cfg_r.clone();
            let pop3 = pop.clone();
            h_btn.connect_clicked(move |_| {
                pop3.popdown();
                let mut c = cfg3.borrow().clone();
                c.dock.enabled = false;
                crate::config::save_config(&c);
                tx3.send(AppEvent::ConfigUpdated(Box::new(c)));
            });
            b.append(&s_btn);
            b.append(&p_btn);
            b.append(&h_btn);
            pop.set_child(Some(&b));
            pop.set_parent(&cont);
            pop.set_pointing_to(Some(&gdk::Rectangle::new(x as i32, y as i32, 1, 1)));
            pop.popup();
        });
        self.container.add_controller(rclick);

        self.win.present();
    }
}

fn resolve_pin(desktop_id: &str) -> Option<DockPin> {
    let mut dirs = vec![PathBuf::from("/usr/share/applications")];
    if let Some(h) = std::env::var_os("HOME") {
        dirs.push(PathBuf::from(h).join(".local/share/applications"));
    }
    for dir in dirs {
        let p = dir.join(desktop_id);
        if let Ok(text) = std::fs::read_to_string(&p) {
            let mut name = None;
            let mut exec = None;
            let mut icon = String::new();
            let mut in_entry = false;
            for line in text.lines() {
                let l = line.trim();
                if l.starts_with('[') {
                    in_entry = l == "[Desktop Entry]";
                    continue;
                }
                if !in_entry {
                    continue;
                }
                if let Some((k, v)) = l.split_once('=') {
                    match k.trim() {
                        "Name" if name.is_none() => name = Some(v.trim().to_string()),
                        "Exec" if exec.is_none() => {
                            exec = Some(
                                v.replace("%u", "")
                                    .replace("%U", "")
                                    .replace("%f", "")
                                    .replace("%F", "")
                                    .trim()
                                    .to_string(),
                            );
                        }
                        "Icon" if icon.is_empty() => icon = v.trim().to_string(),
                        _ => {}
                    }
                }
            }
            return Some(DockPin {
                name: name.unwrap_or_else(|| desktop_id.to_string()),
                exec: exec?,
                icon,
            });
        }
    }
    None
}
