<div align="center">

# Thermalright OLED Telemetry, Loop Video & RTSP Camera HUD

**Ultra-lightweight, 100% native Rust engine for Thermalright `87AD:70DB` USB AMOLED / LCD displays on Windows 10 & 11**

[![Latest Release](https://img.shields.io/github/v/release/hecthork/thermalright-oled-hud?style=for-the-badge&logo=github&color=00e8ff)](https://github.com/hecthork/thermalright-oled-hud/releases/latest)
[![Platform](https://img.shields.io/badge/Platform-Windows%2010%20%2F%2011%20x64-0078D4?style=for-the-badge&logo=windows)](https://github.com/hecthork/thermalright-oled-hud/releases/latest)
[![Language](https://img.shields.io/badge/Built%20With-100%25%20Native%20Rust-F74C00?style=for-the-badge&logo=rust)](Cargo.toml)
[![SSD Wear](https://img.shields.io/badge/Disk%20Writes-0%20Bytes%2Fsec-00ffa8?style=for-the-badge)](#2-key-benefits-detailed-resource-benchmarks--0-bytessec-zero-ssd-wear-architecture)
[![License](https://img.shields.io/badge/License-MIT-ffd434?style=for-the-badge)](LICENSE)

[**⬇ Download Windows Installer (`v1.4.1 .exe`)**](https://github.com/hecthork/thermalright-oled-hud/releases/latest/download/Thermalright-OLED-HUD-Setup-v1.4.1.exe) · [**📦 Download Portable (`v1.4.1 .zip`)**](https://github.com/hecthork/thermalright-oled-hud/releases/latest/download/Thermalright-OLED-HUD-Portable-v1.4.1.zip) · [**📖 Screen Anatomy Guide (`①`–`⑫`)**](#4-complete-screen-anatomy--hardware-sensors-used--to-)

![Animated Live Demo: Loop Videos, 3D Gaming FPS + 1% Low, RTSP Streams & 6 Interchangeable HUDs](assets/thermalright_oled_demo.gif)

*Live capture rendered directly by the engine: seamless 60fps loop video wallpaper, automatic Desktop `Hz` → Gold `3D Game FPS + Frametime + 10s 1% Low` switching, universal hardware auto-detection, and instant switching across all 6 complete HUD layouts (plus `Ctrl+Alt+Up/Down` instant HUD hide/restore).*

</div>

> **📱 Companion Project — Native Android Smartphone & Tablet Edition (`60–120 Hz`):**  
> Want to repurpose **any old or modern Android smartphone/tablet** into a `60–120 Hz` wireless/USB PC telemetry HUD & `x1/x2/x4/x6/x8` live CCTV monitor (`~2–15%` phone CPU, `0.1%` PC CPU, 100% controlled remotely from Windows)? Check out our dedicated sister repository: **[`hecthork/android-pc-telemetry-hud`](https://github.com/hecthork/android-pc-telemetry-hud)**!

> **Disclaimer:** Independent open-source community project (**MIT License**). Not affiliated with, sponsored by, or endorsed by Thermalright, NVIDIA, Intel, or Dahua.

---

## Table of Contents

1. [Overview & Engineering Around the `87AD:70DB` USB 2.0 Protocol](#1-overview--engineering-around-the-87ad70db-usb-20-protocol)
2. [Key Benefits, Detailed Resource Benchmarks & `0 Bytes/sec` Zero-SSD-Wear Architecture](#2-key-benefits-detailed-resource-benchmarks--0-bytessec-zero-ssd-wear-architecture)
3. [Infinite-Loop Videos, Animated Wallpapers & GIFs (`video_hud` & `video`)](#3-infinite-loop-videos-animated-wallpapers--gifs-video_hud--video)
4. [Complete Screen Anatomy & Hardware Sensors Used (`①` to `⑫`)](#4-complete-screen-anatomy--hardware-sensors-used--to-)
5. [Intelligent Hardware Diagnostics & Alert System (`STATES`)](#5-intelligent-hardware-diagnostics--alert-system-states)
6. [The 6 Interchangeable Complete HUD Designs (`HUD 1` Open-Center + `HUDs 2–6` Smoked-Glass)](#6-the-6-interchangeable-complete-hud-designs-hud-1-open-center--huds-26-smoked-glass)
7. [Live IP Security Cameras (`RTSP`) & Remote `Dahua P2P` NVRs](#7-live-ip-security-cameras-rtsp--remote-dahua-p2p-nvrs)
8. [OLED Lifespan Protection, Global Hotkeys & Extra Controls](#8-oled-lifespan-protection-global-hotkeys--extra-controls)
9. [System Tray Interactive Context Menu](#9-system-tray-interactive-context-menu)
10. [Quick Installation & System Requirements](#10-quick-installation--system-requirements)
11. [Full `config.toml` Reference, CLI Flags & Building from Source](#11-full-configtoml-reference-cli-flags--building-from-source)

---

## 1. Overview & Engineering Around the `87AD:70DB` USB 2.0 Protocol

Purpose-built for **Thermalright `USB\VID_87AD&PID_70DB` displays** — specifically tuned for the curved **Thermalright Wonder Vision 6.67" 2K AMOLED (`2400×1080` @ 60 Hz, USB 2.0 `SSCRM-V3` wire protocol at `1600×720`)** as well as compatible *ChiZhu Tech* (`PM / SUB` auto-detected) panels — this engine replaces Thermalright's heavy official *TRCC* utility with a tiny, rock-solid native Rust daemon.

### Solving the USB 2.0 `SSCRM-V3` Hardware Bottleneck
Although the Wonder Vision panel uses a high-grade `2400×1080` 60 Hz AMOLED screen, its onboard USB 2.0 microcontroller receives `64-byte` command headers followed by JPEG frames at `1600×720` and has a strict internal SRAM buffer ceiling:
- **Zero 2-Second Watchdog Reboots / USB Disconnects:** Sending detailed video frames whose compressed JPEG size exceeds `~93 KB` overflows the display MCU's internal SRAM and forces a 2-second hardware reset. Our USB writer dynamically regulates SIMD `4:2:0` JPEG quantization frame-by-frame to keep every video/camera payload inside a safe **`50–68 KB`** window while respecting the `16 ms` WinUSB bulk cycle — achieving **uninterrupted 24/7 streaming**.
- **`2 Hz` Cached Premultiplied RGBA HUD Compositor:** Vector HUD panels and typography are rasterized only when sensor values change (`2 Hz`) and alpha-blended over GPU-decoded video frames in `< 0.4 ms` (`~6–8×` lower CPU usage while gaming).
- **100% In-RAM Operation (`0 Bytes/sec` SSD Wear):** Unlike tools that dump temporary JPEGs, frame caches, or logs to your SSD every frame, every buffer (`RAM_LOG`, real-time ETW traces, decoded RGBA pipes, and JPEG scratch buffers) lives exclusively in RAM.

---

## 2. Key Benefits, Detailed Resource Benchmarks & `0 Bytes/sec` Zero-SSD-Wear Architecture

| Feature / Capability | **Thermalright OLED HUD (Rust)** | Official Thermalright **TRCC** | **AIDA64 / HWiNFO64** Panels |
| :--- | :--- | :--- | :--- |
| **Runtime & Resource Footprint** | **Native Rust (`~1.8 MB` `.exe`, `0.35%–1.64%` CPU, `24–38 MB` RAM)** | Heavy `.NET / WPF` background bloat (`150–400+ MB` RAM) | Requires extra background suites |
| **24/7 Telemetry Without Paid Licenses** | **Yes — 100% Free & Never Expires** | Basic / inaccurate sensors | HWiNFO64 free Shared Memory expires every **12h**; AIDA64 is paid |
| **Continuous SSD / NVMe Disk Writes (`TBW` Wear)** | **Strictly `0 Bytes/sec` (`0.00 GB/year` NAND wear — 100% in RAM)** | Writes temp frame caches & `.log` files to disk | Frequent log / sensor / plugin disk writes |
| **100% Active Panel Coverage (`1600×720`)** | **Yes — Full edge-to-edge + discreet sculpted `#000000` punch-hole cove** | Crops resolution to hide left punch-hole, wasting screen area | Manual positioning required |
| **Anti-Cheat-Safe Live 3D `FPS` + `1% Low (10s)` + `Frametime`** | **Yes — Direct Windows Kernel ETW (`DXGI / D3D9`) + Desktop `DWM`** | Not supported / unreliable | Requires RTSS DLL hooks into games |
| **Multi-Vendor GPU & Universal Hardware Auto-Detection** | **Universal `DXGI` (`NVIDIA / AMD / Intel` GPUs + real VRAM) + `NVML/NVAPI` + `AMD ADL` + `SMBIOS` DDR4/DDR5 + `[C:]` Drive Letters & Monitor Tags** | Basic / generic labels | Requires external sensor software |
| **Direct Motherboard Voltages & CPU Watts** | **Direct `PawnIO` (`NCT6798D` ATX/CMOS rails + Intel RAPL `MSR`)** | Partial / missing rails | Requires HWiNFO64 Pro / AIDA64 |
| **Infinite-Loop Videos & Animated GIFs** | **GPU-decoded (`CUDA NVDEC` / `D3D11VA`) + adaptive SRAM guard (no disconnects)** | Prone to USB disconnects on high-res 60fps videos | Limited / high CPU load |
| **Live IP Cameras (`RTSP` & `Dahua P2P`)** | **Built-in (`x1/x2/x4/x6/x8` live CCTV mosaic, Camera `#1` PC speaker audio, `< 20 ms` Sub-Stream RAM preload, on-demand P2P closure)** | Not supported | Not supported |
| **Automatic OLED Sleep & Screensaver Mirror** | **Blanks to `#000000` (100% pixels off) with Windows monitors & wakes in `< 50 ms`** | Stays lit or requires manual toggle | Stays lit when monitors sleep |

### Real-World Resource Consumption Benchmarks *(Measured Live on Windows 11 x64)*

Measured on an **`Intel Core i5-14400F` (10C / 16T)**, **`32 GB DDR4-3600`**, and **`NVIDIA GeForce RTX 5070`** driving a physical `2400×1080` (`1600×720` wire) Thermalright Wonder Vision AMOLED panel:

| Operating Mode | Total System CPU % | Physical RAM *(Working Set)* | Gaming GPU *(3D Shaders / VRAM)* | Dedicated Video Engine *(NVDEC)* | Active Threads | Continuous SSD / NVMe Writes |
| :--- | :---: | :---: | :---: | :---: | :---: | :---: |
| **Pure-Black OLED Dashboard** *(Sensors Only, 15–30 FPS)* | **`0.30% – 0.40%`** | **`24 – 28 MB`** *(`0.08%` of 32 GB)* | **`0.0%` / `0 MB`** | `0.0%` | `13 – 15` *(Dahua SDK unloaded)* | **`0 Bytes/sec`** |
| **1 Live Camera (`Dahua P2P` / `RTSP`) + Telemetry HUD** *(15 FPS)* | **`~1.64%`** | **`~38 MB`** *(`0.11%` of 32 GB)* | **`0.0%` / `0 MB`** | `0.0%` (`~1%` on RTSP) | `~18` (RTSP) / `~149` (Dahua SDK)* | **`0 Bytes/sec`** |
| **Local Loop Video (`.mp4` / `.gif`) + Telemetry HUD** *(15–25 FPS)* | **`1.40% – 2.10%`** | **`42 – 55 MB`** | **`0.0%` / `0 MB`** | `~1% – 2%` *(zero 3D FPS loss)* | `~20` | **`0 Bytes/sec`** |
| **Multi-Camera `x4` / `x8` Live CCTV Mosaic + HUD** *(Zero-Decode Standby GOP)* | **`2.50% – 3.80%`** | **`55 – 75 MB`** | **`0.0%` / `0 MB`** | `0.0% – 2.5%` | `155 – 170` | **`0 Bytes/sec`** |
| **Automatic Sleep / Screensaver Blank (`#000000`)** | **`< 0.08%`** | **`~35 MB`** | **`0.0%` / `0 MB`** | `0.0%` | Paused / Idle | **`0 Bytes/sec`** |

*\*Note: When viewing Dahua P2P cameras, the official vendor `dhnetsdk.dll` + `dhplay.dll` library maintains ~130 idle network/media worker threads (plus `~16.6 MB` RAM if `dh-fwd.exe` P2P serial relay is active). The moment you switch back to `Dashboard`, `Video Loop`, or pure `RTSP`, the engine invokes `CLIENT_Cleanup` and automatically unloads those ~130 threads.*

---

### Why `0 Bytes/sec` SSD Wear Matters — Protecting Your NVMe / SSD Lifespan (`TBW`)

A hidden flaw in most 24/7 PC sensor panels, vendor LCD/OLED apps (including official *TRCC*), Electron/Chromium dashboards, and CCTV viewers is **relentless background disk writing**:
1. **Continuous `.log` & Diagnostic File Appending:** Most background daemons write status lines, sensor history, reconnect retries, or debug logs to `C:\` (`%LOCALAPPDATA%` or `%TEMP%`) every few seconds. Due to **NVMe NAND Write Amplification (`WAF`)**, even tiny periodic log flushes force the SSD controller to erase and rewrite full `4 KB–16 KB` flash pages — silently burning **hundreds of gigabytes of unnecessary `TBW` (*Terabytes Written*)** over permanent 24/7 operation.
2. **Temporary Frame / JPEG Spooling on Disk:** Poorly optimized USB screen utilities render each frame to a temporary `.jpg` or `.bmp` file on disk (`~65 KB` × `20 FPS` = `1.3 MB/s`), read it back, and delete it — inflicting **over `40 TB/year` of destructive SSD writes** just to drive a small secondary display!

**How `Thermalright OLED HUD` Guarantees Strictly `0 Bytes/sec` Continuous SSD Writes (`0.00 GB/year` NAND Wear):**
- **Bounded Circular In-RAM Logger (`RAM_LOG`):** All runtime diagnostics, USB handshakes, and camera events are recorded exclusively inside a fixed-capacity ring buffer in physical RAM. **No `.log` file is ever opened or appended in the background** — a text file is exported *only* if you explicitly click *"View Diagnostic Log (from RAM)"* in the System Tray menu.
- **Pre-Allocated Recycled In-RAM Frame & SIMD JPEG Buffers:** The `1600×720` RGBA canvas, `2 Hz` cached vector HUD layer, `196 KB` SIMD JPEG scratch vector, FFmpeg anonymous RAM pipes, and `StandbyDhavGop` H.264/HEVC ring buffers are allocated in RAM and overwritten in-place every frame — **zero `%TEMP%` files, zero disk spooling, zero heap churn**.
- **In-Memory Real-Time Kernel ETW (`EVENT_TRACE_REAL_TIME_MODE`):** Live 3D `FPS`, `Frametime`, and `10s 1% Low` consume DirectX `Present` timestamps directly from Windows kernel memory buffers **with zero `.etl` trace files ever touching your SSD**.
- **Non-Destructive In-RAM 3D Game HUD Switching & Zero-Polling Config Watcher:** Launching and exiting 3D games switches HUDs via an in-memory `GameSessionOverride` (`0` disk writes), while `FindFirstChangeNotificationW` watches `config.toml` via kernel events (`0` polling disk reads). Your SSD is touched **only** during the single millisecond you manually save a setting change.

---

## 3. Infinite-Loop Videos, Animated Wallpapers & GIFs (`video_hud` & `video`)

You can turn your curved AMOLED screen into an animated **live wallpaper display** — either **combined with any of the 5 real-time telemetry HUDs (`mode = "video_hud"`)** or as a **100% clean, borderless fullscreen looping video (`mode = "video"`)**:

![Animated Demo: Loop Video Modes & Aspect Ratios (Fit vs 20:9 Fill + HUD 5 vs Clean Fullscreen)](assets/video_loop_aspect_demo.gif)

### What You Can Put on Infinite Loop
- **Supported Formats:** `.mp4` (`H.264 / HEVC / AV1`), `.mkv`, `.webm`, `.mov`, `.avi`, and animated `.gif` files (`-stream_loop -1` seamless gapless looping).
- **Popular Loop Ideas:**
  - **2K / 4K 60fps Scenic & Nature Loops** (ocean waves, rain, space/nebula flythroughs, city skylines).
  - **Anime, Gaming & Cyberpunk Live Wallpapers** (Wallpaper Engine exported `.mp4` / `.webm` loops).
  - **Dark Minimal AMOLED Loops** (abstract neon geometry, liquid metal, or particle waves over `#000000` true black).
  - **Custom PC Build / Hardware Showcase Loops** (ROG / GeForce RTX / custom rig animations).

### 3 Aspect Ratio Modes (`video_aspect`)
1. **`fit` *(Default — Ideal for `HUD 4`)*:** Preserves the video's full vertical height with original `16:9` or `4:3` proportions and `#000000` pure-black side pillars — tucking neatly behind `HUD 4`'s left and right telemetry wings without cropping a single pixel of your video.
2. **`fill` *(100% Edge-to-Edge `20:9` Widescreen — Ideal for `HUD 5` or `video`)*:** Performs a proportional center-crop zoom so `16:9` videos fill **every single pixel of the `1600×720` (`20:9`) curved AMOLED canvas** from left edge to right edge.
3. **`stretch`:** Stretches any video horizontally to `1600×720`.

![20:9 Fullscreen Fill Loop Video with HUD 5 Minimal Bottom Bar](assets/hud5_widescreen_fill.png)

### Zero CPU Bottleneck & Zero USB Saturation
Even if you select a heavy `2560×1440 60fps` `.mp4` file:
- Decoding is automatically offloaded to your GPU's dedicated hardware video engine (**NVIDIA `CUDA NVDEC`** → **Direct3D 11 `D3D11VA` for AMD/Intel/NVIDIA** → CPU fallback), keeping CPU usage near **0% while gaming**.
- Frame pacing is smoothly downsampled to the USB 2.0 safe ceiling (`15–30 FPS`) with automatic `50–68 KB` JPEG payload regulation so the screen **never drops connection**.
- **How to load a video in 2 clicks:** Right-click the System Tray icon → **`Pick Local Video / GIF File (.mp4, .mkv, .gif)...`**, choose any file on your PC, and it starts looping immediately!

---

## 4. Complete Screen Anatomy & Hardware Sensors Used (`①` to `⑫`)

### Desktop Mode (`240 Hz`) vs. Automatic 3D Gaming Mode (`Gold FPS`)
When you launch any 3D game, the top bar automatically shifts from Desktop `Hz` + `DWM 1% Low` into **Gold 3D Gaming Telemetry** while your background loop video or live security camera keeps playing uninterrupted:

![In-Game 3D Telemetry Showcase](assets/hud4_gaming_showcase.png)

### Part-by-Part Breakdown (`①` through `⑫`)

![Numbered Screen Anatomy Guide for HUD 4](assets/hud4_annotated_guide.png)

#### `①` Active Source Badge & Motherboard ATX / CMOS Voltage Rails *(Top-Left)*
- **Displays:** Live emerald indicator + source title (`LIVE // RTSP`, `NVR P2P`, `VIDEO LOOP`, or `KERNEL TELEMETRY // 24/7`), real-time **`+3.3V`**, **`+5V`**, and **`+12V`** ATX rails on line 1, and **`BAT CMOS` (`3V` CR2032 battery)** + motherboard temperature (**`MB °C`**) on line 2.
- **Hardware Sensors Used:** Direct LPC Super I/O register reads (e.g., **Nuvoton `NCT6798D`** Bank 4 on `0x0295 / 0x0296`, synchronized via `Global\Access_ISABUS.HTP.Method`) through signed `\\.\PawnIO` (`LpcIO.bin`), with automatic fallback fusion from *FanControl* (`\\.\pipe\FanControl`) or *HWiNFO64* (`Shared Memory` / non-expiring `HKCU\Software\HWiNFO64\VSB` Gadget Registry).

#### `②` Dynamic System Health & Alert Box (`STATES: OK`)
- **Displays:** Instant hardware health status (`OK` in emerald green, shifting automatically to **Amber Warning** or **Coral-Red Critical** with the exact fault code whenever thermal throttling, ATX voltage drift, or low CMOS battery occurs — see [Section 5](#5-intelligent-hardware-diagnostics--alert-system-states)).

#### `③` System RAM Telemetry *(Top-Center Trapezoid — Left)*
- **Displays:** Used physical RAM in `GB` (`31 px`), total capacity, load percentage, and a 24-segment cyan-to-violet LED bar.
- **Hardware Sensors Used:** Native Win32 kernel `GlobalMemoryStatusEx`.

#### `④` Primary Monitor Refresh (`Hz`) & Giant Live 3D `FPS` Counter (`60 px`)
- **Displays:** Desktop refresh rate (e.g., **`240 Hz` · `MONITOR 2K`**) on desktop, automatically switching to **Gold real-time 3D `FPS`** + cleaned game name (e.g., `3D · CYBERPUNK`) when any 3D game runs.
- **Hardware Sensors Used:** 100% in-RAM Windows Kernel ETW session (`Microsoft-Windows-DXGI` Event 42 `Present::Start` + `Microsoft-Windows-D3D9` Event 1 `Present::Start`), isolating the primary high-throughput `IDXGISwapChain` without injecting DLLs (100% anti-cheat safe), plus automatic `RTSSSharedMemoryV2` fallback for legacy pure-OpenGL games and `EnumDisplaySettingsW` for desktop Hz.

#### `⑤` Frame Pacing Module: Equal-Size `FRAMETIME (ms)` + `1% LOW (10s)` (`36 px`)
- **Displays:** Side-by-side **`FRAMETIME` (`ms`)** and **`1% LOW · 10s`** (or **`1% LOW · DWM`** on desktop) at equal `36 px` hero font size.
- **How it works:** Chronologically merges multi-core `QueryPerformanceCounter` ETW buffers across all CPU threads over a **rolling 10-second window** (`up to 4,096 frames`) and computes the true *MSI Afterburner / RTSS*-standard average of the slowest 1% of rendered frames, colored dynamically (**Mint Green** `≥ 78%` smooth, **Amber** `55%–78%`, **Coral Red** `< 55%` micro-stutter). On desktop, measures real Windows 11 `dwm.exe` composition smoothness while ignoring static VSync pauses.

#### `⑥` Fan Power PWM Percentages *(Top-Right)*
- **Displays:** Live `0%–100%` PWM duty cycle and segmented bars for **`CPU`** (cyan), **`CHA`** (chassis, emerald), and **`GPU`** (magenta).
- **Hardware Sensors Used:** Direct `nvml.dll` (`nvmlDeviceGetFanSpeed_v2`) for GPU PWM %, and *FanControl* Named Pipe / Super I/O tachometer curve fallback for motherboard headers.

#### `⑦` Left Main Wing: `[01] CPU` (`Temp °C`, `Usage %`, `Watts`, `Vcore` & `GHz`)
- **Displays:** Clean CPU model, live boost clock (`GHz`), oversized `TEMP` (`53 px`), `USO %` (`51 px`), `WATTS` (`49 px`) with live **`Vcore`** (e.g., `1.016V`), 24-segment bars, and rolling CPU load sparkline.
- **Hardware Sensors Used:** Direct Intel RAPL & Thermal MSRs (`MSR 0x606`, `MSR 0x611` package energy, `MSR 0x1A2` `TjMax`, `MSR 0x19C` die temperature & hardware `PROCHOT` throttling bit) via `\\.\PawnIO` (`IntelMSR.bin`), Super I/O register `0x80` for `Vcore`, and kernel `GetSystemTimes` for CPU load.

#### `⑧` Sculpted `#000000` Left Punch-Hole Stealth Cove
- **How it works:** The 6.67" Wonder Vision AMOLED substrate has a physical circular smartphone camera punch-hole on its left edge (`x ≈ 36, y = 360, r ≈ 25 px`). `[01] CPU` integrates a chamfered `45°` `#000000` cove around `x = 0..71, y = 322..404` right below `WATTS` and indents only the bottom sparkline — **unlocking 100% edge-to-edge panel area** with zero hidden numbers.

#### `⑨` Right Main Wing: `[02] GPU` with Side-by-Side Multi-Diode Temperatures
- **Displays:** GPU model, live core clock (`GHz`), **all available GPU thermal sensors side-by-side** in the `TEMP` row, `USO %` (`51 px`), milliwatt-accurate `WATTS` (`49 px`), and rolling GPU load sparkline:
  - **RTX 50-Series (Blackwell):** Displays **`VRAM °C` (GDDR7)** + **`CORE °C`** side-by-side (automatically filtering Blackwell's retired `255 °C` HotSpot sentinel).
  - **RTX 30/40-Series & 3-Sensor GPUs:** Automatically displays **`VRAM °C` + `HOT °C` (HotSpot) + `CORE °C`** side-by-side.
- **Hardware Sensors Used:** Direct `nvml.dll` + `nvapi64.dll` (`NvAPI_GPU_ThermalGetSensors` `0x65FE3AAD`).

#### `⑩` Storage Wings: `[03] NVMe & SSD` and `[04] Secondary Drives`
- **Displays:** Up to **4 physical drives** auto-sorted by tier (**NVMe → SATA SSD → HDD**) with live temperature (`°C`) and per-drive real-time **Read (`R:`) / Write (`W:`)** speeds (`KB/s` & `MB/s`).
- **Hardware Sensors Used:** Metadata-only Win32 `DeviceIoControl` on `\\.\PhysicalDrive0..7` (`IOCTL_DISK_PERFORMANCE` + `IOCTL_STORAGE_QUERY_PROPERTY` `StorageDeviceTemperatureProperty = 52`) — **never wakes sleeping HDDs**.

#### `⑪` Bottom-Center Trapezoid: `[05] Real-Time Network // DATA IN, DATA OUT & Live PING (ms)`
- **Displays:** Live download (`↓ DATA IN`) and upload (`↑ DATA OUT`) auto-scaling between `KB/s` and `MB/s` with dual independent history graphs, plus color-coded **Live Internet Latency (`PING: XX ms` — Green `< 40 ms`, Amber `40–100 ms`, Coral Red `> 100 ms`)**.
- **Hardware Sensors Used:** `iphlpapi.dll` `GetIfTable` (filtering physical Ethernet/Wi-Fi NICs and deduplicating Windows WFP/QoS virtual filter layers by 6-byte physical MAC address) + non-blocking 2s `IcmpSendEcho` RTT probe (`< 32 bytes / 2s`).

#### `⑫` Open Central Tactical Viewport (`964 × 518 px`)
- **Displays:** Unobstructed central window for **looping 60fps videos/GIFs**, **live `RTSP` IP cameras**, **remote `Dahua P2P` NVR channels**, or `#000000` pure AMOLED black.

---

## 5. Intelligent Hardware Diagnostics & Alert System (`STATES`)

Audited every `500 ms` across all 5 HUDs:

| Alert Level | Display Code | Trigger Condition |
| :--- | :--- | :--- |
| **Nominal (Green)** | `OK` | All ATX voltage rails, CMOS battery, fans, and temperatures within safe limits. |
| **Critical (Red)** | `THROTTLE!` / `GPU LIMIT!` | CPU hardware `PROCHOT` (`MSR 0x19C`) or GPU *Hardware Thermal Slowdown* (`NVML`). |
| **Critical (Red)** | `12V CRIT!` / `5V CRIT!` / `3.3V CRIT!` | ATX rail outside `±8%` (`12V`: `11.04–12.96V`, `5V`: `4.60–5.40V`, `3.3V`: `3.04–3.56V`). |
| **Warning (Amber)** | `12V ALERTA` / `5V ALERTA` / `3.3V ALERTA` | ATX rail outside `±5%` spec (`12V`: `11.40–12.60V`, `5V`: `4.75–5.25V`, `3.3V`: `3.135–3.465V`). |
| **Critical / Amber** | `BAT 3V!` / `BAT 3V` | Motherboard `CR2032 CMOS` battery low (`< 2.75V` warning, `< 2.55V` critical). |
| **Critical / Amber** | `CPU TEMP!` / `CPU ALTA` | CPU temperature `≥ 85 °C` (warning) or `≥ 92 °C` (critical). |
| **Critical / Amber** | `GPU TEMP!` / `GPU ALTA` | GPU Core `≥ 83 °C` (warning) or `≥ 88 °C` / HotSpot `≥ 100 °C` (critical). |
| **Critical / Amber** | `NVMe / HDD TEMP` | Drive exceeds its NVMe/S.M.A.R.T. warning or critical threshold (`60 °C / 70 °C` default). |
| **Warning (Amber)** | `FAN ALERT` / `RAM > 95%` | CPU fan at `0 RPM` while CPU `> 65 °C`, or physical RAM usage `> 95%`. |

---

## 6. The 6 Interchangeable Complete HUD Designs (`HUD 1` Open-Center + `HUDs 2–6` Smoked-Glass)

Switch instantly from the System Tray menu (`Interchangeable HUD Design`) or set `hud_style` in `config.toml`.
Every single HUD (`HUD 1` through `HUD 6`) displays the **exact same complete telemetry dataset** (`CPU Temp/%/Watts/GHz/Vcore`, `GPU Multi-Diode Temps/%/Watts/VRAM`, `RAM GB + DDR Spec`, `Display Hz / 3D FPS + 10s 1% Low + Frametime ms`, `Network DATA IN/OUT`, `All 4 Drives with [C:] Letters, Temps & R/W`, `CPU/CHA/GPU Fan PWM %`, `Motherboard ATX/CMOS Voltages`, and `STATES` Hardware Health Alert Box):

- **`HUD 1` (`"hud4"` — Central Visor / Principal Open-Center Cockpit):** The **only** HUD engineered with an unobstructed central viewport specifically framed for live IP cameras, `x2/x4/x6/x8` mosaics, loop videos, and GIFs.
- **`HUDs 2–6` (`"hud1"`, `"hud2"`, `"hud3"`, `"hud5"`, `"hud6"`):** Engineered to present large, ultra-organized telemetry across the full canvas while automatically switching their card surfaces to **smoked-glass translucency (`~58%` alpha)** whenever a background video, GIF, or live camera/mosaic is playing behind them!

### `HUD 1` (`hud4`) — Central Visor: Tactical Open-Center Cockpit *(Default)*
![HUD 1 Central Visor Pure Black OLED Mode](assets/hud4_preview.png)

### `HUD 6` (`hud6`) — Human Pro ★ *(NEW in `v1.3.0` — Cognitive-Ergonomics & Symmetrical Sightlines)*
Designed around human visual ergonomics (`< 0.2 s` peripheral glance time):
- **Top Eye-Entry Horizon:** Peripheral-left `STATES` health pill + ATX/CMOS voltages, dead-center hero `FPS / Hz` + `Frametime ms` + `1% Low`, and right-side `CPU / CHA / GPU` cooling PWM triad.
- **Twin Symmetrical `CPU` & `GPU` Silicon Pillars:** Identical horizontal sightlines (`Temp °C` | `Load %` | `Power W` + full-width load waveforms) so your eyes compare CPU vs. GPU load, temperature, and wattage instantaneously.
- **Bottom Infrastructure Trio:** Combined `System RAM (DDR spec) + GPU VRAM` card, live `Network DATA IN / OUT` dual-sparkline module, and a `2×2` matrix of all `4 Physical Drives` (`[C:]`, `[D:]`, capacity, temp, and live R/W).

![HUD 6 Human Pro Ergonomic Design](assets/hud6_preview.png)

### `HUD 2` (`hud1`) — Industrial Radial Gauges *(Complete Telemetry + Smoked-Glass Ready)*
![HUD 2 Industrial Radial](assets/hud1_preview.png)

### `HUD 3` (`hud2`) — Technical Blueprint 3-Column *(Complete Telemetry + Smoked-Glass Ready)*
![HUD 3 Technical Blueprint](assets/hud2_preview.png)

### `HUD 4` (`hud3`) — Cyber Matrix Neon *(Complete Telemetry + Smoked-Glass Ready)*
![HUD 4 Cyber Matrix](assets/hud3_preview.png)

### `HUD 5` (`hud5`) — Panoramic Top & Bottom Decks *(Complete Telemetry + Wide Center Strip)*
![HUD 5 Panoramic Decks](assets/hud5_preview.png)

---

## 7. Live IP Security Cameras (`RTSP`), Remote `Dahua P2P`, `x1/x2/x4/x6/x8` Mosaic & PC Speaker Audio (`v1.2.0`)

Monitor your home, studio, or office cameras live on your PC case / desk OLED screen — even while playing fullscreen 3D games — with instant switching, multi-camera mosaics, and optional live audio:

### `x1 / x2 / x4 / x6 / x8` Simultaneous Multi-Camera CCTV Mosaics (`v1.2.0`)
- Switch instantly between **`x1` (Fullscreen Single Camera)**, **`x2` (`2×1` Side-by-Side)**, **`x4` (`2×2` Quad View)**, **`x6` (`3×2` Grid)**, and **`x8` (`4×2` 8-Camera Matrix)** from the System Tray menu or the visual Camera Order Manager GUI (`camera_grid = 1 | 2 | 4 | 6 | 8`).
- **Zero Extra USB 2.0 Bandwidth:** Each visible camera is decoded in lightweight **Sub-Stream** directly at its exact tile resolution and composited into a single `1600×720` frame before JPEG encoding — requiring the **exact same USB 2.0 transfer bandwidth as a single camera**.
- **Zero HUD Occlusion:** In **`HUD 4` (`camera_hud` / `rtsp_hud`)**, the `x2 / x4 / x6 / x8` mosaic frames itself cleanly inside `HUD 4`'s `956 × 512 px` open central viewport (automatically hiding the decorative center reticle so no telemetry wing covers any camera cell), while **`Camera Only` (`camera` / `rtsp`)** spans 100% of the AMOLED panel.

### Live Camera Audio Through PC Speakers (`camera_audio`, `v1.2.0`)
- Enable **`🔊 Play Camera (#1) Audio on PC Speakers`** from the System Tray menu or Camera Order Manager GUI (`camera_audio = true`, disabled by default).
- **Single-Camera Mode (`x1`):** Plays the active camera's live audio track (`G.711A/U`, `AAC`, `PCM` via native `dhplay.dll` `PLAY_PlaySound` for Dahua NetSDK/P2P or `WinMM waveOut` for RTSP) directly through your default Windows speakers/headphones. Cameras without a microphone continue streaming video silently without errors.
- **Multi-Camera Mosaics (`x2 / x4 / x6 / x8`):** **Strictly isolates audio output to Camera `#1` (the primary top-left slot)** while keeping cameras `#2` through `#8` 100% muted so audio tracks never overlap. Stepping cameras via **`Ctrl + Alt + Left / Right Arrow`** or moving a camera to `#01` shifts both the mosaic order and the active audio channel automatically.

### Sub-Stream Always Default (`rtsp_substream = true`, `camera_substream = true`)
- By default, **all camera connections always request lightweight Sub-Stream video** (`rType = 3` on Dahua NetSDK, `subtype=1` on Dahua RTSP, and `/Channels/X02` on Hikvision/ONVIF RTSP with automatic fallback to Main Stream if a single-stream camera lacks a Sub-Stream).
- Sub-Stream keeps remote internet bandwidth minimal, prevents USB 2.0 frame drops, and decodes instantaneously — while still letting you manually switch to **Main Stream HD** anytime in `x1` mode from the System Tray menu.

### Zero-Decode Standby GOP Preload, Win32 Job Object Guard & Visual Configurator (`v1.4.0`)
- **`~75%–85%` Lower CPU Usage with Preloaded Cameras:** Standby preloaded cameras (`[✓] Preloaded`) store **only a compressed DHAV GOP ring buffer** (from the latest `0xFD` I-frame Keyframe) in RAM at **`0.0%` CPU decoding**, flushing the cached GOP burst into the decoder in `< 2 ms` on `Ctrl+Alt+Arrow` switch while recycling pre-allocated RGBA frame buffers (`0` per-frame heap allocations).
- **Win32 Job Object Anti-Zombie Protection & Lazy SDK Unloading:** `dh-fwd.exe` and `ffmpeg.exe` are bound to a kernel `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE` handle (eliminating orphan `dh-fwd.exe` processes across crashes or upgrades), and `dhnetsdk.dll` unloads all `~115` internal SDK threads via `CLIENT_Cleanup` whenever Dahua mode is exited.
- **Visual Dahua P2P & RTSP Camera Configuration Window:** Open **`⚙ Configure Dahua P2P NVR & RTSP Cameras (Visual Window)...`** directly from the System Tray menu to enter NVR P2P credentials (with masked `••••••` password) and add, rename, update, or remove `rtsp://` cameras without ever opening `config.toml` in a text editor.

### Strict On-Demand Dahua P2P Port Lifecycle & Persistent Sessions (`v1.2.0`)
- **On-Demand P2P Activation & Automatic Port Closure:** `dh-fwd.exe` and local P2P ports (`18777`, `18554`) are opened **exclusively when a Dahua P2P camera view is active**, and are **100% closed (`0` background processes, `0` listening ports)** the instant you switch to `Pure-Black OLED Dashboard`, `Local Loop Video`, or pure `RTSP` — leaving your remote NVR's cloud P2P connections completely free for mobile apps or our companion Android HUD edition.
- **Persistent Dahua NetSDK Login Pool (`dhnetsdk.dll` + `dhplay.dll`):** While viewing Dahua cameras, authenticated `CLIENT_LoginEx2` sessions stay pooled in RAM across channel switches with serialized `CLIENT_RealPlayEx` handshakes (`dh-fwd.log` locked to `0 bytes` Read-Only for `0 B/s` SSD wear).
- **Non-Exclusive `Ctrl + Alt + Left / Right Arrow` Global Hotkey (`WH_KEYBOARD_LL`):** Dedicated `0%`-CPU low-level keyboard hook thread eliminates Win32 `RegisterHotKey` single-process conflicts, allowing both Thermalright OLED HUD and the companion Android Smartphone HUD to use **`Ctrl + Alt + Left / Right Arrow`** on the same PC simultaneously.

### Visual Camera Order & Selective Sub-Stream Preload Manager (`< 20 ms` Instant Zapping)
Open **`⚡ Configure Camera Order & Preload (Ctrl+Alt+◄/►)...`** directly from the System Tray right-click menu to customize your exact monitoring workflow in a dedicated non-blocking window:

- **Custom `Ctrl + Alt + Left / Right Arrow` Sequence (`#01, #02, #03...`):**
  - Freely reorder and mix custom `[[rtsp_cameras]]` and Dahua P2P / SmartPSS NVR channels (`▲ Move Up [Alt+↑]`, `▼ Move Down [Alt+↓]`, `⇈ Move to #01`, `⇊ Move to Bottom`) completely independently of your NVR's physical channel numbering.
- **Per-Camera Selective Sub-Stream RAM Preload (`[✓] Preloaded`):**
  - Instead of wasting bandwidth preloading every camera, each camera has its own individual preload checkbox.
  - Check **1 camera** (when alternating between 2 specific views), **4 cameras** (when monitoring 4 entry points simultaneously), or **0 cameras** (`✕ Clear All Preloads` for `0 KB/s` background traffic).
  - Checked cameras keep their Sub-Stream live-decoded in RAM (`~0.1%` CPU standby mode) and promote to the OLED screen in **`< 20 ms` with zero loading screen** when pressed via `Ctrl + Alt + Left / Right Arrow` or clicked in the tray menu — automatically returning to the RAM preload pool when you switch away.
- **Include / Skip in Hotkey Cycle (`[✓] In Rotation`):**
  - Temporarily uncheck unused or offline NVR channels so `Ctrl + Alt + Left / Right Arrow` skips straight past them.
- **Live OLED Preview & Automatic Local Persistence:**
  - Double-click any camera row (or click **`👁 Preview on OLED Now`**) to display it immediately on the physical screen without closing the manager window.
  - Every order move and checkbox toggle is **atomically saved and flushed (`sync_all` + `.bak` recovery) to your local `config.toml` immediately**, so your custom camera order and preload selections persist automatically across app restarts, Windows reboots, and version upgrades.

### Easy Camera Setup
- **1-Click Clipboard RTSP Import:** Copy any `rtsp://username:password@ip:554/...` URL (`Ctrl + C`), right-click the tray icon → **`Custom RTSP / IP Cameras`** → **`+ Add RTSP camera from Clipboard`**. Supports Hikvision, Dahua, EZVIZ, Tapo, Reolink, Amcrest, Ubiquiti, passwords containing `@` symbols, and Dahua/Imou TCP NetSDK ports (`37777`).
- **Remote Dahua NVR / SmartPSS P2P Serial Support:** Enter your own `nvr_serial`, `nvr_user`, and `nvr_password` in `config.toml` (with `dh-fwd.exe` placed in the app folder). If *SmartPSS* is installed, channel names are imported automatically.
- **Optional Auto-Carousel:** Disabled by default (`camera_carousel_sec = 0`) so your view never changes unexpectedly, with optional `15 s`, `30 s`, or `60 s` automatic rotation.

---

## 8. OLED Lifespan Protection, Global Hotkeys & Extra Controls

- **Global Hotkeys (`Ctrl + Alt + Arrows` — Works Inside Fullscreen Games):**
  - **`Ctrl + Alt + Left / Right Arrow`:** Instantly steps backward/forward through your custom camera sequence (or shifts the active `x2 / x4 / x6 / x8` mosaic & Slot `#1` audio channel).
  - **`Ctrl + Alt + Up Arrow` *(NEW in `v1.3.0`)*:** **Hides the HUD and maximizes the active background** (IP cameras, `x2/x4/x6/x8` mosaic, loop video, or GIF) to occupy the maximum possible screen area **with 0% aspect-ratio distortion** — automatically computing the optimal aspect-preserving `cols × rows` packing for up to 8 simultaneous cameras with zero stretching.
  - **`Ctrl + Alt + Down Arrow` *(NEW in `v1.3.0`)*:** **Restores the HUD** and returns immediately to your exact previous HUD + aspect state.
  - **Per-App Global Hotkey Toggle (`hotkeys_enabled`, *NEW in `v1.4.0`*):** Pause or enable `Ctrl + Alt + Arrow` hotkeys in 1 click from the System Tray menu when running alongside the companion Android Smartphone HUD.
- **Floating Red Emergency Alert Pill & Customizable Auto-3D Game HUD Switcher *(Updated in `v1.4.1`)*:**
  - Even when the HUD is hidden (`Ctrl + Alt + Up` or fullscreen camera/video mode), any **Critical PC hardware alert** (`THROTTLE!`, `CPU ≥ 92°C`, `GPU ≥ 88°C`, critical ATX rail fault) automatically renders a high-contrast **Coral-Red Floating Emergency Pill** at the top of the OLED screen.
  - Optional **`🎮 Auto-HUD on 3D Game Launch`** submenu in the System Tray can be freely **enabled or disabled**, lets you **pick any of the 6 HUDs (`HUD 1` through `HUD 6: Human Pro ★`)** to display automatically whenever a 3D game starts, and **automatically restores your exact previous HUD, visibility, and camera/video state** as soon as the game closes.
- **Universal Multi-PC Hardware & Multi-Display Resolution Support *(NEW in `v1.3.0`)*:**
  - Automatically detects and displays real hardware names & specs on any PC: **any GPU** (`NVIDIA GeForce`, `AMD Radeon` via `atiadlxx.dll`, `Intel Arc / Iris / UHD` via `DXGI` `IDXGIAdapter3` with real dedicated VRAM size & live usage), **any CPU** (`Intel Core`, `Core Ultra`, `AMD Ryzen`, `Threadripper` + live Win32 `CallNtPowerInformation` boost `GHz`), **real RAM spec** (`SMBIOS Type 17` generation & MT/s speed such as `DDR4-3200` or `DDR5-6000`), **real physical drives** (`PhysicalDrive0..15` mapped to mounted volume letters `[C:]`, `[D:]` + exact capacity `1TB`, `2TB`), and **real primary monitor tag** (`FHD · 1920x1080`, `QHD 2K · 2560x1440`, `UWQHD`, `4K UHD`).
  - Vector resolution auto-scaler adapts every HUD layout cleanly across all `87AD:70DB` USB panel resolutions (`1600×720`, `1920×462`, `1920×440`, `1280×480`, `960×540`, `800×480`, `640×480`, `320×320`) in both landscape and portrait orientations.
- **Automatic Windows Monitor Off & Black Screensaver Mirroring (`mirror_monitor_sleep = true`):**
  - Hooks Windows `GUID_CONSOLE_DISPLAY_STATE` power events and active `scrnsave.scr` state. Whenever your main monitors turn off or your Windows screensaver activates, the AMOLED panel automatically turns **100% off (`#000000` pure black)** while keeping video/camera streams warm for **`< 50 ms` instant wake-up** the moment you touch your mouse or keyboard (pausing streams only after >15 minutes of overnight sleep).
- **Orbital Anti-Burn-In (`anti_burn_in = true`):** Smooth `±3 px` sinusoidal pixel-shift every 2 minutes in static `dashboard` mode.
- **4-Way Rotation (`0°`, `90°`, `180°`, `270°`)** with automatic portrait layout adaptation and **Software Brightness (`15%–100%`)**.
- **Live Screen Capture (`--capture` or Tray Menu):** Saves an exact `1600×720` `.png` snapshot of whatever is currently displayed on the Thermalright screen.
- **Zero-Polling Instant Hot-Reload:** Kernel `FindFirstChangeNotificationW` applies any `Ctrl + S` edit in `config.toml` in `< 1 s`.

---

## 9. System Tray Interactive Context Menu

Right-click the tray icon next to your Windows clock to control everything live:

```text
├── OLED 87AD:70DB Connected (SSCRM-V3, 1600x720)
├── Live Telemetry / Camera Status & Current 3D FPS / Hz
├── ──────────────────────────────────────────────
├── Mode: Pure-Black OLED Dashboard
├── Mode: RTSP / IP Camera + Sensor HUD
├── Mode: RTSP / IP Camera Only
├── Mode: Dahua P2P Camera + Sensor HUD
├── Mode: Dahua P2P Camera Only
├── Mode: Local Loop Video + Sensor HUD
├── Mode: Local Loop Video Only
├── ──────────────────────────────────────────────
├── Interchangeable HUD Design          ► (HUD 1 Central Visor / HUD 2..5 Smoked Glass / HUD 6 Human Pro ★)
├── Hide HUD / Maximize Background (Ctrl+Alt+▲) & Restore HUD (Ctrl+Alt+▼)
├── Custom RTSP / IP Cameras            ► (Camera List / + Add from Clipboard / Sub-Stream [Default ON])
├── Dahua P2P / SmartPSS Cameras        ► (Configure P2P / CH01..CH16+ [⚡ PRELOADED] / Sub-Stream [Default ON])
├── ⚡ Configure Order, Mosaic & Preload (Ctrl+Alt+◄/►)...
├── ⊞ Simultaneous Cameras on Screen    ► (x1 Fullscreen / x2 [2×1] / x4 [2×2] / x6 [3×2] / x8 [4×2])
├── 🔊 Play Camera (#1) Audio on PC Speakers
├── Ctrl+Alt+◄/► Sequence & Carousel    ► (Open Manager / ◄ Prev / ► Next / #01..#N Custom Order / Carousel)
├── Pick Local Video / GIF File...
├── Aspect Ratio (Cameras / Video)      ► (Proportional Fit + Black Bars / 20:9 Fill Zoom / Stretch)
├── ──────────────────────────────────────────────
├── Target FPS                          ► (15 / 20 / 25 / 30 / 60 FPS)
├── Screen Rotation                     ► (0° / 90° / 180° / 270°)
├── OLED Brightness                     ► (100% / 80% / 60% / 40%)
├── Full Left Strip Punch-Hole Mask (76px)
├── OLED Anti-Burn-In Pixel Shift
├── Mirror Windows Monitor Sleep / Screensaver
├── Start Automatically with Windows
├── ──────────────────────────────────────────────
├── Capture Current Screen Image (.png)
├── Edit Configuration (config.toml)
├── View Diagnostic Log (from RAM)
└── Exit
```

---

## 10. Quick Installation & System Requirements

### Option 1: Single-File Windows Installer *(Recommended)*
1. Download **[`Thermalright-OLED-HUD-Setup-v1.4.1.exe`](https://github.com/hecthork/thermalright-oled-hud/releases/latest/download/Thermalright-OLED-HUD-Setup-v1.4.1.exe)** *(or **[`Thermalright-OLED-HUD-Portable-v1.4.1.zip`](https://github.com/hecthork/thermalright-oled-hud/releases/latest/download/Thermalright-OLED-HUD-Portable-v1.4.1.zip)**)*.
2. Right-click → **Run as administrator** *(recommended so Setup can register UAC-free elevated logon autostart for Kernel ETW FPS and direct `PawnIO` hardware telemetry)*.
3. Setup installs `thermalright-oled-hud.exe` to `%LOCALAPPDATA%\Programs\Thermalright-OLED-HUD`, **preserves your existing `config.toml` & custom camera order on upgrades** (or generates a clean blank `config.toml` on fresh install), creates Desktop & Start Menu shortcuts, and includes `Uninstall.bat`.

### Requirements & Optional Components
- **OS:** Windows 10 or Windows 11 (`x64`).
- **USB Driver:** Thermalright WinUSB driver for `VID_87AD&PID_70DB` *(installed automatically if TRCC's base driver was ever installed; keep TRCC closed so the USB interface is free)*.
- **`ffmpeg.exe` *(optional — required for loop videos, GIFs, or RTSP cameras)*:** Place `ffmpeg.exe` in the app folder or in your Windows `PATH` (also auto-detects `C:\Program Files\TRCCCAP\ffmpeg.exe`).
- **`PawnIO` / *FanControl* *(optional — recommended for 24/7 direct motherboard ATX voltages & Intel RAPL Watts)*:** Automatically utilizes signed modules if [*FanControl*](https://getfancontrol.com/) or [*PawnIO*](https://pawnio.eu/) is installed.
- **`dh-fwd.exe` *(optional — required only for remote Dahua P2P serial tunneling)*:** Place `dh-fwd.exe` next to the `.exe`.

---

## 11. Full `config.toml` Reference, CLI Flags & Building from Source

### `config.toml` Keys

| Key | Allowed Values | Default | Description |
| :--- | :--- | :--- | :--- |
| `mode` | `"dashboard"`, `"rtsp_hud"`, `"rtsp"`, `"camera_hud"`, `"camera"`, `"video_hud"`, `"video"` | `"dashboard"` | Active visual source and HUD visibility. |
| `hud_style` | `"hud4"`, `"hud1"`, `"hud2"`, `"hud3"`, `"hud5"`, `"hud6"` | `"hud4"` | Active interchangeable HUD template (`"hud4"` = HUD 1 Central Visor, `"hud6"` = HUD 6 Human Pro ★). |
| `video_path` | Local file path | `""` | Path to `.mp4 / .mkv / .webm / .mov / .avi / .gif` for infinite-loop playback. |
| `video_aspect` | `"fit"`, `"fill"`, `"stretch"` | `"fit"` | `fit` (proportional + black OLED bars), `fill` (`20:9` full-bleed zoom), or `stretch`. |
| `active_rtsp_camera` | `1..N` | `1` | Active camera index (1-based) in `[[rtsp_cameras]]`. |
| `rtsp_substream` | `true` / `false` | `true` | Always uses lightweight Sub-Stream by default (`true`); set `false` manually for HD Main Stream. |
| `nvr_label` | Any string | `"NVR P2P"` | Custom badge label for your P2P NVR. |
| `nvr_serial` | P2P Serial | `""` | Your Dahua NVR P2P serial *(empty by default)*. |
| `nvr_user` | Username | `""` | Your Dahua NVR username *(empty by default)*. |
| `nvr_password` | Password | `""` | Your Dahua NVR password *(empty by default)*. |
| `camera_channel` | `1..32` | `1` | Active P2P NVR camera channel. |
| `camera_substream` | `true` / `false` | `true` | Always uses Sub-Stream by default (`true`) for fast, smooth remote P2P streaming. |
| `camera_grid` | `1`, `2`, `4`, `6`, `8` | `1` | Simultaneous cameras displayed on the OLED (`1` fullscreen, `2×1`, `2×2`, `3×2`, `4×2` mosaic). |
| `camera_audio` | `true` / `false` | `false` | Plays live camera audio through PC speakers (strictly Camera `#1` only in `x2/x4/x6/x8` mosaics). |
| `camera_order` | Array of IDs | `[]` | Custom `Ctrl+Alt+Arrow` camera sequence (e.g. `["rtsp:1", "p2p:5", "p2p:1"]`), persisted automatically by the Tray GUI Manager. |
| `preloaded_cameras` | Array of IDs | `[]` | Selected cameras kept pre-connected in Sub-Stream RAM (`< 20 ms` instant zapping), e.g. `["rtsp:1", "p2p:5"]`. |
| `disabled_cameras` | Array of IDs | `[]` | Cameras temporarily skipped during `Ctrl+Alt+Arrow` / carousel rotation. |
| `hide_camera_hole` | `true` / `false` | `false` | `false` uses 100% panel area with the discreet sculpted cove; `true` masks a `76 px` left strip. |
| `camera_carousel_sec` | `0` or `5..3600` | `0` | Seconds between automatic camera rotations (`0` = disabled). |
| `mirror_monitor_sleep` | `true` / `false` | `true` | Blanks OLED (`#000000`) when Windows turns off monitors or runs the screensaver. |
| `fps` | `2..60` | `15` | Target framerate (auto-capped at `30` in video/camera modes for USB 2.0 stability). |
| `rotation` | `0`, `90`, `180`, `270` | `0` | Display orientation in degrees. |
| `brightness` | `15..100` | `80` | Software brightness percentage. |
| `jpeg_quality` | `45..95` | `78` | Base JPEG quality (auto-regulated below the `68 KB` SRAM limit for video/cameras). |
| `anti_burn_in` | `true` / `false` | `true` | `±3 px` orbital pixel-shifting in static `dashboard` mode. |
| `hotkeys_enabled` | `true` / `false` | `true` | Enables or pauses `Ctrl+Alt+Arrow` global hotkeys in this app independently of Companion Smartphone HUD. |
| `auto_game_enabled` | `true` / `false` | `false` | Enables or disables automatic HUD switching when a 3D game starts (restores exact previous state on exit). |
| `auto_game_hud` | `"hud4"`, `"hud1"`, `"hud2"`, `"hud3"`, `"hud5"`, `"hud6"` | `"hud6"` | Target HUD (`HUD 1`..`HUD 6`) shown automatically while a 3D game is running when `auto_game_enabled = true`. |

### Command-Line Flags
- `thermalright-oled-hud.exe --capture [optional_output.png]` — Captures an exact `1600×720` PNG of the live OLED frame.
- `thermalright-oled-hud.exe --self-test [output.png]` — Tests `87AD:70DB` WinUSB connection and sends a live telemetry frame.
- `thermalright-oled-hud.exe --test-rtsp-preview [output.png]` — Tests decoding the first `[[rtsp_cameras]]` stream.
- `thermalright-oled-hud.exe --test-all-huds <output_dir>` — Generates `.png` previews of all 6 HUD designs.
- `thermalright-oled-hud.exe --dump-sensors` — Exports all raw detected hardware sensors to `hwinfo-sensors-dump.txt`.

### Build from Source
```powershell
git clone https://github.com/hecthork/thermalright-oled-hud.git
cd thermalright-oled-hud
Copy-Item config.example.toml config.toml

# Build main optimized executable
cargo build --release --bin hwinfo-oled

# (Optional) Build single-file Windows installer (.exe)
cargo build --release --bin Thermalright-OLED-HUD-Setup
```

---

## License

Distributed under the **MIT License**. See [`LICENSE`](LICENSE) for full details.
