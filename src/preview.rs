//! Quick File Preview window (`Space` or `Esc` to close, Left/Right arrows for next file).

use std::cell::RefCell;
use std::path::PathBuf;
use std::process::Command;
use std::rc::Rc;

use gtk4::prelude::*;
use gtk4::{gdk, glib};

pub fn open_preview(app: &gtk4::Application, initial_path: PathBuf) {
    let mut siblings = Vec::new();
    if let Some(parent) = initial_path.parent() {
        if let Ok(rd) = std::fs::read_dir(parent) {
            for e in rd.flatten() {
                let p = e.path();
                if p.is_file() {
                    siblings.push(p);
                }
            }
        }
    }
    siblings.sort();
    let start_idx = siblings.iter().position(|p| *p == initial_path).unwrap_or(0);
    if siblings.is_empty() {
        siblings.push(initial_path);
    }

    let win = gtk4::ApplicationWindow::builder()
        .application(app)
        .title("Dynamic Perch Preview")
        .default_width(680)
        .default_height(500)
        .build();

    let content = gtk4::Box::new(gtk4::Orientation::Vertical, 8);
    content.set_margin_top(12);
    content.set_margin_bottom(12);
    content.set_margin_start(12);
    content.set_margin_end(12);

    let header = gtk4::Label::new(None);
    let viewer = gtk4::Box::new(gtk4::Orientation::Vertical, 0);
    viewer.set_vexpand(true);
    content.append(&header);
    content.append(&viewer);
    win.set_child(Some(&content));

    let idx_rc = Rc::new(RefCell::new(start_idx));
    let render = {
        let siblings = siblings.clone();
        let idx_rc = idx_rc.clone();
        let header = header.clone();
        let viewer = viewer.clone();
        move || {
            while let Some(c) = viewer.first_child() {
                viewer.remove(&c);
            }
            let p = &siblings[*idx_rc.borrow()];
            header.set_text(&format!(
                "{}  ({}/{}) — ←/→ next · Space/Esc close",
                p.file_name().and_then(|s| s.to_str()).unwrap_or("File"),
                *idx_rc.borrow() + 1,
                siblings.len()
            ));

            let ext = p.extension().and_then(|s| s.to_str()).unwrap_or("").to_lowercase();
            if matches!(ext.as_str(), "png" | "jpg" | "jpeg" | "webp" | "gif" | "bmp" | "svg") {
                let pic = gtk4::Picture::for_filename(p);
                pic.set_can_shrink(true);
                pic.set_vexpand(true);
                viewer.append(&pic);
            } else if ext == "pdf" {
                let cache_dir = crate::kept::data_dir().join("preview-cache");
                let _ = std::fs::create_dir_all(&cache_dir);
                #[cfg(unix)]
                {
                    use std::os::unix::fs::PermissionsExt;
                    let _ = std::fs::set_permissions(&cache_dir, std::fs::Permissions::from_mode(0o700));
                }
                let prefix = format!("dp-preview-{}", std::process::id());
                let tmp = cache_dir.join(&prefix);
                let img_p = cache_dir.join(format!("{prefix}-1.png"));
                let _ = std::fs::remove_file(&img_p);
                let _ = Command::new("pdftoppm").args(["-png", "-f", "1", "-l", "1"]).arg(p).arg(&tmp).output();
                if img_p.exists() {
                    let pic = gtk4::Picture::for_filename(&img_p);
                    pic.set_vexpand(true);
                    viewer.append(&pic);
                } else {
                    viewer.append(&gtk4::Label::new(Some("PDF preview requires pdftoppm")));
                }
            } else if let Ok(txt) = std::fs::read_to_string(p) {
                let scroll = gtk4::ScrolledWindow::new();
                scroll.set_vexpand(true);
                let tv = gtk4::TextView::new();
                tv.set_editable(false);
                tv.set_monospace(true);
                let preview_txt: String = txt.chars().take(24_000).collect();
                tv.buffer().set_text(&preview_txt);
                scroll.set_child(Some(&tv));
                viewer.append(&scroll);
            } else {
                let meta = std::fs::metadata(p).map(|m| format!("Binary file · {} bytes", m.len())).unwrap_or_else(|_| "Cannot preview".into());
                viewer.append(&gtk4::Label::new(Some(&meta)));
            }
        }
    };

    render();

    let kc = gtk4::EventControllerKey::new();
    let win_c = win.clone();
    let len = siblings.len();
    kc.connect_key_pressed(move |_, key, _, _| {
        if key == gdk::Key::Escape || key == gdk::Key::space {
            win_c.close();
            return glib::Propagation::Stop;
        }
        if key == gdk::Key::Right {
            let mut i = idx_rc.borrow_mut();
            *i = (*i + 1) % len;
            drop(i);
            render();
            return glib::Propagation::Stop;
        }
        if key == gdk::Key::Left {
            let mut i = idx_rc.borrow_mut();
            *i = (*i + len - 1) % len;
            drop(i);
            render();
            return glib::Propagation::Stop;
        }
        glib::Propagation::Proceed
    });
    win.add_controller(kc);
    win.present();
}
