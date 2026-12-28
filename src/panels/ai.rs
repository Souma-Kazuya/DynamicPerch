//! AI launcher + inline Gemini Ask panel (ported from Notchie's `lib/ask.js`).

use gtk4::gdk;

use crate::events::AppEvent;
use crate::kept;
use crate::layout::RectF;
use crate::panels::{Ctx, Panel, PanelId};
use crate::ui::hit::{Action, HitRegion};
use crate::ui::painter::{Align, Painter, TextStyle};

pub struct AiPanel {
    query: String,
    answer: String,
    loading: bool,
}

impl AiPanel {
    pub fn new() -> Self {
        Self {
            query: String::new(),
            answer: String::new(),
            loading: false,
        }
    }

    fn send_ask(&mut self, ctx: &Ctx) {
        let q = self.query.trim().to_string();
        let key = ctx.cfg.general.gemini_api_key.trim().to_string();
        if q.is_empty() || key.is_empty() || self.loading {
            return;
        }
        self.loading = true;
        self.answer = "Thinking…".to_string();
        let tx = ctx.tx.clone();
        std::thread::spawn(move || {
            let url = format!(
                "https://generativelanguage.googleapis.com/v1beta/models/gemini-2.5-flash:generateContent?key={}",
                key
            );
            let body = serde_json::json!({
                "contents": [{ "parts": [{ "text": q }] }],
                "generationConfig": { "maxOutputTokens": 260 }
            });
            let res = ureq::post(&url)
                .timeout(std::time::Duration::from_secs(18))
                .send_json(body);
            match res {
                Ok(resp) => {
                    let v: serde_json::Value = resp.into_json().unwrap_or_default();
                    let text = v["candidates"][0]["content"]["parts"][0]["text"]
                        .as_str()
                        .unwrap_or("No response.")
                        .trim()
                        .to_string();
                    tx.send(AppEvent::AiReply(Ok(text)));
                }
                Err(e) => tx.send(AppEvent::AiReply(Err(format!("Gemini error: {e}")))),
            }
        });
    }
}

impl Panel for AiPanel {
    fn id(&self) -> PanelId {
        PanelId::Ai
    }

    fn on_open(&mut self, _ctx: &mut Ctx) {}

    fn draw(&mut self, p: &mut Painter, area: RectF, hits: &mut Vec<HitRegion>, ctx: &Ctx) {
        let has_key = !ctx.cfg.general.gemini_api_key.trim().is_empty();

        // Inline Ask bar
        let bar = RectF::new(area.x, area.y, area.w, 30.0);
        p.fill_round(bar, 10.0, p.theme.surface);
        if has_key {
            p.stroke_round(bar, 10.0, p.theme.accent.with_alpha(0x66), 1.0);
        }
        let prompt_txt = if !has_key {
            "Add a Gemini API key in Settings → General to ask inline"
        } else if self.query.is_empty() {
            "Ask Gemini anything… (type & press Enter)"
        } else {
            self.query.as_str()
        };
        p.text(
            RectF::new(bar.x + 12.0, bar.y, bar.w - 24.0, bar.h),
            prompt_txt,
            TextStyle {
                size: 12.5,
                color: if self.query.is_empty() { p.theme.muted } else { p.theme.text },
                ..Default::default()
            },
        );

        let body_y = area.y + 38.0;
        let body_h = (area.h - 38.0).max(40.0);

        if !self.answer.is_empty() {
            let ans_r = RectF::new(area.x, body_y, area.w, body_h);
            p.fill_round(ans_r, 12.0, p.theme.surface);
            p.text(
                RectF::new(ans_r.x + 12.0, ans_r.y + 10.0, ans_r.w - 24.0, ans_r.h - 20.0),
                &self.answer,
                TextStyle { size: 12.0, color: p.theme.text, ellipsis: false, ..Default::default() },
            );
            return;
        }

        let cols = 2usize;
        let gap = 8.0;
        let card_w = (area.w - gap) / cols as f32;
        let card_h = ((body_h - gap * 2.0) / 3.0).clamp(38.0, 50.0);

        for (i, link) in ctx.cfg.ai.iter().take(6).enumerate() {
            let col = i % cols;
            let row = i / cols;
            let r = RectF::new(
                area.x + col as f32 * (card_w + gap),
                body_y + row as f32 * (card_h + gap),
                card_w,
                card_h,
            );
            let hov = ctx.hover.is_some_and(|(x, y)| r.contains(x, y));
            p.fill_round(r, 11.0, if hov { p.theme.surface_hover } else { p.theme.surface });
            p.text(
                RectF::new(r.x + 12.0, r.y + 6.0, r.w - 24.0, 18.0),
                &link.name,
                TextStyle { size: 13.0, bold: true, color: p.theme.text, ..Default::default() },
            );
            p.text(
                RectF::new(r.x + 12.0, r.y + 23.0, r.w - 24.0, 14.0),
                &link.url,
                TextStyle { size: 10.5, color: p.theme.muted, align: Align::Left, ..Default::default() },
            );
            hits.push(HitRegion { rect: r, action: Action::OpenAi(i), drag: false });
        }
    }

    fn on_action(&mut self, a: &Action, ctx: &mut Ctx) -> bool {
        if let Action::OpenAi(idx) = a {
            if let Some(link) = ctx.cfg.ai.get(*idx) {
                kept::open_http_url(&link.url);
            }
            return true;
        }
        false
    }

    fn on_event(&mut self, e: &AppEvent, _ctx: &mut Ctx) -> bool {
        if let AppEvent::AiReply(res) = e {
            self.loading = false;
            self.answer = match res {
                Ok(txt) => txt.clone(),
                Err(err) => err.clone(),
            };
            return true;
        }
        false
    }

    fn on_key(&mut self, key: gdk::Key, ch: Option<char>, mods: gdk::ModifierType, ctx: &mut Ctx) -> bool {
        if key == gdk::Key::Escape {
            if !self.answer.is_empty() || !self.query.is_empty() {
                self.answer.clear();
                self.query.clear();
                self.loading = false;
                return true;
            }
            return false;
        }
        if key == gdk::Key::BackSpace {
            self.query.pop();
            return true;
        }
        if key == gdk::Key::Return || key == gdk::Key::KP_Enter {
            self.send_ask(ctx);
            return true;
        }
        if let Some(c) = ch {
            if !c.is_control() && !mods.contains(gdk::ModifierType::CONTROL_MASK) {
                self.query.push(c);
                return true;
            }
        }
        false
    }
}
