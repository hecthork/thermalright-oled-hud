//! Direct Kernel, Silicon & NVIDIA Driver Telemetry (0 dependency on HWiNFO64, MSI Afterburner, or RTSS):
//! 1. `NvidiaDirectReader`: Queries `nvml.dll` + `nvapi64.dll` (`NvAPI_GPU_ThermalGetSensors` `0x65FE3AAD`)
//!    directly for RTX 5070 Core Temp, GDDR7 VRAM Temp, HotSpot Temp (if present), Power (mW), Load %,
//!    Fan PWM %, Clocks, Dedicated VRAM, and Hardware Thermal Throttling flags.
//! 2. `PawnIoDirectReader`: Queries `\GLOBALROOT\Device\PawnIO` (`\\.\PawnIO`) using signed `IntelMSR.bin`
//!    (for Intel RAPL `MSR 0x611` CPU Watts + `MSR 0x19C` silicon temperature & `PROCHOT` throttling) and
//!    signed `LpcIO.bin` (for ASUS B760M Nuvoton `NCT6798D` `+3.3V`, `+5V`, `+12V`, `CMOS 3V Battery`, and `Vcore`).
//! 3. `KernelEtwFpsReader`: Runs a 100% in-RAM Windows ETW real-time consumer (`EVENT_TRACE_REAL_TIME_MODE`,
//!    0 bytes written to disk) subscribed to `Microsoft-Windows-DXGI` (`Present::Start`) and
//!    `Microsoft-Windows-D3D9` (`Present::Start`) to measure kernel-accurate 3D Game `FPS` + `1% Low FPS`.

use crate::hwinfo::is_non_game_desktop_process;
use crate::win32::*;
use std::collections::{HashMap, VecDeque};
use std::ffi::c_void;
use std::fs;
use std::ptr::{null, null_mut};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};

// =============================================================================
// 1. DIRECT NVIDIA DRIVER TELEMETRY (nvml.dll + nvapi64.dll)
// =============================================================================

#[repr(C)]
struct NvmlMemory {
    total: u64,
    free: u64,
    used: u64,
}

#[repr(C)]
struct NvmlUtilization {
    gpu: u32,
    memory: u32,
}

struct NvmlApi {
    device: *mut c_void,
    gpu_name: String,
    get_temp: unsafe extern "C" fn(*mut c_void, i32, *mut u32) -> i32,
    get_power: unsafe extern "C" fn(*mut c_void, *mut u32) -> i32,
    get_fan_v2: Option<unsafe extern "C" fn(*mut c_void, u32, *mut u32) -> i32>,
    get_fan_v1: Option<unsafe extern "C" fn(*mut c_void, *mut u32) -> i32>,
    get_clock: unsafe extern "C" fn(*mut c_void, i32, *mut u32) -> i32,
    get_mem: unsafe extern "C" fn(*mut c_void, *mut NvmlMemory) -> i32,
    get_util: unsafe extern "C" fn(*mut c_void, *mut NvmlUtilization) -> i32,
    get_throttle: Option<unsafe extern "C" fn(*mut c_void, *mut u64) -> i32>,
}

unsafe impl Send for NvmlApi {}
unsafe impl Sync for NvmlApi {}

type NvQueryInterfaceFn = unsafe extern "C" fn(u32) -> *const c_void;
type NvInitFn = unsafe extern "C" fn() -> i32;
type NvEnumGpusFn = unsafe extern "C" fn(*mut [*mut c_void; 64], *mut u32) -> i32;
type NvThermalSensorsFn = unsafe extern "C" fn(*mut c_void, *mut u8) -> i32;

struct NvApiThermal {
    gpu_handle: *mut c_void,
    valid_mask: u32,
    get_sensors: NvThermalSensorsFn,
}

unsafe impl Send for NvApiThermal {}
unsafe impl Sync for NvApiThermal {}

#[derive(Debug, Clone, Default)]
pub struct DirectGpuSample {
    pub name: String,
    pub core_temp_c: Option<f64>,
    pub mem_temp_c: Option<f64>,
    pub hotspot_temp_c: Option<f64>,
    pub power_w: Option<f64>,
    pub usage_pct: Option<f64>,
    pub fan_pct: Option<f64>,
    pub clock_mhz: Option<f64>,
    pub vram_used_mb: Option<f64>,
    pub thermal_throttling: bool,
}

pub struct NvidiaDirectReader {
    nvml: Option<NvmlApi>,
    nvapi: Option<NvApiThermal>,
}

impl NvidiaDirectReader {
    pub fn new() -> Self {
        Self {
            nvml: unsafe { init_nvml() },
            nvapi: unsafe { init_nvapi_thermal() },
        }
    }

    pub fn sample(&self) -> Option<DirectGpuSample> {
        let nvml = self.nvml.as_ref()?;
        let mut out = DirectGpuSample {
            name: nvml.gpu_name.clone(),
            ..Default::default()
        };

        unsafe {
            let mut t_core: u32 = 0;
            if (nvml.get_temp)(nvml.device, 0, &mut t_core) == 0 && (1..=130).contains(&t_core) {
                out.core_temp_c = Some(t_core as f64);
            }

            let mut mw: u32 = 0;
            if (nvml.get_power)(nvml.device, &mut mw) == 0 && mw > 100 {
                out.power_w = Some((mw as f64) / 1000.0);
            }

            let mut util = NvmlUtilization { gpu: 0, memory: 0 };
            if (nvml.get_util)(nvml.device, &mut util) == 0 && util.gpu <= 100 {
                out.usage_pct = Some(util.gpu as f64);
            }

            let mut fan: u32 = 0;
            let fan_ok = if let Some(f2) = nvml.get_fan_v2 {
                f2(nvml.device, 0, &mut fan) == 0
            } else if let Some(f1) = nvml.get_fan_v1 {
                f1(nvml.device, &mut fan) == 0
            } else {
                false
            };
            if fan_ok && fan <= 100 {
                out.fan_pct = Some(fan as f64);
            }

            let mut clk: u32 = 0;
            if (nvml.get_clock)(nvml.device, 0, &mut clk) == 0 && (50..=6000).contains(&clk) {
                out.clock_mhz = Some(clk as f64);
            }

            let mut mem = NvmlMemory { total: 0, free: 0, used: 0 };
            if (nvml.get_mem)(nvml.device, &mut mem) == 0 && mem.used > 0 {
                out.vram_used_mb = Some((mem.used as f64) / (1024.0 * 1024.0));
            }

            if let Some(get_thr) = nvml.get_throttle {
                let mut reasons: u64 = 0;
                if get_thr(nvml.device, &mut reasons) == 0 {
                    // 0x20 = SwThermalSlowdown, 0x40 = HwThermalSlowdown
                    if (reasons & 0x60) != 0 {
                        out.thermal_throttling = true;
                    }
                }
            }

            // Query internal silicon & GDDR7/GDDR6X diodes via NvAPI_GPU_ThermalGetSensors (0x65FE3AAD)
            if let Some(ref nva) = self.nvapi {
                let mut buf = [0u8; 168];
                let ver: u32 = (2u32 << 16) | 168u32;
                buf[0..4].copy_from_slice(&ver.to_le_bytes());
                buf[4..8].copy_from_slice(&nva.valid_mask.to_le_bytes());
                if (nva.get_sensors)(nva.gpu_handle, buf.as_mut_ptr()) == 0 {
                    let mut valid_temps: Vec<(usize, f64)> = Vec::new();
                    for idx in 0..32usize {
                        let off = 40 + idx * 4;
                        let raw = i32::from_le_bytes([buf[off], buf[off + 1], buf[off + 2], buf[off + 3]]);
                        let deg = (raw as f64) / 256.0;
                        // Filter out 255.0°C (disabled sensor sentinel = 65280) and 0.0°C
                        if (5.0..=140.0).contains(&deg) {
                            valid_temps.push((idx, deg));
                        }
                    }

                    // Bit 1 is Core silicon temperature (0.01°C precision)
                    if let Some(&(_, t1)) = valid_temps.iter().find(|&&(i, _)| i == 1) {
                        out.core_temp_c = Some(t1);
                    }
                    // On RTX 50 Blackwell (GB205), Bit 2 is GDDR7 VRAM / Memory thermal diode;
                    // On RTX 30/40 Ada/Ampere, Bit 2 is HotSpot and Bit 9 (or 7/8) is GDDR6X Memory!
                    let has_bit9 = valid_temps.iter().find(|&&(i, _)| i == 9).map(|&(_, t)| t);
                    let has_bit2 = valid_temps.iter().find(|&&(i, _)| i == 2).map(|&(_, t)| t);

                    if let Some(mem9) = has_bit9 {
                        out.mem_temp_c = Some(mem9);
                        if let Some(hs2) = has_bit2 {
                            out.hotspot_temp_c = Some(hs2);
                        }
                    } else if let Some(t2) = has_bit2 {
                        // RTX 50 series (no legacy hotspot; bit 2 is secondary Memory/Junction sensor)
                        out.mem_temp_c = Some(t2);
                    }

                    // Any 3rd active diode beyond bits 1, 2, 9
                    if out.hotspot_temp_c.is_none() {
                        if let Some(&(_, extra)) = valid_temps
                            .iter()
                            .find(|&&(i, _)| i != 1 && i != 2 && i != 9)
                        {
                            out.hotspot_temp_c = Some(extra);
                        }
                    }
                }
            }
        }

        Some(out)
    }
}

unsafe fn init_nvml() -> Option<NvmlApi> {
    let h = {
        let h1 = LoadLibraryA(b"nvml.dll\0".as_ptr());
        if !h1.is_null() {
            h1
        } else {
            LoadLibraryA(b"C:\\Windows\\System32\\nvml.dll\0".as_ptr())
        }
    };
    if h.is_null() {
        return None;
    }

    let p_init = GetProcAddress(h, b"nvmlInit_v2\0".as_ptr());
    let p_dev = GetProcAddress(h, b"nvmlDeviceGetHandleByIndex_v2\0".as_ptr());
    let p_name = GetProcAddress(h, b"nvmlDeviceGetName\0".as_ptr());
    let p_temp = GetProcAddress(h, b"nvmlDeviceGetTemperature\0".as_ptr());
    let p_pow = GetProcAddress(h, b"nvmlDeviceGetPowerUsage\0".as_ptr());
    let p_fan2 = GetProcAddress(h, b"nvmlDeviceGetFanSpeed_v2\0".as_ptr());
    let p_fan1 = GetProcAddress(h, b"nvmlDeviceGetFanSpeed\0".as_ptr());
    let p_clk = GetProcAddress(h, b"nvmlDeviceGetClockInfo\0".as_ptr());
    let p_mem = GetProcAddress(h, b"nvmlDeviceGetMemoryInfo\0".as_ptr());
    let p_util = GetProcAddress(h, b"nvmlDeviceGetUtilizationRates\0".as_ptr());
    let p_thr = {
        let p = GetProcAddress(h, b"nvmlDeviceGetCurrentClocksEventReasons\0".as_ptr());
        if !p.is_null() {
            p
        } else {
            GetProcAddress(h, b"nvmlDeviceGetCurrentClocksThrottleReasons\0".as_ptr())
        }
    };

    if p_init.is_null()
        || p_dev.is_null()
        || p_name.is_null()
        || p_temp.is_null()
        || p_pow.is_null()
        || p_clk.is_null()
        || p_mem.is_null()
        || p_util.is_null()
    {
        return None;
    }

    let init_fn: unsafe extern "C" fn() -> i32 = std::mem::transmute(p_init);
    if init_fn() != 0 {
        return None;
    }

    let dev_fn: unsafe extern "C" fn(u32, *mut *mut c_void) -> i32 = std::mem::transmute(p_dev);
    let mut dev: *mut c_void = null_mut();
    if dev_fn(0, &mut dev) != 0 || dev.is_null() {
        return None;
    }

    let name_fn: unsafe extern "C" fn(*mut c_void, *mut u8, u32) -> i32 = std::mem::transmute(p_name);
    let mut nbuf = [0u8; 96];
    let gpu_name = if name_fn(dev, nbuf.as_mut_ptr(), nbuf.len() as u32) == 0 {
        let end = nbuf.iter().position(|&b| b == 0).unwrap_or(nbuf.len());
        String::from_utf8_lossy(&nbuf[..end])
            .replace("NVIDIA ", "")
            .trim()
            .to_string()
    } else {
        "GeForce GPU".to_string()
    };

    Some(NvmlApi {
        device: dev,
        gpu_name,
        get_temp: std::mem::transmute(p_temp),
        get_power: std::mem::transmute(p_pow),
        get_fan_v2: if p_fan2.is_null() { None } else { Some(std::mem::transmute(p_fan2)) },
        get_fan_v1: if p_fan1.is_null() { None } else { Some(std::mem::transmute(p_fan1)) },
        get_clock: std::mem::transmute(p_clk),
        get_mem: std::mem::transmute(p_mem),
        get_util: std::mem::transmute(p_util),
        get_throttle: if p_thr.is_null() { None } else { Some(std::mem::transmute(p_thr)) },
    })
}

unsafe fn init_nvapi_thermal() -> Option<NvApiThermal> {
    let h = LoadLibraryA(b"nvapi64.dll\0".as_ptr());
    if h.is_null() {
        return None;
    }
    let p_qi = GetProcAddress(h, b"nvapi_QueryInterface\0".as_ptr());
    if p_qi.is_null() {
        return None;
    }
    let qi: NvQueryInterfaceFn = std::mem::transmute(p_qi);
    let p_init = qi(0x0150_E828);
    let p_enum = qi(0xE5AC_921F);
    let p_therm = qi(0x65FE_3AAD);
    if p_init.is_null() || p_enum.is_null() || p_therm.is_null() {
        return None;
    }
    let init: NvInitFn = std::mem::transmute(p_init);
    if init() != 0 {
        return None;
    }
    let enum_gpus: NvEnumGpusFn = std::mem::transmute(p_enum);
    let mut handles: [*mut c_void; 64] = [null_mut(); 64];
    let mut count: u32 = 0;
    if enum_gpus(&mut handles, &mut count) != 0 || count == 0 || handles[0].is_null() {
        return None;
    }
    let get_sensors: NvThermalSensorsFn = std::mem::transmute(p_therm);

    let mut valid_mask: u32 = 0;
    let ver: u32 = (2u32 << 16) | 168u32;
    for bit in 0..32u32 {
        let mut buf = [0u8; 168];
        buf[0..4].copy_from_slice(&ver.to_le_bytes());
        buf[4..8].copy_from_slice(&(1u32 << bit).to_le_bytes());
        if get_sensors(handles[0], buf.as_mut_ptr()) == 0 {
            valid_mask |= 1u32 << bit;
        }
    }
    if valid_mask == 0 {
        return None;
    }

    Some(NvApiThermal {
        gpu_handle: handles[0],
        valid_mask,
        get_sensors,
    })
}

// =============================================================================
// 2. DIRECT PAWNIO KERNEL TELEMETRY (Intel MSR RAPL + Nuvoton NCT6798D Voltages)
// =============================================================================

const IOCTL_PIO_LOAD_BINARY: u32 = 0xA1B2_2084;
const IOCTL_PIO_EXECUTE_FN: u32 = 0xA1B2_2104;

// Signed PawnIO module headers inside LibreHardwareMonitorLib.dll
const SIG_INTEL_MSR: [u8; 16] = [
    0x00, 0x02, 0x00, 0x00, 0x73, 0x5E, 0xCB, 0xC5, 0x50, 0xF3, 0x5C, 0xFF, 0xC1, 0xDD, 0x36, 0x92,
];
const SIG_LPC_IO: [u8; 16] = [
    0x00, 0x02, 0x00, 0x00, 0x32, 0xDA, 0x9B, 0xA5, 0x8A, 0x1D, 0x9E, 0x51, 0x1E, 0x36, 0x03, 0xAF,
];

#[derive(Debug, Clone, Default)]
pub struct DirectCpuAndBoardSample {
    pub cpu_temp_c: Option<f64>,
    pub cpu_power_w: Option<f64>,
    pub cpu_throttling: bool,
    pub vcore: Option<f64>,
    pub volt_3v3: Option<f64>,
    pub volt_5v: Option<f64>,
    pub volt_12v: Option<f64>,
    pub volt_cmos_3v: Option<f64>,
}

pub struct PawnIoDirectReader {
    h_msr: HANDLE,
    h_lpc: HANDLE,
    rapl_energy_unit: f64,
    tj_max_c: f64,
    prev_energy_raw: Option<(u32, Instant)>,
    last_cpu_watts: Option<f64>,

    has_nct6798d: bool,
    cached_volts: (Option<f64>, Option<f64>, Option<f64>, Option<f64>, Option<f64>),
    last_volt_poll: Instant,
}

impl PawnIoDirectReader {
    pub fn new() -> Self {
        let now = Instant::now();
        let mut reader = Self {
            h_msr: INVALID_HANDLE_VALUE,
            h_lpc: INVALID_HANDLE_VALUE,
            rapl_energy_unit: 0.5f64.powi(14),
            tj_max_c: 100.0,
            prev_energy_raw: None,
            last_cpu_watts: None,
            has_nct6798d: false,
            cached_volts: (None, None, None, None, None),
            last_volt_poll: now - Duration::from_secs(10),
        };

        let Some(dll_bytes) = fs::read("C:\\Program Files (x86)\\FanControl\\LibreHardwareMonitorLib.dll").ok() else {
            return reader;
        };

        // 1. Load signed IntelMSR.bin into \\.\PawnIO
        if let Some(msr_blob) = extract_signed_pawn_blob(&dll_bytes, &SIG_INTEL_MSR) {
            if let Some(h) = unsafe { open_and_load_pawnio(msr_blob) } {
                reader.h_msr = h;
                if let Some(unit_msr) = unsafe { pawn_exec_1(h, b"ioctl_read_msr", &[0x606]) } {
                    let esu = ((unit_msr as u64 >> 8) & 0x1F) as i32;
                    if (4..=24).contains(&esu) {
                        reader.rapl_energy_unit = 0.5f64.powi(esu);
                    }
                }
                if let Some(tj_msr) = unsafe { pawn_exec_1(h, b"ioctl_read_msr", &[0x1A2]) } {
                    let tj = ((tj_msr as u64 >> 16) & 0x7F) as f64;
                    if (75.0..=125.0).contains(&tj) {
                        reader.tj_max_c = tj;
                    }
                }
                if let Some(e0) = unsafe { pawn_exec_1(h, b"ioctl_read_msr", &[0x611]) } {
                    reader.prev_energy_raw = Some((e0 as u32, Instant::now()));
                }
            }
        }

        // 2. Load signed LpcIO.bin into \\.\PawnIO and unlock Nuvoton NCT6798D HWM I/O space (0x295/0x296)
        if let Some(lpc_blob) = extract_signed_pawn_blob(&dll_bytes, &SIG_LPC_IO) {
            if let Some(h) = unsafe { open_and_load_pawnio(lpc_blob) } {
                reader.h_lpc = h;
                reader.has_nct6798d = unsafe { init_nuvoton_nct6798d_lpc(h) };
                if reader.has_nct6798d {
                    reader.poll_nct6798d_voltages();
                }
            }
        }

        reader
    }

    pub fn sample(&mut self) -> DirectCpuAndBoardSample {
        let mut out = DirectCpuAndBoardSample::default();

        // 1. Direct Intel MSR CPU Package Power + Silicon Temp + PROCHOT
        if self.h_msr != INVALID_HANDLE_VALUE && !self.h_msr.is_null() {
            unsafe {
                if let Some(e_raw) = pawn_exec_1(self.h_msr, b"ioctl_read_msr", &[0x611]) {
                    let cur_e = e_raw as u32;
                    let now = Instant::now();
                    if let Some((prev_e, prev_t)) = self.prev_energy_raw {
                        let dt = now.duration_since(prev_t).as_secs_f64();
                        if dt >= 0.12 {
                            let ticks = cur_e.wrapping_sub(prev_e);
                            let watts = (ticks as f64) * self.rapl_energy_unit / dt;
                            if (0.2..=450.0).contains(&watts) {
                                self.last_cpu_watts = Some(watts);
                            }
                            self.prev_energy_raw = Some((cur_e, now));
                        }
                    } else {
                        self.prev_energy_raw = Some((cur_e, now));
                    }
                    out.cpu_power_w = self.last_cpu_watts;
                }

                if let Some(therm) = pawn_exec_1(self.h_msr, b"ioctl_read_msr", &[0x19C]) {
                    let u = therm as u64;
                    if (u & 0x8000_0000) != 0 {
                        let delta = ((u >> 16) & 0x7F) as f64;
                        let temp = (self.tj_max_c - delta).clamp(0.0, 125.0);
                        out.cpu_temp_c = Some(temp);
                        if delta <= 2.0 || (u & 0x01) != 0 {
                            out.cpu_throttling = true;
                        }
                    }
                }
            }
        }

        // 2. Direct Nuvoton NCT6798D Motherboard Voltages (+3.3V, +5V, +12V, CMOS 3V Battery, Vcore)
        if self.has_nct6798d && self.last_volt_poll.elapsed() >= Duration::from_millis(2500) {
            self.poll_nct6798d_voltages();
        }
        out.vcore = self.cached_volts.0;
        out.volt_3v3 = self.cached_volts.1;
        out.volt_5v = self.cached_volts.2;
        out.volt_12v = self.cached_volts.3;
        out.volt_cmos_3v = self.cached_volts.4;

        out
    }

    fn poll_nct6798d_voltages(&mut self) {
        if !self.has_nct6798d || self.h_lpc == INVALID_HANDLE_VALUE || self.h_lpc.is_null() {
            return;
        }
        self.last_volt_poll = Instant::now();
        unsafe {
            let Some(_guard) = IsaBusMutexGuard::acquire(80) else {
                return;
            };
            // Save current HWM bank on 0x295/0x296
            if !pawn_exec_0(self.h_lpc, b"ioctl_pio_outb", &[0x295, 0x4E]) {
                return;
            }
            let Some(orig_bank) = pawn_exec_1(self.h_lpc, b"ioctl_pio_inb", &[0x296]) else {
                return;
            };

            // Select Bank 4 (0x480..0x488)
            let _ = pawn_exec_0(self.h_lpc, b"ioctl_pio_outb", &[0x295, 0x4E]);
            let _ = pawn_exec_0(self.h_lpc, b"ioctl_pio_outb", &[0x296, 4]);

            let read_b4 = |reg: i64| -> Option<u8> {
                if !pawn_exec_0(self.h_lpc, b"ioctl_pio_outb", &[0x295, reg]) {
                    return None;
                }
                pawn_exec_1(self.h_lpc, b"ioctl_pio_inb", &[0x296]).map(|v| (v & 0xFF) as u8)
            };

            let raw_vcore = read_b4(0x80);
            let raw_5v = read_b4(0x81);
            let raw_3v3 = read_b4(0x83);
            let raw_12v = read_b4(0x84);
            let raw_vbat = read_b4(0x88);

            // Restore original bank immediately (< 60 microseconds total hold time)
            let _ = pawn_exec_0(self.h_lpc, b"ioctl_pio_outb", &[0x295, 0x4E]);
            let _ = pawn_exec_0(self.h_lpc, b"ioctl_pio_outb", &[0x296, orig_bank]);

            if let Some(rv) = raw_vcore.filter(|&b| b > 20 && b < 250) {
                self.cached_volts.0 = Some((rv as f64) * 0.008);
            }
            if let Some(r3) = raw_3v3.filter(|&b| b > 100 && b < 250) {
                self.cached_volts.1 = Some((r3 as f64) * 0.016);
            }
            if let Some(r5) = raw_5v.filter(|&b| b > 50 && b < 250) {
                self.cached_volts.2 = Some((r5 as f64) * 0.040);
            }
            if let Some(r12) = raw_12v.filter(|&b| b > 50 && b < 250) {
                self.cached_volts.3 = Some((r12 as f64) * 0.096);
            }
            if let Some(rb) = raw_vbat.filter(|&b| b > 80 && b < 250) {
                self.cached_volts.4 = Some((rb as f64) * 0.016);
            }
        }
    }
}

impl Drop for PawnIoDirectReader {
    fn drop(&mut self) {
        unsafe {
            if self.h_msr != INVALID_HANDLE_VALUE && !self.h_msr.is_null() {
                let _ = CloseHandle(self.h_msr);
            }
            if self.h_lpc != INVALID_HANDLE_VALUE && !self.h_lpc.is_null() {
                let _ = CloseHandle(self.h_lpc);
            }
        }
    }
}

fn extract_signed_pawn_blob<'a>(dll_bytes: &'a [u8], sig16: &[u8; 16]) -> Option<&'a [u8]> {
    if dll_bytes.len() < 64 {
        return None;
    }
    for i in 4..=(dll_bytes.len() - 32) {
        if &dll_bytes[i..i + 16] == sig16 {
            let len = u32::from_le_bytes([
                dll_bytes[i - 4],
                dll_bytes[i - 3],
                dll_bytes[i - 2],
                dll_bytes[i - 1],
            ]) as usize;
            if (512..=131_072).contains(&len) && i + len <= dll_bytes.len() {
                return Some(&dll_bytes[i..i + len]);
            }
        }
    }
    None
}

unsafe fn open_and_load_pawnio(blob: &[u8]) -> Option<HANDLE> {
    let dev = to_wide("\\\\.\\PawnIO");
    let h = CreateFileW(
        dev.as_ptr(),
        GENERIC_READ | GENERIC_WRITE,
        FILE_SHARE_READ | FILE_SHARE_WRITE,
        null(),
        OPEN_EXISTING,
        0,
        null_mut(),
    );
    if h.is_null() || h == INVALID_HANDLE_VALUE {
        return None;
    }
    let mut ret: u32 = 0;
    let ok = DeviceIoControl(
        h,
        IOCTL_PIO_LOAD_BINARY,
        blob.as_ptr() as *const c_void,
        blob.len() as u32,
        null_mut(),
        0,
        &mut ret,
        null_mut(),
    );
    if ok == 0 {
        let _ = CloseHandle(h);
        None
    } else {
        Some(h)
    }
}

unsafe fn pawn_exec_0(h: HANDLE, fn_ascii: &[u8], args: &[i64]) -> bool {
    let mut req = [0u8; 32 + 4 * 8];
    let n = fn_ascii.len().min(31);
    req[..n].copy_from_slice(&fn_ascii[..n]);
    let argc = args.len().min(4);
    for (idx, &v) in args.iter().take(argc).enumerate() {
        req[32 + idx * 8..32 + (idx + 1) * 8].copy_from_slice(&v.to_le_bytes());
    }
    let req_len = (32 + argc * 8) as u32;
    let mut ret: u32 = 0;
    if DeviceIoControl(
        h,
        IOCTL_PIO_EXECUTE_FN,
        req.as_ptr() as *const c_void,
        req_len,
        null_mut(),
        0,
        &mut ret,
        null_mut(),
    ) != 0
    {
        return true;
    }
    let mut dummy = [0u8; 8];
    DeviceIoControl(
        h,
        IOCTL_PIO_EXECUTE_FN,
        req.as_ptr() as *const c_void,
        req_len,
        dummy.as_mut_ptr() as *mut c_void,
        8,
        &mut ret,
        null_mut(),
    ) != 0
}

unsafe fn pawn_exec_1(h: HANDLE, fn_ascii: &[u8], args: &[i64]) -> Option<i64> {
    let mut req = [0u8; 32 + 4 * 8];
    let n = fn_ascii.len().min(31);
    req[..n].copy_from_slice(&fn_ascii[..n]);
    let argc = args.len().min(4);
    for (idx, &v) in args.iter().take(argc).enumerate() {
        req[32 + idx * 8..32 + (idx + 1) * 8].copy_from_slice(&v.to_le_bytes());
    }
    let req_len = (32 + argc * 8) as u32;
    let mut resp = [0u8; 8];
    let mut ret: u32 = 0;
    if DeviceIoControl(
        h,
        IOCTL_PIO_EXECUTE_FN,
        req.as_ptr() as *const c_void,
        req_len,
        resp.as_mut_ptr() as *mut c_void,
        8,
        &mut ret,
        null_mut(),
    ) == 0
    {
        None
    } else {
        Some(i64::from_le_bytes(resp))
    }
}

unsafe fn init_nuvoton_nct6798d_lpc(h: HANDLE) -> bool {
    let Some(_guard) = IsaBusMutexGuard::acquire(250) else {
        return false;
    };
    let _ = pawn_exec_0(h, b"ioctl_select_slot", &[0]);
    // Enter Nuvoton Super I/O configuration mode (0x87, 0x87 to port 0x2E)
    let _ = pawn_exec_0(h, b"ioctl_pio_outb", &[0x2E, 0x87]);
    let _ = pawn_exec_0(h, b"ioctl_pio_outb", &[0x2E, 0x87]);

    let chip_id = pawn_exec_1(h, b"ioctl_superio_inw", &[0x20]).unwrap_or(0) as u16;
    // NCT6798D has ChipID 0xD428..0xD42F (0xD42B on ASUS B760M-AYW WIFI D4 II)
    let is_nct6798 = (chip_id & 0xFFF0) == 0xD420;
    if is_nct6798 {
        // Clear ASUS BIOS HWM I/O Space Lock (Global Reg 0x28 bit 4 = 0)
        if let Some(r28) = pawn_exec_1(h, b"ioctl_superio_inb", &[0x28]) {
            let _ = pawn_exec_0(h, b"ioctl_superio_outb", &[0x28, r28 & !0x10]);
        }
        let _ = pawn_exec_0(h, b"ioctl_find_bars", &[]);
    }

    // Exit Super I/O configuration mode
    let _ = pawn_exec_0(h, b"ioctl_pio_outb", &[0x2E, 0xAA]);
    if !is_nct6798 {
        return false;
    }

    // Confirm runtime HWM port 0x295 responds inside PawnIO BAR whitelist
    pawn_exec_1(h, b"ioctl_pio_inb", &[0x295]).is_some()
}

struct IsaBusMutexGuard(HANDLE);

impl IsaBusMutexGuard {
    unsafe fn acquire(timeout_ms: u32) -> Option<Self> {
        let name = to_wide("Global\\Access_ISABUS.HTP.Method");
        let mut h = OpenMutexW(SYNCHRONIZE, 0, name.as_ptr());
        if h.is_null() {
            h = CreateMutexW(null(), 0, name.as_ptr());
        }
        if h.is_null() {
            return None;
        }
        let r = WaitForSingleObject(h, timeout_ms);
        // WAIT_OBJECT_0 (0) or WAIT_ABANDONED (0x80)
        if r == 0 || r == 0x80 {
            Some(Self(h))
        } else {
            let _ = CloseHandle(h);
            None
        }
    }
}

impl Drop for IsaBusMutexGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = ReleaseMutex(self.0);
            let _ = CloseHandle(self.0);
        }
    }
}

// =============================================================================
// 3. DIRECT KERNEL ETW REAL-TIME 3D FPS & 1% LOW COLLECTOR (100% IN-RAM)
// =============================================================================

const WNODE_FLAG_TRACED_GUID: u32 = 0x0002_0000;
const EVENT_TRACE_REAL_TIME_MODE: u32 = 0x0000_0100;
const EVENT_TRACE_INDEPENDENT_SESSION_MODE: u32 = 0x0800_0000;
const PROCESS_TRACE_MODE_REAL_TIME: u32 = 0x0000_0100;
const PROCESS_TRACE_MODE_EVENT_RECORD: u32 = 0x1000_0000;
const EVENT_CONTROL_CODE_ENABLE_PROVIDER: u32 = 1;
const EVENT_TRACE_CONTROL_STOP: u32 = 1;

// Microsoft-Windows-DXGI {CA11C036-0102-4A2D-A6AD-F03CFED5D3C9}
const GUID_DXGI_PROVIDER: GUID = GUID {
    Data1: 0xCA11_C036,
    Data2: 0x0102,
    Data3: 0x4A2D,
    Data4: [0xA6, 0xAD, 0xF0, 0x3C, 0xFE, 0xD5, 0xD3, 0xC9],
};

// Microsoft-Windows-D3D9 {783ACA0A-790E-4D7F-8451-AA850511C6B9}
const GUID_D3D9_PROVIDER: GUID = GUID {
    Data1: 0x783A_CA0A,
    Data2: 0x790E,
    Data3: 0x4D7F,
    Data4: [0x84, 0x51, 0xAA, 0x85, 0x05, 0x11, 0xC6, 0xB9],
};

#[repr(C)]
struct EventDescriptor {
    id: u16,
    version: u8,
    channel: u8,
    level: u8,
    opcode: u8,
    task: u16,
    keyword: u64,
}

#[repr(C)]
struct EventHeader {
    size: u16,
    header_type: u16,
    flags: u16,
    event_property: u16,
    thread_id: u32,
    process_id: u32,
    time_stamp: i64,
    provider_id: GUID,
    event_descriptor: EventDescriptor,
     processor_time: u64,
    activity_id: GUID,
}

#[repr(C)]
struct BufferContext {
    processor_info: u16,
    logger_id: u16,
}

#[repr(C)]
struct EventRecord {
    event_header: EventHeader,
    buffer_context: BufferContext,
    extended_data_count: u16,
    user_data_length: u16,
    extended_data: *const c_void,
    user_data: *const u8,
    user_context: *mut c_void,
}

type EventRecordCallback = unsafe extern "system" fn(*mut EventRecord);

#[repr(C)]
struct EventTraceLogfileW {
    log_file_name: *const u16,
    logger_name: *const u16,
    current_time: i64,
    buffers_read: u32,
    process_trace_mode: u32,
    current_event: [u64; 11],   // sizeof(EVENT_TRACE) = 88 bytes
    logfile_header: [u64; 35],  // sizeof(TRACE_LOGFILE_HEADER) on x64 = 280 bytes
    buffer_callback: *const c_void,
    buffer_size: u32,
    filled: u32,
    events_lost: u32,
    _pad_cb: u32,
    event_record_callback: Option<EventRecordCallback>,
    is_kernel_trace: u32,
    _pad_ctx: u32,
    context: *mut c_void,
}

const _: [(); 448] = [(); std::mem::size_of::<EventTraceLogfileW>()];

#[link(name = "advapi32")]
extern "system" {
    fn StartTraceW(TraceHandle: *mut u64, InstanceName: *const u16, Properties: *mut u8) -> u32;
    fn ControlTraceW(
        TraceHandle: u64,
        InstanceName: *const u16,
        Properties: *mut u8,
        ControlCode: u32,
    ) -> u32;
    fn EnableTraceEx2(
        TraceHandle: u64,
        ProviderId: *const GUID,
        ControlCode: u32,
        Level: u8,
        MatchAnyKeyword: u64,
        MatchAllKeyword: u64,
        Timeout: u32,
        EnableParameters: *const c_void,
    ) -> u32;
    fn OpenTraceW(Logfile: *mut EventTraceLogfileW) -> u64;
    fn ProcessTrace(
        HandleArray: *const u64,
        HandleCount: u32,
        StartTime: *const FILETIME,
        EndTime: *const FILETIME,
    ) -> u32;
    fn CloseTrace(TraceHandle: u64) -> u32;
}

#[derive(Clone)]
struct PidMeta {
    clean_tag: String,
    is_dwm: bool,
    excluded: bool,
}

struct SwapPresentTrack {
    pid: u32,
    clean_tag: String,
    is_dwm: bool,
    qpc_stamps: VecDeque<i64>,
    last_seen: Instant,
}

struct EtwShared {
    qpc_freq: f64,
    pid_meta: HashMap<u32, PidMeta>,
    tracks: HashMap<(u32, u64), SwapPresentTrack>,
}

static ETW_STATE: OnceLock<Arc<Mutex<EtwShared>>> = OnceLock::new();

#[derive(Debug, Clone, Default)]
pub struct EtwPresentTelemetry {
    pub game_fps_avg: Option<f64>,
    pub game_1pct_low_10s: Option<f64>,
    pub game_frametime_ms: Option<f64>,
    pub game_app_tag: Option<String>,
    pub dwm_1pct_low_10s: Option<f64>,
    pub dwm_frametime_ms: Option<f64>,
}

/// Standard MSI Afterburner / RTSS / Hardware Unboxed "1% Low FPS" over a rolling 10-second window:
/// takes the slowest 1% of rendered frames by frame count (e.g. 13 frames out of 1,300 at 130 FPS)
/// and computes their true average framerate (`k * 1000.0 / sum_slowest_k_ms`).
fn compute_frame_count_1pct_low(intervals_ms: &mut [f64], max_fps: f64) -> Option<f64> {
    if intervals_ms.len() < 20 {
        return None;
    }
    intervals_ms.sort_by(|a, b| b.partial_cmp(a).unwrap_or(std::cmp::Ordering::Equal));
    let k = (((intervals_ms.len() as f64) * 0.01).round() as usize)
        .max(1)
        .min(intervals_ms.len());
    let sum_slow_ms: f64 = intervals_ms[..k].iter().copied().sum();
    if sum_slow_ms > 0.4 {
        let low_fps = ((k as f64) * 1000.0) / sum_slow_ms;
        Some(low_fps.clamp(1.0, max_fps.max(1.0)))
    } else {
        None
    }
}

struct TrackCopy {
    pid: u32,
    clean_tag: String,
    is_dwm: bool,
    age: Duration,
    stamps: Vec<i64>,
}

pub fn query_kernel_etw_fps() -> EtwPresentTelemetry {
    let mut out = EtwPresentTelemetry::default();
    let state = ETW_STATE.get_or_init(start_etw_background_collector);

    // Hold lock ONLY for ~1-2 microseconds to copy raw QPC i64 slices so ETW callback never blocks or drops events!
    let (freq, copies) = {
        let Ok(mut guard) = state.lock() else {
            return out;
        };
        let f = guard.qpc_freq;
        if f <= 1000.0 {
            return out;
        }

        guard.tracks.retain(|_, tr| {
            let max_idle = if tr.is_dwm {
                Duration::from_secs(30)
            } else {
                Duration::from_millis(2200)
            };
            tr.last_seen.elapsed() <= max_idle
        });
        if guard.pid_meta.len() > 512 {
            let active_pids: std::collections::HashSet<u32> =
                guard.tracks.values().map(|t| t.pid).collect();
            guard.pid_meta.retain(|pid, m| m.excluded || active_pids.contains(pid));
        }

        let mut vec_copies = Vec::with_capacity(guard.tracks.len());
        for tr in guard.tracks.values() {
            if tr.qpc_stamps.len() >= 8 {
                vec_copies.push(TrackCopy {
                    pid: tr.pid,
                    clean_tag: tr.clean_tag.clone(),
                    is_dwm: tr.is_dwm,
                    age: tr.last_seen.elapsed(),
                    stamps: tr.qpc_stamps.iter().copied().collect(),
                });
            }
        }
        (f, vec_copies)
    };

    let mut now_qpc: i64 = 0;
    unsafe {
        let _ = QueryPerformanceCounter(&mut now_qpc);
    }

    let mut fg_pid: u32 = 0;
    unsafe {
        let fg_hwnd = GetForegroundWindow();
        if !fg_hwnd.is_null() {
            let _ = GetWindowThreadProcessId(fg_hwnd, &mut fg_pid);
        }
    }

    let window_10s_ticks = (freq * 10.0) as i64;
    let cutoff_10s_now = if now_qpc > window_10s_ticks {
        now_qpc - window_10s_ticks
    } else {
        0
    };

    // (is_fg, frames_in_1s, inv_age, fps_avg, fps_1pct_low_10s, frametime_ms, clean_tag)
    let mut best_game: Option<(bool, usize, Duration, f64, Option<f64>, f64, String)> = None;

    for tr in &copies {
        if tr.is_dwm {
            // Windows 11 Desktop Window Manager (dwm.exe) real 10-second composition smoothness
            let mut dwm_intervals_10s: Vec<f64> = Vec::with_capacity(tr.stamps.len());
            let mut prev_opt: Option<i64> = None;
            for &ts in &tr.stamps {
                if ts >= cutoff_10s_now {
                    if let Some(p) = prev_opt {
                        let dt_ms = ((ts - p) as f64) * 1000.0 / freq;
                        if (1.8..=36.0).contains(&dt_ms) {
                            dwm_intervals_10s.push(dt_ms);
                        }
                    }
                }
                prev_opt = Some(ts);
            }

            if dwm_intervals_10s.len() >= 45 {
                let tail_n = dwm_intervals_10s.len().min(32);
                let tail_slice = &dwm_intervals_10s[dwm_intervals_10s.len() - tail_n..];
                let recent_ms = tail_slice.iter().copied().sum::<f64>() / (tail_n as f64);
                let recent_fps = (1000.0 / recent_ms.max(1.5)).clamp(1.0, 1000.0);
                if let Some(low1) = compute_frame_count_1pct_low(&mut dwm_intervals_10s, recent_fps) {
                    out.dwm_1pct_low_10s = Some(low1);
                    out.dwm_frametime_ms = Some(recent_ms);
                }
            }
            continue;
        }

        if tr.age > Duration::from_millis(1800) {
            continue;
        }

        let Some(&newest) = tr.stamps.last() else {
            continue;
        };
        let cutoff_1s = newest - (freq * 1.05) as i64;
        let eff_cutoff_10s = newest - window_10s_ticks;

        let mut intervals_10s: Vec<f64> = Vec::with_capacity(tr.stamps.len());
        let mut prev_opt: Option<i64> = None;
        let mut first_in_1s: Option<i64> = None;
        let mut frames_in_1s: usize = 0;

        for &ts in &tr.stamps {
            if ts >= eff_cutoff_10s {
                if let Some(p) = prev_opt {
                    let dt_ms = ((ts - p) as f64) * 1000.0 / freq;
                    if (0.25..=1000.0).contains(&dt_ms) {
                        intervals_10s.push(dt_ms);
                    }
                }
            }
            if ts >= cutoff_1s {
                if first_in_1s.is_none() {
                    first_in_1s = Some(ts);
                } else {
                    frames_in_1s += 1;
                }
            }
            prev_opt = Some(ts);
        }

        let Some(first_ts) = first_in_1s else {
            continue;
        };
        let span_sec = ((newest - first_ts) as f64) / freq;
        if span_sec < 0.15 || frames_in_1s < 4 {
            continue;
        }

        let fps_avg = (frames_in_1s as f64) / span_sec;
        if !(2.0..=1200.0).contains(&fps_avg) {
            continue;
        }

        let frametime_ms = 1000.0 / fps_avg;
        let fps_1pct_low_10s = compute_frame_count_1pct_low(&mut intervals_10s, fps_avg);

        let is_fg = tr.pid == fg_pid && fg_pid != 0;
        let take = match best_game.as_ref() {
            None => true,
            Some((best_fg, best_cnt, best_age, _, _, _, _)) => {
                if is_fg != *best_fg {
                    is_fg
                } else if (frames_in_1s > *best_cnt + 4) || (*best_cnt > frames_in_1s + 4) {
                    // If the same PID owns multiple swapchains (e.g. main 3D swapchain vs slow UI/overlay swapchain),
                    // always pick the primary high-throughput 3D swapchain!
                    frames_in_1s > *best_cnt
                } else {
                    tr.age < *best_age
                }
            }
        };
        if take {
            best_game = Some((
                is_fg,
                frames_in_1s,
                tr.age,
                fps_avg,
                fps_1pct_low_10s,
                frametime_ms,
                tr.clean_tag.clone(),
            ));
        }
    }

    if let Some((_, _, _, g_fps, g_low1, g_ft, g_tag)) = best_game {
        out.game_fps_avg = Some(g_fps);
        out.game_1pct_low_10s = g_low1;
        out.game_frametime_ms = Some(g_ft);
        out.game_app_tag = Some(g_tag);
    }

    out
}

fn start_etw_background_collector() -> Arc<Mutex<EtwShared>> {
    let mut freq_i64: i64 = 10_000_000;
    unsafe {
        let _ = QueryPerformanceFrequency(&mut freq_i64);
    }
    let shared = Arc::new(Mutex::new(EtwShared {
        qpc_freq: (freq_i64.max(1000)) as f64,
        pid_meta: HashMap::new(),
        tracks: HashMap::new(),
    }));

    thread::spawn(move || unsafe {
        run_etw_realtime_session();
    });

    shared
}

unsafe fn run_etw_realtime_session() {
    let sess_name = to_wide("ThermalrightOledFpsTrace");
    // EVENT_TRACE_PROPERTIES is 120 bytes on 64-bit Windows + space for wide session name
    const PROPS_HDR_SZ: usize = 120;
    let total_sz = PROPS_HDR_SZ + 256;
    let mut props = vec![0u8; total_sz];

    let init_props = |buf: &mut [u8]| {
        buf.fill(0);
        // Wnode.BufferSize (offset 0)
        buf[0..4].copy_from_slice(&(total_sz as u32).to_le_bytes());
        // Wnode.ClientContext = 1 (QPC high-res timestamps, offset 40)
        buf[40..44].copy_from_slice(&1u32.to_le_bytes());
        // Wnode.Flags = WNODE_FLAG_TRACED_GUID (offset 44)
        buf[44..48].copy_from_slice(&WNODE_FLAG_TRACED_GUID.to_le_bytes());
        // BufferSize = 256 KB (offset 48), MinBuffers = 16 (52), MaxBuffers = 48 (56) -> prevents freeBufs=0 across 16 CPU threads!
        buf[48..52].copy_from_slice(&256u32.to_le_bytes());
        buf[52..56].copy_from_slice(&16u32.to_le_bytes());
        buf[56..60].copy_from_slice(&48u32.to_le_bytes());
        // LogFileMode = EVENT_TRACE_REAL_TIME_MODE | EVENT_TRACE_INDEPENDENT_SESSION_MODE -> 100% RAM, 0 disk writes!
        buf[64..68].copy_from_slice(&(EVENT_TRACE_REAL_TIME_MODE | EVENT_TRACE_INDEPENDENT_SESSION_MODE).to_le_bytes());
        // FlushTimer = 1s (offset 68)
        buf[68..72].copy_from_slice(&1u32.to_le_bytes());
        // LoggerNameOffset = 120 (offset 116)
        buf[116..120].copy_from_slice(&(PROPS_HDR_SZ as u32).to_le_bytes());
    };

    // Clean up any leftover session from a prior run
    init_props(&mut props);
    let _ = ControlTraceW(0, sess_name.as_ptr(), props.as_mut_ptr(), EVENT_TRACE_CONTROL_STOP);

    init_props(&mut props);
    let mut h_session: u64 = 0;
    if StartTraceW(&mut h_session, sess_name.as_ptr(), props.as_mut_ptr()) != 0 || h_session == 0 {
        return;
    }

    // Enable DXGI Present & D3D9 Present providers
    let _ = EnableTraceEx2(
        h_session,
        &GUID_DXGI_PROVIDER,
        EVENT_CONTROL_CODE_ENABLE_PROVIDER,
        4,
        0,
        0,
        0,
        null(),
    );
    let _ = EnableTraceEx2(
        h_session,
        &GUID_D3D9_PROVIDER,
        EVENT_CONTROL_CODE_ENABLE_PROVIDER,
        4,
        0,
        0,
        0,
        null(),
    );

    let mut logfile: EventTraceLogfileW = std::mem::zeroed();
    logfile.logger_name = sess_name.as_ptr();
    logfile.process_trace_mode = PROCESS_TRACE_MODE_REAL_TIME | PROCESS_TRACE_MODE_EVENT_RECORD;
    logfile.event_record_callback = Some(on_etw_event_record);

    let h_trace = OpenTraceW(&mut logfile);
    const INVALID_PROCESSTRACE_HANDLE: u64 = u64::MAX;
    if h_trace != INVALID_PROCESSTRACE_HANDLE && h_trace != 0 {
        let _ = ProcessTrace(&h_trace, 1, null(), null());
        let _ = CloseTrace(h_trace);
    }

    init_props(&mut props);
    let _ = ControlTraceW(h_session, sess_name.as_ptr(), props.as_mut_ptr(), EVENT_TRACE_CONTROL_STOP);
}

unsafe extern "system" fn on_etw_event_record(rec: *mut EventRecord) {
    if rec.is_null() {
        return;
    }
    let r = &*rec;
    let id = r.event_header.event_descriptor.id;
    let p_d1 = r.event_header.provider_id.Data1;

    // DXGI Present::Start = Event 42; D3D9 Present::Start = Event 1
    let is_dxgi_present = p_d1 == GUID_DXGI_PROVIDER.Data1 && id == 42;
    let is_d3d9_present = p_d1 == GUID_D3D9_PROVIDER.Data1 && id == 1;
    if !is_dxgi_present && !is_d3d9_present {
        return;
    }

    // In DXGI Present::Start (x64): [pIDXGISwapChain: 8 bytes][Flags: u32 (4 bytes)]
    // Ignore DXGI_PRESENT_TEST (0x01) which only polls window occlusion without presenting a frame!
    let mut swap_ptr: u64 = 0;
    if is_dxgi_present && r.user_data_length >= 12 && !r.user_data.is_null() {
        swap_ptr = u64::from_le_bytes([
            *r.user_data,
            *r.user_data.add(1),
            *r.user_data.add(2),
            *r.user_data.add(3),
            *r.user_data.add(4),
            *r.user_data.add(5),
            *r.user_data.add(6),
            *r.user_data.add(7),
        ]);
        let flags = u32::from_le_bytes([
            *r.user_data.add(8),
            *r.user_data.add(9),
            *r.user_data.add(10),
            *r.user_data.add(11),
        ]);
        if (flags & 0x01) != 0 {
            return;
        }
    }

    let pid = r.event_header.process_id;
    if pid <= 4 || pid == std::process::id() {
        return;
    }

    let Some(state) = ETW_STATE.get() else {
        return;
    };
    // Never use try_lock() here (dropping even 2 Present events creates a fake 25-35ms stutter spike!)
    let Ok(mut guard) = state.lock() else {
        return;
    };

    let ts = r.event_header.time_stamp;
    let qpc_freq = guard.qpc_freq;

    let meta = guard
        .pid_meta
        .entry(pid)
        .or_insert_with(|| {
            let exe_upper = resolve_pid_filename_upper(pid);
            let is_dwm = exe_upper == "DWM.EXE";
            let excluded = exe_upper.is_empty() || (!is_dwm && is_non_game_desktop_process(&exe_upper));
            let clean_tag = exe_upper
                .strip_suffix(".EXE")
                .unwrap_or(&exe_upper)
                .replace("-WIN64-SHIPPING", "")
                .replace("_WIN64", "")
                .to_string();
            PidMeta {
                clean_tag,
                is_dwm,
                excluded,
            }
        })
        .clone();

    if meta.excluded {
        return;
    }

    let track_key = (pid, if meta.is_dwm { 0 } else { swap_ptr });
    let entry = guard.tracks.entry(track_key).or_insert_with(|| SwapPresentTrack {
        pid,
        clean_tag: meta.clean_tag,
        is_dwm: meta.is_dwm,
        qpc_stamps: VecDeque::with_capacity(if meta.is_dwm { 2560 } else { 4096 }),
        last_seen: Instant::now(),
    });

    entry.last_seen = Instant::now();

    let min_gap = if entry.is_dwm {
        (qpc_freq * 0.0018) as i64
    } else {
        (qpc_freq * 0.00010) as i64
    };

    // Insert `ts` in true chronological QPC order!
    // Windows ETW maintains separate per-CPU buffers across all 16 threads of the i5-14400F;
    // when a game's render thread hops between P-cores, buffers from two cores can flush out of order!
    let mut pos = entry.qpc_stamps.len();
    while pos > 0 && entry.qpc_stamps[pos - 1] > ts {
        pos -= 1;
    }
    if pos > 0 && (ts - entry.qpc_stamps[pos - 1]) < min_gap {
        return;
    }
    if pos < entry.qpc_stamps.len() && (entry.qpc_stamps[pos] - ts) < min_gap {
        return;
    }
    entry.qpc_stamps.insert(pos, ts);

    // Maintain a rolling ~10.8s window relative to the newest timestamp in RAM (capped at 4096 = 32 KB max)
    let newest_ts = *entry.qpc_stamps.back().unwrap_or(&ts);
    let keep_ticks = (qpc_freq * 10.8) as i64;
    while entry
        .qpc_stamps
        .front()
        .map_or(false, |&old| (newest_ts - old) > keep_ticks)
    {
        entry.qpc_stamps.pop_front();
    }
    if entry.qpc_stamps.len() >= 4096 {
        entry.qpc_stamps.pop_front();
    }
}

unsafe fn resolve_pid_filename_upper(pid: u32) -> String {
    let h = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
    if h.is_null() {
        return String::new();
    }
    let mut buf = [0u16; 512];
    let mut sz = buf.len() as u32;
    let ok = QueryFullProcessImageNameW(h, 0, buf.as_mut_ptr(), &mut sz);
    let _ = CloseHandle(h);
    if ok == 0 || sz == 0 {
        return String::new();
    }
    let full = String::from_utf16_lossy(&buf[..sz as usize]);
    full.rsplit(['\\', '/'])
        .next()
        .unwrap_or(&full)
        .to_ascii_uppercase()
}
