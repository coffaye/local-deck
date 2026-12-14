use std::ffi::{c_char, c_int, c_uint, c_void};
use std::sync::{Arc, Mutex};
use std::time::Instant;
use windows::core::PCWSTR;
use windows::Win32::Foundation::{FreeLibrary, FILETIME, HMODULE};
use windows::Win32::Graphics::Dxgi::{CreateDXGIFactory1, IDXGIFactory1, DXGI_ADAPTER_FLAG_SOFTWARE};
use windows::Win32::NetworkManagement::IpHelper::{
    FreeMibTable, GetIfTable2, MIB_IF_ROW2, MIB_IF_TABLE2,
};
use windows::Win32::NetworkManagement::Ndis::IfOperStatusUp;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::System::Performance::{
    PdhAddEnglishCounterW, PdhCloseQuery, PdhCollectQueryData, PdhGetFormattedCounterArrayW,
    PdhOpenQueryW, PdhRemoveCounter, PDH_FMT_COUNTERVALUE_ITEM_W, PDH_FMT_DOUBLE,
};
use windows::Win32::System::Registry::{
    RegCloseKey, RegOpenKeyExW, RegQueryValueExW, HKEY, HKEY_LOCAL_MACHINE, KEY_READ,
};
use windows::Win32::System::SystemInformation::{GlobalMemoryStatusEx, MEMORYSTATUSEX};
use windows::Win32::System::Threading::GetSystemTimes;

#[derive(Debug, Clone)]
pub struct NetworkAdapterInfo {
    pub id: String,
    pub name: String,
    pub description: String,
    pub type_label: String,
    pub is_connected: bool,
    pub speed: u64,
}

#[derive(Debug, Clone)]
pub struct GpuReading {
    pub available: bool,
    pub name: String,
    pub usage_percent: Option<f64>,
    pub temperature_c: Option<f64>,
}

#[derive(Debug, Clone)]
pub struct SystemSnapshot {
    pub cpu_percent: f64,
    pub memory_percent: f64,
    pub used_memory_gb: f64,
    pub total_memory_gb: f64,
    pub cpu_temperature_c: Option<f64>,
    pub integrated_gpu: GpuReading,
    pub discrete_gpu: GpuReading,
    pub upload_bps: f64,
    pub download_bps: f64,
    pub adapter_name: String,
    pub cpu_name: String,
}

const PDH_MORE_DATA: u32 = 0x8000_07D2;

struct ThermalZoneReader {
    query: isize,
    counter: isize,
    opened: bool,
    last_value: Option<f64>,
}

unsafe impl Send for ThermalZoneReader {}

impl ThermalZoneReader {
    fn new() -> Option<Self> {
        let mut query = 0isize;
        let mut counter = 0isize;
        let path: Vec<u16> = "\\Thermal Zone Information(*)\\Temperature\0"
            .encode_utf16()
            .collect();
        unsafe {
            if PdhOpenQueryW(PCWSTR::null(), 0, &mut query) != 0 {
                return None;
            }
            if PdhAddEnglishCounterW(query, PCWSTR(path.as_ptr()), 0, &mut counter) != 0 {
                let _ = PdhCloseQuery(query);
                return None;
            }
            let _ = PdhCollectQueryData(query);
        }
        Some(Self {
            query,
            counter,
            opened: true,
            last_value: None,
        })
    }

    fn read_celsius(&mut self) -> Option<f64> {
        if !self.opened {
            return self.last_value;
        }
        unsafe {
            if PdhCollectQueryData(self.query) != 0 {
                return self.last_value;
            }
            let mut buf_size = 0u32;
            let mut item_count = 0u32;
            let status = PdhGetFormattedCounterArrayW(
                self.counter,
                PDH_FMT_DOUBLE,
                &mut buf_size,
                &mut item_count,
                None,
            );
            if status != PDH_MORE_DATA || buf_size == 0 || item_count == 0 {
                return self.last_value;
            }
            let mut buf = vec![0u8; buf_size as usize];
            let items_ptr = buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
            let status = PdhGetFormattedCounterArrayW(
                self.counter,
                PDH_FMT_DOUBLE,
                &mut buf_size,
                &mut item_count,
                Some(items_ptr),
            );
            if status != 0 || item_count == 0 {
                return self.last_value;
            }
            let items = std::slice::from_raw_parts(items_ptr, item_count as usize);
            let mut best: Option<f64> = None;
            for item in items {
                let cstatus = item.FmtValue.CStatus;
                if cstatus != 0 && cstatus != 1 {
                    continue;
                }
                let raw = item.FmtValue.Anonymous.doubleValue;
                if !raw.is_finite() || raw <= 0.0 {
                    continue;
                }
                let c = if raw > 180.0 { raw - 273.15 } else { raw };
                if c > 5.0 && c < 125.0 {
                    best = Some(best.map_or(c, |prev| prev.max(c)));
                }
            }
            if best.is_some() {
                self.last_value = best;
            }
        }
        self.last_value
    }
}

impl Drop for ThermalZoneReader {
    fn drop(&mut self) {
        unsafe {
            if self.counter != 0 {
                let _ = PdhRemoveCounter(self.counter);
            }
            if self.query != 0 {
                let _ = PdhCloseQuery(self.query);
            }
        }
    }
}

/// Zero-driver, zero-LHM integrated GPU 3D engine utilization reader using
/// DXGI LUID discovery + native Windows PDH `\GPU Engine(*engtype_3D)\Utilization Percentage`.
struct PdhIntegratedGpuReader {
    name: String,
    luid_token: String, // lowercase "luid_0x00000000_0x00012345"
    query: isize,
    counter: isize,
    opened: bool,
    last_usage: Option<f64>,
}

unsafe impl Send for PdhIntegratedGpuReader {}

impl PdhIntegratedGpuReader {
    fn new() -> Option<Self> {
        let (name, luid_token) = find_integrated_gpu_dxgi()?;
        let mut query = 0isize;
        let mut counter = 0isize;
        let path: Vec<u16> = "\\GPU Engine(*engtype_3D)\\Utilization Percentage\0"
            .encode_utf16()
            .collect();
        unsafe {
            if PdhOpenQueryW(PCWSTR::null(), 0, &mut query) != 0 {
                return None;
            }
            if PdhAddEnglishCounterW(query, PCWSTR(path.as_ptr()), 0, &mut counter) != 0 {
                let _ = PdhCloseQuery(query);
                return None;
            }
            let _ = PdhCollectQueryData(query);
        }
        Some(Self {
            name,
            luid_token,
            query,
            counter,
            opened: true,
            last_usage: None,
        })
    }

    fn read_usage(&mut self) -> Option<f64> {
        if !self.opened {
            return self.last_usage;
        }
        unsafe {
            if PdhCollectQueryData(self.query) != 0 {
                return self.last_usage;
            }
            let mut buf_size = 0u32;
            let mut item_count = 0u32;
            let status = PdhGetFormattedCounterArrayW(
                self.counter,
                PDH_FMT_DOUBLE,
                &mut buf_size,
                &mut item_count,
                None,
            );
            if status != PDH_MORE_DATA || buf_size == 0 || item_count == 0 {
                return self.last_usage;
            }
            let mut buf = vec![0u8; buf_size as usize];
            let items_ptr = buf.as_mut_ptr() as *mut PDH_FMT_COUNTERVALUE_ITEM_W;
            let status = PdhGetFormattedCounterArrayW(
                self.counter,
                PDH_FMT_DOUBLE,
                &mut buf_size,
                &mut item_count,
                Some(items_ptr),
            );
            if status != 0 || item_count == 0 {
                return self.last_usage;
            }
            let items = std::slice::from_raw_parts(items_ptr, item_count as usize);
            let mut sum = 0.0f64;
            let mut matched = false;
            for item in items {
                let cstatus = item.FmtValue.CStatus;
                if cstatus != 0 && cstatus != 1 {
                    continue;
                }
                if item.szName.is_null() {
                    continue;
                }
                let inst = item.szName.to_string().unwrap_or_default().to_ascii_lowercase();
                if inst.contains(&self.luid_token) {
                    let val = item.FmtValue.Anonymous.doubleValue;
                    if val.is_finite() && val >= 0.0 {
                        sum += val;
                        matched = true;
                    }
                }
            }
            if matched {
                self.last_usage = Some(sum.clamp(0.0, 100.0));
            }
        }
        self.last_usage
    }
}

impl Drop for PdhIntegratedGpuReader {
    fn drop(&mut self) {
        unsafe {
            if self.counter != 0 {
                let _ = PdhRemoveCounter(self.counter);
            }
            if self.query != 0 {
                let _ = PdhCloseQuery(self.query);
            }
        }
    }
}

fn find_integrated_gpu_dxgi() -> Option<(String, String)> {
    unsafe {
        let factory: IDXGIFactory1 = CreateDXGIFactory1().ok()?;
        let mut idx = 0u32;
        let mut fallback: Option<(String, String)> = None;
        loop {
            let adapter = match factory.EnumAdapters1(idx) {
                Ok(a) => a,
                Err(_) => break,
            };
            idx += 1;
            let desc = match adapter.GetDesc1() {
                Ok(d) => d,
                Err(_) => continue,
            };
            if (desc.Flags & DXGI_ADAPTER_FLAG_SOFTWARE.0 as u32) != 0 {
                continue;
            }
            let name_end = desc
                .Description
                .iter()
                .position(|&c| c == 0)
                .unwrap_or(desc.Description.len());
            let name = String::from_utf16_lossy(&desc.Description[..name_end])
                .trim()
                .to_string();
            let luid_token = format!(
                "luid_0x{:08x}_0x{:08x}",
                desc.AdapterLuid.HighPart as u32, desc.AdapterLuid.LowPart
            );
            // Prefer AMD (0x1002) or Intel (0x8086) integrated adapter over NVIDIA (0x10DE).
            if desc.VendorId == 0x1002 || desc.VendorId == 0x8086 {
                // Skip high-VRAM discrete AMD/Intel if another smaller-VRAM integrated GPU exists.
                if desc.DedicatedVideoMemory < 4 * 1024 * 1024 * 1024 {
                    return Some((name, luid_token));
                }
                fallback.get_or_insert((name, luid_token));
            }
        }
        fallback
    }
}

#[repr(C)]
struct NvmlUtilization {
    gpu: c_uint,
    memory: c_uint,
}

#[repr(C)]
struct NvmlMemory {
    total: u64,
    free: u64,
    used: u64,
}

type FnNvmlInitV2 = unsafe extern "C" fn() -> c_int;
type FnNvmlShutdown = unsafe extern "C" fn() -> c_int;
type FnNvmlDeviceGetCountV2 = unsafe extern "C" fn(*mut c_uint) -> c_int;
type FnNvmlDeviceGetHandleByIndexV2 = unsafe extern "C" fn(c_uint, *mut *mut c_void) -> c_int;
type FnNvmlDeviceGetName = unsafe extern "C" fn(*mut c_void, *mut c_char, c_uint) -> c_int;
type FnNvmlDeviceGetUtilizationRates =
    unsafe extern "C" fn(*mut c_void, *mut NvmlUtilization) -> c_int;
type FnNvmlDeviceGetTemperature = unsafe extern "C" fn(*mut c_void, c_uint, *mut c_uint) -> c_int;
type FnNvmlDeviceGetMemoryInfo = unsafe extern "C" fn(*mut c_void, *mut NvmlMemory) -> c_int;

struct NvidiaGpuReader {
    module: HMODULE,
    device: *mut c_void,
    name: String,
    fn_shutdown: FnNvmlShutdown,
    fn_util: FnNvmlDeviceGetUtilizationRates,
    fn_temp: FnNvmlDeviceGetTemperature,
    last_usage: Option<f64>,
    last_temp: Option<f64>,
}

unsafe impl Send for NvidiaGpuReader {}

impl NvidiaGpuReader {
    fn new() -> Option<Self> {
        unsafe {
            let dll_w: Vec<u16> = "nvml.dll\0".encode_utf16().collect();
            let module = LoadLibraryW(PCWSTR(dll_w.as_ptr())).ok()?;
            let get = |name: &[u8]| -> Option<*const c_void> {
                GetProcAddress(module, windows::core::PCSTR(name.as_ptr())).map(|f| f as *const c_void)
            };

            let fn_init: FnNvmlInitV2 = std::mem::transmute(get(b"nvmlInit_v2\0")?);
            let fn_shutdown: FnNvmlShutdown = std::mem::transmute(get(b"nvmlShutdown\0")?);
            let fn_count: FnNvmlDeviceGetCountV2 =
                std::mem::transmute(get(b"nvmlDeviceGetCount_v2\0")?);
            let fn_handle: FnNvmlDeviceGetHandleByIndexV2 =
                std::mem::transmute(get(b"nvmlDeviceGetHandleByIndex_v2\0")?);
            let fn_name: FnNvmlDeviceGetName = std::mem::transmute(get(b"nvmlDeviceGetName\0")?);
            let fn_util: FnNvmlDeviceGetUtilizationRates =
                std::mem::transmute(get(b"nvmlDeviceGetUtilizationRates\0")?);
            let fn_temp: FnNvmlDeviceGetTemperature =
                std::mem::transmute(get(b"nvmlDeviceGetTemperature\0")?);
            let fn_mem: FnNvmlDeviceGetMemoryInfo =
                std::mem::transmute(get(b"nvmlDeviceGetMemoryInfo\0")?);

            if fn_init() != 0 {
                let _ = FreeLibrary(module);
                return None;
            }

            let mut count = 0u32;
            if fn_count(&mut count) != 0 || count == 0 {
                let _ = fn_shutdown();
                let _ = FreeLibrary(module);
                return None;
            }

            let mut best: *mut c_void = std::ptr::null_mut();
            let mut best_mem = 0u64;
            for i in 0..count {
                let mut h: *mut c_void = std::ptr::null_mut();
                if fn_handle(i, &mut h) != 0 || h.is_null() {
                    continue;
                }
                let mut mem = NvmlMemory {
                    total: 0,
                    free: 0,
                    used: 0,
                };
                if fn_mem(h, &mut mem) == 0 && mem.total > best_mem {
                    best_mem = mem.total;
                    best = h;
                }
            }

            if best.is_null() {
                let _ = fn_shutdown();
                let _ = FreeLibrary(module);
                return None;
            }

            let mut name_buf = [0u8; 96];
            let name = if fn_name(best, name_buf.as_mut_ptr() as *mut c_char, name_buf.len() as u32)
                == 0
            {
                let end = name_buf
                    .iter()
                    .position(|&b| b == 0)
                    .unwrap_or(name_buf.len());
                String::from_utf8_lossy(&name_buf[..end]).trim().to_string()
            } else {
                "NVIDIA GPU".to_string()
            };

            Some(Self {
                module,
                device: best,
                name,
                fn_shutdown,
                fn_util,
                fn_temp,
                last_usage: None,
                last_temp: None,
            })
        }
    }

    fn read(&mut self) -> (Option<f64>, Option<f64>) {
        unsafe {
            let mut util = NvmlUtilization { gpu: 0, memory: 0 };
            if (self.fn_util)(self.device, &mut util) == 0 {
                self.last_usage = Some(util.gpu as f64);
            }
            let mut temp = 0u32;
            if (self.fn_temp)(self.device, 0, &mut temp) == 0 {
                self.last_temp = Some(temp as f64);
            }
        }
        (self.last_usage, self.last_temp)
    }
}

impl Drop for NvidiaGpuReader {
    fn drop(&mut self) {
        unsafe {
            let _ = (self.fn_shutdown)();
            let _ = FreeLibrary(self.module);
        }
    }
}

struct Devices {
    thermal: Option<ThermalZoneReader>,
    igpu: Option<PdhIntegratedGpuReader>,
    dgpu: Option<NvidiaGpuReader>,
    ready: bool,
}

pub struct SystemSampler {
    cpu_name: String,
    last_idle: u64,
    last_kernel: u64,
    last_user: u64,
    cpu_init: bool,
    active_adapter_id: String,
    last_bytes_sent: u64,
    last_bytes_recv: u64,
    last_net_instant: Option<Instant>,
    devices: Arc<Mutex<Devices>>,
}

impl SystemSampler {
    pub fn new(lazy_devices: bool) -> Self {
        let cpu_name = read_cpu_name();
        let (idle, kernel, user, ok) = read_system_times();
        let devices = Arc::new(Mutex::new(Devices {
            thermal: None,
            igpu: None,
            dgpu: None,
            ready: false,
        }));

        if lazy_devices {
            let dev_clone = Arc::clone(&devices);
            std::thread::spawn(move || init_devices(&dev_clone));
        } else {
            init_devices(&devices);
        }

        Self {
            cpu_name,
            last_idle: idle,
            last_kernel: kernel,
            last_user: user,
            cpu_init: ok,
            active_adapter_id: String::new(),
            last_bytes_sent: 0,
            last_bytes_recv: 0,
            last_net_instant: None,
            devices,
        }
    }

    pub fn sample(&mut self, preferred_adapter_id: &str) -> SystemSnapshot {
        let cpu_percent = self.sample_cpu();
        let (memory_percent, used_memory_gb, total_memory_gb) = sample_memory();

        let (temp, igpu, dgpu) = if let Ok(mut dev) = self.devices.lock() {
            let t = dev.thermal.as_mut().and_then(|r| r.read_celsius());
            let i = match dev.igpu.as_mut() {
                Some(r) => GpuReading {
                    available: true,
                    name: r.name.clone(),
                    usage_percent: r.read_usage(),
                    temperature_c: None,
                },
                None => GpuReading {
                    available: false,
                    name: if dev.ready { "核显不可用" } else { "核显加载中" }.into(),
                    usage_percent: None,
                    temperature_c: None,
                },
            };
            let d = match dev.dgpu.as_mut() {
                Some(r) => {
                    let (u, temp_c) = r.read();
                    GpuReading {
                        available: true,
                        name: r.name.clone(),
                        usage_percent: u,
                        temperature_c: temp_c,
                    }
                }
                None => GpuReading {
                    available: false,
                    name: if dev.ready { "独显不可用" } else { "独显加载中" }.into(),
                    usage_percent: None,
                    temperature_c: None,
                },
            };
            (t, i, d)
        } else {
            (
                None,
                GpuReading {
                    available: false,
                    name: "核显不可用".into(),
                    usage_percent: None,
                    temperature_c: None,
                },
                GpuReading {
                    available: false,
                    name: "独显不可用".into(),
                    usage_percent: None,
                    temperature_c: None,
                },
            )
        };

        let (adapter_name, upload_bps, download_bps) = self.sample_network(preferred_adapter_id);

        SystemSnapshot {
            cpu_percent,
            memory_percent,
            used_memory_gb,
            total_memory_gb,
            cpu_temperature_c: temp,
            integrated_gpu: igpu,
            discrete_gpu: dgpu,
            upload_bps,
            download_bps,
            adapter_name,
            cpu_name: self.cpu_name.clone(),
        }
    }

    fn sample_cpu(&mut self) -> f64 {
        let (idle, kernel, user, ok) = read_system_times();
        if !ok {
            return 0.0;
        }
        if !self.cpu_init {
            self.last_idle = idle;
            self.last_kernel = kernel;
            self.last_user = user;
            self.cpu_init = true;
            return 0.0;
        }
        let idle_d = idle.saturating_sub(self.last_idle) as f64;
        let kernel_d = kernel.saturating_sub(self.last_kernel) as f64;
        let user_d = user.saturating_sub(self.last_user) as f64;
        self.last_idle = idle;
        self.last_kernel = kernel;
        self.last_user = user;
        let total = kernel_d + user_d;
        if total <= 0.0 {
            return 0.0;
        }
        ((total - idle_d) / total * 100.0).clamp(0.0, 100.0)
    }

    fn sample_network(&mut self, preferred_id: &str) -> (String, f64, f64) {
        let rows = enumerate_if_rows();
        if rows.is_empty() {
            return ("无网络".into(), 0.0, 0.0);
        }

        let selected = if !preferred_id.trim().is_empty() {
            rows.iter()
                .find(|r| r.info.id.eq_ignore_ascii_case(preferred_id.trim()))
                .or_else(|| pick_default_row(&rows))
        } else {
            pick_default_row(&rows)
        };

        let Some(row) = selected else {
            return ("无网络".into(), 0.0, 0.0);
        };

        if self.active_adapter_id != row.info.id {
            self.active_adapter_id = row.info.id.clone();
            self.last_bytes_sent = row.out_octets;
            self.last_bytes_recv = row.in_octets;
            self.last_net_instant = Some(Instant::now());
            return (row.info.name.clone(), 0.0, 0.0);
        }

        let now = Instant::now();
        let (up, down) = if let Some(prev) = self.last_net_instant {
            let secs = now.duration_since(prev).as_secs_f64();
            if secs > 0.05 {
                let up = row.out_octets.saturating_sub(self.last_bytes_sent) as f64 / secs;
                let down = row.in_octets.saturating_sub(self.last_bytes_recv) as f64 / secs;
                (up, down)
            } else {
                (0.0, 0.0)
            }
        } else {
            (0.0, 0.0)
        };

        self.last_bytes_sent = row.out_octets;
        self.last_bytes_recv = row.in_octets;
        self.last_net_instant = Some(now);
        (row.info.name.clone(), up, down)
    }
}

fn init_devices(devices: &Arc<Mutex<Devices>>) {
    let thermal = ThermalZoneReader::new();
    let dgpu = NvidiaGpuReader::new();
    let igpu = PdhIntegratedGpuReader::new();
    if let Ok(mut d) = devices.lock() {
        d.thermal = thermal;
        d.dgpu = dgpu;
        d.igpu = igpu;
        d.ready = true;
    }
}

fn filetime_u64(ft: FILETIME) -> u64 {
    ((ft.dwHighDateTime as u64) << 32) | (ft.dwLowDateTime as u64)
}

fn read_system_times() -> (u64, u64, u64, bool) {
    let mut idle = FILETIME::default();
    let mut kernel = FILETIME::default();
    let mut user = FILETIME::default();
    let ok = unsafe { GetSystemTimes(Some(&mut idle), Some(&mut kernel), Some(&mut user)).is_ok() };
    (filetime_u64(idle), filetime_u64(kernel), filetime_u64(user), ok)
}

fn sample_memory() -> (f64, f64, f64) {
    let mut st = MEMORYSTATUSEX {
        dwLength: std::mem::size_of::<MEMORYSTATUSEX>() as u32,
        ..Default::default()
    };
    if unsafe { GlobalMemoryStatusEx(&mut st).is_err() } {
        return (0.0, 0.0, 0.0);
    }
    let gb = 1024.0 * 1024.0 * 1024.0;
    let total = st.ullTotalPhys as f64 / gb;
    let used = st.ullTotalPhys.saturating_sub(st.ullAvailPhys) as f64 / gb;
    (st.dwMemoryLoad as f64, used, total)
}

fn read_cpu_name() -> String {
    let subkey: Vec<u16> = "HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0\0"
        .encode_utf16()
        .collect();
    let val_name: Vec<u16> = "ProcessorNameString\0".encode_utf16().collect();
    let mut hkey = HKEY::default();
    unsafe {
        if RegOpenKeyExW(
            HKEY_LOCAL_MACHINE,
            PCWSTR(subkey.as_ptr()),
            0,
            KEY_READ,
            &mut hkey,
        )
        .is_err()
        {
            return "本机处理器".into();
        }
        let mut buf = vec![0u16; 256];
        let mut bytes = (buf.len() * 2) as u32;
        let ok = RegQueryValueExW(
            hkey,
            PCWSTR(val_name.as_ptr()),
            None,
            None,
            Some(buf.as_mut_ptr() as *mut u8),
            Some(&mut bytes),
        )
        .is_ok();
        let _ = RegCloseKey(hkey);
        if ok {
            let chars = (bytes as usize) / 2;
            let raw = String::from_utf16_lossy(&buf[..chars.min(buf.len())])
                .trim_end_matches('\0')
                .trim()
                .to_string();
            if !raw.is_empty() {
                if let Some(pos) = raw.to_ascii_lowercase().find(" w/ ") {
                    return raw[..pos].trim().to_string();
                }
                return raw;
            }
        }
    }
    "本机处理器".into()
}

struct IfRowSample {
    info: NetworkAdapterInfo,
    in_octets: u64,
    out_octets: u64,
}

fn utf16_array_to_string(arr: &[u16]) -> String {
    let end = arr.iter().position(|&c| c == 0).unwrap_or(arr.len());
    String::from_utf16_lossy(&arr[..end]).trim().to_string()
}

fn guid_to_braced_string(g: windows::core::GUID) -> String {
    format!(
        "{{{:08X}-{:04X}-{:04X}-{:02X}{:02X}-{:02X}{:02X}{:02X}{:02X}{:02X}{:02X}}}",
        g.data1,
        g.data2,
        g.data3,
        g.data4[0],
        g.data4[1],
        g.data4[2],
        g.data4[3],
        g.data4[4],
        g.data4[5],
        g.data4[6],
        g.data4[7],
    )
}

fn enumerate_if_rows() -> Vec<IfRowSample> {
    let mut result = Vec::new();
    let mut table_ptr: *mut MIB_IF_TABLE2 = std::ptr::null_mut();
    unsafe {
        if GetIfTable2(&mut table_ptr).is_err() || table_ptr.is_null() {
            return result;
        }
        let count = (*table_ptr).NumEntries as usize;
        let rows_ptr = (*table_ptr).Table.as_ptr();
        let rows: &[MIB_IF_ROW2] = std::slice::from_raw_parts(rows_ptr, count);
        for row in rows {
            // IF_TYPE_ETHERNET_CSMACD = 6, IF_TYPE_ISO88025_TOKENRING = 9,
            // IF_TYPE_PPP = 23, IF_TYPE_IEEE80211 = 71, IF_TYPE_TUNNEL = 131
            let type_label = match row.Type {
                71 => "Wi-Fi",
                23 | 131 => "VPN",
                6 | 117 => "以太网",
                _ => continue,
            };
            // Skip virtual/filter miniports when not hardware-connected unless VPN.
            let desc = utf16_array_to_string(&row.Description);
            let name = utf16_array_to_string(&row.Alias);
            if name.is_empty() {
                continue;
            }
            let lower = desc.to_ascii_lowercase();
            let name_lower = name.to_ascii_lowercase();
            if lower.contains("filter")
                || lower.contains("qos")
                || lower.contains("wfp")
                || lower.contains("miniport")
                || lower.contains("loopback")
                || lower.contains("npcap")
                || lower.contains("lightweight")
                || name_lower.contains("npcap")
                || name_lower.contains("wfp")
            {
                continue;
            }
            let connected = row.OperStatus == IfOperStatusUp;
            let id = guid_to_braced_string(row.InterfaceGuid);
            result.push(IfRowSample {
                info: NetworkAdapterInfo {
                    id,
                    name,
                    description: desc,
                    type_label: type_label.into(),
                    is_connected: connected,
                    speed: row.TransmitLinkSpeed.max(row.ReceiveLinkSpeed),
                },
                in_octets: row.InOctets,
                out_octets: row.OutOctets,
            });
        }
        FreeMibTable(table_ptr as *const c_void);
    }
    result.sort_by(|a, b| {
        b.info
            .is_connected
            .cmp(&a.info.is_connected)
            .then_with(|| {
                (a.info.type_label != "以太网").cmp(&(b.info.type_label != "以太网"))
            })
            .then_with(|| a.info.name.to_lowercase().cmp(&b.info.name.to_lowercase()))
    });
    result
}

pub fn get_network_adapters() -> Vec<NetworkAdapterInfo> {
    enumerate_if_rows().into_iter().map(|r| r.info).collect()
}

fn pick_default_row(rows: &[IfRowSample]) -> Option<&IfRowSample> {
    let connected: Vec<&IfRowSample> = rows.iter().filter(|r| r.info.is_connected).collect();
    if connected.is_empty() {
        return rows.first();
    }
    connected
        .into_iter()
        .max_by_key(|r| {
            let mut score: u64 = if r.info.type_label == "以太网" {
                40
            } else if r.info.type_label == "Wi-Fi" {
                30
            } else {
                10
            };
            if r.in_octets + r.out_octets > 0 {
                score += 40;
            }
            if r.info.speed > 0 {
                score += ((r.info.speed as f64).log10().min(20.0)) as u64;
            }
            score
        })
}

pub fn format_rate(bps: f64) -> String {
    if !bps.is_finite() || bps < 0.0 {
        return "0 B/s".into();
    }
    if bps < 1024.0 {
        return format!("{:.0} B/s", bps);
    }
    if bps < 1024.0 * 1024.0 {
        return format!("{:.1} KB/s", bps / 1024.0);
    }
    if bps < 1024.0 * 1024.0 * 1024.0 {
        return format!("{:.1} MB/s", bps / (1024.0 * 1024.0));
    }
    format!("{:.2} GB/s", bps / (1024.0 * 1024.0 * 1024.0))
}
