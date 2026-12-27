//! Tools panel: Screenshots (saved to `screenshots/`) and Local File Converter
//! (`magick`, `ffmpeg`, `pdftotext`, `pdftoppm`, `libreoffice`).

use std::path::{Path, PathBuf};
use std::process::Command;

use crate::events::{AppEvent, EventSender};
use crate::kept;
use crate::layout::RectF;
use crate::panels::{Ctx, Panel, PanelId};
use crate::ui::hit::{Action, HitRegion};
use crate::ui::painter::{Align, Painter, TextStyle};

#[derive(Clone, Copy, PartialEq, Eq)]
enum FileKind {
    Image,
    Audio,
    Video,
    Pdf,
    Doc,
    Unknown,
}

pub struct ToolsPanel {
    files: Vec<PathBuf>,
    status: String,
}

impl ToolsPanel {
    pub fn new() -> Self {
        Self { files: Vec::new(), status: "Screenshots & local file converter".into() }
    }

    pub fn set_files(&mut self, paths: Vec<PathBuf>) {
        if !paths.is_empty() {
            self.files = paths;
            self.status = format!("{} file(s) ready to convert", self.files.len());
        }
    }

    fn target_formats(&self) -> &'static [&'static str] {
        let Some(first) = self.files.first() else { return &[] };
        match classify(first) {
            FileKind::Image => &["PNG", "JPG", "TIFF", "BMP", "PDF"],
            FileKind::Audio => &["MP3", "M4A", "WAV", "FLAC"],
            FileKind::Video => &["MP4", "Small MP4", "MP3 Audio"],
            FileKind::Pdf => &["TXT", "PNG Pages"],
            FileKind::Doc => &["PDF", "TXT"],
            FileKind::Unknown => &[],
        }
    }
}

fn classify(path: &Path) -> FileKind {
    let ext = path.extension().and_then(|s| s.to_str()).unwrap_or("").to_lowercase();
    match ext.as_str() {
        "png" | "jpg" | "jpeg" | "webp" | "bmp" | "tiff" | "tif" | "gif" => FileKind::Image,
        "mp3" | "m4a" | "wav" | "flac" | "ogg" | "aac" | "opus" => FileKind::Audio,
        "mp4" | "mkv" | "webm" | "mov" | "avi" => FileKind::Video,
        "pdf" => FileKind::Pdf,
        "doc" | "docx" | "odt" | "rtf" | "txt" | "xls" | "xlsx" | "ods" | "csv" | "ppt" | "pptx" | "odp" => FileKind::Doc,
        _ => FileKind::Unknown,
    }
}

fn unique_output(src: &Path, ext: &str) -> PathBuf {
    let dir = src.parent().unwrap_or_else(|| Path::new("."));
    let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("output");
    let mut candidate = dir.join(format!("{stem}.{ext}"));
    if candidate == src || candidate.exists() {
        candidate = dir.join(format!("{stem}-converted.{ext}"));
        let mut n = 2;
        while candidate.exists() {
            candidate = dir.join(format!("{stem}-converted-{n}.{ext}"));
            n += 1;
        }
    }
    candidate
}

fn run_convert(files: Vec<PathBuf>, fmt: &'static str, tx: EventSender) {
    std::thread::spawn(move || {
        let mut ok_count = 0usize;
        let mut err_msg = None;
        for src in &files {
            let kind = classify(src);
            let res: Result<(), String> = match (kind, fmt) {
                (FileKind::Image, "PNG" | "JPG" | "TIFF" | "BMP" | "PDF") => {
                    let ext = fmt.to_lowercase();
                    let out = unique_output(src, &ext);
                    Command::new("magick").arg(src).arg(&out).output()
                        .map_err(|e| e.to_string())
                        .and_then(|o| if o.status.success() { Ok(()) } else { Err("ImageMagick failed".into()) })
                }
                (FileKind::Audio, "MP3" | "M4A" | "WAV" | "FLAC") => {
                    let ext = fmt.to_lowercase();
                    let out = unique_output(src, &ext);
                    Command::new("ffmpeg").args(["-y", "-i"]).arg(src).arg(&out).output()
                        .map_err(|e| e.to_string())
                        .and_then(|o| if o.status.success() { Ok(()) } else { Err("ffmpeg failed".into()) })
                }
                (FileKind::Video, "MP4") => {
                    let out = unique_output(src, "mp4");
                    Command::new("ffmpeg").args(["-y", "-i"]).arg(src).args(["-c:v", "libx264", "-c:a", "aac"]).arg(&out).output()
                        .map_err(|e| e.to_string())
                        .and_then(|o| if o.status.success() { Ok(()) } else { Err("ffmpeg failed".into()) })
                }
                (FileKind::Video, "Small MP4") => {
                    let out = unique_output(src, "mp4");
                    Command::new("ffmpeg").args(["-y", "-i"]).arg(src).args(["-vcodec", "libx264", "-crf", "28", "-preset", "fast"]).arg(&out).output()
                        .map_err(|e| e.to_string())
                        .and_then(|o| if o.status.success() { Ok(()) } else { Err("ffmpeg failed".into()) })
                }
                (FileKind::Video, "MP3 Audio") => {
                    let out = unique_output(src, "mp3");
                    Command::new("ffmpeg").args(["-y", "-i"]).arg(src).args(["-vn", "-acodec", "libmp3lame"]).arg(&out).output()
                        .map_err(|e| e.to_string())
                        .and_then(|o| if o.status.success() { Ok(()) } else { Err("ffmpeg failed".into()) })
                }
                (FileKind::Pdf, "TXT") => {
                    let out = unique_output(src, "txt");
                    Command::new("pdftotext").arg(src).arg(&out).output()
                        .map_err(|e| e.to_string())
                        .and_then(|o| if o.status.success() { Ok(()) } else { Err("pdftotext failed".into()) })
                }
                (FileKind::Pdf, "PNG Pages") => {
                    let dir = src.parent().unwrap_or_else(|| Path::new("."));
                    let stem = src.file_stem().and_then(|s| s.to_str()).unwrap_or("page");
                    let prefix = dir.join(format!("{stem}-page"));
                    Command::new("pdftoppm").args(["-png"]).arg(src).arg(&prefix).output()
                        .map_err(|e| e.to_string())
                        .and_then(|o| if o.status.success() { Ok(()) } else { Err("pdftoppm failed".into()) })
                }
                (FileKind::Doc, "PDF" | "TXT") => {
                    let ext = fmt.to_lowercase();
                    let dir = src.parent().unwrap_or_else(|| Path::new("."));
                    Command::new("libreoffice").args(["--headless", "--convert-to", &ext, "--outdir"]).arg(dir).arg(src).output()
                        .map_err(|_| "Install LibreOffice to convert documents".to_string())
                        .and_then(|o| if o.status.success() { Ok(()) } else { Err("LibreOffice conversion failed".into()) })
                }
                _ => Err("Unsupported conversion".into()),
            };
            match res {
                Ok(()) => ok_count += 1,
                Err(e) => err_msg = Some(e),
            }
        }
        let msg = if let Some(e) = err_msg {
            e
        } else {
            format!("Converted {ok_count} file(s) to {fmt}")
        };
        tx.send(AppEvent::ToolResult(msg));
    });
}

pub fn take_screenshot(region: bool) -> String {
    let dir = kept::data_dir().join("screenshots");
    let _ = std::fs::create_dir_all(&dir);
    let out = dir.join(format!("shot-{}.png", chrono::Local::now().format("%Y%m%d-%H%M%S")));
    let out_s = out.to_string_lossy().to_string();
    let fname = out.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_else(|| "shot.png".into());

    if Command::new("which").arg("spectacle").output().is_ok_and(|o| o.status.success()) {
        let flag = if region { "-r" } else { "-f" };
        let _ = Command::new("spectacle").args([flag, "-b", "-c", "-o", &out_s]).spawn();
        return format!("Spectacle saving to screenshots/{fname}");
    }

    let out_clone = out.clone();
    std::thread::spawn(move || {
        use std::io::Write;
        use std::process::Stdio;
        let ok = if region {
            if let Ok(slurp) = Command::new("slurp").output()
                && slurp.status.success()
            {
                let geom = String::from_utf8_lossy(&slurp.stdout).trim().to_string();
                !geom.is_empty()
                    && Command::new("grim")
                        .args(["-g", &geom])
                        .arg(&out_clone)
                        .status()
                        .is_ok_and(|s| s.success())
            } else {
                false
            }
        } else {
            Command::new("grim")
                .arg(&out_clone)
                .status()
                .is_ok_and(|s| s.success())
        };
        if ok && let Ok(bytes) = std::fs::read(&out_clone)
            && let Ok(mut child) = Command::new("wl-copy").stdin(Stdio::piped()).spawn()
        {
            if let Some(mut stdin) = child.stdin.take() {
                let _ = stdin.write_all(&bytes);
            }
            let _ = child.wait();
        }
    });
    format!("Saved to screenshots/{fname}")
}

impl Panel for ToolsPanel {
    fn id(&self) -> PanelId {
        PanelId::Tools
    }

    fn on_open(&mut self, _ctx: &mut Ctx) {}

    fn on_files_dropped(&mut self, paths: Vec<PathBuf>, _ctx: &mut Ctx) -> bool {
        self.set_files(paths);
        true
    }

    fn draw(&mut self, p: &mut Painter, area: RectF, hits: &mut Vec<HitRegion>, ctx: &Ctx) {
        let hov = |r: RectF| ctx.hover.is_some_and(|(x, y)| r.contains(x, y));

        let card_w = (area.w - 12.0) / 2.0;
        let r1 = RectF::new(area.x, area.y + 4.0, card_w, 54.0);
        let r2 = RectF::new(area.x + card_w + 12.0, area.y + 4.0, card_w, 54.0);

        p.fill_round(r1, 10.0, if hov(r1) { p.theme.surface_hover } else { p.theme.surface });
        p.text(
            RectF::new(r1.x, r1.y + 10.0, r1.w, 20.0),
            "✂  Region Screenshot",
            TextStyle { size: 13.0, bold: true, color: p.theme.text, align: Align::Center, ..Default::default() },
        );
        p.text(
            RectF::new(r1.x, r1.y + 30.0, r1.w, 16.0),
            "Drag area · saves to screenshots/",
            TextStyle { size: 10.5, color: p.theme.muted, align: Align::Center, ..Default::default() },
        );

        p.fill_round(r2, 10.0, if hov(r2) { p.theme.surface_hover } else { p.theme.surface });
        p.text(
            RectF::new(r2.x, r2.y + 10.0, r2.w, 20.0),
            "▣  Fullscreen Screenshot",
            TextStyle { size: 13.0, bold: true, color: p.theme.text, align: Align::Center, ..Default::default() },
        );
        p.text(
            RectF::new(r2.x, r2.y + 30.0, r2.w, 16.0),
            "Entire screen + clipboard",
            TextStyle { size: 10.5, color: p.theme.muted, align: Align::Center, ..Default::default() },
        );

        hits.push(HitRegion { rect: r1, action: Action::ToolScreenshotRegion, drag: false });
        hits.push(HitRegion { rect: r2, action: Action::ToolScreenshotFull, drag: false });

        // File Converter section
        let conv_r = RectF::new(area.x, area.y + 68.0, area.w, area.h - 92.0);
        p.fill_round(conv_r, 10.0, p.theme.surface);
        p.text(
            RectF::new(conv_r.x + 12.0, conv_r.y + 8.0, 140.0, 18.0),
            "CONVERT FILES",
            TextStyle { size: 10.0, bold: true, color: p.theme.accent, ..Default::default() },
        );
        let pick_btn = RectF::new(conv_r.x + conv_r.w - 108.0, conv_r.y + 6.0, 96.0, 22.0);
        p.button(pick_btn, "Choose files", false, hov(pick_btn));
        hits.push(HitRegion { rect: pick_btn, action: Action::ToolPickConvert, drag: false });

        if self.files.is_empty() {
            p.text(
                RectF::new(conv_r.x + 12.0, conv_r.y + 36.0, conv_r.w - 24.0, 24.0),
                "Drop files on the notch or click Choose files (images, audio, video, PDF, docs)",
                TextStyle { size: 11.5, color: p.theme.muted, ..Default::default() },
            );
        } else {
            let names: Vec<String> = self.files.iter().filter_map(|f| f.file_name().map(|n| n.to_string_lossy().to_string())).collect();
            p.text(
                RectF::new(conv_r.x + 12.0, conv_r.y + 30.0, conv_r.w - 24.0, 18.0),
                &format!("Selected: {}", names.join(", ")),
                TextStyle { size: 11.5, color: p.theme.text, ..Default::default() },
            );
            let fmts = self.target_formats();
            if fmts.is_empty() {
                p.text(
                    RectF::new(conv_r.x + 12.0, conv_r.y + 54.0, conv_r.w - 24.0, 20.0),
                    "Unsupported file type",
                    TextStyle { size: 11.5, color: p.theme.warn, ..Default::default() },
                );
            } else {
                let mut fx = conv_r.x + 12.0;
                for (i, fmt) in fmts.iter().enumerate() {
                    let w = (fmt.len() as f32 * 8.0 + 22.0).max(58.0);
                    let fr = RectF::new(fx, conv_r.y + 52.0, w, 26.0);
                    p.button(fr, fmt, false, hov(fr));
                    hits.push(HitRegion { rect: fr, action: Action::ToolConvertTo(i), drag: false });
                    fx += w + 8.0;
                }
            }
        }

        p.text(
            RectF::new(area.x, area.y + area.h - 18.0, area.w, 18.0),
            &self.status,
            TextStyle { size: 11.0, color: p.theme.accent, align: Align::Center, ..Default::default() },
        );
    }

    fn on_action(&mut self, a: &Action, ctx: &mut Ctx) -> bool {
        match a {
            Action::ToolScreenshotRegion => {
                self.status = take_screenshot(true);
                true
            }
            Action::ToolScreenshotFull => {
                self.status = take_screenshot(false);
                true
            }
            Action::ToolPickConvert => {
                let tx = ctx.tx.clone();
                // Use zenity/kdialog for clean non-blocking file picker
                std::thread::spawn(move || {
                    let out = Command::new("kdialog").args(["--getopenfilename", ".", "--multiple", "--separate-output"]).output()
                        .or_else(|_| Command::new("zenity").args(["--file-selection", "--multiple", "--separator=\n"]).output());
                    if let Ok(o) = out {
                        if o.status.success() {
                            let paths: Vec<PathBuf> = String::from_utf8_lossy(&o.stdout)
                                .lines()
                                .map(|s| PathBuf::from(s.trim()))
                                .filter(|p| p.exists())
                                .collect();
                            if !paths.is_empty() {
                                // Send via ToolResult / dedicated drop path? Reuse Shelf or reload via clipboard? Better:
                                // Store in temp handoff or let user drop; actually let's convert via ToolResult?
                                // Even cleaner: write selected paths to `pending-convert.json` and trigger Redraw!
                                kept::save_json("pending-convert.json", &paths);
                                tx.send(AppEvent::ToolResult("__PICKED__".into()));
                            }
                        }
                    }
                });
                true
            }
            Action::ToolConvertTo(i) => {
                if let Some(&fmt) = self.target_formats().get(*i) {
                    self.status = format!("Converting to {fmt}...");
                    run_convert(self.files.clone(), fmt, ctx.tx.clone());
                }
                true
            }
            _ => false,
        }
    }

    fn on_event(&mut self, e: &AppEvent, _ctx: &mut Ctx) -> bool {
        if let AppEvent::ToolResult(msg) = e {
            if msg == "__PICKED__" {
                let paths: Vec<PathBuf> = kept::load_json("pending-convert.json");
                self.set_files(paths);
            } else {
                self.status = msg.clone();
            }
            return true;
        }
        false
    }
}
