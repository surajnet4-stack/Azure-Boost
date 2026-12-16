//! Fallback platform for non-Windows builds. Only RAM and CPU are real here.
//! Clean finds no candidates, GPU is unavailable and temperature is unavailable.

use std::fs;
use std::thread;
use std::time::Duration;

use crate::cleaner::RawProcess;
use crate::model::{SystemMetrics, TempStatus, TerminateError};

pub struct Sampler {
    previous_cpu: Option<(u64, u64)>,
}

impl Sampler {
    pub fn new() -> Self {
        let previous_cpu = read_cpu_times();
        thread::sleep(Duration::from_millis(250));
        Self { previous_cpu }
    }

    pub fn sample(&mut self) -> SystemMetrics {
        let (ram_total_mb, ram_used_mb) = read_memory_mb().unwrap_or((0, 0));
        let current_cpu = read_cpu_times();
        let cpu_percent = match (self.previous_cpu, current_cpu) {
            (Some(previous), Some(current)) => cpu_percent(previous, current),
            _ => 0.0,
        };
        if current_cpu.is_some() {
            self.previous_cpu = current_cpu;
        }

        SystemMetrics {
            ram_used_mb,
            ram_total_mb,
            cpu_percent,
            gpu_percent: 0.0,
            gpu_available: false,
            temperature_c: None,
            temp_status: TempStatus::Unavailable,
            temp_source: None,
            foreground_pid: None,
            foreground_name: None,
            foreground_gpu_percent: 0.0,
            foreground_live: false,
            refresh_hz: 60,
            has_admin: false,
            has_sample: true,
        }
    }
}

fn read_memory_mb() -> Option<(u64, u64)> {
    let text = fs::read_to_string("/proc/meminfo").ok()?;
    let mut total_kb = None;
    let mut available_kb = None;
    for line in text.lines() {
        if let Some(rest) = line.strip_prefix("MemTotal:") {
            total_kb = rest.split_whitespace().next()?.parse::<u64>().ok();
        } else if let Some(rest) = line.strip_prefix("MemAvailable:") {
            available_kb = rest.split_whitespace().next()?.parse::<u64>().ok();
        }
    }
    let total_kb = total_kb?;
    let available_kb = available_kb?;
    let total_mb = total_kb / 1024;
    let used_mb = total_mb.saturating_sub(available_kb / 1024);
    Some((total_mb, used_mb))
}

/// Returns `(idle_ticks, total_ticks)` from the first line of `/proc/stat`.
fn read_cpu_times() -> Option<(u64, u64)> {
    let text = fs::read_to_string("/proc/stat").ok()?;
    let line = text.lines().next()?;
    let rest = line.strip_prefix("cpu ")?;
    let values: Vec<u64> = rest
        .split_whitespace()
        .take(8)
        .filter_map(|part| part.parse().ok())
        .collect();
    if values.len() < 4 {
        return None;
    }
    let idle = values[3] + values.get(4).copied().unwrap_or(0);
    let total: u64 = values.iter().sum();
    Some((idle, total))
}

fn cpu_percent(previous: (u64, u64), current: (u64, u64)) -> f32 {
    let total_delta = current.1.saturating_sub(previous.1);
    if total_delta == 0 {
        return 0.0;
    }
    let idle_delta = current.0.saturating_sub(previous.0);
    let busy_delta = total_delta.saturating_sub(idle_delta);
    ((busy_delta as f32 / total_delta as f32) * 100.0).clamp(0.0, 100.0)
}

pub fn snapshot_processes() -> Vec<RawProcess> {
    Vec::new()
}

pub fn foreground_process() -> Option<(u32, String)> {
    None
}

pub fn current_pid() -> u32 {
    std::process::id()
}

pub fn available_ram_bytes() -> u64 {
    0
}

pub fn windows_dir() -> String {
    String::new()
}

pub fn terminate_process(_pid: u32) -> Result<(), TerminateError> {
    Err(TerminateError::AccessDenied)
}
