# Thermalright OLED Telemetry & RTSP/P2P Camera HUD (`87AD:70DB`)

> **Disclaimer:** Independent open-source community project (**MIT License**). Not affiliated with, sponsored by, or endorsed by Thermalright, NVIDIA, Intel, or Dahua.

An ultra-lightweight, 100% native **Rust** engine for driving **Thermalright AMOLED / LCD USB displays (`USB\VID_87AD&PID_70DB`)** on Windows 10/11 — purpose-built for the curved **Thermalright Wonder Vision 6.67" AMOLED (`2400×1080` @ 60 Hz, USB 2.0 `SSCRM-V3` wire protocol at `1600×720`)** — replacing the official *TRCC* software with **24/7 direct silicon & kernel telemetry**, **5 interchangeable HUD designs**, **GPU-accelerated live IP camera (`RTSP` / `Dahua P2P`) and local video streaming**, and **zero continuous disk writes (`0 bytes` SSD wear)**.

![HUD 4 Live Showcase with Video Stream Background](assets/hud4_live_showcase.png)

---

## Table of Contents

1. [Why This Project Exists (Engineering Around the `87AD:70DB` USB 2.0 Protocol)](#1-why-this-project-exists-engineering-around-the-87ad70db-usb-20-protocol)
2. [Complete Screen Anatomy & Hardware Sensors Used (`①` to `⑫`)](#2-complete-screen-anatomy--hardware-sensors-used--to-)
3. [Intelligent Hardware Diagnostics & Alert System (`STATES`)](#3-intelligent-hardware-diagnostics--alert-system-states)
4. [The 5 Interchangeable HUD Designs](#4-the-5-interchangeable-hud-designs)
5. [The 7 Display Modes & Camera / Video Sources](#5-the-7-display-modes--camera--video-sources)
6. [Advanced Features, OLED Protection & Extra Controls](#6-advanced-features-oled-protection--extra-controls)
7. [System Tray Interactive Context Menu](#7-system-tray-interactive-context-menu)
8. [Quick Installation & System Requirements](#8-quick-installation--system-requirements)
9. [Full `config.toml` Reference & CLI Flags](#9-full-configtoml-reference--cli-flags)
10. [Building from Source](#10-building-from-source)

---

## 1. Why This Project Exists (Engineering Around the `87AD:70DB` USB 2.0 Protocol)

While the **Thermalright Wonder Vision** features a sharp **2K AMOLED panel (`2400×1080`, 60 Hz)**, its internal USB controller (`SSCRM-V3`, `PM=64 / SUB=32`) communicates over **USB 2.0 High-Speed** by receiving a `64-byte` command header followed by a JPEG payload at **`1600×720`** wire resolution:

- **Eliminating MCU SRAM Watchdog Reboots:** Pushing high-rate video frames with JPEG payloads exceeding `~93 KB` overflows the display controller's internal SRAM buffer and triggers a 2-second hardware watchdog reboot. This engine dynamically regulates SIMD `4:2:0` JPEG quantization frame-by-frame to keep video/camera packets strictly within a safe **`50–68 KB`** window while enforcing the minimum `16 ms` WinUSB transfer cycle for rock-solid **24/7 uptime**.
- **`2 Hz` Premultiplied RGBA Vector HUD Cache:** Instead of re-rasterizing vector panels and glyphs 15–30 times per second on top of live video, the HUD overlay is rendered into a cached transparent `RGBA` layer only when telemetry updates (`2 Hz`) and alpha-composited onto GPU-decoded video frames in `< 0.4 ms`.
- **Zero SSD / NVMe Wear (`0 bytes` continuous disk I/O):** All diagnostic ring buffers (`RAM_LOG`), kernel FPS traces (`EVENT_TRACE_REAL_TIME_MODE`), disk performance counters, and decoded video pipes run **100% in RAM**.
- **No Paid Licenses or 12-Hour Limits:** Requires neither *AIDA64* nor *HWiNFO64 Pro* (whose free shared memory expires every 12 hours). Telemetry is queried directly from official GPU drivers, CPU MSRs, Super I/O registers, and native Windows kernel APIs.

---

## 2. Complete Screen Anatomy & Hardware Sensors Used (`①` to `⑫`)

The annotated diagram below details all **12 functional zones** of **`HUD 4` (Tactical Open-Center Cockpit)**, what each module displays, and the exact hardware register, driver DLL, or kernel API powering it:

![Numbered Screen Anatomy Guide for HUD 4](assets/hud4_annotated_guide.png)

### `①` Active Source Badge & Motherboard ATX / CMOS Voltage Rails (Top-Left)
- **What it displays:**
  - Live emerald status dot with the active `RTSP` camera name, `NVR P2P` channel, local video badge, or `KERNEL TELEMETRY // 24/7`.
  - **Line 1 (ATX Power Rails):** Real-time **`+3.3V`**, **`+5V`**, and **`+12V`** motherboard voltage readings.
  - **Line 2 (Board Health):** **`BAT CMOS` (`3V` CR2032 battery)** voltage and physical motherboard temperature (**`MB °C`**).
- **Sensors & data sources used:**
  - **Direct Super I/O Silicon Access:** Queries the motherboard Super I/O controller (such as **Nuvoton `NCT6798D`**, Bank 4 on LPC ports `0x0295 / 0x0296`, synchronized via the global hardware mutex `Global\Access_ISABUS.HTP.Method`) through the signed `\\.\PawnIO` kernel driver (`LpcIO.bin`), applying exact hardware scaling registers (`0x83` `+3.3V`, `0x81` `+5V`, `0x84` `+12V`, `0x88` `VBAT CMOS 3V`).
  - **Automatic Fallback:** Seamlessly fuses readings from *FanControl* (`\\.\pipe\FanControl`) or *HWiNFO64* (Shared Memory / non-expiring Gadget Registry `HKCU\Software\HWiNFO64\VSB`) when available.

### `②` Dynamic System Health & Alert Box (`STATES: OK`)
- **What it displays:** Real-time hardware status module embedded in the top-left wing. Displays **`OK`** in emerald green under nominal conditions, and automatically shifts color, border glow, and status code to **Amber (Warning)** or **Coral Red (Critical)** whenever an electrical or thermal anomaly is detected *(see full threshold table in [Section 3](#3-intelligent-hardware-diagnostics--alert-system-states))*.

### `③` System RAM Telemetry (Top-Center Trapezoid — Left Section)
- **What it displays:** Used physical memory in `GB` (`31 px` bold), total installed RAM, utilization percentage, and a 24-segment cyan-to-violet LED bar.
- **Sensors & data sources used:** Native Win32 kernel `GlobalMemoryStatusEx` (`ullTotalPhys`, `ullAvailPhys`, `dwMemoryLoad`).

### `④` Primary Display Refresh Rate (`Hz`) & Giant Live 3D `FPS` Counter (`60 px`)
- **What it displays:**
  - **On Desktop (no active 3D game):** Displays your primary monitor's live refresh rate in crisp white/cyan (e.g., **`240 Hz` · `MONITOR 2K`**).
  - **In 3D Games:** Automatically switches to **Gold** to show **instantaneous real-time 3D FPS** alongside the cleaned executable tag (e.g., `3D · CYBERPUNK`, `3D · ZENLESSZONE`), automatically excluding browsers, IDEs, and desktop helper processes.
- **Sensors & data sources used:**
  - **Direct In-RAM Windows Kernel ETW:** Subscribes to `Microsoft-Windows-DXGI` (`Event 42: Present::Start`, filtering out `DXGI_PRESENT_TEST` occlusion probes) and `Microsoft-Windows-D3D9` (`Event 1: Present::Start`), isolating the primary high-throughput `IDXGISwapChain` pointer per process with **zero DLL injection** and **100% anti-cheat compatibility**.
  - **Pure OpenGL Fallback:** Automatically reads `RTSSSharedMemoryV2` (*RivaTuner Statistics Server*) if a legacy pure-OpenGL title runs outside DXGI.
  - **Desktop Refresh Rate:** `EnumDisplaySettingsW(ENUM_CURRENT_SETTINGS)`.

### `⑤` Frame Pacing Module: Equal-Size `FRAMETIME (ms)` + `1% LOW (10s)` (`36 px`)
- **What it displays:** Two side-by-side hero columns (`36 px` bold) to the right of the vertical divider:
  1. **`FRAMETIME` (`ms`):** Exact frame delivery interval in milliseconds (e.g., `4.2 ms` @ 240 FPS, `7.7 ms` @ 130 FPS, `16.7 ms` @ 60 FPS).
  2. **`1% LOW · 10s` (in-game) / `1% LOW · DWM` (on desktop):** True average framerate of the **slowest 1% of rendered frames over a rolling 10-second window** (standard *MSI Afterburner / RTSS* frame-count definition, chronologically merging per-CPU ETW buffers across all logical processor threads via `QueryPerformanceCounter`).
  - **Dynamic Fluidity Semaphore:** Colors the `1% LOW` readout in **Mint Green** when `≥ 78%` of current FPS (buttery smooth), **Amber** between `55%–78%`, and **Coral Red** below `55%` (heavy micro-stuttering).
  - **Desktop Compositor Tracking (`DWM`):** When no 3D game is open, measures real Windows 11 Desktop Window Manager (`dwm.exe`) composition smoothness while ignoring intentional idle VSync pauses on static screens.

### `⑥` Fan Power PWM Percentages (Top-Right Wing)
- **What it displays:** Real-time PWM duty cycle (`0%–100%`) and individual segmented bars for all three thermal zones:
  - **`CPU`** (CPU cooler / AIO pump) in cyan.
  - **`CHA`** (Chassis / case fans) in emerald green.
  - **`GPU`** (Graphics card fans) in magenta.
- **Sensors & data sources used:**
  - **`GPU %`:** Direct `nvml.dll` (`nvmlDeviceGetFanSpeed_v2`).
  - **`CPU %` & `CHA %`:** Direct *FanControl* in-RAM Named Pipe (`\\.\pipe\FanControl` `/SensorsRPC/GetAllSensors`), with automatic RPM-to-duty fallback if only tachometer RPMs are available.

### `⑦` Left Main Wing: `[01] CPU` (Temperature, `Usage %`, `Watts`, `Vcore` & Clock)
- **What it displays:** Clean processor name, live boost clock in **`GHz`**, three large telemetry blocks (`53 px / 51 px / 49 px`) with 24-segment LED bars, real-time **`Vcore`** readout beneath `WATTS`, and a rolling CPU load sparkline:
  - **`TEMP` (`53 px`):** Silicon package temperature in `°C` (shifts to amber `≥ 73 °C` and red `≥ 85 °C`).
  - **`USO %` (`51 px`):** Total logical processor utilization.
  - **`WATTS` (`49 px`) + `Vcore`:** Real CPU package power draw in Watts + live core voltage (e.g., `1.016V`).
- **Sensors & data sources used:**
  - **Direct Intel RAPL & Thermal MSRs:** Queries `MSR 0x606` (power unit), `MSR 0x611` (`MSR_PKG_ENERGY_STATUS` energy counter), `MSR 0x1A2` (`TjMax`), and `MSR 0x19C` (`IA32_THERM_STATUS` + hardware `PROCHOT` thermal throttling bit) directly via `\\.\PawnIO` (`IntelMSR.bin`).
  - **`Vcore`:** Super I/O Bank 4 register `0x80` (`× 0.008 V`).
  - **`Usage %`:** Native Win32 kernel scheduler times (`GetSystemTimes`).

### `⑧` Sculpted `#000000` Left Punch-Hole Stealth Cove
- **What it does:** The 6.67" AMOLED panel inside the Thermalright Wonder Vision originates from a smartphone OLED substrate that has a **physical circular punch-hole** near the left edge (centered at wire coordinates `x ≈ 36, y = 360, radius ≈ 25 px`).
- Instead of wasting an entire `76 px` vertical strip down the left side of the screen (as official software does by shrinking the resolution), `[01] CPU` integrates a **custom-chamfered `45°` `#000000` stealth cove across `x = 0..71, y = 322..404`** right below the `WATTS` bar and cleanly indents the CPU sparkline beside it — utilizing **100% of the active panel width and height** with zero obscured numbers *(an optional full-strip mask `hide_camera_hole = true` is also available)*.

### `⑨` Right Main Wing: `[02] GPU` with Side-by-Side Multi-Diode Temperatures
- **What it displays:** GPU model name, live core clock in **`GHz`**, and:
  - **Side-by-Side Multi-Sensor `TEMP` Row:** Automatically displays **all physical thermal diodes exposed by your GPU side-by-side**:
    - On **NVIDIA RTX 50-series (Blackwell)** cards (where NVIDIA retired the legacy HotSpot sensor, returning a `255 °C` sentinel), displays **`VRAM °C` (GDDR7 memory diode)** alongside **`CORE °C`**.
    - On **NVIDIA RTX 30/40-series or 3-sensor GPUs**, automatically renders all **3 columns side-by-side**: **`VRAM °C` + `HOT °C` (HotSpot) + `CORE °C`**.
  - **`USO %` (`51 px`):** GPU 3D engine load.
  - **`WATTS` (`49 px`):** Real board power draw with milliwatt precision + rolling GPU load sparkline.
- **Sensors & data sources used:** Direct in-process calls to official NVIDIA driver libraries:
  - **`nvml.dll`:** `nvmlDeviceGetTemperature`, `nvmlDeviceGetPowerUsage`, `nvmlDeviceGetUtilizationRates`, `nvmlDeviceGetClockInfo`, `nvmlDeviceGetMemoryInfo`, and `nvmlDeviceGetCurrentClocksThrottleReasons` (mask `0x60` for hardware thermal slowdown).
  - **`nvapi64.dll`:** `NvAPI_QueryInterface(0x65FE3AAD)` (`NvAPI_GPU_ThermalGetSensors`) to read internal GDDR VRAM and HotSpot thermal diodes directly.

### `⑩` Lower Side Wings: `[03] DISCOS // NVMe & SSD` and `[04] DISCOS // SECUNDARIOS`
- **What it displays:** Up to **4 physical storage drives**, automatically sorted by speed tier (**NVMe -> SATA SSD -> HDD**), displaying for each drive:
  - Physical drive index, media badge (`[NVMe]`, `[SSD]`, `[HDD]`), and model name.
  - **Live temperature in `°C`** color-coded against the drive's own warning/critical thresholds (or emerald `OK` if a secondary HDD omits a thermal attribute).
  - **Per-drive real-time Read (`R:`) and Write (`W:`) throughput**, dynamically scaling between `KB/s` and `MB/s`, plus an activity/thermal bar.
- **Sensors & data sources used:** Direct Windows kernel `DeviceIoControl` calls on `\\.\PhysicalDrive0..7` opened with metadata-only access (`dwDesiredAccess = 0`, **never spinning up sleeping mechanical HDDs**):
  - `IOCTL_DISK_PERFORMANCE` (in-RAM Windows partition manager counters).
  - `IOCTL_STORAGE_QUERY_PROPERTY` (`StorageDeviceTemperatureProperty = 52` NVMe/S.M.A.R.T. query every 5 s).

### `⑪` Bottom-Center Trapezoid: `[05] REAL-TIME NETWORK // DATA IN & DATA OUT`
- **What it displays:** Live download (**`↓ DATA IN`** in cyan) and upload (**`↑ DATA OUT`** in violet) throughput with automatic `KB/s` <-> `MB/s` scaling and dual independent history waveforms.
- **Sensors & data sources used:** `GetIfTable` (`iphlpapi.dll`), strictly filtering active physical Ethernet (`IF_TYPE_ETHERNET_CSMACD = 6`) and Wi-Fi (`IF_TYPE_IEEE80211 = 71`) adapters and **deduplicating Windows WFP/QoS virtual filter sub-layers by 6-byte physical MAC address** so throughput is never double-counted and local loopback traffic (`127.0.0.1` RTSP tunnels) is ignored.

### `⑫` Open Central Tactical Viewport (`964 × 518 px` Clear Camera / Video Window)
- **What it displays:** Subtle edge-hugging HUD reticle leaving the entire center unobstructed for live **`RTSP` IP security cameras**, remote **`Dahua P2P / SmartPSS` NVR feeds**, **60 fps local videos**, or `#000000` pure AMOLED black in sensor-only mode.

---

## 3. Intelligent Hardware Diagnostics & Alert System (`STATES`)

The **`STATES`** module (present across all 5 HUDs) evaluates electrical and thermal health every `500 ms` using the following priority rules:

| Alert Level | Display Code | Trigger Condition |
| :--- | :--- | :--- |
| **Nominal (Green)** | `OK` | All ATX voltage rails, CMOS battery, fans, and temperatures within nominal range. |
| **Critical (Red)** | `THROTTLE!` / `GPU LIMIT!` | CPU asserted hardware `PROCHOT` (`MSR 0x19C`) or GPU triggered *Hardware Thermal Slowdown* (`NVML`). |
| **Critical (Red)** | `12V CRIT!` / `5V CRIT!` / `3.3V CRIT!` | ATX rail outside `±8%` (`12V` outside `11.04–12.96V`, `5V` outside `4.60–5.40V`, `3.3V` outside `3.04–3.56V`). |
| **Warning (Amber)** | `12V ALERTA` / `5V ALERTA` / `3.3V ALERTA` | ATX rail outside ATX `±5%` spec (`12V` outside `11.40–12.60V`, `5V` outside `4.75–5.25V`, `3.3V` outside `3.135–3.465V`). |
| **Critical / Amber** | `BAT 3V!` / `BAT 3V` | `CMOS CR2032` motherboard battery low (`< 2.75V` warning, `< 2.55V` critical). |
| **Critical / Amber** | `CPU TEMP!` / `CPU ALTA` | CPU temperature `≥ 85 °C` (warning) or `≥ 92 °C` (critical). |
| **Critical / Amber** | `GPU TEMP!` / `GPU ALTA` | GPU Core `≥ 83 °C` (warning) or `≥ 88 °C` / HotSpot `≥ 100 °C` (critical). |
| **Critical / Amber** | `NVMe / HDD TEMP` | Any drive exceeds its NVMe/S.M.A.R.T. warning or critical temperature (`60 °C / 70 °C` default). |
| **Warning (Amber)** | `FAN ALERT` / `RAM > 95%` | CPU fan at `0 RPM` while CPU `> 65 °C`, or system RAM usage above `95%`. |

---

## 4. The 5 Interchangeable HUD Designs

Switch live between **5 complete full-panel HUD layouts** from the system tray menu or via `hud_style` in `config.toml`:

### `hud4` — Tactical Open-Center Cockpit *(Default & Recommended for Cameras / Video)*
Engineered to frame live 4:3 or 16:9 camera/video streams in the center without obstructing the view, with oversized telemetry readouts and the sculpted punch-hole cove.
![HUD 4 Pure Black OLED Mode](assets/hud4_preview.png)

### `hud1` — Industrial Orange & Radial Gauges
Inspired by industrial sensor panels featuring circular load/power arcs, shaded history waveforms, ATX/CMOS voltage rails, and segmented fan PWM bars.
![HUD 1 Industrial Orange](assets/hud1_preview.png)

### `hud2` — Technical Blueprint (3-Column Architecture)
Clean symmetrical 3-column engineering layout (`CPU + RAM` | `GPU + Network Analyzer` | `4 Drives + FPS/1% Low + Fan PWM`) in ice-cyan and emerald.
![HUD 2 Technical Blueprint](assets/hud2_preview.png)

### `hud3` — Cyber Matrix Neon (Cyan & Magenta)
Color-coded telemetry chambers for CPU (`Cyan`), GPU (`Magenta`), Dedicated VRAM (`Violet`), dual-stream network analyzer, and 4-bay storage thermal array.
![HUD 3 Cyber Matrix](assets/hud3_preview.png)

### `hud5` — Minimal Bottom Dock Bar
Leaves ~`85%` of the upper screen completely open for large camera/video viewing while condensing all 8 core metrics + `STATES` into a sleek bottom bar.
![HUD 5 Minimal Bottom Bar](assets/hud5_preview.png)

---

## 5. The 7 Display Modes & Camera / Video Sources

Selectable on the fly from the right-click tray menu or via `mode` in `config.toml`:

1. **`dashboard`** — Telemetry HUD only over **`#000000` pure AMOLED black** (black pixels are physically powered off for zero light bleed and maximum contrast).
2. **`rtsp_hud`** — Live IP `RTSP` camera stream background + selected telemetry HUD overlay.
3. **`rtsp`** — Fullscreen clean IP `RTSP` camera stream only.
4. **`camera_hud`** — Live `Dahua P2P / SmartPSS` NVR channel background + telemetry HUD overlay.
5. **`camera`** — Fullscreen clean `Dahua P2P / SmartPSS` NVR channel only.
6. **`video_hud`** — Infinite-loop local video file (`.mp4`, `.mkv`, `.webm`, `.avi`, `.mov`, `.gif`) + telemetry HUD overlay.
7. **`video`** — Fullscreen local video loop only.

> **Universal Camera URL Parser:** Supports standard **RTSP** (`rtsp://`, `rtsps://` for Hikvision `/Streaming/Channels/101`, Dahua `/cam/realmonitor`, Tapo, EZVIZ, Reolink, Amcrest — including passwords containing `@` symbols), as well as **Dahua/Imou TCP NetSDK ports** (`37777` / `40777` via `dhnetsdk.dll` + `dhplay.dll` when SmartPSS is installed) and one-click switching between *Main Stream HD* and *Sub-Stream*.

---

## 6. Advanced Features, OLED Protection & Extra Controls

- **Dedicated GPU Hardware Video Decoding (`NVDEC CUDA / D3D11VA`):**
  - `FFmpeg` automatically negotiates **`-hwaccel cuda` (NVIDIA NVDEC engine) -> `-hwaccel d3d11va` (Direct3D 11 Video Acceleration for NVIDIA/AMD/Intel) -> `CPU`**, offloading H.264/HEVC camera and video decoding away from the CPU.
  - Built-in **Pre-IDR Green-Frame Filter**: automatically drops uninitialized `YUV(0,0,0)` green P-frames when connecting mid-GOP to live RTSP streams until the first clean keyframe arrives.
- **Uninterrupted Camera Monitoring While Gaming:** Launching a 3D game **never pauses or disconnects your live security cameras** — streams remain active on the dedicated NVDEC hardware engine while the HUD seamlessly switches to Gold 3D FPS mode.
- **Global Keyboard Shortcuts (`Ctrl + Alt + Left / Right Arrow`):**
  - Registered system-wide (`RegisterHotKey`): switch to the previous or next camera anytime (even while inside a fullscreen game) across all configured P2P channels and custom `[[rtsp_cameras]]`.
- **Optional Camera Carousel:**
  - **Disabled by default (`camera_carousel_sec = 0`)** so the view never switches away while you are actively watching an event, with optional **`15 s`**, **`30 s`**, or **`60 s`** auto-rotation in the tray menu.
- **Automatic Windows Monitor Off & Screensaver Mirroring (`mirror_monitor_sleep`):**
  - Listens to Windows kernel power notifications (`GUID_CONSOLE_DISPLAY_STATE`) and detects active Windows screensavers (`scrnsave.scr`, ignoring Control Panel mini-previews `/p`).
  - Whenever Windows turns off your desktop monitors or activates a black screensaver, the Thermalright AMOLED automatically blanks to **`#000000` pure black (100% pixels off)** while keeping the stream warm for **`< 50 ms` instant wake-up** on mouse/keyboard activity (pausing the stream only after >15 minutes of continuous overnight monitor sleep).
- **3 Video Aspect Ratio Modes (`video_aspect`):**
  - **`fit` (Default):** Preserves full proportional height inside the panel with `#000000` OLED side pillars (aligning flush behind `HUD 4`'s side wings).
  - **`fill`:** Fills the entire `20:9` widescreen canvas via proportional center-crop zoom.
  - **`stretch`:** Stretches video horizontally across `1600×720`.
- **Orbital Anti-Burn-In (`anti_burn_in`):** Imperceptible `±3 px` sinusoidal pixel-shift every 2 minutes in static `dashboard` mode.
- **4-Way Rotation (`0°`, `90°`, `180°`, `270°`)** *(including a dedicated portrait layout)* and **Software Brightness Control (`15%–100%`)**.
- **Zero-Polling Live Config Reload:** Uses Win32 `FindFirstChangeNotificationW` kernel events so pressing `Ctrl + S` in `config.toml` applies changes live in `< 1 s` with zero periodic disk polling.

---

## 7. System Tray Interactive Context Menu

Right-clicking the system tray icon (next to the Windows clock) gives instant access to every setting:

- **Primary Display Mode:** Pure-Black OLED Dashboard / RTSP + HUD / RTSP Only / Dahua P2P + HUD / P2P Only / Local Video + HUD / Video Only.
- **Interchangeable HUD Design:** Instant switch between `HUD 4`, `HUD 1`, `HUD 2`, `HUD 3`, and `HUD 5`.
- **Custom RTSP / IP Cameras:**
  - Click any saved camera to switch immediately.
  - **`+ Add RTSP camera from Clipboard (Ctrl+C)`:** Copy any `rtsp://...` URL, click this option, and the app validates, saves, and streams it immediately.
  - Toggle *Main Stream HD* vs *Lightweight Sub-Stream*.
- **Dahua P2P / SmartPSS Cameras:** Shortcut to configure your P2P Serial/Username/Password, channel selector (`CH01..CH16+`, auto-reading channel names if *SmartPSS* is installed), and *Sub-Stream* toggle.
- **Camera Switching & Carousel:** `◄ Previous Camera` / `► Next Camera` (`Ctrl+Alt+Arrows`) and Carousel interval (`Disabled` / `15 s` / `30 s` / `60 s`).
- **Pick Local Video / GIF File (`.mp4, .mkv, .gif`)...:** Native Windows file dialog.
- **Aspect Ratio:** `Proportional Fit + Black Bars`, `Fill Full Screen (Zoom)`, or `Stretch 20:9`.
- **Display & Power Options:** `Target FPS` (`15 / 20 / 25 / 30 / 60`), `Rotation` (`0° / 90° / 180° / 270°`), `OLED Brightness` (`100% / 80% / 60% / 40%`), `Left Punch-Hole Full Strip Mask`, `Anti-Burn-In`, **`Mirror Windows Monitor Sleep / Screensaver`**, and **`Start Automatically with Windows`**.
- **Built-In Utilities:**
  - **`Capture Current Screen Image (.png)`:** Saves the exact `1600×720` frame currently displayed on the Thermalright panel to `captura_pantalla_thermalright.png` and opens it.
  - **`Edit Configuration (config.toml)`** *(also triggered by double-clicking the tray icon)*.
  - **`View Diagnostic Log (from RAM)`:** Materializes the in-RAM diagnostic ring buffer to `hwinfo-oled.log` on demand.

---

## 8. Quick Installation & System Requirements

### Option 1: Single-File Windows Installer (Recommended)
1. Download **[`Thermalright-OLED-HUD-Setup-v1.0.0.exe`](https://github.com/hecthork/thermalright-oled-hud/releases/latest)** from **Releases** *(a clean `Portable .zip` archive is also provided)*.
2. Run the installer *(recommended: right-click -> **Run as administrator** so it can register UAC-free elevated logon autostart for Kernel ETW FPS and `PawnIO` direct hardware telemetry)*.
3. The setup wizard installs the clean binary to `%LOCALAPPDATA%\Programs\Thermalright-OLED-HUD`, creates a **blank `config.toml`** ready for your own settings/cameras, adds Desktop & Start Menu shortcuts, and creates `Uninstall.bat`.

### Requirements & Optional Dependencies
- **OS:** Windows 10 or Windows 11 (`x64`).
- **USB Display Driver:** Thermalright WinUSB driver for `VID_87AD&PID_70DB` *(automatically present if TRCC's base driver was ever installed; keep TRCC closed so it does not lock the USB interface)*.
- **`ffmpeg.exe` *(optional — required only for RTSP cameras or local video files)*:** Place `ffmpeg.exe` in the app folder or in your Windows `PATH` (also auto-detects `C:\Program Files\TRCCCAP\ffmpeg.exe` if present).
- **`PawnIO` / *FanControl* *(optional — recommended for 24/7 direct motherboard voltages & CPU RAPL Watts)*:** If [*FanControl*](https://getfancontrol.com/) or [*PawnIO*](https://pawnio.eu/) is installed, its signed modules are used automatically for direct silicon reads without HWiNFO64.
- **`dh-fwd.exe` *(optional — required only for remote Dahua P2P serial tunneling)*:** Place `dh-fwd.exe` next to the executable (its `dh-fwd.log` is automatically locked at `0 bytes` Read-Only to prevent SSD writes).

---

## 9. Full `config.toml` Reference & CLI Flags

### `config.toml` Parameters

| Key | Allowed Values | Default | Description |
| :--- | :--- | :--- | :--- |
| `mode` | `"dashboard"`, `"rtsp_hud"`, `"rtsp"`, `"camera_hud"`, `"camera"`, `"video_hud"`, `"video"` | `"dashboard"` | Active visual mode and HUD overlay state. |
| `hud_style` | `"hud4"`, `"hud1"`, `"hud2"`, `"hud3"`, `"hud5"` | `"hud4"` | Active interchangeable HUD layout. |
| `active_rtsp_camera` | `1..N` | `1` | Selected camera index (1-based) in `[[rtsp_cameras]]`. |
| `rtsp_substream` | `true` / `false` | `false` | Requests lightweight Sub-Stream (`true`) or HD Main Stream (`false`). |
| `nvr_label` | Any string | `"NVR P2P"` | Display label shown on the HUD and tray menu for your P2P NVR. |
| `nvr_serial` | P2P Serial | `""` | Your Dahua NVR P2P serial number *(empty by default)*. |
| `nvr_user` | Username | `""` | Your Dahua NVR username *(empty by default)*. |
| `nvr_password` | Password | `""` | Your Dahua NVR password *(empty by default)*. |
| `camera_channel` | `1..32` | `1` | Active P2P NVR camera channel number. |
| `camera_substream` | `true` / `false` | `true` | Uses Sub-Stream for smooth remote P2P streaming over the internet. |
| `video_aspect` | `"fit"`, `"fill"`, `"stretch"` | `"fit"` | Aspect ratio scaling mode for cameras and videos. |
| `hide_camera_hole` | `true` / `false` | `false` | `false` uses 100% panel coverage with the discreet sculpted cove; `true` masks a `76 px` left strip. |
| `camera_carousel_sec` | `0` or `5..3600` | `0` | Seconds between automatic camera switches (`0` = disabled). |
| `mirror_monitor_sleep` | `true` / `false` | `true` | Automatically blanks the OLED (`#000000`) when Windows turns off monitors or runs the screensaver. |
| `video_path` | File path | `""` | Path to local `.mp4 / .mkv / .webm / .gif` file for `video_hud` / `video` modes. |
| `fps` | `2..60` | `15` | Target framerate (capped at `30` in video/camera modes for USB 2.0 stability). |
| `rotation` | `0`, `90`, `180`, `270` | `0` | Display rotation in degrees. |
| `brightness` | `15..100` | `80` | Software brightness percentage. |
| `jpeg_quality` | `45..95` | `78` | Base JPEG quality (dynamically regulated in video modes to stay below the `68 KB` SRAM ceiling). |
| `anti_burn_in` | `true` / `false` | `true` | Enables `±3 px` orbital pixel-shifting in `dashboard` mode. |

### Adding Multiple IP / RTSP Cameras
```toml
[[rtsp_cameras]]
name = "Front Entrance"
url = "rtsp://admin:your_password@192.168.1.50:554/Streaming/Channels/101"

[[rtsp_cameras]]
name = "Garage"
url = "rtsp://admin:your_password@192.168.1.51:554/cam/realmonitor?channel=1&subtype=0"
```

### Command-Line Interface (CLI) Flags
- `thermalright-oled-hud.exe --capture [optional_output.png]` — Asks the running daemon to save an exact `1600×720` PNG screenshot of the current OLED frame.
- `thermalright-oled-hud.exe --self-test [output.png]` — Tests WinUSB `87AD:70DB` connectivity, renders live telemetry, and pushes a test frame.
- `thermalright-oled-hud.exe --test-rtsp-preview [output.png]` — Tests decoding the first configured `[[rtsp_cameras]]` stream and sends a preview frame.
- `thermalright-oled-hud.exe --test-all-huds <output_dir>` — Generates `.png` previews of all 5 HUD layouts using live system sensors.
- `thermalright-oled-hud.exe --dump-sensors` — Dumps all raw detected sensor readings to `hwinfo-sensors-dump.txt` and stdout.

---

## 10. Building from Source

Requires [Rust](https://rustup.rs/) on Windows (`x86_64-pc-windows-msvc` or `x86_64-pc-windows-gnu`):

```powershell
# 1. Clone the repository
git clone https://github.com/hecthork/thermalright-oled-hud.git
cd thermalright-oled-hud

# 2. Create your local config from the clean template
Copy-Item config.example.toml config.toml

# 3. Build the optimized main executable
cargo build --release --bin hwinfo-oled

# 4. (Optional) Build the standalone single-file Windows installer (.exe)
cargo build --release --bin Thermalright-OLED-HUD-Setup
```

---

## License

Distributed under the **MIT License**. See [`LICENSE`](LICENSE) for full details.
