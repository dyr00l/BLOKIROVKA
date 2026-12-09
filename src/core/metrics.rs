//! Системные метрики для «Диагностики»: CPU, RAM, GPU и процессы.
//!
//! Всё через Win32, без внешних утилит и без новых зависимостей: движок
//! опрашивает счётчики раз в две секунды в своём tokio-потоке, UI только
//! читает готовый снимок.
//!
//! GPU берётся из счётчиков PDH (`\GPU Engine(*)\Utilization Percentage`).
//! Если счётчиков нет (старый драйвер), поле остаётся `None` - интерфейс
//! просто не показывает строку GPU.

use std::collections::HashMap;
use std::time::Instant;

/// Одна строка списка процессов.
#[derive(Debug, Clone, Default)]
pub struct ProcRow {
    pub name: String,
    pub pid: u32,
    pub mem_mb: f32,
    pub cpu: f32,
}

/// Готовый снимок для `Snapshot`.
#[derive(Debug, Clone, Default)]
pub struct Metrics {
    pub cpu: f32,
    pub ram_used_mb: u64,
    pub ram_total_mb: u64,
    pub gpu: Option<f32>,
    pub gpu_mem_mb: Option<u64>,
    pub processes: Vec<ProcRow>,
    /// Процессы самой BLOKIROVKA и её подпроцессов (sing-box и т.д.).
    pub app_processes: Vec<ProcRow>,
    /// Сколько всего процессов в системе (в списке - только верхушка).
    pub process_count: usize,
}

/// Сэмплер живёт в движке: хранит предыдущие значения для дельт.
pub struct Sampler {
    prev_cpu: Option<(u64, u64)>, // (idle, total) в 100 нс
    prev_proc: HashMap<u32, u64>,
    prev_at: Option<Instant>,
    gpu: Option<GpuQuery>,
    ncpu: f32,
}

impl Default for Sampler {
    fn default() -> Self {
        Self {
            prev_cpu: None,
            prev_proc: HashMap::new(),
            prev_at: None,
            // PDH-запрос создаём при первом снимке: на старте он не нужен,
            // а открытие счётчиков GPU стоит времени и дескрипторов.
            gpu: None,
            ncpu: std::thread::available_parallelism()
                .map(|n| n.get() as f32)
                .unwrap_or(4.0),
        }
    }
}

impl Sampler {
    /// Освобождает дескрипторы PDH и историю процессов при уходе с экрана диагностики.
    pub fn release(&mut self) {
        self.gpu = None;
        self.prev_cpu = None;
        self.prev_proc.clear();
        self.prev_proc.shrink_to_fit();
        self.prev_at = None;
    }

    pub fn sample(&mut self) -> Metrics {
        let now = Instant::now();
        let elapsed = self
            .prev_at
            .map(|t| now.duration_since(t).as_secs_f64())
            .unwrap_or(0.0);

        let (ram_used_mb, ram_total_mb) = memory();
        let cpu = self.cpu_percent();
        if self.gpu.is_none() {
            self.gpu = GpuQuery::new();
        }
        let gpu = self.gpu.as_mut().and_then(|q| q.sample());
        let (processes, app_processes, process_count) = self.processes(elapsed);

        self.prev_at = Some(now);
        Metrics {
            cpu,
            ram_used_mb,
            ram_total_mb,
            gpu: gpu.as_ref().map(|g| g.0),
            gpu_mem_mb: gpu.and_then(|g| g.1),
            processes,
            app_processes,
            process_count,
        }
    }

    fn cpu_percent(&mut self) -> f32 {
        #[cfg(windows)]
        unsafe {
            use windows_sys::Win32::Foundation::FILETIME;
            use windows_sys::Win32::System::Threading::GetSystemTimes;

            let mut idle = FILETIME::default();
            let mut kernel = FILETIME::default();
            let mut user = FILETIME::default();
            if GetSystemTimes(&mut idle, &mut kernel, &mut user) == 0 {
                return 0.0;
            }
            let to_u64 = |t: FILETIME| ((t.dwHighDateTime as u64) << 32) | t.dwLowDateTime as u64;
            let idle = to_u64(idle);
            let total = to_u64(kernel) + to_u64(user);
            let result = if let Some((prev_idle, prev_total)) = self.prev_cpu {
                let d_idle = idle.saturating_sub(prev_idle) as f64;
                let d_total = total.saturating_sub(prev_total) as f64;
                if d_total > 0.0 {
                    ((1.0 - d_idle / d_total) * 100.0).clamp(0.0, 100.0) as f32
                } else {
                    0.0
                }
            } else {
                0.0
            };
            self.prev_cpu = Some((idle, total));
            result
        }
        #[cfg(not(windows))]
        {
            0.0
        }
    }

    fn processes(&mut self, elapsed: f64) -> (Vec<ProcRow>, Vec<ProcRow>, usize) {
        #[cfg(windows)]
        unsafe {
            use windows_sys::Win32::Foundation::{CloseHandle, INVALID_HANDLE_VALUE};
            use windows_sys::Win32::System::Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW,
                TH32CS_SNAPPROCESS,
            };
            use windows_sys::Win32::System::ProcessStatus::{
                K32GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS,
            };
            use windows_sys::Win32::System::Threading::{
                GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION,
            };

            let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snapshot == INVALID_HANDLE_VALUE {
                return (Vec::new(), Vec::new(), 0);
            }

            let mut entry = PROCESSENTRY32W {
                dwSize: std::mem::size_of::<PROCESSENTRY32W>() as u32,
                ..Default::default()
            };
            let mut rows: Vec<ProcRow> = Vec::new();
            let mut total = 0usize;
            let mut next_cpu: HashMap<u32, u64> = HashMap::new();

            let mut ok = Process32FirstW(snapshot, &mut entry) != 0;
            while ok {
                total += 1;
                let pid = entry.th32ProcessID;
                let name = String::from_utf16_lossy(
                    &entry.szExeFile[..entry
                        .szExeFile
                        .iter()
                        .position(|&c| c == 0)
                        .unwrap_or(entry.szExeFile.len())],
                );

                let mut mem_mb = 0.0_f32;
                let mut cpu = 0.0_f32;
                let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
                if !handle.is_null() {
                    let mut counters = PROCESS_MEMORY_COUNTERS {
                        cb: std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
                        ..Default::default()
                    };
                    if K32GetProcessMemoryInfo(
                        handle,
                        &mut counters,
                        std::mem::size_of::<PROCESS_MEMORY_COUNTERS>() as u32,
                    ) != 0
                    {
                        mem_mb = counters.WorkingSetSize as f32 / (1024.0 * 1024.0);
                    }

                    let mut created = Default::default();
                    let mut exited = Default::default();
                    let mut kernel = Default::default();
                    let mut user = Default::default();
                    if GetProcessTimes(handle, &mut created, &mut exited, &mut kernel, &mut user) != 0
                    {
                        let to_u64 = |t: windows_sys::Win32::Foundation::FILETIME| {
                            ((t.dwHighDateTime as u64) << 32) | t.dwLowDateTime as u64
                        };
                        let used = to_u64(kernel) + to_u64(user);
                        next_cpu.insert(pid, used);
                        if elapsed > 0.05 {
                            if let Some(prev) = self.prev_proc.get(&pid) {
                                let delta = used.saturating_sub(*prev) as f64;
                                cpu = ((delta / 10_000_000.0) / elapsed * 100.0
                                    / self.ncpu as f64)
                                    .clamp(0.0, 100.0) as f32;
                            }
                        }
                    }
                    CloseHandle(handle);
                }

                rows.push(ProcRow {
                    name,
                    pid,
                    mem_mb,
                    cpu,
                });
                ok = Process32NextW(snapshot, &mut entry) != 0;
            }
            CloseHandle(snapshot);
            self.prev_proc = next_cpu;

            // Сверху - самые прожорливые по памяти; 8 строк достаточно,
            // полный список всё равно не поместится в карточку.
            let mut app_rows: Vec<ProcRow> = rows
                .iter()
                .filter(|r| {
                    let low = r.name.to_ascii_lowercase();
                    low == "blokirovka.exe"
                        || low == "blokirovka-vpn.exe"
                        || low == "sing-box.exe"
                })
                .cloned()
                .collect();
            app_rows.sort_by(|a, b| {
                b.mem_mb
                    .partial_cmp(&a.mem_mb)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });

            rows.sort_by(|a, b| {
                b.mem_mb
                    .partial_cmp(&a.mem_mb)
                    .unwrap_or(std::cmp::Ordering::Equal)
            });
            rows.truncate(8);
            (rows, app_rows, total)
        }
        #[cfg(not(windows))]
        {
            let _ = elapsed;
            (Vec::new(), Vec::new(), 0)
        }
    }
}

#[cfg(windows)]
fn memory() -> (u64, u64) {
    unsafe {
        use windows_sys::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
        let mut status = MEMORYSTATUSEX {
            dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
            ..Default::default()
        };
        if GlobalMemoryStatusEx(&mut status) == 0 {
            return (0, 0);
        }
        let used = status.ullTotalPhys.saturating_sub(status.ullAvailPhys);
        (used / (1024 * 1024), status.ullTotalPhys / (1024 * 1024))
    }
}

#[cfg(not(windows))]
fn memory() -> (u64, u64) {
    (0, 0)
}

/// Запрос PDH по GPU. Держим один, чтобы не пересоздавать каждые 2 секунды.
struct GpuQuery {
    query: windows_sys::Win32::System::Performance::PDH_HQUERY,
    engine: windows_sys::Win32::System::Performance::PDH_HCOUNTER,
    memory: windows_sys::Win32::System::Performance::PDH_HCOUNTER,
}

#[cfg(windows)]
impl GpuQuery {
    fn new() -> Option<Self> {
        use windows_sys::Win32::System::Performance::{
            PDH_HCOUNTER, PDH_HQUERY, PdhAddEnglishCounterW, PdhOpenQueryW,
        };
        unsafe {
            let mut query: PDH_HQUERY = std::ptr::null_mut();
            if PdhOpenQueryW(std::ptr::null(), 0, &mut query) != 0 {
                return None;
            }
            let mut engine: PDH_HCOUNTER = std::ptr::null_mut();
            let mut memory: PDH_HCOUNTER = std::ptr::null_mut();
            let engine_path = crate::platform::winapi::wide(r"\GPU Engine(*)\Utilization Percentage");
            let memory_path = crate::platform::winapi::wide(r"\GPU Adapter Memory(*)\Dedicated Usage");
            let ok_engine =
                PdhAddEnglishCounterW(query, engine_path.as_ptr(), 0, &mut engine) == 0;
            let _ = PdhAddEnglishCounterW(query, memory_path.as_ptr(), 0, &mut memory);
            if !ok_engine {
                windows_sys::Win32::System::Performance::PdhCloseQuery(query);
                return None;
            }
            Some(Self {
                query,
                engine,
                memory,
            })
        }
    }

    fn sample(&mut self) -> Option<(f32, Option<u64>)> {
        use windows_sys::Win32::System::Performance::{PDH_FMT_DOUBLE, PdhCollectQueryData};
        unsafe {
            if PdhCollectQueryData(self.query) != 0 {
                return None;
            }
            let usage = counter_sum(self.engine, PDH_FMT_DOUBLE)?;
            let mem = counter_sum(self.memory, PDH_FMT_DOUBLE)
                .map(|bytes| (bytes / (1024.0 * 1024.0)) as u64);
            Some(((usage as f32).clamp(0.0, 100.0), mem))
        }
    }
}

#[cfg(windows)]
impl Drop for GpuQuery {
    fn drop(&mut self) {
        if !self.query.is_null() {
            unsafe {
                let _ = windows_sys::Win32::System::Performance::PdhCloseQuery(self.query);
            }
        }
    }
}

#[cfg(windows)]
unsafe fn counter_sum(
    counter: windows_sys::Win32::System::Performance::PDH_HCOUNTER,
    format: u32,
) -> Option<f64> {
    use windows_sys::Win32::System::Performance::{
        PDH_FMT_COUNTERVALUE_ITEM_W, PdhGetFormattedCounterArrayW,
    };
    unsafe {
        if counter.is_null() {
            return None;
        }
        let mut size = 0u32;
        let mut count = 0u32;
        let status = PdhGetFormattedCounterArrayW(
            counter,
            format,
            &mut size,
            &mut count,
            std::ptr::null_mut(),
        );
        const PDH_MORE_DATA: u32 = 0x8000_07D2;
        if status != PDH_MORE_DATA || size == 0 {
            return None;
        }
        // PDH требует выравнивание под структуру, поэтому берём u64-буфер.
        let words = (size as usize).div_ceil(8) + 1;
        let mut buffer = vec![0u64; words];
        let items = buffer.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
        let mut size2 = size;
        if PdhGetFormattedCounterArrayW(counter, format, &mut size2, &mut count, items) != 0 {
            return None;
        }
        let mut sum = 0.0f64;
        for index in 0..count as usize {
            let item = &*items.add(index);
            if item.FmtValue.CStatus <= 1 {
                sum += item.FmtValue.Anonymous.doubleValue;
            }
        }
        Some(sum)
    }
}

#[cfg(not(windows))]
impl GpuQuery {
    fn new() -> Option<Self> {
        None
    }
    fn sample(&mut self) -> Option<(f32, Option<u64>)> {
        None
    }
}
