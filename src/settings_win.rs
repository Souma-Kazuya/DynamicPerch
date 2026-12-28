//! Native GTK4 Settings window covering General, Appearance, Tabs, Calendar, Dock, and Data.

use std::cell::RefCell;
use std::rc::Rc;

use gtk4::prelude::*;

use crate::config::{CalendarFeed, Config, DockEdge, FaceStyle, Idle, MotionPreset, Rgba, Shape, Theme, ThemePreset, save_config};
use crate::events::{AppEvent, EventSender};
use crate::kept;
use crate::panels::PanelId;

pub fn open_settings_window(app: &gtk4::Application, initial: Config, tx: EventSender) {
    let win = gtk4::ApplicationWindow::builder()
        .application(app)
        .title("Dynamic Perch Settings")
        .default_width(560)
        .default_height(460)
        .build();

    let cfg = Rc::new(RefCell::new(initial));
    let apply = {
        let cfg = cfg.clone();
        let tx = tx.clone();
        move || {
            let snap = cfg.borrow().clone();
            save_config(&snap);
            tx.send(AppEvent::ConfigUpdated(Box::new(snap)));
        }
    };

    let notebook = gtk4::Notebook::new();
    notebook.set_margin_top(8);
    notebook.set_margin_bottom(8);
    notebook.set_margin_start(8);
    notebook.set_margin_end(8);

    // 1. General
    let gen_box = gtk4::Box::new(gtk4::Orientation::Vertical, 10);
    gen_box.set_margin_all(16);
    let add_check = |parent: &gtk4::Box, label: &str, val: bool, on_toggle: Box<dyn Fn(bool)>| {
        let cb = gtk4::CheckButton::with_label(label);
        cb.set_active(val);
        cb.connect_toggled(move |b| on_toggle(b.is_active()));
        parent.append(&cb);
    };

    {
        let c = cfg.borrow().general.clone();
        let cfg1 = cfg.clone();
        let ap1 = apply.clone();
        add_check(&gen_box, "Look for updates on GitHub", c.updates, Box::new(move |v| {
            cfg1.borrow_mut().general.updates = v;
            ap1();
        }));
        let cfg1b = cfg.clone();
        let ap1b = apply.clone();
        add_check(&gen_box, "Automatically download, verify & install updates", c.auto_install_updates, Box::new(move |v| {
            cfg1b.borrow_mut().general.auto_install_updates = v;
            ap1b();
        }));
        let cfg2 = cfg.clone();
        let ap2 = apply.clone();
        add_check(&gen_box, "Fetch synced lyrics (LRCLIB) while playing music", c.synced_lyrics, Box::new(move |v| {
            cfg2.borrow_mut().general.synced_lyrics = v;
            ap2();
        }));
        let cfg3 = cfg.clone();
        let ap3 = apply.clone();
        add_check(&gen_box, "Alert 10 minutes before calendar events", c.calendar_alert_10m, Box::new(move |v| {
            cfg3.borrow_mut().general.calendar_alert_10m = v;
            ap3();
        }));
        let cfg4 = cfg.clone();
        let ap4 = apply.clone();
        add_check(&gen_box, "Track screen time (today & last 7 days)", c.screentime_enabled, Box::new(move |v| {
            cfg4.borrow_mut().general.screentime_enabled = v;
            ap4();
        }));
        let cfg5 = cfg.clone();
        let ap5 = apply.clone();
        add_check(&gen_box, "Background clipboard watcher", c.clipboard_watcher, Box::new(move |v| {
            cfg5.borrow_mut().general.clipboard_watcher = v;
            ap5();
        }));
    }

    let loc_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    loc_row.append(&gtk4::Label::new(Some("Weather location (city or \"auto\"):")));
    let loc_entry = gtk4::Entry::new();
    loc_entry.set_text(&cfg.borrow().weather_place);
    loc_entry.set_hexpand(true);
    let loc_btn = gtk4::Button::with_label("Save");
    {
        let cfg_l = cfg.clone();
        let ap_l = apply.clone();
        let ent = loc_entry.clone();
        loc_btn.connect_clicked(move |_| {
            let txt = ent.text().trim().to_string();
            if !txt.is_empty() {
                cfg_l.borrow_mut().weather_place = txt;
                ap_l();
            }
        });
    }
    loc_row.append(&loc_entry);
    loc_row.append(&loc_btn);
    gen_box.append(&loc_row);

    let gem_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    gem_row.append(&gtk4::Label::new(Some("Gemini API key (inline Ask):")));
    let gem_entry = gtk4::PasswordEntry::new();
    gem_entry.set_text(&cfg.borrow().general.gemini_api_key);
    gem_entry.set_hexpand(true);
    let gem_btn = gtk4::Button::with_label("Save");
    {
        let cfg_g = cfg.clone();
        let ap_g = apply.clone();
        let ent = gem_entry.clone();
        gem_btn.connect_clicked(move |_| {
            cfg_g.borrow_mut().general.gemini_api_key = ent.text().trim().to_string();
            ap_g();
        });
    }
    gem_row.append(&gem_entry);
    gem_row.append(&gem_btn);
    gen_box.append(&gem_row);

    let hooks_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    let install_hooks_btn = gtk4::Button::with_label("Install AI Agent Hooks (Claude, Cursor, Gemini)");
    let remove_hooks_btn = gtk4::Button::with_label("Remove Hooks");
    let hooks_status = gtk4::Label::new(None);
    hooks_status.set_xalign(0.0);
    {
        let st = hooks_status.clone();
        install_hooks_btn.connect_clicked(move |_| {
            st.set_text(&crate::agent_ipc::install_agent_hooks());
        });
        let st2 = hooks_status.clone();
        remove_hooks_btn.connect_clicked(move |_| {
            st2.set_text(&crate::agent_ipc::uninstall_agent_hooks());
        });
    }
    hooks_row.append(&install_hooks_btn);
    hooks_row.append(&remove_hooks_btn);
    gen_box.append(&hooks_row);
    gen_box.append(&hooks_status);

    notebook.append_page(&gen_box, Some(&gtk4::Label::new(Some("General"))));

    // 2. Appearance
    let app_box = gtk4::Box::new(gtk4::Orientation::Vertical, 12);
    app_box.set_margin_all(16);

    let preset_label = gtk4::Label::new(Some("Theme & Architecture:"));
    preset_label.set_xalign(0.0);
    app_box.append(&preset_label);

    let preset_flow = gtk4::FlowBox::new();
    preset_flow.set_selection_mode(gtk4::SelectionMode::None);
    preset_flow.set_max_children_per_line(4);
    preset_flow.set_column_spacing(8);
    preset_flow.set_row_spacing(8);
    let presets = [
        ("Liquid Glass", ThemePreset::LiquidGlass),
        ("Dynamic Glass", ThemePreset::DynamicGlass),
        ("Cyberpunk 2077", ThemePreset::Cyberpunk),
        ("Crimson", ThemePreset::Crimson),
        ("Midnight", ThemePreset::Midnight),
        ("Forest", ThemePreset::Forest),
        ("Amber", ThemePreset::Amber),
    ];
    for (name, preset) in presets {
        let b = gtk4::Button::with_label(name);
        let cfg_p = cfg.clone();
        let ap_p = apply.clone();
        b.connect_clicked(move |_| {
            cfg_p.borrow_mut().theme = Theme::from_preset(preset);
            ap_p();
        });
        preset_flow.insert(&b, -1);
    }
    app_box.append(&preset_flow);

    let shape_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    shape_row.append(&gtk4::Label::new(Some("Shape:")));
    let b_hang = gtk4::Button::with_label("Hanging Notch");
    let b_float = gtk4::Button::with_label("Floating Pill");
    {
        let cfg_s = cfg.clone();
        let ap_s = apply.clone();
        b_hang.connect_clicked(move |_| { cfg_s.borrow_mut().island.shape = Shape::Hanging; ap_s(); });
        let cfg_s2 = cfg.clone();
        let ap_s2 = apply.clone();
        b_float.connect_clicked(move |_| { cfg_s2.borrow_mut().island.shape = Shape::Floating; ap_s2(); });
    }
    shape_row.append(&b_hang);
    shape_row.append(&b_float);
    app_box.append(&shape_row);

    let idle_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    idle_row.append(&gtk4::Label::new(Some("Closed style:")));
    for (lbl, idl) in [("Clock", Idle::Clock), ("Pill", Idle::Pill), ("Thin Line", Idle::Line)] {
        let b = gtk4::Button::with_label(lbl);
        let cfg_i = cfg.clone();
        let ap_i = apply.clone();
        b.connect_clicked(move |_| { cfg_i.borrow_mut().island.idle = idl; ap_i(); });
        idle_row.append(&b);
    }
    app_box.append(&idle_row);

    let motion_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    motion_row.append(&gtk4::Label::new(Some("Motion:")));
    for (lbl, m) in [
        ("Bouncy", MotionPreset::Bouncy),
        ("Smooth", MotionPreset::Smooth),
        ("Quick", MotionPreset::Quick),
        ("None", MotionPreset::None),
    ] {
        let b = gtk4::Button::with_label(lbl);
        let cfg_m = cfg.clone();
        let ap_m = apply.clone();
        b.connect_clicked(move |_| { cfg_m.borrow_mut().island.motion = m; ap_m(); });
        motion_row.append(&b);
    }
    app_box.append(&motion_row);

    let face_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    face_row.append(&gtk4::Label::new(Some("Notchie Face:")));
    for (lbl, f) in [
        ("Notchie", FaceStyle::Notchie),
        ("Cat", FaceStyle::Cat),
        ("Bunny", FaceStyle::Bunny),
        ("Eyes", FaceStyle::Eyes),
        ("Off", FaceStyle::None),
    ] {
        let b = gtk4::Button::with_label(lbl);
        let cfg_f = cfg.clone();
        let ap_f = apply.clone();
        b.connect_clicked(move |_| { cfg_f.borrow_mut().island.face = f; ap_f(); });
        face_row.append(&b);
    }
    app_box.append(&face_row);

    let notchie_toggles = gtk4::Box::new(gtk4::Orientation::Vertical, 4);
    for (lbl, init, setter) in [
        (
            "Per-tab accent colors & ambient glow",
            cfg.borrow().island.tab_colors,
            Box::new(|c: &mut Config, v: bool| c.island.tab_colors = v) as Box<dyn Fn(&mut Config, bool)>,
        ),
        (
            "Scrollable Peek glance card on hover",
            cfg.borrow().island.peek_enabled,
            Box::new(|c: &mut Config, v: bool| c.island.peek_enabled = v),
        ),
        (
            "Auto-hide to thin edge strip when idle",
            cfg.borrow().island.auto_tuck,
            Box::new(|c: &mut Config, v: bool| c.island.auto_tuck = v),
        ),
        (
            "Privacy mode (hide titles & notifications)",
            cfg.borrow().island.privacy_mode,
            Box::new(|c: &mut Config, v: bool| c.island.privacy_mode = v),
        ),
    ] {
        let cb = gtk4::CheckButton::with_label(lbl);
        cb.set_active(init);
        let cfg_c = cfg.clone();
        let ap_c = apply.clone();
        cb.connect_toggled(move |b| {
            setter(&mut cfg_c.borrow_mut(), b.is_active());
            ap_c();
        });
        notchie_toggles.append(&cb);
    }
    app_box.append(&notchie_toggles);

    notebook.append_page(&app_box, Some(&gtk4::Label::new(Some("Appearance"))));

    // 3. Tabs (Enable / Disable / Reorder every tab)
    let tabs_scroll = gtk4::ScrolledWindow::new();
    let tabs_box = gtk4::Box::new(gtk4::Orientation::Vertical, 6);
    tabs_box.set_margin_all(16);
    let rebuild_tabs: std::rc::Rc<dyn Fn()> = {
        let tabs_box = tabs_box.clone();
        let cfg = cfg.clone();
        let apply_rc: std::rc::Rc<dyn Fn()> = std::rc::Rc::new(apply.clone());
        std::rc::Rc::new(move || {
            fn build_list(
                tabs_box: &gtk4::Box,
                cfg: &std::rc::Rc<std::cell::RefCell<Config>>,
                apply: &std::rc::Rc<dyn Fn()>,
            ) {
                while let Some(ch) = tabs_box.first_child() {
                    tabs_box.remove(&ch);
                }
                let mut ordered: Vec<PanelId> = cfg
                    .borrow()
                    .panels
                    .iter()
                    .filter_map(|n| PanelId::ALL.iter().copied().find(|p| p.config_name() == n))
                    .collect();
                for pid in PanelId::ALL {
                    if !ordered.contains(&pid) {
                        ordered.push(pid);
                    }
                }
                for pid in ordered {
                    let row = gtk4::Box::new(gtk4::Orientation::Horizontal, 6);
                    let name = pid.config_name().to_string();
                    let enabled = cfg.borrow().panels.iter().any(|p| p == &name);
                    let cb = gtk4::CheckButton::with_label(&format!("{}  {}", pid.icon(), pid.title()));
                    cb.set_active(enabled);
                    cb.set_hexpand(true);
                    let cfg_t = cfg.clone();
                    let ap_t = apply.clone();
                    let name_c = name.clone();
                    cb.connect_toggled(move |b| {
                        let mut c = cfg_t.borrow_mut();
                        if b.is_active() {
                            if !c.panels.contains(&name_c) {
                                c.panels.push(name_c.clone());
                            }
                        } else if c.panels.len() > 1 {
                            c.panels.retain(|x| x != &name_c);
                        }
                        drop(c);
                        ap_t();
                    });
                    row.append(&cb);

                    if enabled {
                        let up = gtk4::Button::with_label("↑");
                        let dn = gtk4::Button::with_label("↓");
                        for (btn, dir) in [(up, -1isize), (dn, 1isize)] {
                            let cfg_m = cfg.clone();
                            let ap_m = apply.clone();
                            let tb = tabs_box.clone();
                            let nm = name.clone();
                            btn.connect_clicked(move |_| {
                                let moved = {
                                    let mut c = cfg_m.borrow_mut();
                                    if let Some(i) = c.panels.iter().position(|x| x == &nm) {
                                        let j = (i as isize + dir).clamp(0, c.panels.len() as isize - 1) as usize;
                                        if i != j {
                                            c.panels.swap(i, j);
                                            true
                                        } else {
                                            false
                                        }
                                    } else {
                                        false
                                    }
                                };
                                if moved {
                                    ap_m();
                                    build_list(&tb, &cfg_m, &ap_m);
                                }
                            });
                            row.append(&btn);
                        }
                    }
                    tabs_box.append(&row);
                }
            }
            build_list(&tabs_box, &cfg, &apply_rc);
        })
    };
    rebuild_tabs();
    tabs_scroll.set_child(Some(&tabs_box));
    notebook.append_page(&tabs_scroll, Some(&gtk4::Label::new(Some("Tabs"))));

    // 4. Calendar (.ics feeds)
    let cal_box = gtk4::Box::new(gtk4::Orientation::Vertical, 10);
    cal_box.set_margin_all(16);
    cal_box.append(&gtk4::Label::new(Some("Subscribe to Google Calendar, Outlook, or Todoist secret .ics links:")));
    let name_ent = gtk4::Entry::new();
    name_ent.set_placeholder_text(Some("Calendar Name (e.g. Work)"));
    let url_ent = gtk4::Entry::new();
    url_ent.set_placeholder_text(Some("https://calendar.google.com/calendar/ical/.../basic.ics"));
    let add_cal_btn = gtk4::Button::with_label("Add Calendar Feed");
    let feed_list = gtk4::Label::new(None);
    feed_list.set_xalign(0.0);
    let refresh_feed_label = {
        let cfg_c = cfg.clone();
        let lbl = feed_list.clone();
        move || {
            let names: Vec<String> = cfg_c.borrow().calendars.iter().map(|f| format!("• {} ({})", f.name, f.url)).collect();
            lbl.set_text(&if names.is_empty() { "No subscribed calendars yet.".into() } else { names.join("\n") });
        }
    };
    refresh_feed_label();
    {
        let cfg_c = cfg.clone();
        let ap_c = apply.clone();
        let n_e = name_ent.clone();
        let u_e = url_ent.clone();
        let rf = refresh_feed_label.clone();
        add_cal_btn.connect_clicked(move |_| {
            let name = n_e.text().trim().to_string();
            let url = u_e.text().trim().to_string();
            if !url.is_empty() {
                cfg_c.borrow_mut().calendars.push(CalendarFeed {
                    name: if name.is_empty() { "Calendar".into() } else { name },
                    url,
                    color: Rgba(0xE1, 0x1D, 0x48, 0xFF),
                });
                n_e.set_text("");
                u_e.set_text("");
                ap_c();
                rf();
            }
        });
    }
    cal_box.append(&name_ent);
    cal_box.append(&url_ent);
    cal_box.append(&add_cal_btn);
    cal_box.append(&feed_list);
    notebook.append_page(&cal_box, Some(&gtk4::Label::new(Some("Calendar"))));

    // 5. Dock
    let dock_box = gtk4::Box::new(gtk4::Orientation::Vertical, 10);
    dock_box.set_margin_all(16);
    {
        let d = cfg.borrow().dock.clone();
        let cfg_d1 = cfg.clone();
        let ap_d1 = apply.clone();
        add_check(&dock_box, "Enable Glass Dock", d.enabled, Box::new(move |v| {
            cfg_d1.borrow_mut().dock.enabled = v;
            ap_d1();
        }));
        let cfg_d2 = cfg.clone();
        let ap_d2 = apply.clone();
        add_check(&dock_box, "Floating pill dock style", d.floating, Box::new(move |v| {
            cfg_d2.borrow_mut().dock.floating = v;
            ap_d2();
        }));
        let cfg_d3 = cfg.clone();
        let ap_d3 = apply.clone();
        add_check(&dock_box, "Show clock on dock", d.show_clock, Box::new(move |v| {
            cfg_d3.borrow_mut().dock.show_clock = v;
            ap_d3();
        }));
    }
    let edge_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 8);
    edge_row.append(&gtk4::Label::new(Some("Position:")));
    for (lbl, edge) in [("Bottom", DockEdge::Bottom), ("Top", DockEdge::Top), ("Left", DockEdge::Left), ("Right", DockEdge::Right)] {
        let b = gtk4::Button::with_label(lbl);
        let cfg_e = cfg.clone();
        let ap_e = apply.clone();
        b.connect_clicked(move |_| { cfg_e.borrow_mut().dock.edge = edge; ap_e(); });
        edge_row.append(&b);
    }
    dock_box.append(&edge_row);
    notebook.append_page(&dock_box, Some(&gtk4::Label::new(Some("Dock"))));

    // 6. Data & About
    let data_box = gtk4::Box::new(gtk4::Orientation::Vertical, 10);
    data_box.set_margin_all(16);
    let data_dir = kept::data_dir();
    let cfg_path = crate::config::config_path();
    let logo_row = gtk4::Box::new(gtk4::Orientation::Horizontal, 12);
    let logo_bytes = gtk4::glib::Bytes::from_static(include_bytes!("../assets/logo/variants/dynamic-perch-app-icon-64.png"));
    if let Ok(tex) = gtk4::gdk::Texture::from_bytes(&logo_bytes) {
        let img = gtk4::Image::from_paintable(Some(&tex));
        img.set_pixel_size(48);
        logo_row.append(&img);
    }
    let ver_lbl = gtk4::Label::new(Some(&format!("Dynamic Perch v{}", env!("CARGO_PKG_VERSION"))));
    logo_row.append(&ver_lbl);
    data_box.append(&logo_row);
    data_box.append(&gtk4::Label::new(Some(&format!("Config: {}", cfg_path.display()))));
    data_box.append(&gtk4::Label::new(Some(&format!("Data folder: {}", data_dir.display()))));
    let open_data = gtk4::Button::with_label("Open Data Folder");
    let dd = data_dir.clone();
    open_data.connect_clicked(move |_| {
        let _ = std::process::Command::new("xdg-open").arg(&dd).spawn();
    });
    let open_cfg = gtk4::Button::with_label("Edit config.toml");
    let cp = cfg_path.clone();
    open_cfg.connect_clicked(move |_| {
        let _ = std::process::Command::new("xdg-open").arg(&cp).spawn();
    });
    let check_upd = gtk4::Button::with_label("Check for Updates Now");
    {
        let tx_u = tx.clone();
        let cfg_u = cfg.clone();
        check_upd.connect_clicked(move |_| {
            let auto = cfg_u.borrow().general.auto_install_updates;
            crate::updater::check_for_update_with_feedback(tx_u.clone(), auto, true);
        });
    }
    data_box.append(&open_data);
    data_box.append(&open_cfg);
    data_box.append(&check_upd);
    notebook.append_page(&data_box, Some(&gtk4::Label::new(Some("Data & About"))));

    win.set_child(Some(&notebook));
    win.present();
}

trait MarginExt {
    fn set_margin_all(&self, m: i32);
}

impl MarginExt for gtk4::Box {
    fn set_margin_all(&self, m: i32) {
        self.set_margin_top(m);
        self.set_margin_bottom(m);
        self.set_margin_start(m);
        self.set_margin_end(m);
    }
}
