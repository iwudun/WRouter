//! 进程自身资源的采样：经 PowerShell 读 `Get-Process`，不额外依赖 Windows crate。

#[derive(Debug, Clone, Copy, Default, serde::Serialize)]
pub struct ProcSample {
    /// 累计 CPU 时间（秒，全部线程）。
    pub cpu_s: f64,
    pub working_set: u64,
    pub private: u64,
}

/// 两次采样的差：墙钟时长内的平均 CPU 占用。
#[derive(Debug, Clone, Copy, Default, serde::Serialize)]
pub struct CpuDelta {
    pub wall_s: f64,
    pub cpu_s: f64,
    /// 占单核的百分比。
    pub pct_one_core: f64,
    /// 占全部逻辑核的百分比。
    pub pct_machine: f64,
}

/// 读一次本进程的累计 CPU 时间与内存。PowerShell 慢（几百毫秒），只在自动场景里用。
pub fn sample() -> Option<ProcSample> {
    let pid = std::process::id();
    // 不做区域性格式化：Windows PowerShell 5.1 下 `[string]::Format` + InvariantCulture 那种写法会报错，
    // 而 `$p.CPU` 的默认输出就是小数点。
    let script = format!(
        r#"$p = Get-Process -Id {pid}; "$($p.CPU)|$($p.WorkingSet64)|$($p.PrivateMemorySize64)""#
    );
    let output = std::process::Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-Command", &script])
        .output()
        .ok()?;
    if !output.status.success() {
        return None;
    }
    let text = String::from_utf8_lossy(&output.stdout);
    let mut parts = text.trim().split('|');
    let cpu_s = parts.next()?.trim().parse().ok()?;
    let working_set = parts.next()?.trim().parse().ok()?;
    let private = parts.next()?.trim().parse().ok()?;
    Some(ProcSample {
        cpu_s,
        working_set,
        private,
    })
}

pub fn delta(a: ProcSample, b: ProcSample, wall_s: f64) -> CpuDelta {
    let cpu_s = (b.cpu_s - a.cpu_s).max(0.0);
    let cores = std::thread::available_parallelism()
        .map(|n| n.get() as f64)
        .unwrap_or(1.0);
    CpuDelta {
        wall_s,
        cpu_s,
        pct_one_core: cpu_s / wall_s.max(1e-6) * 100.0,
        pct_machine: cpu_s / wall_s.max(1e-6) / cores * 100.0,
    }
}
