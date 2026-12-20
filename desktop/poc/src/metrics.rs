//! 帧计时、更新耗时与进程资源的采样。所有数字只在自动场景里打印，不进发布物。

use std::collections::VecDeque;
use std::time::{Duration, Instant};

use cpui::{FrameTiming, Ui};

/// 保留最近多少帧，供自动场景统计。
const SAMPLES: usize = 4000;

/// 一帧的分段耗时。
#[derive(Debug, Clone, Copy)]
pub struct Timings {
    pub input: Duration,
    pub layout: Duration,
    pub paint: Duration,
    pub total: Duration,
}

impl From<FrameTiming> for Timings {
    fn from(t: FrameTiming) -> Timings {
        Timings {
            input: t.input,
            layout: t.layout,
            paint: t.paint,
            total: t.total,
        }
    }
}

impl Timings {
    /// 界面线程上的 CPU 工作：输入分发 + 构建与布局 + 绘制。
    fn work(&self) -> Duration {
        self.input + self.layout + self.paint
    }
}

/// 一组分位，单位毫秒。
#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct Stat {
    pub mean_ms: f64,
    pub p50_ms: f64,
    pub p95_ms: f64,
    pub max_ms: f64,
    /// 超过 16.7ms（60Hz 一帧）的帧数。
    pub over_16_ms: usize,
    /// 超过 33.3ms 的帧数。
    pub over_33_ms: usize,
}

#[derive(Debug, Clone, Default, serde::Serialize)]
pub struct Breakdown {
    pub frames: usize,
    pub input: Stat,
    pub layout: Stat,
    pub paint: Stat,
    /// 界面线程的 CPU 工作（input + layout + paint）。
    pub work: Stat,
    /// 整帧：各阶段及其间的工作。
    pub total: Stat,
}

fn stat_of(mut ms: Vec<f64>) -> Stat {
    ms.sort_by(|a, b| a.total_cmp(b));
    let pick = |q: f64| -> f64 {
        if ms.is_empty() {
            0.0
        } else {
            ms[(((ms.len() - 1) as f64 * q).round() as usize).min(ms.len() - 1)]
        }
    };
    Stat {
        mean_ms: ms.iter().sum::<f64>() / ms.len().max(1) as f64,
        p50_ms: pick(0.5),
        p95_ms: pick(0.95),
        max_ms: pick(1.0),
        over_16_ms: ms.iter().filter(|v| **v > 16.7).count(),
        over_33_ms: ms.iter().filter(|v| **v > 33.3).count(),
    }
}

fn ms_of(samples: &[Timings], pick: impl Fn(&Timings) -> Duration) -> Stat {
    stat_of(
        samples
            .iter()
            .map(|s| pick(s).as_secs_f64() * 1000.0)
            .collect(),
    )
}

pub fn breakdown_of(samples: &[Timings]) -> Breakdown {
    Breakdown {
        frames: samples.len(),
        input: ms_of(samples, |s| s.input),
        layout: ms_of(samples, |s| s.layout),
        paint: ms_of(samples, |s| s.paint),
        work: ms_of(samples, Timings::work),
        total: ms_of(samples, |s| s.total),
    }
}

#[derive(Debug, Default)]
pub struct Metrics {
    /// 已呈现的帧数（按 `frame_times` 新增条目计）。
    pub frames_seen: u64,
    last: Option<(Duration, Duration, Duration, Duration)>,
    /// 进程启动到首帧呈现。
    pub first_frame_at: Option<Duration>,
    pub samples: VecDeque<Timings>,
    /// `App::update` 的次数与耗时。
    pub updates: u64,
    pub update_max: Duration,
    pub update_total: Duration,
    /// `App::paint` 的最大单次耗时。
    pub paint_max_us: u128,
    pub paint_count: u64,
    /// 一次 `App::ui` 的最大墙钟耗时。
    pub ui_max: Duration,
    /// 第一次 `App::ui` 收尾时：此前 `App::update` 跑过几次、距进程启动多久。
    pub first_ui: Option<(u64, Duration)>,
}

impl Metrics {
    /// 每帧 `ui` 末尾调用。`frame_times` 在一帧呈现后才记入，所以这里读到的是上一帧；
    /// `since_start` 是进程启动时刻，`ui_started` 是本次 `ui` 的进入时刻。
    pub fn tick(&mut self, ui: &Ui<'_>, since_start: Instant, ui_started: Instant) {
        if let Some(t) = ui.frame_times().last() {
            let key = (t.input, t.layout, t.paint, t.total);
            if self.last != Some(key) {
                self.last = Some(key);
                self.frames_seen += 1;
                if self.samples.len() == SAMPLES {
                    self.samples.pop_front();
                }
                self.samples.push_back(Timings::from(*t));
                if self.first_frame_at.is_none() {
                    self.first_frame_at = Some(since_start.elapsed());
                }
            }
        }
        self.ui_max = self.ui_max.max(ui_started.elapsed());
        self.first_ui
            .get_or_insert((self.updates, since_start.elapsed()));
    }

    pub fn on_update(&mut self, elapsed: Duration) {
        self.updates += 1;
        self.update_total += elapsed;
        self.update_max = self.update_max.max(elapsed);
    }

    pub fn on_paint(&mut self, elapsed: Duration) {
        self.paint_max_us = self.paint_max_us.max(elapsed.as_micros());
        self.paint_count += 1;
    }

    /// 从第 `skip` 个样本起的分段统计。
    pub fn since(&self, skip: usize) -> Breakdown {
        breakdown_of(&self.samples.iter().skip(skip).copied().collect::<Vec<_>>())
    }

    /// 最近 `count` 帧的分段统计。
    pub fn recent(&self, count: usize) -> Breakdown {
        let skip = self.samples.len().saturating_sub(count);
        self.since(skip)
    }
}
