use std::fmt;

/// Where the temperature value comes from, and why it may be missing.
#[cfg_attr(not(any(windows, test)), allow(dead_code))]
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum TempStatus {
    Ok,
    NeedsAdmin,
    WarmingUp,
    Unavailable,
}

/// One live snapshot shown by the user interface.
#[derive(Clone, Debug)]
pub struct SystemMetrics {
    pub ram_used_mb: u64,
    pub ram_total_mb: u64,
    pub cpu_percent: f32,
    pub gpu_percent: f32,
    pub gpu_available: bool,
    pub temperature_c: Option<f32>,
    pub temp_status: TempStatus,
    pub temp_source: Option<String>,
    /// The app or game in front, or the last one seen in front for a short time.
    pub foreground_pid: Option<u32>,
    pub foreground_name: Option<String>,
    pub foreground_gpu_percent: f32,
    /// True when `foreground_name` is in front right now.
    pub foreground_live: bool,
    pub refresh_hz: u32,
    pub has_admin: bool,
    pub has_sample: bool,
}

impl Default for SystemMetrics {
    fn default() -> Self {
        Self {
            ram_used_mb: 0,
            ram_total_mb: 0,
            cpu_percent: 0.0,
            gpu_percent: 0.0,
            gpu_available: true,
            temperature_c: None,
            temp_status: TempStatus::WarmingUp,
            temp_source: None,
            foreground_pid: None,
            foreground_name: None,
            foreground_gpu_percent: 0.0,
            foreground_live: false,
            refresh_hz: 60,
            has_admin: false,
            has_sample: false,
        }
    }
}

impl SystemMetrics {
    pub fn ram_percent(&self) -> f32 {
        if self.ram_total_mb == 0 {
            return 0.0;
        }
        ((self.ram_used_mb as f32 / self.ram_total_mb as f32) * 100.0).clamp(0.0, 100.0)
    }

    pub fn ram_free_mb(&self) -> u64 {
        self.ram_total_mb.saturating_sub(self.ram_used_mb)
    }

    pub fn refresh_hz(&self) -> u32 {
        if self.refresh_hz == 0 {
            60
        } else {
            self.refresh_hz
        }
    }

    /// A clearly labelled FPS estimate.
    ///
    /// It is not a frame count. It multiplies the screen refresh rate by the
    /// foreground app's 3D GPU busy share. Returns `None` when there is no
    /// foreground app with GPU activity.
    pub fn fps_estimate(&self) -> Option<u32> {
        self.foreground_pid?;
        if self.foreground_gpu_percent < 0.5 {
            return None;
        }
        let hz = self.refresh_hz() as f32;
        let share = (self.foreground_gpu_percent / 100.0).clamp(0.0, 1.0);
        let estimate = (hz * share).round().clamp(1.0, hz) as u32;
        Some(estimate)
    }

    pub fn fps_fraction(&self) -> f32 {
        match self.fps_estimate() {
            Some(fps) => (fps as f32 / self.refresh_hz() as f32).clamp(0.0, 1.0),
            None => 0.0,
        }
    }
}

/// Errors from the low-level process close call.
#[cfg_attr(not(windows), allow(dead_code))]
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum TerminateError {
    AccessDenied,
    AlreadyGone,
    Other(u32),
}

impl fmt::Display for TerminateError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            TerminateError::AccessDenied => write!(f, "permission denied"),
            TerminateError::AlreadyGone => write!(f, "already closed"),
            TerminateError::Other(code) => write!(f, "error {code}"),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn metrics_with_fg(gpu_percent: f32, refresh_hz: u32) -> SystemMetrics {
        SystemMetrics {
            foreground_pid: Some(42),
            foreground_name: Some("game.exe".to_string()),
            foreground_gpu_percent: gpu_percent,
            refresh_hz,
            has_sample: true,
            ..Default::default()
        }
    }

    #[test]
    fn ram_percent_and_free_are_consistent() {
        let m = SystemMetrics {
            ram_used_mb: 4096,
            ram_total_mb: 8192,
            ..Default::default()
        };
        assert!((m.ram_percent() - 50.0).abs() < 0.01);
        assert_eq!(m.ram_free_mb(), 4096);
    }

    #[test]
    fn fps_estimate_needs_a_foreground_app_with_gpu_work() {
        let mut m = metrics_with_fg(50.0, 60);
        assert_eq!(m.fps_estimate(), Some(30));
        m.foreground_gpu_percent = 0.0;
        assert_eq!(m.fps_estimate(), None);
        m.foreground_gpu_percent = 50.0;
        m.foreground_pid = None;
        assert_eq!(m.fps_estimate(), None);
    }

    #[test]
    fn fps_estimate_never_exceeds_the_refresh_rate() {
        let m = metrics_with_fg(180.0, 120);
        assert_eq!(m.fps_estimate(), Some(120));
        assert!((m.fps_fraction() - 1.0).abs() < 0.001);
    }

    #[test]
    fn refresh_rate_zero_falls_back_to_60() {
        let m = metrics_with_fg(50.0, 0);
        assert_eq!(m.refresh_hz(), 60);
        assert_eq!(m.fps_estimate(), Some(30));
    }
}
