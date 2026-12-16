//! Windows implementation.
//!
//! - RAM: GlobalMemoryStatusEx
//! - CPU: GetSystemTimes deltas
//! - GPU and foreground GPU share: PDH "GPU Engine" counter
//! - Temperature: optional WMI read, only when already running as admin
//! - Processes: Toolhelp snapshot, QueryFullProcessImageNameW, K32GetProcessMemoryInfo

use std::ffi::c_void;
use std::mem::{size_of, zeroed};
use std::os::windows::process::CommandExt;
use std::process::{Command, Stdio};
use std::sync::mpsc::{self, Receiver, TryRecvError};
use std::thread;
use std::time::{Duration, Instant};

use windows_sys::Win32::Foundation::{
    CloseHandle, GetLastError, FILETIME, HANDLE, ERROR_ACCESS_DENIED, ERROR_INVALID_PARAMETER,
    INVALID_HANDLE_VALUE,
};
use windows_sys::Win32::Graphics::Gdi::{EnumDisplaySettingsW, DEVMODEW, ENUM_CURRENT_SETTINGS};
use windows_sys::Win32::Security::{
    GetTokenInformation, TokenElevation, TOKEN_ELEVATION, TOKEN_QUERY,
};
use windows_sys::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, Process32FirstW, Process32NextW, PROCESSENTRY32W, TH32CS_SNAPPROCESS,
};
use windows_sys::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
    PdhOpenQueryW, PDH_CSTATUS_NEW_DATA, PDH_CSTATUS_VALID_DATA, PDH_FMT_COUNTERVALUE_ITEM_W,
    PDH_FMT_DOUBLE, PDH_MORE_DATA,
};
use windows_sys::Win32::System::ProcessStatus::{K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS};
use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows_sys::Win32::System::Threading::{
    GetCurrentProcess, GetCurrentProcessId, GetSystemTimes, OpenProcess, OpenProcessToken,
    QueryFullProcessImageNameW, TerminateProcess, CREATE_NO_WINDOW, PROCESS_QUERY_INFORMATION,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_TERMINATE, PROCESS_VM_READ,
};
use windows_sys::Win32::UI::WindowsAndMessaging::{GetForegroundWindow, GetWindowThreadProcessId};

use crate::cleaner::{self, RawProcess};
use crate::gpu::{summarize_gpu, GpuReading};
use crate::model::{SystemMetrics, TempStatus, TerminateError};
use crate::temperature::{parse_temperature_output, TemperatureReading, WMI_TEMP_SCRIPT};

const MB: u64 = 1_048_576;
const FOREGROUND_HINT: Duration = Duration::from_secs(10);
const PDH_FMT_NOCAP100: u32 = 0x0000_8000;
const PDH_FMT_NOSCALE: u32 = 0x0000_1000;
const GPU_COUNTER_PATH: &str = r"\GPU Engine(*)\Utilization Percentage";

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

fn wide_to_string(buffer: &[u16]) -> String {
    let end = buffer
        .iter()
        .position(|&unit| unit == 0)
        .unwrap_or(buffer.len());
    String::from_utf16_lossy(&buffer[..end])
}

/// Reads a null-terminated UTF-16 string from a pointer owned by a PDH buffer.
unsafe fn wide_ptr_to_string(pointer: *const u16) -> String {
    let mut length = 0usize;
    while length < 1024 && *pointer.add(length) != 0 {
        length += 1;
    }
    String::from_utf16_lossy(std::slice::from_raw_parts(pointer, length))
}

fn filetime_to_u64(time: FILETIME) -> u64 {
    ((time.dwHighDateTime as u64) << 32) | time.dwLowDateTime as u64
}

fn read_cpu_times() -> Option<(u64, u64)> {
    let mut idle: FILETIME = unsafe { zeroed() };
    let mut kernel: FILETIME = unsafe { zeroed() };
    let mut user: FILETIME = unsafe { zeroed() };
    let ok = unsafe { GetSystemTimes(&mut idle, &mut kernel, &mut user) };
    if ok == 0 {
        return None;
    }
    let idle = filetime_to_u64(idle);
    // Kernel time includes idle time.
    let total = filetime_to_u64(kernel).saturating_add(filetime_to_u64(user));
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

fn read_memory() -> Option<(u64, u64)> {
    let mut status: MEMORYSTATUSEX = unsafe { zeroed() };
    status.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
    let ok = unsafe { GlobalMemoryStatusEx(&mut status) };
    if ok == 0 {
        return None;
    }
    let total = status.ullTotalPhys;
    let available = status.ullAvailPhys.min(total);
    Some((total, total - available))
}

pub fn available_ram_bytes() -> u64 {
    let mut status: MEMORYSTATUSEX = unsafe { zeroed() };
    status.dwLength = size_of::<MEMORYSTATUSEX>() as u32;
    let ok = unsafe { GlobalMemoryStatusEx(&mut status) };
    if ok == 0 {
        0
    } else {
        status.ullAvailPhys
    }
}

pub fn current_pid() -> u32 {
    unsafe { GetCurrentProcessId() }
}

pub fn windows_dir() -> String {
    std::env::var_os("SystemRoot")
        .or_else(|| std::env::var_os("windir"))
        .map(|value| value.to_string_lossy().into_owned())
        .unwrap_or_else(|| r"C:\Windows".to_string())
}

fn is_elevated() -> bool {
    unsafe {
        let mut token: HANDLE = std::ptr::null_mut();
        if OpenProcessToken(GetCurrentProcess(), TOKEN_QUERY, &mut token) == 0 {
            return false;
        }
        let mut elevation = TOKEN_ELEVATION {
            TokenIsElevated: 0,
        };
        let mut returned: u32 = 0;
        let ok = GetTokenInformation(
            token,
            TokenElevation,
            &mut elevation as *mut TOKEN_ELEVATION as *mut c_void,
            size_of::<TOKEN_ELEVATION>() as u32,
            &mut returned,
        );
        CloseHandle(token);
        ok != 0 && elevation.TokenIsElevated != 0
    }
}

fn refresh_hz() -> u32 {
    let mut mode: DEVMODEW = unsafe { zeroed() };
    mode.dmSize = size_of::<DEVMODEW>() as u16;
    let ok = unsafe { EnumDisplaySettingsW(std::ptr::null(), ENUM_CURRENT_SETTINGS, &mut mode) };
    if ok != 0 {
        let hz = mode.dmDisplayFrequency;
        if (30..=360).contains(&hz) {
            return hz;
        }
    }
    60
}

unsafe fn query_image_path(handle: HANDLE) -> Option<String> {
    let mut buffer = [0u16; 1024];
    let mut length = buffer.len() as u32;
    let ok = QueryFullProcessImageNameW(handle, 0, buffer.as_mut_ptr(), &mut length);
    if ok == 0 || length == 0 {
        return None;
    }
    let end = (length as usize).min(buffer.len());
    Some(String::from_utf16_lossy(&buffer[..end]))
}

fn process_name(pid: u32) -> Option<String> {
    unsafe {
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return None;
        }
        let path = query_image_path(handle);
        CloseHandle(handle);
        path.and_then(|path| {
            path.rsplit(['\\', '/'])
                .next()
                .filter(|name| !name.is_empty())
                .map(|name| name.to_string())
        })
    }
}

pub fn foreground_process() -> Option<(u32, String)> {
    unsafe {
        let window = GetForegroundWindow();
        if window.is_null() {
            return None;
        }
        let mut pid: u32 = 0;
        GetWindowThreadProcessId(window, &mut pid);
        if pid == 0 {
            return None;
        }
        let name = process_name(pid).unwrap_or_else(|| format!("pid {pid}"));
        Some((pid, name))
    }
}

fn process_details(pid: u32) -> (Option<String>, u64) {
    unsafe {
        let first_access = PROCESS_QUERY_LIMITED_INFORMATION | PROCESS_VM_READ;
        let mut handle = OpenProcess(first_access, 0, pid);
        let mut memory_bytes: u64 = 0;

        if handle.is_null() {
            // Some processes do not allow VM_READ. Their path may still be readable,
            // but they will never be candidates because memory stays unknown.
            handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if handle.is_null() {
                return (None, 0);
            }
            let path = query_image_path(handle);
            CloseHandle(handle);
            return (path, 0);
        }

        let path = query_image_path(handle);
        let mut counters: PROCESS_MEMORY_COUNTERS = zeroed();
        counters.cb = size_of::<PROCESS_MEMORY_COUNTERS>() as u32;
        if K32GetProcessMemoryInfo(handle, &mut counters, counters.cb) != 0 {
            memory_bytes = counters.WorkingSetSize as u64;
        }
        CloseHandle(handle);

        if path.is_none() {
            let fallback = OpenProcess(PROCESS_QUERY_INFORMATION | PROCESS_VM_READ, 0, pid);
            if !fallback.is_null() {
                let path = query_image_path(fallback);
                CloseHandle(fallback);
                return (path, memory_bytes);
            }
        }
        (path, memory_bytes)
    }
}

pub fn snapshot_processes() -> Vec<RawProcess> {
    let mut processes = Vec::new();
    unsafe {
        let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if snapshot.is_null() || snapshot == INVALID_HANDLE_VALUE {
            return processes;
        }
        let mut entry: PROCESSENTRY32W = zeroed();
        entry.dwSize = size_of::<PROCESSENTRY32W>() as u32;
        let mut has_entry = Process32FirstW(snapshot, &mut entry) != 0;
        while has_entry {
            let pid = entry.th32ProcessID;
            let (image_path, memory_bytes) = if pid == 0 {
                (None, 0)
            } else {
                process_details(pid)
            };
            processes.push(RawProcess {
                pid,
                parent_pid: entry.th32ParentProcessID,
                exe_name: wide_to_string(&entry.szExeFile),
                image_path,
                memory_bytes,
            });
            has_entry = Process32NextW(snapshot, &mut entry) != 0;
        }
        CloseHandle(snapshot);
    }
    processes
}

pub fn terminate_process(pid: u32) -> Result<(), TerminateError> {
    unsafe {
        let handle = OpenProcess(PROCESS_TERMINATE | PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return Err(map_open_error(GetLastError()));
        }

        // Defense in depth: this low-level call refuses anything that is not on
        // the safe list or that lives inside the Windows directory.
        let Some(path) = query_image_path(handle) else {
            CloseHandle(handle);
            return Err(TerminateError::AccessDenied);
        };
        let base_name = path.rsplit(['\\', '/']).next().unwrap_or_default();
        if cleaner::allow_entry(base_name).is_none()
            || cleaner::is_under_windows(&path, &windows_dir())
        {
            CloseHandle(handle);
            return Err(TerminateError::AccessDenied);
        }

        let ok = TerminateProcess(handle, 0);
        let error = if ok == 0 { GetLastError() } else { 0 };
        CloseHandle(handle);
        if ok != 0 {
            Ok(())
        } else {
            Err(map_open_error(error))
        }
    }
}

fn map_open_error(code: u32) -> TerminateError {
    if code == ERROR_ACCESS_DENIED {
        TerminateError::AccessDenied
    } else if code == ERROR_INVALID_PARAMETER {
        TerminateError::AlreadyGone
    } else {
        TerminateError::Other(code)
    }
}

struct GpuCounter {
    query: isize,
    counter: isize,
}

impl GpuCounter {
    fn new() -> Option<Self> {
        unsafe {
            let mut query: isize = 0;
            if PdhOpenQueryW(std::ptr::null(), 0, &mut query) != 0 {
                return None;
            }
            let path = wide(GPU_COUNTER_PATH);
            let mut counter: isize = 0;
            if PdhAddEnglishCounterW(query, path.as_ptr(), 0, &mut counter) != 0 {
                PdhCloseQuery(query);
                return None;
            }
            // First collect primes the counter. The next collect returns data.
            let _ = PdhCollectQueryData(query);
            Some(Self { query, counter })
        }
    }

    fn read(&self) -> Option<Vec<(String, f32)>> {
        unsafe {
            if PdhCollectQueryData(self.query) != 0 {
                return None;
            }
            let flags = PDH_FMT_DOUBLE | PDH_FMT_NOCAP100 | PDH_FMT_NOSCALE;
            let mut buffer_size: u32 = 0;
            let mut item_count: u32 = 0;

            let mut status = PdhGetFormattedCounterArrayW(
                self.counter,
                flags,
                &mut buffer_size,
                &mut item_count,
                std::ptr::null_mut(),
            );
            if status == 0 && item_count == 0 {
                return Some(Vec::new());
            }
            if status != PDH_MORE_DATA {
                return None;
            }

            // Retry if the instance list grows between the size query and read.
            for _ in 0..3 {
                let words = (buffer_size as usize).div_ceil(8) + 8;
                let mut buffer: Vec<u64> = vec![0; words];
                status = PdhGetFormattedCounterArrayW(
                    self.counter,
                    flags,
                    &mut buffer_size,
                    &mut item_count,
                    buffer.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W,
                );
                if status == PDH_MORE_DATA {
                    continue;
                }
                if status != 0 {
                    return None;
                }

                let items = std::slice::from_raw_parts(
                    buffer.as_ptr() as *const PDH_FMT_COUNTERVALUE_ITEM_W,
                    item_count as usize,
                );
                let mut readings = Vec::with_capacity(items.len());
                for item in items {
                    let cstatus = item.FmtValue.CStatus;
                    if cstatus != PDH_CSTATUS_VALID_DATA && cstatus != PDH_CSTATUS_NEW_DATA {
                        continue;
                    }
                    if item.szName.is_null() {
                        continue;
                    }
                    let value = item.FmtValue.Anonymous.doubleValue;
                    if !value.is_finite() {
                        continue;
                    }
                    let name = wide_ptr_to_string(item.szName);
                    readings.push((name, value as f32));
                }
                return Some(readings);
            }
            None
        }
    }
}

impl Drop for GpuCounter {
    fn drop(&mut self) {
        unsafe {
            PdhCloseQuery(self.query);
        }
    }
}

#[derive(Clone)]
struct LastForeground {
    pid: u32,
    name: String,
    gpu_percent: f32,
    seen: Instant,
}

struct TemperatureWorker {
    receiver: Receiver<TemperatureReading>,
    latest: TemperatureReading,
}

impl TemperatureWorker {
    fn start() -> Self {
        let (sender, receiver) = mpsc::channel();
        thread::spawn(move || loop {
            let reading = read_temperature_wmi();
            if sender.send(reading).is_err() {
                break;
            }
            thread::sleep(Duration::from_secs(10));
        });
        Self {
            receiver,
            latest: TemperatureReading {
                celsius: None,
                status: TempStatus::WarmingUp,
                source: None,
            },
        }
    }

    fn poll(&mut self) {
        loop {
            match self.receiver.try_recv() {
                Ok(reading) => self.latest = reading,
                Err(TryRecvError::Empty) => break,
                Err(TryRecvError::Disconnected) => {
                    if self.latest.status == TempStatus::WarmingUp {
                        self.latest = TemperatureReading::unavailable();
                    }
                    break;
                }
            }
        }
    }
}

fn read_temperature_wmi() -> TemperatureReading {
    let mut command = Command::new("powershell.exe");
    command
        .args([
            "-NoProfile",
            "-NonInteractive",
            "-ExecutionPolicy",
            "Bypass",
            "-Command",
            WMI_TEMP_SCRIPT,
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW);

    let Ok(mut child) = command.spawn() else {
        return TemperatureReading::unavailable();
    };
    let started = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(_)) => break,
            Ok(None) => {
                if started.elapsed() > Duration::from_secs(12) {
                    let _ = child.kill();
                    let _ = child.wait();
                    return TemperatureReading::unavailable();
                }
                thread::sleep(Duration::from_millis(50));
            }
            Err(_) => {
                let _ = child.kill();
                let _ = child.wait();
                return TemperatureReading::unavailable();
            }
        }
    }

    match child.wait_with_output() {
        Ok(output) => parse_temperature_output(&String::from_utf8_lossy(&output.stdout)),
        Err(_) => TemperatureReading::unavailable(),
    }
}

pub struct Sampler {
    gpu: Option<GpuCounter>,
    previous_cpu: Option<(u64, u64)>,
    refresh_hz: u32,
    has_admin: bool,
    temperature: Option<TemperatureWorker>,
    temperature_status: TempStatus,
    last_foreground: Option<LastForeground>,
}

impl Sampler {
    pub fn new() -> Self {
        let has_admin = is_elevated();
        let mut sampler = Self {
            gpu: GpuCounter::new(),
            previous_cpu: read_cpu_times(),
            refresh_hz: refresh_hz(),
            has_admin,
            temperature: None,
            temperature_status: TempStatus::NeedsAdmin,
            last_foreground: None,
        };

        if has_admin {
            sampler.temperature = Some(TemperatureWorker::start());
            sampler.temperature_status = TempStatus::WarmingUp;
        }

        // Let the CPU and GPU counters collect their first short sample.
        thread::sleep(Duration::from_millis(300));
        sampler
    }

    pub fn sample(&mut self) -> SystemMetrics {
        // RAM and CPU.
        let (ram_total_bytes, ram_used_bytes) = read_memory().unwrap_or((0, 0));
        let ram_total_mb = ram_total_bytes / MB;
        let ram_used_mb = ram_used_bytes / MB;

        let current_cpu = read_cpu_times();
        let cpu_percent = match (self.previous_cpu, current_cpu) {
            (Some(previous), Some(current)) => cpu_percent(previous, current),
            _ => 0.0,
        };
        if current_cpu.is_some() {
            self.previous_cpu = current_cpu;
        }

        // Who is in front? Azure Boost itself and the desktop shell do not count.
        let self_pid = current_pid();
        let raw_foreground = foreground_process();
        let live_foreground: Option<(u32, String)> = match raw_foreground {
            Some((pid, name))
                if pid != self_pid && !name.eq_ignore_ascii_case("explorer.exe") =>
            {
                Some((pid, name))
            }
            _ => None,
        };

        // GPU: whole system plus the live foreground process.
        let gpu_reading: Option<GpuReading> = self.gpu.as_ref().and_then(|counter| {
            counter
                .read()
                .map(|instances| summarize_gpu(&instances, live_foreground.as_ref().map(|(pid, _)| *pid)))
        });
        let gpu_available = gpu_reading.is_some();
        let gpu_percent = gpu_reading.map(|reading| reading.total_percent).unwrap_or(0.0);

        // Remember the last app with GPU activity so its estimate stays visible
        // for a few seconds while the user looks at Azure Boost.
        let now = Instant::now();
        if let (Some((pid, name)), Some(reading)) = (&live_foreground, gpu_reading) {
            self.last_foreground = Some(LastForeground {
                pid: *pid,
                name: name.clone(),
                gpu_percent: reading.foreground_percent,
                seen: now,
            });
        }

        let (foreground_pid, foreground_name, foreground_gpu_percent, foreground_live) =
            if let (Some((pid, name)), Some(reading)) = (live_foreground, gpu_reading) {
                (Some(pid), Some(name), reading.foreground_percent, true)
            } else if let Some(last) = self.last_foreground.as_ref().filter(|last| {
                now.duration_since(last.seen) <= FOREGROUND_HINT && last.gpu_percent >= 0.5
            }) {
                (Some(last.pid), Some(last.name.clone()), last.gpu_percent, false)
            } else {
                (None, None, 0.0, false)
            };

        // Temperature.
        if let Some(worker) = self.temperature.as_mut() {
            worker.poll();
            self.temperature_status = worker.latest.status;
        }
        let (temperature_c, temperature_source) = match self.temperature.as_ref() {
            Some(worker) => (worker.latest.celsius, worker.latest.source.clone()),
            None => (None, None),
        };

        SystemMetrics {
            ram_used_mb,
            ram_total_mb,
            cpu_percent,
            gpu_percent,
            gpu_available,
            temperature_c,
            temp_status: if self.has_admin {
                self.temperature_status
            } else {
                TempStatus::NeedsAdmin
            },
            temp_source: temperature_source,
            foreground_pid,
            foreground_name,
            foreground_gpu_percent,
            foreground_live,
            refresh_hz: self.refresh_hz,
            has_admin: self.has_admin,
            has_sample: true,
        }
    }
}
