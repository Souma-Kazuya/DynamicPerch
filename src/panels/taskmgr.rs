//! Task Manager panel backed by Linux `/proc` (`stat`, `meminfo`, `<pid>/stat`).

use std::collections::HashMap;

use crate::events::{AppEvent, EventSender, ProcessInfo, SystemStats};
use crate::layout::RectF;
use crate::panels::{Ctx, Panel, PanelId};
use crate::ui::hit::{Action, HitRegion};
use crate::ui::painter::{Align, Painter, TextStyle};

#[derive(Clone, Copy, PartialEq, Eq)]
enum SortMode {
    Cpu,
    Mem,
}

pub struct TaskMgrPanel {
    stats: Option<SystemStats>,
    sort: SortMode,
}

impl TaskMgrPanel {
    pub fn new() -> Self {
        Self { stats: None, sort: SortMode::Cpu }
    }

    pub fn poll_once(tx: &EventSender) {
        let tx = tx.clone();
        std::thread::spawn(move || {
            let stats = sample_proc();
            tx.send(AppEvent::Stats(stats));
        });
    }
}

fn read_cpu_total() -> (u64, u64) {
    let text = std::fs::read_to_string("/proc/stat").unwrap_or_default();
    if let Some(line) = text.lines().next() {
        let nums: Vec<u64> = line.split_whitespace().skip(1).filter_map(|s| s.parse().ok()).collect();
        let total: u64 = nums.iter().sum();
        let idle = nums.get(3).copied().unwrap_or(0) + nums.get(4).copied().unwrap_or(0);
        return (total, idle);
    }
    (0, 0)
}

fn read_mem() -> (f32, f32) {
    let text = std::fs::read_to_string("/proc/meminfo").unwrap_or_default();
    let mut total_kb = 0f32;
    let mut avail_kb = 0f32;
    for line in text.lines() {
        if let Some(v) = line.strip_prefix("MemTotal:") {
            total_kb = v.split_whitespace().next().and_then(|s| s.parse().ok()).unwrap_or(0.0);
        } else if let Some(v) = line.strip_prefix("MemAvailable:") {
            avail_kb = v.split_whitespace().next().and_then(|s| s.parse().ok()).unwrap_or(0.0);
        }
    }
    let total_gb = total_kb / 1_048_576.0;
    let used_gb = (total_kb - avail_kb).max(0.0) / 1_048_576.0;
    (used_gb, total_gb)
}

fn read_proc_times() -> HashMap<i32, (String, u64, u64, f32)> {
    let mut map = HashMap::new();
    let Ok(entries) = std::fs::read_dir("/proc") else { return map };
    for entry in entries.flatten() {
        let Ok(pid) = entry.file_name().to_string_lossy().parse::<i32>() else { continue };
        let stat_path = entry.path().join("stat");
        let Ok(stat) = std::fs::read_to_string(stat_path) else { continue };
        let Some(rparen) = stat.rfind(')') else { continue };
        let Some(lparen) = stat.find('(') else { continue };
        let name = stat[lparen + 1..rparen].to_string();
        let rest: Vec<&str> = stat[rparen + 2..].split_whitespace().collect();
        if rest.len() < 22 {
            continue;
        }
        let utime: u64 = rest[11].parse().unwrap_or(0);
        let stime: u64 = rest[12].parse().unwrap_or(0);
        let start_time: u64 = rest[19].parse().unwrap_or(0);
        let rss_pages: f32 = rest[21].parse().unwrap_or(0.0);
        let mem_mb = (rss_pages * 4096.0) / 1_048_576.0;
        map.insert(pid, (name, utime + stime, start_time, mem_mb));
    }
    map
}

fn read_pid_start_time(pid: i32) -> Option<u64> {
    let stat = std::fs::read_to_string(format!("/proc/{pid}/stat")).ok()?;
    let rparen = stat.rfind(')')?;
    let rest: Vec<&str> = stat[rparen + 2..].split_whitespace().collect();
    rest.get(19)?.parse().ok()
}

fn sample_proc() -> SystemStats {
    let (t1, i1) = read_cpu_total();
    let p1 = read_proc_times();
    std::thread::sleep(std::time::Duration::from_millis(220));
    let (t2, i2) = read_cpu_total();
    let p2 = read_proc_times();

    let dt = t2.saturating_sub(t1).max(1) as f32;
    let di = i2.saturating_sub(i1) as f32;
    let cpu_pct = ((dt - di) / dt * 100.0).clamp(0.0, 100.0);
    let (mem_used_gb, mem_total_gb) = read_mem();
    let cpus = std::thread::available_parallelism().map(|n| n.get() as f32).unwrap_or(1.0);

    let mut procs: Vec<ProcessInfo> = p2
        .into_iter()
        .map(|(pid, (name, time2, start_time, mem_mb))| {
            let time1 = p1.get(&pid).map(|x| x.1).unwrap_or(time2);
            let dp = time2.saturating_sub(time1) as f32;
            let pct = (dp / dt * 100.0 * cpus).clamp(0.0, 100.0 * cpus);
            ProcessInfo { pid, start_time, name, cpu_pct: pct, mem_mb }
        })
        .collect();

    procs.sort_by(|a, b| b.cpu_pct.partial_cmp(&a.cpu_pct).unwrap_or(std::cmp::Ordering::Equal));
    SystemStats { cpu_pct, mem_used_gb, mem_total_gb, procs }
}

impl Panel for TaskMgrPanel {
    fn id(&self) -> PanelId {
        PanelId::TaskMgr
    }

    fn on_open(&mut self, ctx: &mut Ctx) {
        Self::poll_once(ctx.tx);
    }

    fn draw(&mut self, p: &mut Painter, area: RectF, hits: &mut Vec<HitRegion>, ctx: &Ctx) {
        let hov = |r: RectF| ctx.hover.is_some_and(|(x, y)| r.contains(x, y));
        let Some(st) = &self.stats else {
            p.text(
                area,
                "Sampling /proc...",
                TextStyle { size: 13.0, color: p.theme.muted, align: Align::Center, ..Default::default() },
            );
            return;
        };

        // Top summary + sort pills
        p.text(
            RectF::new(area.x, area.y, 260.0, 22.0),
            &format!("CPU {:.1}%   •   RAM {:.1} / {:.1} GB", st.cpu_pct, st.mem_used_gb, st.mem_total_gb),
            TextStyle { size: 12.0, bold: true, mono: true, color: p.theme.text, ..Default::default() },
        );
        let b_cpu = RectF::new(area.x + area.w - 116.0, area.y - 2.0, 54.0, 22.0);
        let b_mem = RectF::new(area.x + area.w - 58.0, area.y - 2.0, 58.0, 22.0);
        p.button(b_cpu, "CPU", self.sort == SortMode::Cpu, hov(b_cpu));
        p.button(b_mem, "RAM", self.sort == SortMode::Mem, hov(b_mem));
        hits.push(HitRegion { rect: b_cpu, action: Action::TaskSortCpu, drag: false });
        hits.push(HitRegion { rect: b_mem, action: Action::TaskSortMem, drag: false });

        let mut list = st.procs.clone();
        if self.sort == SortMode::Mem {
            list.sort_by(|a, b| b.mem_mb.partial_cmp(&a.mem_mb).unwrap_or(std::cmp::Ordering::Equal));
        }

        let mut y = area.y + 28.0;
        for proc in list.iter().take(5) {
            let row = RectF::new(area.x, y, area.w, 26.0);
            p.fill_round(row, 8.0, p.theme.surface);
            p.text(
                RectF::new(row.x + 10.0, row.y, 200.0, row.h),
                &proc.name,
                TextStyle { size: 12.0, bold: true, color: p.theme.text, ..Default::default() },
            );
            p.text(
                RectF::new(row.x + 210.0, row.y, 70.0, row.h),
                &format!("{:.1}%", proc.cpu_pct),
                TextStyle { size: 11.0, mono: true, color: p.theme.accent, align: Align::Right, ..Default::default() },
            );
            p.text(
                RectF::new(row.x + 290.0, row.y, 90.0, row.h),
                &format!("{:.0} MB", proc.mem_mb),
                TextStyle { size: 11.0, mono: true, color: p.theme.muted, align: Align::Right, ..Default::default() },
            );
            let kill = RectF::new(row.x + row.w - 28.0, row.y + 3.0, 22.0, 20.0);
            p.text(kill, "✕", TextStyle { size: 11.0, color: p.theme.warn, align: Align::Center, ..Default::default() });
            hits.push(HitRegion { rect: kill, action: Action::TaskKill(proc.pid), drag: false });
            y += 30.0;
        }
    }

    fn on_action(&mut self, a: &Action, ctx: &mut Ctx) -> bool {
        match a {
            Action::TaskSortCpu => {
                self.sort = SortMode::Cpu;
                true
            }
            Action::TaskSortMem => {
                self.sort = SortMode::Mem;
                true
            }
            Action::TaskKill(pid) => {
                if *pid > 1 {
                    let expected_start = self
                        .stats
                        .as_ref()
                        .and_then(|st| st.procs.iter().find(|p| p.pid == *pid))
                        .map(|p| p.start_time);
                    let start_matches = expected_start
                        .is_some_and(|exp| exp != 0 && read_pid_start_time(*pid) == Some(exp));
                    if start_matches {
                        unsafe {
                            libc::kill(*pid, libc::SIGTERM);
                        }
                    }
                }
                Self::poll_once(ctx.tx);
                true
            }
            _ => false,
        }
    }

    fn on_event(&mut self, e: &AppEvent, _ctx: &mut Ctx) -> bool {
        if let AppEvent::Stats(s) = e {
            self.stats = Some(s.clone());
            return true;
        }
        false
    }
}
