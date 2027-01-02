#![allow(dead_code)]
use crate::direct_hw::{
    clean_cpu_display_name, clean_gpu_display_name, query_kernel_etw_fps,
    query_live_internet_ping_ms, query_physical_disk_volume_letters, query_smbios_ram_spec,
    query_windows_cpu_live_mhz, AmdAdlDirectReader, DxgiUniversalGpuReader, NvidiaDirectReader,
    PawnIoDirectReader,
};
use crate::win32::*;
use std::collections::HashMap;
use std::ffi::c_void;
use std::ptr::{null, null_mut};
use std::time::{Duration, Instant};

const HWINFO_SIG_LE: u32 = 0x5369_5748; // 'HWiS'
const MAHM_SIG_1: u32 = 0x4D41_484D; // 'MAHM'
const MAHM_SIG_2: u32 = 0x4D48_414D; // 'MHAM'
const RTSS_SIG_1: u32 = 0x5254_5353; // 'RTSS' MSVC multi-char constant (0x52545353)
const RTSS_SIG_2: u32 = 0x5353_5452; // 'RTSS' byte-order fallback

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum AlertLevel {
    #[default]
    Ok,
    Warning,
    Critical,
}

#[derive(Debug, Clone)]
pub struct DriveTempReading {
    pub drive_idx: u8,
    pub model: String,
    pub is_nvme: bool,
    pub is_ssd: bool,
    pub temp_c: Option<i16>,
    pub warn_c: i16,
    pub crit_c: i16,
    pub read_bps: f64,
    pub write_bps: f64,
}

#[derive(Debug, Clone)]
pub struct RawReading {
    pub sensor_name: String,
    pub label: String,
    pub unit: String,
    pub value: f64,
    pub reading_type: u32,
}

#[derive(Debug, Clone, Default)]
pub struct TelemetrySnapshot {
    pub hwinfo_connected: bool,
    pub source_label: String,
    pub sensor_count: usize,

    // 1. CPU
    pub cpu_vendor: String,
    pub cpu_name: String,
    pub cpu_temp_c: Option<f64>,
    pub cpu_usage_pct: Option<f64>,
    pub cpu_clock_mhz: Option<f64>,
    pub cpu_power_w: Option<f64>,
    pub cpu_vcore: Option<f64>,
    pub cpu_throttling: bool,

    // 2. GPU
    pub gpu_vendor: String,
    pub gpu_name: String,
    pub gpu_temp_c: Option<f64>,
    pub gpu_mem_temp_c: Option<f64>,
    pub gpu_hotspot_c: Option<f64>,
    pub gpu_usage_pct: Option<f64>,
    pub gpu_clock_mhz: Option<f64>,
    pub gpu_power_w: Option<f64>,
    pub gpu_vram_mb: Option<f64>,
    pub gpu_vram_total_mb: Option<f64>,
    pub gpu_throttling: bool,

    // 3. Real-Time Network (Bytes/sec + Live Internet Ping ms)
    pub net_in_bps: f64,
    pub net_out_bps: f64,
    pub net_ping_ms: Option<f64>,

    // 4. RAM
    pub ram_spec: String,
    pub ram_usage_pct: Option<f64>,
    pub ram_used_gb: Option<f64>,
    pub ram_total_gb: Option<f64>,

    // 5. Storage Drives (Temperatures + Real-Time Read/Write Bytes/sec)
    pub drive_temps: Vec<DriveTempReading>,
    pub disk_max_temp_c: Option<f64>,
    pub disk_read_bps: f64,
    pub disk_write_bps: f64,

    // 6. Main Screen FPS / Refresh Rate + Resolution + 10-Second Rolling 1% Low & Frametime (ms)
    pub fps_3d: Option<f64>,
    pub fps_1pct_low: Option<f64>,
    pub frametime_ms: Option<f64>,
    pub fps_1pct_is_dwm: bool,
    pub fps_3d_app: Option<String>,
    pub main_display_hz: Option<u32>,
    pub main_display_res: Option<(u32, u32)>,
    pub main_display_tag: String,

    // 7. Fan Power Percentages (%) & RPMs
    pub cpu_fan_pct: Option<f64>,
    pub chassis_fan_pct: Option<f64>,
    pub gpu_fan_pct: Option<f64>,
    pub cpu_fan_rpm: Option<f64>,
    pub chassis_fan_rpm: Option<f64>,
    pub gpu_fan_rpm: Option<f64>,
    pub pump_rpm: Option<f64>,

    // 8. Motherboard Health & Voltages (+3.3V, +5V, +12V, 3V CMOS Battery)
    pub mobo_temp_c: Option<f64>,
    pub liquid_or_drive_temp_c: Option<f64>,
    pub liquid_is_coolant: bool,
    pub volt_3v3: Option<f64>,
    pub volt_5v: Option<f64>,
    pub volt_12v: Option<f64>,
    pub volt_cmos_3v: Option<f64>,

    // Evaluated System State / Alert Box
    pub alert_level: AlertLevel,
    pub status_code: String,
    pub status_detail: String,

    pub raw_readings: Vec<RawReading>,
}

pub fn format_rate_dynamic(bytes_per_sec: f64) -> String {
    let kb = (bytes_per_sec / 1024.0).max(0.0);
    if kb >= 1024.0 {
        let mb = kb / 1024.0;
        if mb >= 100.0 {
            format!("{:.0} MB/s", mb)
        } else {
            format!("{:.1} MB/s", mb)
        }
    } else if kb >= 10.0 {
        format!("{:.0} KB/s", kb)
    } else if kb >= 0.1 {
        format!("{:.1} KB/s", kb)
    } else {
        "0 KB/s".to_string()
    }
}

pub struct HwInfoReader {
    prev_idle: u64,
    prev_kernel: u64,
    prev_user: u64,
    cpu_vendor: String,
    cpu_brand: String,
    ram_spec: String,

    // Network rate state (per unique 6-byte physical MAC -> (last_in_u32, last_out_u32))
    prev_net_macs: HashMap<[u8; 6], (u32, u32)>,
    prev_net_instant: Option<Instant>,
    last_net_in_bps: f64,
    last_net_out_bps: f64,

    // Disk throughput & cached temperatures / per-drive metadata
    prev_disk_read_bytes: Option<u64>,
    prev_disk_write_bytes: Option<u64>,
    prev_per_drive_io: HashMap<u8, (u64, u64)>,
    per_drive_rates: HashMap<u8, (f64, f64)>,
    drive_letters: HashMap<u8, String>,
    drive_models: HashMap<u8, (String, bool, bool)>,
    drive_temp_map: HashMap<u8, (Option<i16>, i16, i16)>,
    prev_disk_instant: Option<Instant>,
    last_disk_read_bps: f64,
    last_disk_write_bps: f64,
    cached_drive_temps: Vec<DriveTempReading>,
    last_drive_temp_poll: Instant,

    // Cached primary display Hz + Resolution + 10-second RTSS OpenGL fallback history
    cached_display_info: (Option<u32>, Option<(u32, u32)>, String),
    last_hz_poll: Instant,
    rtss_fps_history_10s: std::collections::VecDeque<(Instant, String, f64)>,

    // Direct Silicon & Kernel Readers (Universal DXGI + NVIDIA NVML/NvAPI + AMD ADL + PawnIO + Kernel ETW)
    dxgi_gpu: DxgiUniversalGpuReader,
    nvidia_direct: NvidiaDirectReader,
    amd_direct: AmdAdlDirectReader,
    pawnio_direct: PawnIoDirectReader,
}

impl HwInfoReader {
    pub fn new() -> Self {
        let now = Instant::now();
        // Prime kernel ETW DXGI/D3D9 background FPS collector & live Internet Ping probe immediately
        let _ = query_kernel_etw_fps();
        let _ = query_live_internet_ping_ms();
        let (cpu_vendor, cpu_brand) = read_cpu_brand_and_vendor();
        let mut r = Self {
            prev_idle: 0,
            prev_kernel: 0,
            prev_user: 0,
            cpu_vendor,
            cpu_brand,
            ram_spec: query_smbios_ram_spec(),
            prev_net_macs: HashMap::new(),
            prev_net_instant: None,
            last_net_in_bps: 0.0,
            last_net_out_bps: 0.0,
            prev_disk_read_bytes: None,
            prev_disk_write_bytes: None,
            prev_per_drive_io: HashMap::new(),
            per_drive_rates: HashMap::new(),
            drive_letters: query_physical_disk_volume_letters(),
            drive_models: HashMap::new(),
            drive_temp_map: HashMap::new(),
            prev_disk_instant: None,
            last_disk_read_bps: 0.0,
            last_disk_write_bps: 0.0,
            cached_drive_temps: Vec::new(),
            last_drive_temp_poll: now - Duration::from_secs(10),
            cached_display_info: query_primary_display_info(),
            last_hz_poll: now,
            rtss_fps_history_10s: std::collections::VecDeque::with_capacity(64),
            dxgi_gpu: DxgiUniversalGpuReader::new(),
            nvidia_direct: NvidiaDirectReader::new(),
            amd_direct: AmdAdlDirectReader::new(),
            pawnio_direct: PawnIoDirectReader::new(),
        };
        let _ = r.sample_windows_cpu();
        r.sample_network_rates();
        r.sample_disk_io_and_temps();
        r
    }

    pub fn read(&mut self, collect_raw: bool) -> TelemetrySnapshot {
        let init_gpu_name = if !self.dxgi_gpu.gpu_name.is_empty() {
            self.dxgi_gpu.gpu_name.clone()
        } else {
            "GPU".to_string()
        };
        let init_gpu_vendor = if !self.dxgi_gpu.vendor.is_empty() {
            self.dxgi_gpu.vendor.clone()
        } else {
            "GPU".to_string()
        };
        let mut snap = TelemetrySnapshot {
            cpu_vendor: self.cpu_vendor.clone(),
            cpu_name: self.cpu_brand.clone(),
            gpu_vendor: init_gpu_vendor,
            gpu_name: init_gpu_name,
            gpu_vram_total_mb: self.dxgi_gpu.vram_total_mb,
            ram_spec: self.ram_spec.clone(),
            status_code: "OK".to_string(),
            status_detail: "SISTEMA NOMINAL".to_string(),
            ..Default::default()
        };

        // 1. OS baseline CPU, live CPU MHz, RAM, Network IN/OUT, Disk R/W & Temperatures, and Display Hz/Resolution
        self.populate_os_cpu_and_ram(&mut snap);
        if let Some(win_mhz) = query_windows_cpu_live_mhz() {
            snap.cpu_clock_mhz = Some(win_mhz);
        }
        if let Some(dxgi_vram_used) = self.dxgi_gpu.query_vram_used_mb() {
            snap.gpu_vram_mb = Some(dxgi_vram_used);
        }
        self.sample_network_rates();
        snap.net_in_bps = self.last_net_in_bps;
        snap.net_out_bps = self.last_net_out_bps;
        snap.net_ping_ms = query_live_internet_ping_ms();

        self.sample_disk_io_and_temps();
        snap.disk_read_bps = self.last_disk_read_bps;
        snap.disk_write_bps = self.last_disk_write_bps;
        snap.drive_temps = self.cached_drive_temps.clone();
        if let Some(max_t) = snap.drive_temps.iter().filter_map(|d| d.temp_c).max() {
            snap.disk_max_temp_c = Some(max_t as f64);
            snap.liquid_or_drive_temp_c = Some(max_t as f64);
        }

        if self.last_hz_poll.elapsed() >= Duration::from_secs(5) {
            self.cached_display_info = query_primary_display_info();
            self.last_hz_poll = Instant::now();
        }
        snap.main_display_hz = self.cached_display_info.0;
        snap.main_display_res = self.cached_display_info.1;
        snap.main_display_tag = self.cached_display_info.2.clone();

        // 2. Direct Hardware & Kernel Layer (NVIDIA NVML/NvAPI + AMD ADL + PawnIO + Kernel ETW FPS)
        let mut direct_ok = !self.dxgi_gpu.gpu_name.is_empty();
        if let Some(nv) = self.nvidia_direct.sample() {
            direct_ok = true;
            if !nv.name.is_empty() {
                snap.gpu_name = clean_gpu_display_name(&nv.name);
            }
            snap.gpu_vendor = "NVIDIA".to_string();
            snap.gpu_temp_c = nv.core_temp_c;
            snap.gpu_mem_temp_c = nv.mem_temp_c;
            snap.gpu_hotspot_c = nv.hotspot_temp_c;
            snap.gpu_power_w = nv.power_w;
            snap.gpu_usage_pct = nv.usage_pct;
            snap.gpu_fan_pct = nv.fan_pct;
            snap.gpu_clock_mhz = nv.clock_mhz;
            if let Some(vu) = nv.vram_used_mb {
                snap.gpu_vram_mb = Some(vu);
            }
            if let Some(vt) = nv.vram_total_mb {
                snap.gpu_vram_total_mb = Some(vt);
            }
            if nv.thermal_throttling {
                snap.gpu_throttling = true;
            }
        } else if let Some(amd) = self.amd_direct.sample() {
            direct_ok = true;
            snap.gpu_vendor = "AMD".to_string();
            if amd.core_temp_c.is_some() {
                snap.gpu_temp_c = amd.core_temp_c;
            }
            if amd.usage_pct.is_some() {
                snap.gpu_usage_pct = amd.usage_pct;
            }
            if amd.clock_mhz.is_some() {
                snap.gpu_clock_mhz = amd.clock_mhz;
            }
            if amd.fan_pct.is_some() {
                snap.gpu_fan_pct = amd.fan_pct;
            }
        }

        let pio = self.pawnio_direct.sample();
        if pio.cpu_temp_c.is_some() || pio.cpu_power_w.is_some() || pio.volt_12v.is_some() {
            direct_ok = true;
        }
        if let Some(ct) = pio.cpu_temp_c {
            snap.cpu_temp_c = Some(ct);
        }
        if let Some(cp) = pio.cpu_power_w {
            snap.cpu_power_w = Some(cp);
        }
        if pio.cpu_throttling {
            snap.cpu_throttling = true;
        }
        snap.cpu_vcore = pio.vcore;
        snap.volt_3v3 = pio.volt_3v3;
        snap.volt_5v = pio.volt_5v;
        snap.volt_12v = pio.volt_12v;
        snap.volt_cmos_3v = pio.volt_cmos_3v;

        // Direct Windows Kernel ETW DXGI/D3D9 FPS + 10s Rolling 1% Low (Games + Windows Desktop DWM!)
        let etw = query_kernel_etw_fps();
        if let Some(g_fps) = etw.game_fps_avg {
            snap.fps_3d = Some(g_fps);
            snap.fps_1pct_low = etw.game_1pct_low_10s;
            snap.frametime_ms = etw.game_frametime_ms;
            snap.fps_1pct_is_dwm = false;
            snap.fps_3d_app = etw.game_app_tag;
        }

        // 3. Fuse with HWiNFO64 Shared Memory or non-expiring HWiNFO64 Gadget (Registry VSB)
        let hwinfo_sm = try_read_hwinfo_shared_mem(&mut snap, collect_raw);
        let hwinfo_reg = if !hwinfo_sm {
            try_read_hwinfo_registry_vsb(&mut snap, collect_raw)
        } else {
            false
        };

        // 4. Fuse with FanControl IPC Named Pipe (\\.\pipe\FanControl — NCT6798D Fan PWM % & RPMs + Mobo Temp)
        let fanctrl_ok = try_read_fancontrol_ipc(&mut snap, collect_raw);

        // 5. Fuse with MSI Afterburner (MAHMSharedMemory) + RivaTuner (RTSSSharedMemoryV2 fallback for pure OpenGL)
        let mahm_ok = try_read_mahm_fallback(&mut snap);
        try_read_rtss_foreground_fps(&mut snap);

        // Populate 10s 1% Low + Frametime for pure OpenGL RTSS fallback or Desktop DWM when no 3D game is active
        let now_inst = Instant::now();
        while self
            .rtss_fps_history_10s
            .front()
            .map_or(false, |(t, _, _)| now_inst.duration_since(*t) > Duration::from_secs(10))
        {
            self.rtss_fps_history_10s.pop_front();
        }

        if let Some(g_fps) = snap.fps_3d {
            if snap.frametime_ms.is_none() && g_fps > 0.5 {
                snap.frametime_ms = Some(1000.0 / g_fps);
            }
            if snap.fps_1pct_low.is_none() {
                let tag_key = snap.fps_3d_app.clone().unwrap_or_default();
                self.rtss_fps_history_10s.push_back((now_inst, tag_key.clone(), g_fps));
                let mut app_samples: Vec<f64> = self
                    .rtss_fps_history_10s
                    .iter()
                    .filter(|(_, k, _)| *k == tag_key)
                    .map(|(_, _, f)| *f)
                    .collect();
                if app_samples.len() >= 3 {
                    app_samples.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
                    snap.fps_1pct_low = Some(app_samples[0].clamp(1.0, g_fps));
                }
            }
        } else {
            // Desktop Mode (no 3D game open): show real 10-second Windows Desktop DWM 1% Low + Frametime (ms)
            snap.fps_1pct_is_dwm = true;
            let cap_hz = snap.main_display_hz.map(|h| h as f64).unwrap_or(500.0);
            if let Some(dwm_low) = etw.dwm_1pct_low_10s {
                snap.fps_1pct_low = Some(dwm_low.min(cap_hz));
                snap.frametime_ms = etw
                    .dwm_frametime_ms
                    .map(|ms| ms.max(1000.0 / cap_hz.max(1.0)));
            } else if let Some(hz) = snap.main_display_hz.filter(|&h| h > 0) {
                snap.fps_1pct_low = Some(hz as f64);
                snap.frametime_ms = Some(1000.0 / (hz as f64));
            }
        }

        snap.hwinfo_connected = direct_ok || hwinfo_sm || hwinfo_reg || fanctrl_ok || mahm_ok;
        snap.source_label = if hwinfo_sm {
            format!("HWiNFO64 + TELEMETRÍA KERNEL ({} SENSORES EN VIVO)", snap.sensor_count)
        } else if fanctrl_ok {
            format!("TELEMETRÍA KERNEL 24/7 ({} SENSORES EN VIVO)", snap.sensor_count)
        } else if hwinfo_reg {
            format!("HWiNFO64 GADGET ({} SENSORES EN VIVO)", snap.sensor_count)
        } else if mahm_ok {
            "TELEMETRÍA MSI AFTERBURNER + KERNEL EN VIVO".to_string()
        } else {
            "TELEMETRÍA WIN32 ACTIVA".to_string()
        };

        // Estimate fan % from RPM only if hardware PWM % wasn't provided directly
        if snap.cpu_fan_pct.is_none() {
            if let Some(rpm) = snap.cpu_fan_rpm.or(snap.pump_rpm) {
                snap.cpu_fan_pct = Some(((rpm / 3100.0) * 100.0).clamp(0.0, 100.0));
            }
        }
        if snap.chassis_fan_pct.is_none() {
            if let Some(rpm) = snap.chassis_fan_rpm {
                snap.chassis_fan_pct = Some(((rpm / 1650.0) * 100.0).clamp(0.0, 100.0));
            }
        }
        if snap.gpu_fan_pct.is_none() {
            if let Some(rpm) = snap.gpu_fan_rpm {
                snap.gpu_fan_pct = Some(((rpm / 3600.0) * 100.0).clamp(0.0, 100.0));
            }
        }

        // 5. Evaluate Hardware Health & Alert Rules -> STATUS Box ("OK" vs Warning / Critical)
        evaluate_system_alerts(&mut snap);

        snap
    }

    fn populate_os_cpu_and_ram(&mut self, snap: &mut TelemetrySnapshot) {
        if let Some(cpu) = self.sample_windows_cpu() {
            snap.cpu_usage_pct = Some(cpu);
        }
        unsafe {
            let mut mem: MEMORYSTATUSEX = std::mem::zeroed();
            mem.dwLength = std::mem::size_of::<MEMORYSTATUSEX>() as u32;
            if GlobalMemoryStatusEx(&mut mem) != 0 && mem.ullTotalPhys > 0 {
                let total_gb = mem.ullTotalPhys as f64 / (1024.0 * 1024.0 * 1024.0);
                let avail_gb = mem.ullAvailPhys as f64 / (1024.0 * 1024.0 * 1024.0);
                snap.ram_total_gb = Some(total_gb);
                snap.ram_used_gb = Some((total_gb - avail_gb).max(0.0));
                snap.ram_usage_pct = Some(mem.dwMemoryLoad as f64);
            }
        }
    }

    fn sample_windows_cpu(&mut self) -> Option<f64> {
        unsafe {
            let mut idle_ft = FILETIME::default();
            let mut kernel_ft = FILETIME::default();
            let mut user_ft = FILETIME::default();
            if GetSystemTimes(&mut idle_ft, &mut kernel_ft, &mut user_ft) == 0 {
                return None;
            }
            let idle = ((idle_ft.dwHighDateTime as u64) << 32) | idle_ft.dwLowDateTime as u64;
            let kernel = ((kernel_ft.dwHighDateTime as u64) << 32) | kernel_ft.dwLowDateTime as u64;
            let user = ((user_ft.dwHighDateTime as u64) << 32) | user_ft.dwLowDateTime as u64;

            let d_idle = idle.wrapping_sub(self.prev_idle);
            let d_total = kernel
                .wrapping_sub(self.prev_kernel)
                .wrapping_add(user.wrapping_sub(self.prev_user));

            self.prev_idle = idle;
            self.prev_kernel = kernel;
            self.prev_user = user;

            if d_total == 0 {
                return None;
            }
            let busy = 100.0 * (1.0 - (d_idle as f64 / d_total as f64));
            Some(busy.clamp(0.0, 100.0))
        }
    }

    /// Reads exact byte counters from physical NICs via `GetIfTable` (`iphlpapi.dll`),
    /// deduplicating Windows WFP/QoS LightWeight Filter sub-layers by physical 6-byte MAC address!
    fn sample_network_rates(&mut self) {
        unsafe {
            let mut sz: u32 = 0;
            let _ = IpHlp_GetIfTable(null_mut(), &mut sz, 0);
            if sz < 864 || sz > 2_000_000 {
                return;
            }
            let mut buf = vec![0u8; sz as usize];
            if IpHlp_GetIfTable(buf.as_mut_ptr(), &mut sz, 0) != 0 {
                return;
            }
            let num_entries = read_u32(&buf, 0) as usize;
            const ROW_SIZE: usize = 860;
            if 4 + num_entries * ROW_SIZE > buf.len() {
                return;
            }

            let mut cur_macs: HashMap<[u8; 6], (u32, u32)> = HashMap::new();
            for i in 0..num_entries {
                let ro = 4 + i * ROW_SIZE;
                let if_type = read_u32(&buf, ro + 516);
                // Only physical Ethernet (6) or IEEE 802.11 Wi-Fi (71); skip Loopback (24) & Tunnel (131)
                if if_type != 6 && if_type != 71 {
                    continue;
                }
                let oper_status = read_u32(&buf, ro + 544);
                // Operational (5) or Connected (4)
                if oper_status != 5 && oper_status != 4 {
                    continue;
                }
                let phys_len = read_u32(&buf, ro + 528) as usize;
                if phys_len < 6 {
                    continue;
                }
                let mut mac = [0u8; 6];
                mac.copy_from_slice(&buf[ro + 532..ro + 538]);
                if mac == [0, 0, 0, 0, 0, 0] {
                    continue;
                }
                let in_oct = read_u32(&buf, ro + 552);
                let out_oct = read_u32(&buf, ro + 576);

                let entry = cur_macs.entry(mac).or_insert((0, 0));
                entry.0 = entry.0.max(in_oct);
                entry.1 = entry.1.max(out_oct);
            }

            let now = Instant::now();
            if let Some(prev_t) = self.prev_net_instant {
                let dt = now.duration_since(prev_t).as_secs_f64();
                if dt >= 0.15 {
                    let mut d_in: u64 = 0;
                    let mut d_out: u64 = 0;
                    for (mac, &(cur_in, cur_out)) in &cur_macs {
                        if let Some(&(prev_in, prev_out)) = self.prev_net_macs.get(mac) {
                            d_in += cur_in.wrapping_sub(prev_in) as u64;
                            d_out += cur_out.wrapping_sub(prev_out) as u64;
                        }
                    }
                    self.last_net_in_bps = (d_in as f64) / dt;
                    self.last_net_out_bps = (d_out as f64) / dt;
                }
            }
            self.prev_net_macs = cur_macs;
            self.prev_net_instant = Some(now);
        }
    }

    /// Queries kernel `IOCTL_DISK_PERFORMANCE` (0 disk reads/writes, pure RAM kernel counter)
    /// and `IOCTL_STORAGE_QUERY_PROPERTY` (`StorageDeviceTemperatureProperty = 52`) across PhysicalDrive0..7.
    fn sample_disk_io_and_temps(&mut self) {
        let now = Instant::now();
        let poll_temps = self.last_drive_temp_poll.elapsed() >= Duration::from_millis(2500);
        let dt_opt = self
            .prev_disk_instant
            .map(|pt| now.duration_since(pt).as_secs_f64())
            .filter(|&d| d >= 0.15);

        let mut total_read: u64 = 0;
        let mut total_write: u64 = 0;
        let mut any_io = false;
        let mut present_drives: Vec<u8> = Vec::new();

        unsafe {
            for drv in 0..16u8 {
                let path = to_wide(&format!("\\\\.\\PhysicalDrive{}", drv));
                let h = CreateFileW(
                    path.as_ptr(),
                    0,
                    FILE_SHARE_READ | FILE_SHARE_WRITE,
                    null(),
                    OPEN_EXISTING,
                    0,
                    null_mut(),
                );
                if h.is_null() || h == INVALID_HANDLE_VALUE {
                    continue;
                }
                present_drives.push(drv);

                // Cache drive hardware model, bus type, capacity, and mounted drive letters once in RAM (0 disk touches thereafter)
                if !self.drive_models.contains_key(&drv) {
                    const IOCTL_DISK_GET_LENGTH_INFO: u32 = 0x0007_405C;
                    let mut len_buf = [0u8; 8];
                    let mut lret: u32 = 0;
                    let cap_tag = if DeviceIoControl(
                        h,
                        IOCTL_DISK_GET_LENGTH_INFO,
                        null(),
                        0,
                        len_buf.as_mut_ptr() as *mut c_void,
                        8,
                        &mut lret,
                        null_mut(),
                    ) != 0
                        && lret >= 8
                    {
                        let bytes = u64::from_le_bytes(len_buf);
                        format_drive_capacity_short(bytes)
                    } else {
                        String::new()
                    };

                    let q_dev: [u32; 4] = [0, 0, 0, 0]; // StorageDeviceProperty = 0
                    let mut dbuf = [0u8; 512];
                    let mut dret: u32 = 0;
                    if DeviceIoControl(
                        h,
                        IOCTL_STORAGE_QUERY_PROPERTY,
                        q_dev.as_ptr() as *const c_void,
                        16,
                        dbuf.as_mut_ptr() as *mut c_void,
                        dbuf.len() as u32,
                        &mut dret,
                        null_mut(),
                    ) != 0
                        && dret >= 32
                    {
                        let slice = &dbuf[..dret as usize];
                        let vid_off = read_u32(slice, 12) as usize;
                        let pid_off = read_u32(slice, 16) as usize;
                        let bus_type = slice[28]; // 0x11 = NVMe, 0x0B = SATA, 0x07 = USB, 0x08 = RAID
                        let raw_vid = if vid_off > 0 && vid_off < slice.len() {
                            decode_cstr_cp1252(&slice[vid_off..])
                        } else {
                            String::new()
                        };
                        let raw_prod = if pid_off > 0 && pid_off < slice.len() {
                            decode_cstr_cp1252(&slice[pid_off..])
                        } else {
                            format!("DISCO {}", drv)
                        };
                        let combined = combine_vendor_and_product(&raw_vid, &raw_prod);
                        let up_p = combined.to_ascii_uppercase();
                        let is_nvme = bus_type == 0x11
                            || up_p.contains("NVME")
                            || up_p.contains("980 ")
                            || up_p.contains("990 ")
                            || up_p.contains("SN850")
                            || up_p.contains("SN770")
                            || up_p.contains("SKC3000")
                            || up_p.contains("KC3000");
                        let is_ssd = is_nvme
                            || up_p.contains("SSD")
                            || up_p.contains("KINGSTON")
                            || up_p.contains("CRUCIAL")
                            || up_p.contains("SAMSUNG")
                            || up_p.contains("WD_BLACK")
                            || up_p.contains("WD BLACK")
                            || up_p.contains("SANDISK")
                            || up_p.contains("LEXAR")
                            || up_p.contains("ADATA")
                            || up_p.contains("CORSAIR")
                            || up_p.contains("SHFS");
                        let letter_opt = self.drive_letters.get(&drv).map(|s| s.as_str());
                        let short_model = format_drive_display_label(&combined, drv, letter_opt, &cap_tag);
                        self.drive_models.insert(drv, (short_model, is_nvme, is_ssd));
                    } else {
                        let letter_opt = self.drive_letters.get(&drv).map(|s| s.as_str());
                        let fallback = format_drive_display_label(&format!("DISCO {}", drv), drv, letter_opt, &cap_tag);
                        self.drive_models.insert(drv, (fallback, false, false));
                    }
                }

                // 1. IOCTL_DISK_PERFORMANCE -> per-drive & total BytesRead / BytesWritten
                let mut perf_buf = [0u8; 88];
                let mut ret_bytes: u32 = 0;
                if DeviceIoControl(
                    h,
                    IOCTL_DISK_PERFORMANCE,
                    null(),
                    0,
                    perf_buf.as_mut_ptr() as *mut c_void,
                    perf_buf.len() as u32,
                    &mut ret_bytes,
                    null_mut(),
                ) != 0
                    && ret_bytes >= 16
                {
                    let br = i64::from_le_bytes(perf_buf[0..8].try_into().unwrap_or([0; 8]));
                    let bw = i64::from_le_bytes(perf_buf[8..16].try_into().unwrap_or([0; 8]));
                    if br >= 0 && bw >= 0 {
                        let bru = br as u64;
                        let bwu = bw as u64;
                        total_read = total_read.wrapping_add(bru);
                        total_write = total_write.wrapping_add(bwu);
                        any_io = true;

                        if let Some(dt) = dt_opt {
                            if let Some(&(p_r, p_w)) = self.prev_per_drive_io.get(&drv) {
                                let r_bps = (bru.saturating_sub(p_r) as f64) / dt;
                                let w_bps = (bwu.saturating_sub(p_w) as f64) / dt;
                                self.per_drive_rates.insert(drv, (r_bps, w_bps));
                            }
                        }
                        if dt_opt.is_some() || !self.prev_per_drive_io.contains_key(&drv) {
                            self.prev_per_drive_io.insert(drv, (bru, bwu));
                        }
                    }
                }

                // 2. StorageDeviceTemperatureProperty (PropertyId = 52)
                if poll_temps {
                    let query: [u32; 4] = [52, 0, 0, 0];
                    let mut tbuf = [0u8; 128];
                    let mut tret: u32 = 0;
                    if DeviceIoControl(
                        h,
                        IOCTL_STORAGE_QUERY_PROPERTY,
                        query.as_ptr() as *const c_void,
                        16,
                        tbuf.as_mut_ptr() as *mut c_void,
                        tbuf.len() as u32,
                        &mut tret,
                        null_mut(),
                    ) != 0
                        && tret >= 28
                    {
                        let crit_raw = i16::from_le_bytes([tbuf[8], tbuf[9]]);
                        let warn_raw = i16::from_le_bytes([tbuf[10], tbuf[11]]);
                        let cnt = u16::from_le_bytes([tbuf[12], tbuf[13]]);
                        let temp = i16::from_le_bytes([tbuf[26], tbuf[27]]);
                        if cnt > 0 && temp > -20 && temp < 125 {
                            let warn_c = if warn_raw > 30 && warn_raw < 115 { warn_raw } else { 70 };
                            let crit_c = if crit_raw > 35 && crit_raw < 120 {
                                crit_raw
                            } else {
                                warn_c + 8
                            };
                            self.drive_temp_map.insert(drv, (Some(temp), warn_c, crit_c));
                        }
                    }
                    self.drive_temp_map.entry(drv).or_insert((None, 60, 68));
                }

                let _ = CloseHandle(h);
            }
        }

        if any_io {
            if let (Some(pr), Some(pw), Some(dt)) = (
                self.prev_disk_read_bytes,
                self.prev_disk_write_bytes,
                dt_opt,
            ) {
                self.last_disk_read_bps = (total_read.saturating_sub(pr) as f64) / dt;
                self.last_disk_write_bps = (total_write.saturating_sub(pw) as f64) / dt;
            }
            if dt_opt.is_some() || self.prev_disk_instant.is_none() {
                self.prev_disk_read_bytes = Some(total_read);
                self.prev_disk_write_bytes = Some(total_write);
                self.prev_disk_instant = Some(now);
            }
        }

        if poll_temps {
            self.last_drive_temp_poll = now;
        }

        let mut list: Vec<DriveTempReading> = present_drives
            .into_iter()
            .map(|drv| {
                let (model, is_nvme, is_ssd) = self
                    .drive_models
                    .get(&drv)
                    .cloned()
                    .unwrap_or_else(|| (format!("DISCO {}", drv), false, false));
                let (temp_c, warn_c, crit_c) = self
                    .drive_temp_map
                    .get(&drv)
                    .copied()
                    .unwrap_or((None, 65, 75));
                let (read_bps, write_bps) = self.per_drive_rates.get(&drv).copied().unwrap_or((0.0, 0.0));
                DriveTempReading {
                    drive_idx: drv,
                    model,
                    is_nvme,
                    is_ssd,
                    temp_c,
                    warn_c,
                    crit_c,
                    read_bps,
                    write_bps,
                }
            })
            .collect();

        // Sort priority: NVMe first, then SATA SSD, then HDDs (by temperature / index)
        list.sort_by(|a, b| {
            b.is_nvme
                .cmp(&a.is_nvme)
                .then_with(|| b.is_ssd.cmp(&a.is_ssd))
                .then_with(|| b.temp_c.unwrap_or(-50).cmp(&a.temp_c.unwrap_or(-50)))
                .then_with(|| a.drive_idx.cmp(&b.drive_idx))
        });
        self.cached_drive_temps = list;
    }
}

/// Evaluates all hardware safety rules for the STATUS box:
/// - CPU / GPU Thermal Throttling (PROCHOT / Temp Limit)
/// - CPU / GPU / Storage critical & warning temperatures
/// - Motherboard ATX Voltages (+3.3V, +5V, +12V) outside nominal ±5% / ±8%
/// - CMOS 3V Battery (VBAT) low (< 2.75V warn, < 2.55V critical)
/// - CPU Fan stopped while CPU hot (> 65°C) & RAM saturation (> 95%)
fn evaluate_system_alerts(snap: &mut TelemetrySnapshot) {
    // 1. Critical Thermal Throttling
    if snap.cpu_throttling {
        snap.alert_level = AlertLevel::Critical;
        snap.status_code = "THROTTLE!".to_string();
        snap.status_detail = "CPU THERMAL LIMIT".to_string();
        return;
    }
    if snap.gpu_throttling {
        snap.alert_level = AlertLevel::Critical;
        snap.status_code = "GPU LIMIT!".to_string();
        snap.status_detail = "GPU THERMAL LIMIT".to_string();
        return;
    }

    // 2. Motherboard ATX Voltage Rails (+12V, +5V, +3.3V) & 3V CMOS Battery
    if let Some(v12) = snap.volt_12v.filter(|&v| v > 1.0) {
        if !(11.04..=12.96).contains(&v12) {
            snap.alert_level = AlertLevel::Critical;
            snap.status_code = "12V CRIT!".to_string();
            snap.status_detail = format!("12V = {:.2}V", v12);
            return;
        } else if !(11.40..=12.60).contains(&v12) {
            snap.alert_level = AlertLevel::Warning;
            snap.status_code = "12V ALERTA".to_string();
            snap.status_detail = format!("12V = {:.2}V", v12);
            return;
        }
    }
    if let Some(v5) = snap.volt_5v.filter(|&v| v > 1.0) {
        if !(4.60..=5.40).contains(&v5) {
            snap.alert_level = AlertLevel::Critical;
            snap.status_code = "5V CRIT!".to_string();
            snap.status_detail = format!("5V = {:.2}V", v5);
            return;
        } else if !(4.75..=5.25).contains(&v5) {
            snap.alert_level = AlertLevel::Warning;
            snap.status_code = "5V ALERTA".to_string();
            snap.status_detail = format!("5V = {:.2}V", v5);
            return;
        }
    }
    if let Some(v33) = snap.volt_3v3.filter(|&v| v > 0.5) {
        if !(3.04..=3.56).contains(&v33) {
            snap.alert_level = AlertLevel::Critical;
            snap.status_code = "3.3V CRIT!".to_string();
            snap.status_detail = format!("3.3V = {:.2}V", v33);
            return;
        } else if !(3.135..=3.465).contains(&v33) {
            snap.alert_level = AlertLevel::Warning;
            snap.status_code = "3.3V ALERTA".to_string();
            snap.status_detail = format!("3.3V = {:.2}V", v33);
            return;
        }
    }
    if let Some(vbat) = snap.volt_cmos_3v.filter(|&v| v > 0.2) {
        if vbat < 2.55 {
            snap.alert_level = AlertLevel::Critical;
            snap.status_code = "BAT 3V!".to_string();
            snap.status_detail = format!("CMOS {:.2}V BAJA", vbat);
            return;
        } else if vbat < 2.75 || vbat > 3.65 {
            snap.alert_level = AlertLevel::Warning;
            snap.status_code = "BAT 3V".to_string();
            snap.status_detail = format!("CMOS {:.2}V", vbat);
            return;
        }
    }

    // 3. Critical / Warning CPU, GPU & Disk Temperatures
    if let Some(ct) = snap.cpu_temp_c {
        if ct >= 92.0 {
            snap.alert_level = AlertLevel::Critical;
            snap.status_code = "CPU TEMP!".to_string();
            snap.status_detail = format!("CPU {:.0}°C CRIT", ct);
            return;
        } else if ct >= 85.0 {
            snap.alert_level = AlertLevel::Warning;
            snap.status_code = "CPU ALTA".to_string();
            snap.status_detail = format!("CPU {:.0}°C", ct);
            return;
        }
    }
    if let Some(gt) = snap.gpu_temp_c {
        if gt >= 88.0 || snap.gpu_hotspot_c.unwrap_or(0.0) >= 100.0 {
            snap.alert_level = AlertLevel::Critical;
            snap.status_code = "GPU TEMP!".to_string();
            snap.status_detail = format!("GPU {:.0}°C CRIT", gt);
            return;
        } else if gt >= 83.0 {
            snap.alert_level = AlertLevel::Warning;
            snap.status_code = "GPU ALTA".to_string();
            snap.status_detail = format!("GPU {:.0}°C", gt);
            return;
        }
    }
    for d in &snap.drive_temps {
        if let Some(tc) = d.temp_c {
            if tc >= d.crit_c {
                snap.alert_level = AlertLevel::Critical;
                snap.status_code = "DISCO!".to_string();
                snap.status_detail = format!("D{} {}°C CRIT", d.drive_idx, tc);
                return;
            } else if tc >= d.warn_c {
                snap.alert_level = AlertLevel::Warning;
                snap.status_code = "DISCO ALTO".to_string();
                snap.status_detail = format!("D{} {}°C", d.drive_idx, tc);
                return;
            }
        }
    }

    // 4. CPU Fan stalled while warm & RAM near exhaustion
    if snap.cpu_temp_c.unwrap_or(0.0) >= 65.0 {
        let fan_dead = match (snap.cpu_fan_rpm, snap.cpu_fan_pct) {
            (Some(rpm), _) => rpm < 120.0,
            (None, Some(pct)) => pct < 1.0,
            _ => false,
        };
        if fan_dead {
            snap.alert_level = AlertLevel::Critical;
            snap.status_code = "CPU FAN!".to_string();
            snap.status_detail = "VENTILADOR 0%".to_string();
            return;
        }
    }
    if let Some(rp) = snap.ram_usage_pct.filter(|&p| p >= 95.0) {
        snap.alert_level = AlertLevel::Warning;
        snap.status_code = "RAM ALTA".to_string();
        snap.status_detail = format!("{:.0}% EN USO", rp);
        return;
    }

    // All systems nominal!
    snap.alert_level = AlertLevel::Ok;
    snap.status_code = "OK".to_string();
    snap.status_detail = if snap.volt_3v3.is_some() || snap.volt_cmos_3v.is_some() {
        "VOLT · TEMP OK".to_string()
    } else {
        "SISTEMA NOMINAL".to_string()
    };
}

/// Reads 24/7 kernel sensors from FanControl's in-RAM Named Pipe (`\\.\pipe\FanControl` -> `/SensorsRPC/GetAllSensors`).
fn try_read_fancontrol_ipc(snap: &mut TelemetrySnapshot, collect_raw: bool) -> bool {
    unsafe {
        let pipe_name = to_wide("\\\\.\\pipe\\FanControl");
        if WaitNamedPipeW(pipe_name.as_ptr(), 15) == 0 {
            return false;
        }
        let h = CreateFileW(
            pipe_name.as_ptr(),
            GENERIC_READ | GENERIC_WRITE,
            0,
            null(),
            OPEN_EXISTING,
            0,
            null_mut(),
        );
        if h.is_null() || h == INVALID_HANDLE_VALUE {
            return false;
        }

        let mode: u32 = PIPE_READMODE_MESSAGE;
        let _ = SetNamedPipeHandleState(h, &mode, null(), null());

        // Varint-framed single-transaction gRPC request for /SensorsRPC/GetAllSensors
        const REQ_TX: &[u8] = &[
            29, 0x0A, 27, 0x0A, 25, b'/', b'S', b'e', b'n', b's', b'o', b'r', b's', b'R', b'P', b'C',
            b'/', b'G', b'e', b't', b'A', b'l', b'l', b'S', b'e', b'n', b's', b'o', b'r', b's',
            4, 0x1A, 2, 0x10, 0x01,
            2, 0x20, 0x02,
        ];

        let mut written: u32 = 0;
        let ok_w = WriteFile(h, REQ_TX.as_ptr(), REQ_TX.len() as u32, &mut written, null_mut());
        if ok_w == 0 || written as usize != REQ_TX.len() {
            let _ = CloseHandle(h);
            return false;
        }

        let mut buf = vec![0u8; 65536];
        let mut read_len: u32 = 0;
        let ok_r = ReadFile(h, buf.as_mut_ptr(), buf.len() as u32, &mut read_len, null_mut());
        let _ = CloseHandle(h);
        if ok_r == 0 || read_len < 12 {
            return false;
        }

        let raw = &buf[..read_len as usize];
        let Some((tmsg_len, pos1)) = read_varint(raw, 0) else {
            return false;
        };
        if pos1 + tmsg_len > raw.len() {
            return false;
        }
        let payload_start = pos1 + tmsg_len;
        let payload_sz = parse_transport_payload_size(&raw[pos1..payload_start]).unwrap_or(0);
        if payload_sz == 0 || payload_start + payload_sz > raw.len() {
            return false;
        }

        let payload = &raw[payload_start..payload_start + payload_sz];
        let mut i = 0usize;
        let mut count = 0usize;

        while i < payload.len() {
            let Some((tag, next_i)) = read_varint(payload, i) else {
                break;
            };
            i = next_i;
            if tag != 0x0A {
                break;
            }
            let Some((mlen, msg_start)) = read_varint(payload, i) else {
                break;
            };
            if msg_start + mlen > payload.len() {
                break;
            }
            let msg = &payload[msg_start..msg_start + mlen];
            i = msg_start + mlen;

            let mut mi = 0usize;
            let mut ident = "";
            let mut name = "";
            let mut origin = "";
            let mut stype: u32 = 0;
            let mut val_opt: Option<f64> = None;

            while mi < msg.len() {
                let Some((ftag, nmi)) = read_varint(msg, mi) else {
                    break;
                };
                mi = nmi;
                let fnum = ftag >> 3;
                let wtype = ftag & 7;
                match wtype {
                    0 => {
                        let Some((v, nmi2)) = read_varint(msg, mi) else {
                            break;
                        };
                        mi = nmi2;
                        if fnum == 2 {
                            stype = v as u32;
                        }
                    }
                    2 => {
                        let Some((slen, sstart)) = read_varint(msg, mi) else {
                            break;
                        };
                        if sstart + slen > msg.len() {
                            break;
                        }
                        let sbytes = &msg[sstart..sstart + slen];
                        mi = sstart + slen;
                        match fnum {
                            1 => ident = std::str::from_utf8(sbytes).unwrap_or(""),
                            3 => name = std::str::from_utf8(sbytes).unwrap_or(""),
                            4 => origin = std::str::from_utf8(sbytes).unwrap_or(""),
                            5 if sbytes.len() >= 5 && sbytes[0] == 0x0D => {
                                let fv = f32::from_le_bytes([sbytes[1], sbytes[2], sbytes[3], sbytes[4]]) as f64;
                                if fv.is_finite() {
                                    val_opt = Some(fv);
                                }
                            }
                            _ => {}
                        }
                    }
                    5 => {
                        mi = mi.saturating_add(4);
                    }
                    1 => {
                        mi = mi.saturating_add(8);
                    }
                    _ => break,
                }
            }

            let Some(val) = val_opt else {
                continue;
            };
            count += 1;

            if collect_raw {
                snap.raw_readings.push(RawReading {
                    sensor_name: origin.to_string(),
                    label: format!("{} ({})", name, ident),
                    unit: format!("fc_type={}", stype),
                    value: val,
                    reading_type: stype,
                });
            }

            apply_fancontrol_sensor(snap, ident, origin, name, stype, val);
        }

        if count > snap.sensor_count {
            snap.sensor_count = count;
        }
        count > 0
    }
}

fn apply_fancontrol_sensor(
    snap: &mut TelemetrySnapshot,
    ident: &str,
    origin: &str,
    name: &str,
    stype: u32,
    val: f64,
) {
    let orig_up = origin.to_ascii_uppercase();
    let name_up = name.to_ascii_uppercase();

    // Update friendly CPU / GPU device names & vendors
    if ident.contains("cpu/") && !origin.is_empty() {
        let (vend, cname) = clean_cpu_display_name(origin);
        snap.cpu_vendor = vend;
        snap.cpu_name = cname;
    } else if (orig_up.contains("GEFORCE") || orig_up.contains("RADEON") || orig_up.contains("ARC"))
        && snap.gpu_name == "GPU"
    {
        snap.gpu_name = clean_gpu_display_name(origin);
        if orig_up.contains("GEFORCE") || orig_up.contains("NVIDIA") {
            snap.gpu_vendor = "NVIDIA".to_string();
        } else if orig_up.contains("RADEON") || orig_up.contains("AMD") {
            snap.gpu_vendor = "AMD".to_string();
        } else if orig_up.contains("ARC") || orig_up.contains("INTEL") {
            snap.gpu_vendor = "INTEL".to_string();
        }
    }

    match stype {
        // 1 = Control (%) -> Fan PWM percentages!
        1 => {
            if ident.starts_with("NVApiWrapper/") || orig_up.contains("GEFORCE") || orig_up.contains("RADEON") {
                if snap.gpu_fan_pct.is_none() {
                    snap.gpu_fan_pct = Some(val.clamp(0.0, 100.0));
                }
            } else if ident.ends_with("/control/1") || name_up.contains("CPU") {
                // On ASUS B760M (NCT6798D), control/1 is CPU Fan header ("CPU" in FanControl userConfig.json)
                if snap.cpu_fan_pct.is_none() || ident.ends_with("/control/1") {
                    snap.cpu_fan_pct = Some(val.clamp(0.0, 100.0));
                }
            } else if ident.ends_with("/control/0") || name_up.contains("CHA") || name_up == "FAN #1" {
                // control/0 is Fan #1 (Chassis Fan)
                if snap.chassis_fan_pct.is_none() || ident.ends_with("/control/0") {
                    snap.chassis_fan_pct = Some(val.clamp(0.0, 100.0));
                }
            }
        }
        // 2 = RPM
        2 => {
            if val <= 0.0 {
                return;
            }
            if ident.starts_with("NVApiWrapper/") || orig_up.contains("GEFORCE") || orig_up.contains("RADEON") {
                if snap.gpu_fan_rpm.is_none() {
                    snap.gpu_fan_rpm = Some(val);
                }
            } else if ident.ends_with("/fan/1") || name_up.contains("CPU") {
                if snap.cpu_fan_rpm.is_none() {
                    snap.cpu_fan_rpm = Some(val);
                }
            } else if ident.ends_with("/fan/0") {
                if snap.chassis_fan_rpm.is_none() {
                    snap.chassis_fan_rpm = Some(val);
                }
            }
        }
        // 3 = Temperature (°C)
        3 => {
            if ident.contains("cpu/") {
                if name_up.contains("DISTANCE TO TJMAX") {
                    if (0.0..=2.0).contains(&val) {
                        snap.cpu_throttling = true;
                    }
                } else if name_up == "CPU PACKAGE" || (snap.cpu_temp_c.is_none() && name_up == "CORE MAX") {
                    snap.cpu_temp_c = Some(val);
                }
            } else if ident.starts_with("NVApiWrapper/") || orig_up.contains("GEFORCE") || orig_up.contains("RADEON") {
                if snap.gpu_temp_c.is_none() {
                    snap.gpu_temp_c = Some(val);
                }
            } else if ident.ends_with("/temperature/1") && snap.mobo_temp_c.is_none() && val > 5.0 && val < 110.0 {
                snap.mobo_temp_c = Some(val);
            }
        }
        // 4 = Usage (%)
        4 => {
            if ident.ends_with("/load/0") && ident.contains("cpu/") {
                snap.cpu_usage_pct = Some(val.clamp(0.0, 100.0));
            }
        }
        // 5 = Frequency (MHz)
        5 => {
            if ident.contains("cpu/0/clock/") && !name_up.contains("BUS") && val < 10_000.0 {
                let cur = snap.cpu_clock_mhz.unwrap_or(0.0);
                if val > cur {
                    snap.cpu_clock_mhz = Some(val);
                }
            }
        }
        // 6 = Voltage (V)
        6 => {
            if name_up == "+3.3V" || name_up == "3.3V" {
                if snap.volt_3v3.is_none() {
                    snap.volt_3v3 = Some(val);
                }
            } else if name_up == "CMOS BATTERY" || name_up == "VBAT" {
                if snap.volt_cmos_3v.is_none() {
                    snap.volt_cmos_3v = Some(val);
                }
            } else if name_up == "+5V" || name_up == "5V" {
                if snap.volt_5v.is_none() {
                    snap.volt_5v = Some(val);
                }
            } else if name_up == "+12V" || name_up == "12V" {
                if snap.volt_12v.is_none() {
                    snap.volt_12v = Some(val);
                }
            } else if orig_up.contains("ASUS") && ident.contains("/nct6798d/voltage/") {
                // ASUS Intel 600/700 NCT6798D resistor dividers: VIN1 (voltage/1) = +5V / 5, VIN4 (voltage/4) = +12V / 12
                if ident.ends_with("/voltage/1") && snap.volt_5v.is_none() && (0.5..=1.5).contains(&val) {
                    snap.volt_5v = Some(val * 5.0);
                } else if ident.ends_with("/voltage/4") && snap.volt_12v.is_none() && (0.5..=1.5).contains(&val) {
                    snap.volt_12v = Some(val * 12.0);
                }
            }
        }
        // 7 = Power (W)
        7 => {
            if ident.ends_with("/power/0") && ident.contains("cpu/") && snap.cpu_power_w.is_none() {
                snap.cpu_power_w = Some(val);
            }
        }
        _ => {}
    }
}

fn read_varint(b: &[u8], mut i: usize) -> Option<(usize, usize)> {
    let mut res: usize = 0;
    let mut shift: u32 = 0;
    while i < b.len() && shift < 35 {
        let byte = b[i];
        i += 1;
        res |= ((byte & 0x7F) as usize) << shift;
        if (byte & 0x80) == 0 {
            return Some((res, i));
        }
        shift += 7;
    }
    None
}

fn parse_transport_payload_size(tmsg: &[u8]) -> Option<usize> {
    let mut i = 0;
    while i < tmsg.len() {
        let (tag, ni) = read_varint(tmsg, i)?;
        i = ni;
        if tag == 0x1A {
            let (plen, pstart) = read_varint(tmsg, i)?;
            let pend = (pstart + plen).min(tmsg.len());
            let mut pi = pstart;
            while pi < pend {
                let (ptag, npi) = read_varint(tmsg, pi)?;
                let (pval, npi2) = read_varint(tmsg, npi)?;
                pi = npi2;
                if ptag == 0x08 {
                    return Some(pval);
                }
            }
            return Some(0);
        } else {
            break;
        }
    }
    None
}

fn try_read_rtss_foreground_fps(snap: &mut TelemetrySnapshot) {
    if snap.fps_3d.is_some() {
        return;
    }
    unsafe {
        let wide = to_wide("RTSSSharedMemoryV2");
        let h_map = OpenFileMappingW(FILE_MAP_READ, 0, wide.as_ptr());
        if h_map.is_null() {
            return;
        }
        let view = MapViewOfFile(h_map, FILE_MAP_READ, 0, 0, 0);
        if view.is_null() {
            let _ = CloseHandle(h_map);
            return;
        }

        let base = view as *const u8;
        let hdr = std::slice::from_raw_parts(base, 36);
        let sig = read_u32(hdr, 0);
        if sig != RTSS_SIG_1 && sig != RTSS_SIG_2 {
            let _ = UnmapViewOfFile(view);
            let _ = CloseHandle(h_map);
            return;
        }

        let app_esz = read_u32(hdr, 8) as usize;
        let app_off = read_u32(hdr, 12) as usize;
        let app_cnt = (read_u32(hdr, 16) as usize).min(256);
        // Official RTSS_SHARED_MEMORY_APP_ENTRY:
        // +0:   DWORD dwProcessID
        // +4:   char  szName[MAX_PATH=260] (4..264)
        // +264: DWORD dwFlags (low byte = 3D API mask)
        // +268: DWORD dwTime0 (ms start of sample period)
        // +272: DWORD dwTime1 (ms end of sample period)
        // +276: DWORD dwFrames (frames rendered in [dwTime0..dwTime1])
        // +280: DWORD dwFrameTime (instantaneous frame time in microseconds)
        if app_esz < 284 || app_cnt == 0 {
            let _ = UnmapViewOfFile(view);
            let _ = CloseHandle(h_map);
            return;
        }

        let mut fg_pid: u32 = 0;
        let fg_hwnd = GetForegroundWindow();
        if !fg_hwnd.is_null() {
            let _ = GetWindowThreadProcessId(fg_hwnd, &mut fg_pid);
        }
        let now_tick = GetTickCount();

        let buf = std::slice::from_raw_parts(base, app_off + app_esz * app_cnt);
        // Best non-foreground active 3D game: (age_ms, fps, clean_game_tag)
        let mut best_bg_game: Option<(u32, f64, String)> = None;

        for i in 0..app_cnt {
            let ao = app_off + i * app_esz;
            let pid = read_u32(buf, ao);
            if pid == 0 || pid == std::process::id() {
                continue;
            }
            let flags = read_u32(buf, ao + 264);
            let t0 = read_u32(buf, ao + 268);
            let t1 = read_u32(buf, ao + 272);
            let frames = read_u32(buf, ao + 276);
            let frame_time_us = read_u32(buf, ao + 280);

            if t1 == 0 || (frames == 0 && frame_time_us == 0) {
                continue;
            }
            let age_ms = now_tick.wrapping_sub(t1);
            if age_ms > 2800 {
                continue;
            }

            // Prefer 1-second RTSS averaged framerate (matches RTSS/Afterburner OSD without 1-frame jitter)
            let dt_ms = t1.wrapping_sub(t0);
            let fps = if (150..=5000).contains(&dt_ms) && frames > 0 {
                (frames as f64) * 1000.0 / (dt_ms as f64)
            } else if frame_time_us > 0 {
                1_000_000.0 / (frame_time_us as f64)
            } else {
                continue;
            };

            if !(1.0..=1200.0).contains(&fps) {
                continue;
            }

            let full_path = decode_cstr_cp1252(&buf[ao + 4..ao + 264]);
            let file_name = full_path
                .rsplit(['\\', '/'])
                .next()
                .unwrap_or(&full_path)
                .to_ascii_uppercase();
            if is_non_game_desktop_process(&file_name) {
                continue;
            }

            let clean_tag = file_name
                .strip_suffix(".EXE")
                .unwrap_or(&file_name)
                .replace("-WIN64-SHIPPING", "")
                .replace("_WIN64", "")
                .to_string();

            if pid == fg_pid && fg_pid != 0 {
                snap.fps_3d = Some(fps);
                snap.fps_3d_app = Some(clean_tag);
                break;
            }

            if (flags & 0xFF) != 0 {
                let replace = match best_bg_game.as_ref() {
                    Some((best_age, _, _)) => age_ms < *best_age,
                    None => true,
                };
                if replace {
                    best_bg_game = Some((age_ms, fps, clean_tag));
                }
            }
        }

        if snap.fps_3d.is_none() {
            if let Some((_, fps, tag)) = best_bg_game {
                snap.fps_3d = Some(fps);
                snap.fps_3d_app = Some(tag);
            }
        }

        let _ = UnmapViewOfFile(view);
        let _ = CloseHandle(h_map);
    }
}

pub fn is_non_game_desktop_process(file_upper: &str) -> bool {
    const EXCLUDED: &[&str] = &[
        "ANTIGRAVITY",
        "CODE.EXE",
        "CHROME.EXE",
        "MSEDGE.EXE",
        "MSEDGEWEBVIEW",
        "WEBVIEW",
        "BROWSER",
        "FIREFOX.EXE",
        "BRAVE.EXE",
        "OPERA.EXE",
        "DISCORD",
        "SPOTIFY.EXE",
        "SLACK.EXE",
        "TEAMS.EXE",
        "EXPLORER.EXE",
        "SEARCHHOST",
        "SHELLEXPERIENCEHOST",
        "STARTMENUEXPERIENCEHOST",
        "APPLICATIONFRAMEHOST",
        "SYSTEMSETTINGS",
        "TASKMGR",
        "RAZER",
        "HYP.EXE",
        "HELPER",
        "SMARTPSS",
        "STEAM.EXE",
        "STEAMWEBHELPER",
        "EPICGAMESLAUNCHER",
        "EPICWEBHELPER",
        "BATTLE.NET",
        "FANCONTROL",
        "HWINFO",
        "TRCC",
        "CRASHREPORT",
        "OBS64.EXE",
        "NVIDIA OVERLAY",
        "NVIDIA SHARE",
    ];
    EXCLUDED.iter().any(|pat| file_upper.contains(pat))
}

fn query_primary_display_info() -> (Option<u32>, Option<(u32, u32)>, String) {
    unsafe {
        let mut devmode = [0u8; 256];
        // dmSize = 220 at byte offset 68 in DEVMODEW
        devmode[68..70].copy_from_slice(&220u16.to_le_bytes());
        if EnumDisplaySettingsW(null(), ENUM_CURRENT_SETTINGS, devmode.as_mut_ptr()) != 0 {
            let w = read_u32(&devmode, 172);
            let h = read_u32(&devmode, 176);
            let raw_hz = read_u32(&devmode, 184);
            let hz = if (24..=1000).contains(&raw_hz) { Some(raw_hz) } else { None };
            let res = if w >= 320 && h >= 200 { Some((w, h)) } else { None };
            let tag = match res {
                Some((rw, rh)) => {
                    let tier = if rw >= 3800 && rh >= 2000 {
                        "4K UHD"
                    } else if rw >= 3400 && rh >= 1400 {
                        "UWQHD"
                    } else if rw >= 2500 && rh >= 1400 {
                        "QHD 2K"
                    } else if rw >= 2500 && rh >= 1000 {
                        "UWFHD"
                    } else if rw == 1920 && rh == 1200 {
                        "WUXGA"
                    } else if rw >= 1900 && rh >= 1050 {
                        "FHD"
                    } else {
                        "MONITOR"
                    };
                    format!("{} · {}x{}", tier, rw, rh)
                }
                None => "MONITOR".to_string(),
            };
            return (hz, res, tag);
        }
        (None, None, "MONITOR".to_string())
    }
}

fn try_read_hwinfo_shared_mem(snap: &mut TelemetrySnapshot, collect_raw: bool) -> bool {
    for mapping_name in ["Global\\HWiNFO_SENS_SM2", "HWiNFO_SENS_SM2"] {
        unsafe {
            let wide = to_wide(mapping_name);
            let h_map = OpenFileMappingW(FILE_MAP_READ, 0, wide.as_ptr());
            if h_map.is_null() {
                continue;
            }
            let view = MapViewOfFile(h_map, FILE_MAP_READ, 0, 0, 0);
            if view.is_null() {
                let _ = CloseHandle(h_map);
                continue;
            }

            let base = view as *const u8;
            let header = std::slice::from_raw_parts(base, 44);
            let sig = read_u32(header, 0);
            if sig != HWINFO_SIG_LE {
                let _ = UnmapViewOfFile(view);
                let _ = CloseHandle(h_map);
                continue;
            }

            let sensor_off = read_u32(header, 20) as usize;
            let sensor_sz = read_u32(header, 24) as usize;
            let sensor_cnt = read_u32(header, 28) as usize;
            let reading_off = read_u32(header, 32) as usize;
            let reading_sz = read_u32(header, 36) as usize;
            let reading_cnt = read_u32(header, 40) as usize;

            if sensor_sz < 136 || reading_sz < 308 || sensor_cnt > 512 || reading_cnt > 16384 {
                let _ = UnmapViewOfFile(view);
                let _ = CloseHandle(h_map);
                continue;
            }

            let total_map_len = (reading_off + reading_sz * reading_cnt)
                .max(sensor_off + sensor_sz * sensor_cnt);
            let buf = std::slice::from_raw_parts(base, total_map_len);

            let mut sensor_names = Vec::with_capacity(sensor_cnt);
            for i in 0..sensor_cnt {
                let off = sensor_off + i * sensor_sz;
                let orig = decode_cstr_cp1252(&buf[off + 8..off + 136]);
                let user = if sensor_sz >= 264 {
                    decode_cstr_cp1252(&buf[off + 136..off + 264])
                } else {
                    String::new()
                };
                let name = if !user.is_empty() { user } else { orig.clone() };
                update_device_names_from_sensor(snap, &orig);
                sensor_names.push(name);
            }

            let mut ram_used_mb: Option<f64> = None;
            let mut ram_avail_mb: Option<f64> = None;

            for i in 0..reading_cnt {
                let off = reading_off + i * reading_sz;
                let r_type = read_u32(buf, off);
                let s_idx = read_u32(buf, off + 4) as usize;
                let lbl_orig = decode_cstr_cp1252(&buf[off + 12..off + 140]);
                let lbl_user = decode_cstr_cp1252(&buf[off + 140..off + 268]);
                let unit = decode_cstr_cp1252(&buf[off + 268..off + 284]);
                let val = read_f64(buf, off + 284);

                if !val.is_finite() {
                    continue;
                }

                let sensor_name = sensor_names
                    .get(s_idx)
                    .map(|s| s.as_str())
                    .unwrap_or("");
                let label = if !lbl_user.is_empty() { &lbl_user } else { &lbl_orig };

                if collect_raw {
                    snap.raw_readings.push(RawReading {
                        sensor_name: sensor_name.to_string(),
                        label: label.to_string(),
                        unit: unit.clone(),
                        value: val,
                        reading_type: r_type,
                    });
                }

                apply_hwinfo_reading(
                    snap,
                    sensor_name,
                    &lbl_orig,
                    label,
                    &unit,
                    r_type,
                    val,
                    &mut ram_used_mb,
                    &mut ram_avail_mb,
                );
            }

            if let (Some(used), Some(avail)) = (ram_used_mb, ram_avail_mb) {
                let tot = used + avail;
                if tot > 512.0 {
                    snap.ram_used_gb = Some(used / 1024.0);
                    snap.ram_total_gb = Some(tot / 1024.0);
                }
            }

            snap.sensor_count = reading_cnt;
            let _ = UnmapViewOfFile(view);
            let _ = CloseHandle(h_map);
            return reading_cnt > 0;
        }
    }
    false
}

fn try_read_hwinfo_registry_vsb(snap: &mut TelemetrySnapshot, collect_raw: bool) -> bool {
    unsafe {
        let subkey = to_wide("Software\\HWiNFO64\\VSB");
        let mut h_key: HKEY = null_mut();
        if RegOpenKeyExW(HKEY_CURRENT_USER, subkey.as_ptr(), 0, KEY_READ, &mut h_key) != 0
            || h_key.is_null()
        {
            return false;
        }

        let mut count = 0usize;
        let mut ram_used_mb: Option<f64> = None;
        let mut ram_avail_mb: Option<f64> = None;

        for idx in 0..256 {
            let Some(label) = reg_query_string(h_key, &format!("Label{}", idx)) else {
                if idx == 0 {
                    break;
                }
                continue;
            };
            let sensor = reg_query_string(h_key, &format!("Sensor{}", idx)).unwrap_or_default();
            let raw_str = reg_query_string(h_key, &format!("ValueRaw{}", idx))
                .or_else(|| reg_query_string(h_key, &format!("Value{}", idx)))
                .unwrap_or_default();
            let val_with_unit = reg_query_string(h_key, &format!("Value{}", idx)).unwrap_or_default();

            let Some(val) = parse_first_f64(&raw_str).or_else(|| parse_first_f64(&val_with_unit)) else {
                continue;
            };

            let unit = extract_unit(&val_with_unit);
            let r_type = infer_reading_type(&unit, &label);

            update_device_names_from_sensor(snap, &sensor);

            if collect_raw {
                snap.raw_readings.push(RawReading {
                    sensor_name: sensor.clone(),
                    label: label.clone(),
                    unit: unit.clone(),
                    value: val,
                    reading_type: r_type,
                });
            }

            apply_hwinfo_reading(
                snap,
                &sensor,
                &label,
                &label,
                &unit,
                r_type,
                val,
                &mut ram_used_mb,
                &mut ram_avail_mb,
            );
            count += 1;
        }

        let _ = RegCloseKey(h_key);
        snap.sensor_count = count;
        count > 0
    }
}

fn update_device_names_from_sensor(snap: &mut TelemetrySnapshot, sensor_header: &str) {
    let up = sensor_header.to_ascii_uppercase();
    if up.starts_with("CPU [") {
        let parts: Vec<&str> = sensor_header.split(':').map(|s| s.trim()).collect();
        if parts.len() >= 2 && !parts[1].is_empty() {
            let (vend, cname) = clean_cpu_display_name(parts[1]);
            snap.cpu_vendor = vend;
            snap.cpu_name = cname;
        }
    } else if up.starts_with("GPU [") && snap.gpu_name == "GPU" {
        let parts: Vec<&str> = sensor_header.split(':').map(|s| s.trim()).collect();
        if parts.len() >= 2 && !parts[1].is_empty() {
            snap.gpu_name = clean_gpu_display_name(parts[1]);
            let p_up = parts[1].to_ascii_uppercase();
            if p_up.contains("NVIDIA") || p_up.contains("GEFORCE") || p_up.contains("RTX") || p_up.contains("GTX") {
                snap.gpu_vendor = "NVIDIA".to_string();
            } else if p_up.contains("AMD") || p_up.contains("RADEON") {
                snap.gpu_vendor = "AMD".to_string();
            } else if p_up.contains("INTEL") || p_up.contains("ARC") || p_up.contains("IRIS") {
                snap.gpu_vendor = "INTEL".to_string();
            }
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn apply_hwinfo_reading(
    snap: &mut TelemetrySnapshot,
    sensor_name: &str,
    lbl_orig: &str,
    lbl_display: &str,
    unit: &str,
    r_type: u32,
    val: f64,
    ram_used_mb: &mut Option<f64>,
    ram_avail_mb: &mut Option<f64>,
) {
    let s_up = sensor_name.to_ascii_uppercase();
    let l_up = format!("{} {}", lbl_orig, lbl_display).to_ascii_uppercase();
    let u_up = unit.to_ascii_uppercase();

    let is_cpu_sensor = s_up.contains("CPU") || s_up.contains("CORE");
    let is_gpu_sensor =
        s_up.contains("GPU") || s_up.contains("GEFORCE") || s_up.contains("RADEON") || s_up.contains("ARC");

    match r_type {
        // 1 = Temperature
        1 => {
            if is_cpu_sensor {
                if l_up.contains("TJMAX") || l_up.contains("DISTANCIA") {
                    if (0.0..=2.0).contains(&val) {
                        snap.cpu_throttling = true;
                    }
                    return;
                }
                if l_up.contains("PACKAGE")
                    || l_up.contains("PAQUETE")
                    || l_up.contains("TCTL")
                    || l_up.contains("TDIE")
                    || l_up.contains("CORE MAX")
                {
                    snap.cpu_temp_c = Some(val);
                } else if snap.cpu_temp_c.is_none() {
                    snap.cpu_temp_c = Some(val);
                }
            } else if is_gpu_sensor {
                if l_up.contains("HOT SPOT") || l_up.contains("HOTSPOT") || l_up.contains("JUNCTION") {
                    if l_up.contains("MEM") {
                        snap.gpu_mem_temp_c = Some(val);
                    } else {
                        snap.gpu_hotspot_c = Some(val);
                    }
                } else if l_up.contains("MEMORY") || l_up.contains("MEMORIA") || l_up.contains("VRAM") {
                    snap.gpu_mem_temp_c = Some(val);
                } else if l_up.contains("GPU TEMPERATURE")
                    || l_up.contains("TEMPERATURA DE LA GPU")
                    || snap.gpu_temp_c.is_none()
                {
                    snap.gpu_temp_c = Some(val);
                }
            } else if l_up.contains("LIQUID")
                || l_up.contains("COOLANT")
                || l_up.contains("WATER")
                || l_up.contains("LÍQUIDO")
                || l_up.contains("LIQUIDO")
                || s_up.contains("AIO")
            {
                snap.liquid_or_drive_temp_c = Some(val);
                snap.liquid_is_coolant = true;
            } else if l_up.contains("MOTHERBOARD")
                || l_up.contains("PLACA BASE")
                || l_up.contains("SYSTEM")
                || l_up.contains("SISTEMA")
            {
                if snap.mobo_temp_c.is_none() {
                    snap.mobo_temp_c = Some(val);
                }
            } else if s_up.contains("S.M.A.R.T") || s_up.contains("DRIVE") || l_up.contains("DRIVE") {
                if snap.disk_max_temp_c.map_or(true, |cur| val > cur) {
                    snap.disk_max_temp_c = Some(val);
                }
                if snap.liquid_or_drive_temp_c.is_none() {
                    snap.liquid_or_drive_temp_c = Some(val);
                }
            }
        }
        // 2 = Voltage (V)
        2 => {
            if !is_cpu_sensor && !is_gpu_sensor {
                if l_up.contains("+12V") || l_up.trim().starts_with("12V") {
                    snap.volt_12v = Some(val);
                } else if (l_up.contains("+5V") || l_up.trim().starts_with("5V")) && !l_up.contains("5VSB") && !l_up.contains("STANDBY") {
                    snap.volt_5v = Some(val);
                } else if (l_up.contains("+3.3V") || l_up.contains("3VCC")) && !l_up.contains("3VSB") {
                    snap.volt_3v3 = Some(val);
                } else if l_up.contains("VBAT") || l_up.contains("CMOS") || l_up.contains("BATTERY") || l_up.contains("BATERÍA") {
                    snap.volt_cmos_3v = Some(val);
                }
            }
        }
        // 3 = Fan RPM
        3 => {
            if val <= 0.0 {
                return;
            }
            if l_up.contains("PUMP") || l_up.contains("AIO") || l_up.contains("BOMBA") || l_up.contains("WATER") {
                snap.pump_rpm = Some(val);
            } else if is_gpu_sensor || l_up.contains("GPU") {
                snap.gpu_fan_rpm = Some(val);
            } else if l_up.contains("CHA") || l_up.contains("SYS") || l_up.contains("CASE") {
                snap.chassis_fan_rpm = Some(val);
            } else if l_up.contains("CPU") || snap.cpu_fan_rpm.is_none() {
                snap.cpu_fan_rpm = Some(val);
            }
        }
        // 5 = Power (W)
        5 => {
            if is_cpu_sensor
                && (l_up.contains("PACKAGE")
                    || l_up.contains("PAQUETE")
                    || l_up.contains("CPU POWER")
                    || snap.cpu_power_w.is_none())
            {
                if l_up.contains("PACKAGE") || l_up.contains("PAQUETE") || snap.cpu_power_w.is_none() {
                    snap.cpu_power_w = Some(val);
                }
            } else if is_gpu_sensor
                && (l_up.contains("GPU POWER")
                    || l_up.contains("TOTAL")
                    || l_up.contains("BOARD")
                    || l_up.contains("POTENCIA")
                    || snap.gpu_power_w.is_none())
            {
                if l_up.contains("GPU POWER") || l_up.contains("POTENCIA DE LA GPU") || snap.gpu_power_w.is_none() {
                    snap.gpu_power_w = Some(val);
                }
            }
        }
        // 6 = Clock (MHz)
        6 => {
            if is_cpu_sensor && (l_up.contains("CORE") || l_up.contains("NÚCLEO") || l_up.contains("NUCLEO")) {
                if !l_up.contains("EFFECTIVE") || snap.cpu_clock_mhz.is_none() {
                    let cur = snap.cpu_clock_mhz.unwrap_or(0.0);
                    if val > cur && val < 10_000.0 {
                        snap.cpu_clock_mhz = Some(val);
                    }
                }
            } else if is_gpu_sensor
                && (l_up.contains("GPU CLOCK")
                    || l_up.contains("CORE")
                    || l_up.contains("RELOJ DE GPU")
                    || snap.gpu_clock_mhz.is_none())
                && !l_up.contains("MEMORY")
                && !l_up.contains("MEMORIA")
                && !l_up.contains("VIDEO")
            {
                snap.gpu_clock_mhz = Some(val);
            }
        }
        // 7 = Usage / Percentage (%)
        7 => {
            if l_up.contains("TOTAL CPU USAGE")
                || l_up.contains("USO TOTAL DE LA CPU")
                || l_up.contains("TOTAL CPU UTILITY")
            {
                snap.cpu_usage_pct = Some(val.clamp(0.0, 100.0));
            } else if is_gpu_sensor && l_up.contains("FAN") {
                snap.gpu_fan_pct = Some(val.clamp(0.0, 100.0));
            } else if l_up.contains("CPU") && l_up.contains("FAN") {
                snap.cpu_fan_pct = Some(val.clamp(0.0, 100.0));
            } else if (l_up.contains("CHA") || l_up.contains("SYS")) && l_up.contains("FAN") {
                snap.chassis_fan_pct = Some(val.clamp(0.0, 100.0));
            } else if is_gpu_sensor
                && (l_up.contains("GPU CORE LOAD")
                    || l_up.contains("CARGA DEL NÚCLEO")
                    || l_up.contains("GPU D3D USAGE")
                    || (l_up.contains("GPU") && l_up.contains("LOAD") && snap.gpu_usage_pct.is_none()))
            {
                if l_up.contains("GPU CORE LOAD") || snap.gpu_usage_pct.is_none() {
                    snap.gpu_usage_pct = Some(val.clamp(0.0, 100.0));
                }
            } else if l_up.contains("PHYSICAL MEMORY LOAD") || l_up.contains("CARGA DE MEMORIA FÍSICA") {
                snap.ram_usage_pct = Some(val.clamp(0.0, 100.0));
            }
        }
        // 8 = Other (Flags, FPS, MB/GB, Fan %)
        _ => {
            if is_cpu_sensor && (l_up.contains("THERMAL THROTTLING") || l_up.contains("ESTRANGULAMIENTO TÉRMICO")) {
                if val >= 0.5 {
                    snap.cpu_throttling = true;
                }
            } else if u_up == "%" && l_up.contains("FAN") {
                if is_gpu_sensor || l_up.contains("GPU") {
                    snap.gpu_fan_pct = Some(val.clamp(0.0, 100.0));
                } else if l_up.contains("CPU") {
                    snap.cpu_fan_pct = Some(val.clamp(0.0, 100.0));
                } else if l_up.contains("CHA") || l_up.contains("SYS") {
                    snap.chassis_fan_pct = Some(val.clamp(0.0, 100.0));
                }
            } else if l_up.contains("FRAMERATE") || l_up.contains("FRAME RATE") || u_up == "FPS" {
                if val > 0.0 && val < 5000.0 {
                    snap.fps_3d = Some(val);
                }
            } else if is_gpu_sensor
                && (l_up.contains("D3D MEMORY DEDICATED")
                    || l_up.contains("GPU MEMORY ALLOCATED")
                    || l_up.contains("MEMORIA DEDICADA")
                    || l_up.contains("MEMORIA DE GPU ASIGNADA"))
            {
                let mb = if u_up.contains("GB") { val * 1024.0 } else { val };
                if l_up.contains("DEDICATED") || l_up.contains("DEDICADA") || snap.gpu_vram_mb.is_none() {
                    snap.gpu_vram_mb = Some(mb);
                }
            } else if l_up.contains("PHYSICAL MEMORY USED") || l_up.contains("MEMORIA FÍSICA UTILIZADA") {
                *ram_used_mb = Some(if u_up.contains("GB") { val * 1024.0 } else { val });
            } else if l_up.contains("PHYSICAL MEMORY AVAILABLE") || l_up.contains("MEMORIA FÍSICA DISPONIBLE") {
                *ram_avail_mb = Some(if u_up.contains("GB") { val * 1024.0 } else { val });
            }
        }
    }
}

fn try_read_mahm_fallback(snap: &mut TelemetrySnapshot) -> bool {
    unsafe {
        let wide = to_wide("MAHMSharedMemory");
        let h_map = OpenFileMappingW(FILE_MAP_READ, 0, wide.as_ptr());
        if h_map.is_null() {
            return false;
        }
        let view = MapViewOfFile(h_map, FILE_MAP_READ, 0, 0, 0);
        if view.is_null() {
            let _ = CloseHandle(h_map);
            return false;
        }

        let base = view as *const u8;
        let hdr = std::slice::from_raw_parts(base, 32);
        let sig = read_u32(hdr, 0);
        if sig != MAHM_SIG_1 && sig != MAHM_SIG_2 {
            let _ = UnmapViewOfFile(view);
            let _ = CloseHandle(h_map);
            return false;
        }

        let header_sz = read_u32(hdr, 8) as usize;
        let num_entries = read_u32(hdr, 12) as usize;
        let entry_sz = read_u32(hdr, 16) as usize;
        let num_gpus = read_u32(hdr, 24) as usize;
        let gpu_entry_sz = read_u32(hdr, 28) as usize;

        if entry_sz < 1304 || num_entries > 512 {
            let _ = UnmapViewOfFile(view);
            let _ = CloseHandle(h_map);
            return false;
        }

        let total_len = header_sz + num_entries * entry_sz + num_gpus * gpu_entry_sz;
        let buf = std::slice::from_raw_parts(base, total_len);

        for i in 0..num_entries {
            let off = header_sz + i * entry_sz;
            let name = decode_cstr_cp1252(&buf[off..off + 260]);
            let val = f32::from_le_bytes([
                buf[off + 1300],
                buf[off + 1301],
                buf[off + 1302],
                buf[off + 1303],
            ]) as f64;
            if !val.is_finite() || val.abs() > 1.0e9 {
                continue;
            }

            match name.to_ascii_uppercase().as_str() {
                "GPU TEMPERATURE" | "GPU1 TEMPERATURE" => {
                    if snap.gpu_temp_c.is_none() {
                        snap.gpu_temp_c = Some(val);
                    }
                }
                "GPU USAGE" | "GPU1 USAGE" => {
                    if snap.gpu_usage_pct.is_none() {
                        snap.gpu_usage_pct = Some(val);
                    }
                }
                "CORE CLOCK" | "GPU1 CORE CLOCK" => {
                    if snap.gpu_clock_mhz.is_none() {
                        snap.gpu_clock_mhz = Some(val);
                    }
                }
                "MEMORY USAGE" | "GPU1 MEMORY USAGE" => {
                    if snap.gpu_vram_mb.is_none() {
                        snap.gpu_vram_mb = Some(val);
                    }
                }
                "POWER" | "GPU1 POWER" => {
                    if val > 0.5 && snap.gpu_power_w.is_none() {
                        snap.gpu_power_w = Some(val);
                    }
                }
                "FAN SPEED" | "GPU1 FAN SPEED" => {
                    if (0.0..=100.0).contains(&val) && snap.gpu_fan_pct.is_none() {
                        snap.gpu_fan_pct = Some(val);
                    }
                }
                "FAN TACHOMETER" | "GPU1 FAN TACHOMETER" => {
                    if val > 0.0 && snap.gpu_fan_rpm.is_none() {
                        snap.gpu_fan_rpm = Some(val);
                    }
                }
                "TEMP LIMIT" | "GPU1 TEMP LIMIT" => {
                    if val >= 0.5 {
                        snap.gpu_throttling = true;
                    }
                }
                "CPU TEMPERATURE" => {
                    if val > 0.0 && val < 130.0 {
                        if snap.cpu_temp_c.is_none() {
                            snap.cpu_temp_c = Some(val);
                        }
                        if val >= 97.0 {
                            snap.cpu_throttling = true;
                        }
                    }
                }
                "CPU USAGE" => {
                    if (0.0..=100.0).contains(&val) && snap.cpu_usage_pct.is_none() {
                        snap.cpu_usage_pct = Some(val);
                    }
                }
                "CPU CLOCK" => {
                    if val > 100.0 && snap.cpu_clock_mhz.is_none() {
                        snap.cpu_clock_mhz = Some(val);
                    }
                }
                "CPU POWER" => {
                    if val > 0.5 && snap.cpu_power_w.is_none() {
                        snap.cpu_power_w = Some(val);
                    }
                }
                _ => {}
            }
        }

        if num_gpus > 0 && gpu_entry_sz >= 780 && snap.gpu_name == "GPU" {
            let gpu_off = header_sz + num_entries * entry_sz;
            let dev = decode_cstr_cp1252(&buf[gpu_off + 520..gpu_off + 780]);
            if !dev.is_empty() {
                snap.gpu_name = clean_brand(&dev);
            }
        }

        let _ = UnmapViewOfFile(view);
        let _ = CloseHandle(h_map);
        true
    }
}

fn read_cpu_brand_and_vendor() -> (String, String) {
    unsafe {
        let subkey = to_wide("HARDWARE\\DESCRIPTION\\System\\CentralProcessor\\0");
        let mut h_key: HKEY = null_mut();
        if RegOpenKeyExW(HKEY_LOCAL_MACHINE, subkey.as_ptr(), 0, KEY_READ, &mut h_key) != 0
            || h_key.is_null()
        {
            return ("CPU".to_string(), "CPU".to_string());
        }
        let val = reg_query_string(h_key, "ProcessorNameString").unwrap_or_else(|| "CPU".to_string());
        let _ = RegCloseKey(h_key);
        clean_cpu_display_name(&val)
    }
}

fn clean_brand(s: &str) -> String {
    clean_gpu_display_name(s)
}

fn format_drive_capacity_short(bytes: u64) -> String {
    if bytes == 0 {
        return String::new();
    }
    // Storage vendors label decimal TB/GB (1 TB = 1_000_000_000_000 B)
    let gb_dec = (bytes as f64) / 1_000_000_000.0;
    if gb_dec >= 960.0 {
        let tb = gb_dec / 1000.0;
        if (tb - tb.round()).abs() < 0.14 {
            format!("{:.0}TB", tb.round())
        } else {
            format!("{:.1}TB", tb)
        }
    } else if gb_dec >= 16.0 {
        format!("{:.0}GB", gb_dec.round())
    } else {
        String::new()
    }
}

fn combine_vendor_and_product(vid: &str, pid: &str) -> String {
    let v = vid
        .trim()
        .trim_matches(|c: char| c == '_' || c == '-')
        .to_string();
    let p = pid.trim();
    let v_up = v.to_ascii_uppercase();
    if v.is_empty()
        || v_up == "ATA"
        || v_up == "NVME"
        || v_up == "GENERIC"
        || v_up == "STANDARD"
        || p.to_ascii_uppercase().starts_with(&v_up)
    {
        p.to_string()
    } else {
        format!("{} {}", v, p)
    }
}

fn format_drive_display_label(
    raw: &str,
    idx: u8,
    letter_opt: Option<&str>,
    cap_tag: &str,
) -> String {
    let cleaned = raw
        .replace("SCSI Disk Device", "")
        .replace("ATA Device", "")
        .replace("Samsung SSD ", "SAMSUNG ")
        .replace('_', " ");
    let mut base = cleaned.split_whitespace().collect::<Vec<_>>().join(" ");
    // Only strip trailing "-XXXXXX" OEM revision suffix if the base before '-' is >= 8 chars
    if let Some((left, right)) = base.rsplit_once('-') {
        let r_trim = right.trim();
        let looks_like_cap = r_trim.ends_with("GB") || r_trim.ends_with("TB") || r_trim.ends_with("G");
        if left.trim().len() >= 8 && !looks_like_cap && r_trim.len() >= 4 {
            base = left.trim().to_string();
        }
    }
    if base.is_empty() {
        base = format!("DISCO {}", idx);
    }
    let up = base.to_ascii_uppercase();
    let has_cap_in_name = up.contains("TB") || up.contains("GB") || up.ends_with("0G") || up.ends_with("2G") || up.ends_with("6G");
    let with_cap = if !cap_tag.is_empty() && !has_cap_in_name {
        format!("{} {}", base, cap_tag)
    } else {
        base
    };
    let max_model_chars = if letter_opt.is_some() { 19 } else { 24 };
    let short_m: String = with_cap.chars().take(max_model_chars).collect();
    match letter_opt.filter(|s| !s.is_empty()) {
        Some(let_s) => format!("[{}] {}", let_s, short_m.trim()),
        None => short_m.trim().to_string(),
    }
}

unsafe fn reg_query_string(h_key: HKEY, name: &str) -> Option<String> {
    let wname = to_wide(name);
    let mut val_type: u32 = 0;
    let mut byte_len: u32 = 0;
    if RegQueryValueExW(
        h_key,
        wname.as_ptr(),
        null(),
        &mut val_type,
        null_mut(),
        &mut byte_len,
    ) != 0
        || (val_type != REG_SZ && val_type != REG_EXPAND_SZ)
        || byte_len < 2
    {
        return None;
    }

    let mut buf = vec![0u8; byte_len as usize];
    if RegQueryValueExW(
        h_key,
        wname.as_ptr(),
        null(),
        &mut val_type,
        buf.as_mut_ptr(),
        &mut byte_len,
    ) != 0
    {
        return None;
    }

    let u16_cnt = (byte_len as usize) / 2;
    let mut wide = Vec::with_capacity(u16_cnt);
    for i in 0..u16_cnt {
        let ch = u16::from_le_bytes([buf[i * 2], buf[i * 2 + 1]]);
        if ch == 0 {
            break;
        }
        wide.push(ch);
    }
    Some(String::from_utf16_lossy(&wide).trim().to_string())
}

fn read_u32(b: &[u8], off: usize) -> u32 {
    u32::from_le_bytes([b[off], b[off + 1], b[off + 2], b[off + 3]])
}

fn read_f64(b: &[u8], off: usize) -> f64 {
    f64::from_le_bytes([
        b[off],
        b[off + 1],
        b[off + 2],
        b[off + 3],
        b[off + 4],
        b[off + 5],
        b[off + 6],
        b[off + 7],
    ])
}

fn decode_cstr_cp1252(bytes: &[u8]) -> String {
    let end = bytes.iter().position(|&b| b == 0).unwrap_or(bytes.len());
    let slice = &bytes[..end];
    if let Ok(utf8) = std::str::from_utf8(slice) {
        return utf8.trim().to_string();
    }
    slice.iter().map(|&b| b as char).collect::<String>().trim().to_string()
}

fn parse_first_f64(s: &str) -> Option<f64> {
    let normalized = s.replace(',', ".");
    let mut num_str = String::new();
    let mut started = false;
    for ch in normalized.chars() {
        if ch.is_ascii_digit() || (ch == '.' && started) || ((ch == '-' || ch == '+') && !started) {
            num_str.push(ch);
            started = true;
        } else if started {
            break;
        }
    }
    num_str.parse::<f64>().ok()
}

fn extract_unit(s: &str) -> String {
    s.trim()
        .trim_start_matches(|c: char| {
            c.is_ascii_digit() || c == '.' || c == ',' || c == '-' || c == '+' || c == ' '
        })
        .trim()
        .to_string()
}

fn infer_reading_type(unit: &str, label: &str) -> u32 {
    let u = unit.to_ascii_uppercase();
    let l = label.to_ascii_uppercase();
    if u.contains('C') && (u.contains('°') || u == "C") {
        1
    } else if u == "V" {
        2
    } else if u == "RPM" {
        3
    } else if u == "W" {
        5
    } else if u == "MHZ" || u == "GHZ" {
        6
    } else if u == "%" && !l.contains("FAN") {
        7
    } else {
        8
    }
}
