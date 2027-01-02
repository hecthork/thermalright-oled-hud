#![windows_subsystem = "windows"]

mod cam_config_dlg;
mod cam_manager;
mod config;
mod dahua_sdk;
mod direct_hw;
mod hwinfo;
mod p2p;
mod pc_audio;
mod render;
mod tray;
mod usb;
mod video;
mod win32;

use config::{AppConfig, AspectMode, CameraId, HudStyle};
use dahua_sdk::{
    invalidate_host_logins, is_dahua_sdk_available, logout_all_pooled_sessions,
    stop_all_dahua_audio, suspend_dahua_sdk_if_idle, take_p2p_tunnel_heal_needed,
};
use hwinfo::HwInfoReader;
use p2p::{load_smartpss_cameras, CameraChannel, DahuaP2pTunnel, LOCAL_P2P_SDK_PORT};
use pc_audio::RtspPcAudioMonitor;
use render::OledRenderer;
use std::collections::{HashMap, HashSet, VecDeque};
use std::path::PathBuf;
use std::ptr::null;
use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering};
use std::sync::mpsc::sync_channel;
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;
use std::time::{Duration, Instant};
use tray::{SharedStatus, SystemTray};
use usb::ThermalrightUsb;
use video::{redact_camera_url, VideoStream};
use win32::*;

struct UsbWorkerStats {
    is_connected: AtomicBool,
    frames_sent: AtomicU64,
    last_frame_bytes: AtomicUsize,
    wire_w: AtomicUsize,
    wire_h: AtomicUsize,
    pm_sub: AtomicUsize,
    status_text: Mutex<String>,
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.len() > 1 {
        unsafe {
            let _ = AttachConsole(ATTACH_PARENT_PROCESS);
        }
        match args[1].as_str() {
            "--self-test" => {
                let out_png = args.get(2).cloned();
                std::process::exit(run_self_test(out_png));
            }
            "--test-rtsp-preview" => {
                let out_png = args.get(2).cloned();
                std::process::exit(run_rtsp_preview_test(out_png));
            }
            "--test-all-huds" => {
                let out_dir = args.get(2).cloned().unwrap_or_else(|| ".".to_string());
                std::process::exit(run_test_all_huds(&out_dir));
            }
            "--capture" => {
                let out_png = args.get(2).cloned();
                std::process::exit(run_capture_live_frame(out_png));
            }
            "--dump-sensors" => {
                std::process::exit(run_dump_sensors());
            }
            _ => {}
        }
    }

    unsafe {
        let mutex_name = to_wide("Global\\ThermalrightOledHud_87AD_70DB");
        let h_mutex = CreateMutexW(null(), 1, mutex_name.as_ptr());
        if h_mutex.is_null() || GetLastError() == ERROR_ALREADY_EXISTS {
            log_line("Otra instancia de hwinfo-oled ya está activa; saliendo.");
            return;
        }
    }

    run_daemon();
}

fn spawn_usb_writer_thread(
    stop_flag: Arc<AtomicBool>,
) -> (
    std::sync::mpsc::SyncSender<Vec<u8>>,
    Arc<UsbWorkerStats>,
    thread::JoinHandle<()>,
) {
    let mut usb = ThermalrightUsb::new();
    let ok = usb.try_connect();
    let stats = Arc::new(UsbWorkerStats {
        is_connected: AtomicBool::new(ok),
        frames_sent: AtomicU64::new(0),
        last_frame_bytes: AtomicUsize::new(0),
        wire_w: AtomicUsize::new(usb.wire_width as usize),
        wire_h: AtomicUsize::new(usb.wire_height as usize),
        pm_sub: AtomicUsize::new(((usb.pm_code as usize) << 8) | (usb.sub_code as usize)),
        status_text: Mutex::new(usb.last_status.clone()),
    });

    let (tx, rx) = sync_channel::<Vec<u8>>(2);
    let stats_bg = Arc::clone(&stats);

    let handle = thread::spawn(move || {
        while !stop_flag.load(Ordering::Relaxed) {
            let Ok(packet) = rx.recv_timeout(Duration::from_millis(200)) else {
                continue;
            };
            let write_start = Instant::now();
            let sent = usb.send_prebuilt_packet(&packet);
            stats_bg.is_connected.store(usb.is_connected, Ordering::Relaxed);
            stats_bg.wire_w.store(usb.wire_width as usize, Ordering::Relaxed);
            stats_bg.wire_h.store(usb.wire_height as usize, Ordering::Relaxed);
            stats_bg.pm_sub.store(
                ((usb.pm_code as usize) << 8) | (usb.sub_code as usize),
                Ordering::Relaxed,
            );
            if sent {
                stats_bg.frames_sent.store(usb.frames_sent, Ordering::Relaxed);
                stats_bg
                    .last_frame_bytes
                    .store(usb.last_frame_bytes, Ordering::Relaxed);
                // Hardware safety guard: enforce >= 16ms minimum cycle like official USBLCDNEW.dll (Sleep(15)+1)
                let min_gap = Duration::from_millis(16);
                let took = write_start.elapsed();
                if took < min_gap {
                    thread::sleep(min_gap - took);
                }
            } else if usb.is_connected {
                // Transient single-frame timeout cleared via WinUsb_ResetPipe: brief 20ms breather, NO USB reset!
                thread::sleep(Duration::from_millis(20));
            } else {
                if let Ok(mut st) = stats_bg.status_text.lock() {
                    *st = usb.last_status.clone();
                }
                thread::sleep(Duration::from_millis(250));
            }
        }
    });

    (tx, stats, handle)
}

fn run_daemon() {
    unsafe {
        let _ = timeBeginPeriod(1);
    }

    let (detected_serial, detected_label, cameras) = load_smartpss_cameras();
    let (mut initial_cfg, mut last_cfg_mtime, loaded_ok) = AppConfig::load_or_create_checked();
    let mut dirty_init = false;
    if loaded_ok {
        if initial_cfg.nvr_serial.trim().is_empty() && !detected_serial.is_empty() {
            initial_cfg.nvr_serial = detected_serial;
            dirty_init = true;
        }
        if initial_cfg.nvr_label == "NVR P2P" {
            if let Some(lbl) = detected_label {
                initial_cfg.nvr_label = lbl;
                dirty_init = true;
            }
        }
        if initial_cfg.ensure_camera_order_persisted(&cameras) {
            dirty_init = true;
        }
        if dirty_init {
            initial_cfg.save();
            last_cfg_mtime = std::fs::metadata(AppConfig::config_path())
                .ok()
                .and_then(|m| m.modified().ok());
        }
    }

    pc_audio::set_global_hotkeys_enabled(initial_cfg.hotkeys_enabled);
    log_line(&format!(
        "Iniciando hwinfo-oled. mode={}, fps={}, rtsp_cams={}, active_rtsp={}, smartpss_cams={}",
        initial_cfg.mode,
        initial_cfg.fps,
        initial_cfg.rtsp_cameras.len(),
        initial_cfg.active_rtsp_camera,
        cameras.len()
    ));

    let mut renderer = match OledRenderer::new() {
        Ok(r) => r,
        Err(e) => {
            log_line(&format!("Error fatal iniciando renderizador: {}", e));
            return;
        }
    };

    let stop_flag = Arc::new(AtomicBool::new(false));
    let (usb_tx, usb_stats, usb_thread) = spawn_usb_writer_thread(Arc::clone(&stop_flag));

    let init_usb_status = usb_stats
        .status_text
        .lock()
        .map(|s| s.clone())
        .unwrap_or_default();
    log_line(&format!("Estado USB inicial: {}", init_usb_status));

    let shared_state = Arc::new(Mutex::new(SharedStatus {
        config: initial_cfg,
        cameras: cameras.clone(),
        usb_status: init_usb_status,
        hwinfo_status: "Iniciando...".to_string(),
        measured_fps: 0.0,
        auto_game_3d_active: false,
        game_override: None,
    }));

    let mut tray = SystemTray::new(Arc::clone(&shared_state), Arc::clone(&stop_flag));
    let mut hwinfo = HwInfoReader::new();
    let mut p2p_tunnel: Option<DahuaP2pTunnel> = None;
    let mut last_tunnel_attempt = Instant::now() - Duration::from_secs(10);
    let mut video_stream: Option<VideoStream> = None;
    let mut active_cam_id: Option<CameraId> = None;
    let mut preload_pool: HashMap<CameraId, VideoStream> = HashMap::new();
    let mut preload_retry_at: HashMap<CameraId, Instant> = HashMap::new();
    let mut mosaic_pool: HashMap<CameraId, VideoStream> = HashMap::new();
    let mut mosaic_retry_at: HashMap<CameraId, Instant> = HashMap::new();
    let mut mosaic_rgba_buf: Vec<u8> = Vec::new();
    let mut rtsp_audio_mon = RtspPcAudioMonitor::new();
    let mut preload_sync_timer = Instant::now() - Duration::from_secs(5);
    let mut last_stream_attempt = Instant::now() - Duration::from_secs(10);
    let mut switch_stopwatch: Option<(CameraId, String, Instant)> = None;
    // Preserves the last valid RGBA camera frame across transient P2P relay reconnects so the OLED
    // NEVER drops to a black error screen while silently re-establishing the same camera stream!
    let mut retained_camera_frame: Option<(CameraId, u32, u32, Vec<u8>, Instant)> = None;

    thread::sleep(Duration::from_millis(120));
    let mut snapshot = hwinfo.read(false);
    renderer.record_sample(&snapshot);

    let mut rgb_scratch = Vec::with_capacity(1600 * 720 * 3);
    let mut jpeg_scratch = Vec::with_capacity(196_608);
    // Keep camera/video JPEGs around ~55-68 KB so SSCRM-V3 internal SRAM never hits its ~93 KB watchdog reset!
    let mut adaptive_video_q: u8 = 54;

    // Zero-disk-polling kernel change notification on config directory (0 disk reads while running 24/7)
    let cfg_dir_notify = unsafe {
        AppConfig::config_path()
            .parent()
            .map(|d| {
                let w = to_wide(&d.to_string_lossy());
                FindFirstChangeNotificationW(w.as_ptr(), 0, FILE_NOTIFY_CHANGE_LAST_WRITE)
            })
            .filter(|&h| !h.is_null() && h != INVALID_HANDLE_VALUE)
    };

    let mut sensor_timer = Instant::now();
    let mut cfg_check_timer = Instant::now();
    let mut fps_timer = Instant::now();
    let mut heartbeat_timer = Instant::now();
    let mut tray_timer = Instant::now();
    let mut prev_sent_count = 0u64;
    let mut measured_fps = 0.0f64;
    let mut sensor_seq: u64 = 1;
    let mut last_sent_state: Option<(u64, u64, String, String)> = None;
    let mut last_usb_keepalive = Instant::now() - Duration::from_secs(5);
    let mut carousel_timer = Instant::now();
    let mut sleep_check_timer = Instant::now();
    let mut oled_is_blanked = false;
    let mut blank_since: Option<Instant> = None;
    let mut black_packet_cache: Option<(u32, u32, Vec<u8>)> = None;
    let mut game_3d_ticks: u32 = 0;
    let mut desktop_ticks: u32 = 10;
    let mut auto_game_active = false;

    while !stop_flag.load(Ordering::Relaxed) {
        let frame_start = Instant::now();

        // Immediate wakeup on Ctrl+Alt+Arrow global hotkey camera switch!
        if CAMERA_SWITCH_EVENT.swap(false, Ordering::SeqCst) {
            sensor_seq = sensor_seq.wrapping_add(1);
            last_sent_state = None;
            last_stream_attempt = Instant::now() - Duration::from_secs(10);
            carousel_timer = Instant::now();
        }

        if sensor_timer.elapsed() >= Duration::from_millis(500) {
            snapshot = hwinfo.read(false);
            renderer.record_sample(&snapshot);
            if snapshot.fps_3d.filter(|&f| f > 1.0).is_some() {
                game_3d_ticks = game_3d_ticks.saturating_add(1);
                desktop_ticks = 0;
            } else {
                desktop_ticks = desktop_ticks.saturating_add(1);
                game_3d_ticks = 0;
            }
            let next_auto_game = if game_3d_ticks >= 2 {
                true
            } else if desktop_ticks >= 6 {
                false
            } else {
                auto_game_active
            };
            if next_auto_game != auto_game_active {
                auto_game_active = next_auto_game;
                if let Ok(mut st) = shared_state.lock() {
                    st.auto_game_3d_active = next_auto_game;
                    if st.config.auto_game_enabled {
                        if next_auto_game {
                            st.game_override =
                                Some(tray::GameSessionOverride::from_baseline(&st.config));
                            log_line(&format!(
                                "Juego 3D detectado -> Auto-HUD cambiando a {} (restaurará {} al cerrar el juego).",
                                AppConfig::hud_display_name(&st.config.auto_game_hud),
                                AppConfig::hud_display_name(&st.config.hud_style)
                            ));
                        } else {
                            st.game_override = None;
                            log_line(&format!(
                                "Juego 3D cerrado -> Restaurando estado anterior (mode={}, hud={}).",
                                st.config.mode,
                                AppConfig::hud_display_name(&st.config.hud_style)
                            ));
                        }
                        last_sent_state = None;
                    } else {
                        st.game_override = None;
                    }
                }
            }
            sensor_seq = sensor_seq.wrapping_add(1);
            sensor_timer = Instant::now();
        }

        if cfg_check_timer.elapsed() >= Duration::from_millis(800) {
            let dir_changed = match cfg_dir_notify {
                Some(h) => unsafe {
                    if WaitForSingleObject(h, 0) == WAIT_OBJECT_0 {
                        let _ = FindNextChangeNotification(h);
                        true
                    } else {
                        false
                    }
                },
                None => true,
            };
            if dir_changed {
                if let Ok(mut st) = shared_state.lock() {
                    if st.config.try_reload_if_changed(&mut last_cfg_mtime) {
                        pc_audio::set_global_hotkeys_enabled(st.config.hotkeys_enabled);
                        if st.config.auto_game_enabled && st.auto_game_3d_active {
                            st.game_override =
                                Some(tray::GameSessionOverride::from_baseline(&st.config));
                        } else {
                            st.game_override = None;
                        }
                        log_line(&format!(
                            "Config recargada: mode={}, hud={}, rtsp_idx={}/{}, cam_ch={}, fps={}, hole_mask={}",
                            st.config.mode,
                            st.config.hud_style,
                            st.config.active_rtsp_camera,
                            st.config.rtsp_cameras.len(),
                            st.config.camera_channel,
                            st.config.fps,
                            st.config.hide_camera_hole
                        ));
                        sensor_seq = sensor_seq.wrapping_add(1);
                        last_sent_state = None;
                        last_stream_attempt = Instant::now() - Duration::from_secs(10);
                    }
                }
            }
            cfg_check_timer = Instant::now();
        }

        let cfg = shared_state
            .lock()
            .map(|mut s| {
                let mut eff = s.config.clone();
                if s.config.auto_game_enabled && s.auto_game_3d_active {
                    if s.game_override.is_none() {
                        let init_ov = tray::GameSessionOverride::from_baseline(&s.config);
                        s.game_override = Some(init_ov);
                    }
                    if let Some(ref ov) = s.game_override {
                        eff.mode = ov.live_mode.clone();
                        eff.hud_style = ov.live_hud.clone();
                        eff.video_aspect = ov.live_aspect.clone();
                    }
                }
                eff
            })
            .unwrap_or_default();
        pc_audio::set_global_hotkeys_enabled(cfg.hotkeys_enabled);

        // Optional Camera Carousel (0 = Disabled by default; only rotates when user explicitly activates 15/30/60s)
        if cfg.camera_carousel_sec >= 5
            && !oled_is_blanked
            && matches!(cfg.mode.as_str(), "camera" | "camera_hud" | "rtsp" | "rtsp_hud")
            && carousel_timer.elapsed() >= Duration::from_secs(cfg.camera_carousel_sec as u64)
        {
            carousel_timer = Instant::now();
            if let Ok(mut st) = shared_state.lock() {
                let cams_clone = st.cameras.clone();
                if tray::cycle_camera_step(&mut st.config, &cams_clone, 1) {
                    st.config.save();
                    sensor_seq = sensor_seq.wrapping_add(1);
                    last_sent_state = None;
                    last_stream_attempt = Instant::now() - Duration::from_secs(10);
                }
            }
        }

        // Mirror Windows Monitor Power Off & Windows Screensaver (scrnsave.scr) automatically!
        if sleep_check_timer.elapsed() >= Duration::from_millis(300) {
            sleep_check_timer = Instant::now();
            let want_blank = tray::should_blank_oled_for_monitor_state(cfg.mirror_monitor_sleep);
            if want_blank != oled_is_blanked {
                oled_is_blanked = want_blank;
                last_sent_state = None;
                if want_blank {
                    blank_since = Some(Instant::now());
                    last_usb_keepalive = Instant::now() - Duration::from_secs(5);
                    log_line("Monitor / Protector de pantalla activo -> Apagando píxeles OLED (#000000).");
                } else {
                    let slept_for = blank_since.map(|t| t.elapsed()).unwrap_or_default();
                    blank_since = None;
                    // If dh-fwd sat completely idle (> 45s) while monitors were off with no active stream,
                    // recycle it immediately on wake so we never hit an expired 30s cloud relay agent!
                    if slept_for >= Duration::from_secs(45) && video_stream.is_none() && mosaic_pool.is_empty() {
                        preload_pool.clear();
                        mosaic_pool.clear();
                        p2p_tunnel = None;
                        invalidate_host_logins("127.0.0.1", LOCAL_P2P_SDK_PORT);
                        last_tunnel_attempt = Instant::now() - Duration::from_secs(10);
                    }
                    sensor_seq = sensor_seq.wrapping_add(1);
                    last_stream_attempt = Instant::now() - Duration::from_secs(10);
                    log_line("Monitor reactivado -> Restaurando pantalla OLED al instante.");
                }
            }
        }

        let wire_w = usb_stats.wire_w.load(Ordering::Relaxed) as u32;
        let wire_h = usb_stats.wire_h.load(Ordering::Relaxed) as u32;
        let pm_sub = usb_stats.pm_sub.load(Ordering::Relaxed);
        let pm = ((pm_sub >> 8) & 0xFF) as u8;
        let sub = (pm_sub & 0xFF) as u8;

        // While Windows screensaver or monitor power-off is active: emit pure #000000 AMOLED black
        // (100% pixels physically off, ~0.0% CPU). Keep camera warm for instant <50ms wake-up during
        // short breaks (<15 min), and pause stream only if monitors stay off >15 minutes overnight!
        if oled_is_blanked {
            rtsp_audio_mon.stop();
            stop_all_dahua_audio();
            if let Some(vs) = video_stream.as_ref() {
                vs.set_audio_enabled(false);
            }
            for vs in mosaic_pool.values() {
                vs.set_audio_enabled(false);
            }
            if blank_since.map_or(false, |t| t.elapsed() >= Duration::from_secs(900)) {
                active_cam_id = None;
                video_stream = None;
                preload_pool.clear();
                mosaic_pool.clear();
                p2p_tunnel = None;
                logout_all_pooled_sessions();
            } else {
                if let Some(vs) = video_stream.as_mut() {
                    // Drain decoded frames silently without rendering or JPEG encoding so channel doesn't stall
                    let _ = vs.poll_latest_frame();
                }
                for vs in mosaic_pool.values_mut() {
                    let _ = vs.poll_latest_frame();
                }
            }

            if last_usb_keepalive.elapsed() >= Duration::from_millis(1600) {
                let need_build = black_packet_cache
                    .as_ref()
                    .map_or(true, |(bw, bh, _)| *bw != wire_w || *bh != wire_h);
                if need_build {
                    let black_rgba = vec![0u8; (wire_w as usize) * (wire_h as usize) * 4];
                    if let Some(pkt) = ThermalrightUsb::encode_rgba_packet(
                        &black_rgba,
                        wire_w,
                        wire_h,
                        wire_w,
                        wire_h,
                        pm,
                        sub,
                        0,
                        45,
                        15,
                        true,
                        &mut rgb_scratch,
                        &mut jpeg_scratch,
                    ) {
                        black_packet_cache = Some((wire_w, wire_h, pkt));
                    }
                }
                if let Some((_, _, ref pkt)) = black_packet_cache {
                    let _ = usb_tx.send(pkt.clone());
                    last_usb_keepalive = Instant::now();
                }
            }

            if tray_timer.elapsed() >= Duration::from_millis(60) {
                if let Some(t) = tray.as_mut() {
                    t.pump_messages("OLED en Reposo (Espejo de Monitor / Protector)");
                }
                tray_timer = Instant::now();
            }
            thread::sleep(Duration::from_millis(80));
            continue;
        }
        let (canvas_w, canvas_h) = if cfg.rotation == 90 || cfg.rotation == 270 {
            (wire_h, wire_w)
        } else {
            (wire_w, wire_h)
        };

        let is_rtsp_mode = cfg.mode == "rtsp" || cfg.mode == "rtsp_hud";
        let is_cam_mode = cfg.mode == "camera" || cfg.mode == "camera_hud";
        let is_vid_mode = cfg.mode == "video" || cfg.mode == "video_hud";
        let is_any_stream_mode = is_rtsp_mode || is_cam_mode || is_vid_mode;
        let show_hud = cfg.mode == "rtsp_hud" || cfg.mode == "camera_hud" || cfg.mode == "video_hud";
        let aspect = cfg.aspect_mode();

        // Safe FPS cap: 25-30 FPS max for video/camera to guarantee 24/7 USB stability
        let stream_fps = cfg.fps.clamp(5, 30);
        let effective_fps = if is_any_stream_mode {
            stream_fps
        } else {
            cfg.fps.clamp(2, 60)
        };

        let smartpss_cam_name = cameras
            .iter()
            .find(|c| c.channel_num == cfg.camera_channel)
            .map(|c| c.name.as_str())
            .unwrap_or("Cámara");

        let active_rtsp = cfg.current_rtsp_camera().cloned();
        let rtsp_cam_name = active_rtsp
            .as_ref()
            .map(|c| c.name.as_str())
            .unwrap_or("RTSP");

        // Activate Dahua P2P tunnel & ports (18777/18554) ONLY when a visible camera mode needs Dahua P2P!
        // As soon as the user switches to Dashboard OLED, Video/GIF, or pure RTSP, close all P2P ports & sessions so P2P is 100% free!
        let need_dahua_p2p = cfg.warm_dahua_p2p_needed(&cameras);
        let is_mosaic_mode = (is_cam_mode || is_rtsp_mode) && cfg.camera_grid > 1;
        if need_dahua_p2p {
            let need_relay_heal = take_p2p_tunnel_heal_needed();
            if need_relay_heal {
                log_line("Auto-curación P2P: el relay en la nube dejó de responder -> reciclando dh-fwd.exe automáticamente...");
                video_stream = None;
                preload_pool.clear();
                mosaic_pool.clear();
                p2p_tunnel = None;
                invalidate_host_logins("127.0.0.1", LOCAL_P2P_SDK_PORT);
                last_tunnel_attempt = Instant::now() - Duration::from_secs(10);
                last_stream_attempt = Instant::now() - Duration::from_secs(10);
            }
            let tunnel_dead = match p2p_tunnel.as_mut() {
                Some(t) => t.serial != cfg.nvr_serial.trim() || !t.is_alive(),
                None => true,
            };
            if tunnel_dead && last_tunnel_attempt.elapsed() >= Duration::from_secs(4) {
                last_tunnel_attempt = Instant::now();
                p2p_tunnel = None;
                invalidate_host_logins("127.0.0.1", LOCAL_P2P_SDK_PORT);
                log_line(&format!(
                    "Iniciando túnel P2P bajo demanda Dahua hacia serial {} (NetSDK 18777->37777 + RTSP 18554->554)...",
                    cfg.nvr_serial
                ));
                match DahuaP2pTunnel::start(&cfg.nvr_serial) {
                    Ok(t) => {
                        log_line(&format!(
                            "Túnel P2P activo (NetSDK=127.0.0.1:{}, RTSP=127.0.0.1:{})",
                            t.sdk_port, t.local_port
                        ));
                        p2p_tunnel = Some(t);
                    }
                    Err(e) => {
                        log_line(&format!("Error túnel P2P: {}", e));
                    }
                }
            }
        } else {
            let had_p2p_preloads = preload_pool
                .keys()
                .any(|cid| matches!(cid, CameraId::P2pChannel(_)))
                || mosaic_pool
                    .keys()
                    .any(|cid| matches!(cid, CameraId::P2pChannel(_)));
            if had_p2p_preloads {
                preload_pool.retain(|cid, _| !matches!(cid, CameraId::P2pChannel(_)));
                mosaic_pool.retain(|cid, _| !matches!(cid, CameraId::P2pChannel(_)));
            }
            if p2p_tunnel.is_some() || had_p2p_preloads {
                stop_all_dahua_audio();
                p2p_tunnel = None;
                invalidate_host_logins("127.0.0.1", LOCAL_P2P_SDK_PORT);
                log_line("Fondo distinto a Dahua P2P -> túnel y puertos P2P Dahua (18777/18554) cerrados y liberados.");
            }
            if video_stream.is_none() && preload_pool.is_empty() && mosaic_pool.is_empty() {
                suspend_dahua_sdk_if_idle();
            }
        }

        let desired_cam_id: Option<CameraId> = if is_mosaic_mode {
            None
        } else if is_rtsp_mode {
            if cfg.rtsp_cameras.is_empty() {
                None
            } else {
                Some(CameraId::CustomRtsp(
                    cfg.active_rtsp_camera.clamp(1, cfg.rtsp_cameras.len()),
                ))
            }
        } else if is_cam_mode && cfg.has_p2p_credentials() {
            Some(CameraId::P2pChannel(cfg.camera_channel))
        } else {
            None
        };

        if !is_mosaic_mode && !mosaic_pool.is_empty() {
            mosaic_pool.clear();
        }

        // Demote previous active camera back to Sub-Stream preload pool if user checked it for preload (0 ms reuse!),
        // or drop it asynchronously (< 0.05 ms, 0 bandwidth) if unchecked!
        if active_cam_id != desired_cam_id {
            // Clear retained freeze-frame ONLY when the user intentionally switches to a different camera/mode!
            if retained_camera_frame
                .as_ref()
                .map_or(false, |(rid, _, _, _, _)| Some(rid) != desired_cam_id.as_ref())
            {
                retained_camera_frame = None;
            }
            if let Some(prev_id) = active_cam_id.take() {
                if let Some(mut prev_vs) = video_stream.take() {
                    let allow_preload_keep = match prev_id {
                        CameraId::P2pChannel(_) => is_cam_mode,
                        CameraId::CustomRtsp(_) => is_rtsp_mode,
                    };
                    if allow_preload_keep
                        && cfg.is_camera_preloaded(&prev_id)
                        && prev_vs.substream_pref
                        && prev_vs.width == canvas_w
                        && prev_vs.height == canvas_h
                        && prev_vs.hide_left_hole == cfg.hide_camera_hole
                        && prev_vs.aspect_mode == aspect
                        && !prev_vs.is_stalled()
                    {
                        prev_vs.set_standby(true);
                        preload_pool.insert(prev_id.clone(), prev_vs);
                        log_line(&format!(
                            "Cámara {} devuelta al pool de precarga Sub-Stream en RAM.",
                            prev_id.to_key()
                        ));
                    }
                }
            }
            // Reset retry cooldown whenever user switches to a different camera target!
            last_stream_attempt = Instant::now() - Duration::from_secs(10);
        }

        let mut status_banner: Option<(String, bool)> = None;
        let mut mosaic_frame_ready: Option<u64> = None;

        if is_mosaic_mode {
            video_stream = None;
            active_cam_id = None;
            preload_pool.clear();

            let vis_ids = cfg.visible_grid_camera_ids(&cameras);
            if vis_ids.is_empty() {
                mosaic_pool.clear();
                stop_all_dahua_audio();
                rtsp_audio_mon.stop();
                status_banner = Some((
                    "CONFIGURA TUS CÁMARAS NVR P2P O RTSP PARA ACTIVAR EL MOSAICO".to_string(),
                    true,
                ));
            } else {
                mosaic_frame_ready = Some(update_and_composite_oled_mosaic(
                    &vis_ids,
                    &cfg,
                    &cameras,
                    p2p_tunnel.as_ref(),
                    canvas_w,
                    canvas_h,
                    show_hud,
                    stream_fps,
                    aspect,
                    &mut mosaic_pool,
                    &mut mosaic_retry_at,
                    &mut mosaic_rgba_buf,
                    &mut renderer,
                    &mut rtsp_audio_mon,
                ));
            }
        } else if let Some(ref target_cid) = desired_cam_id {
            if let Some((target_url, want_sub, cam_label)) =
                resolve_camera_stream_spec(target_cid, &cfg, &cameras, p2p_tunnel.as_ref(), false)
            {
                let need_start = match video_stream.as_ref() {
                    Some(vs) => {
                        !vs.matches(
                            &target_url,
                            canvas_w,
                            canvas_h,
                            stream_fps,
                            cfg.hide_camera_hole,
                            want_sub,
                            aspect,
                        ) || vs.is_stalled()
                    }
                    None => true,
                };

                if need_start {
                    // 1. Check for instant < 50 ms promotion from the Sub-Stream preload pool!
                    let mut promoted = false;
                    if want_sub {
                        if let Some(mut pre_vs) = preload_pool.remove(target_cid) {
                            if !pre_vs.is_stalled()
                                && pre_vs.width == canvas_w
                                && pre_vs.height == canvas_h
                                && pre_vs.hide_left_hole == cfg.hide_camera_hole
                                && pre_vs.aspect_mode == aspect
                            {
                                pre_vs.set_standby(false);
                                let ready_now = pre_vs.poll_latest_frame().is_some();
                                video_stream = Some(pre_vs);
                                active_cam_id = Some(target_cid.clone());
                                promoted = true;
                                if ready_now {
                                    log_line(&format!(
                                        "⚡ Zapping instantáneo (< 20 ms) desde precarga Sub-Stream -> '{}'",
                                        cam_label
                                    ));
                                    switch_stopwatch = None;
                                } else {
                                    switch_stopwatch = Some((target_cid.clone(), cam_label.clone(), Instant::now()));
                                }
                            }
                        }
                    }

                    // 2. Otherwise connect directly over persistent Dahua NetSDK login pool (or fast D3D11VA RTSP)!
                    if !promoted && last_stream_attempt.elapsed() >= Duration::from_millis(2200) {
                        if let Some(old_err) = video_stream.as_ref().and_then(|v| v.last_error()) {
                            log_line(&format!("Reintentando cámara '{}' tras error: {}", cam_label, old_err));
                        }
                        last_stream_attempt = Instant::now();
                        video_stream = None;
                        log_line(&format!(
                            "Abriendo cámara '{}' [{}] -> {} (sub={}, aspect={})...",
                            cam_label,
                            target_cid.to_key(),
                            redact_camera_url(&target_url),
                            want_sub,
                            cfg.video_aspect
                        ));
                        match VideoStream::start_with_options(
                            &target_url,
                            canvas_w,
                            canvas_h,
                            stream_fps,
                            cfg.hide_camera_hole,
                            want_sub,
                            aspect,
                        ) {
                            Ok(vs) => {
                                video_stream = Some(vs);
                                active_cam_id = Some(target_cid.clone());
                                switch_stopwatch =
                                    Some((target_cid.clone(), cam_label.clone(), Instant::now()));
                            }
                            Err(e) => log_line(&format!("Error iniciando cámara '{}': {}", cam_label, e)),
                        }
                    }
                }

                let stream_err = video_stream.as_ref().and_then(|v| v.last_error());
                if let Some(err_txt) = stream_err {
                    let is_real_auth_err = err_txt.starts_with("Credenciales")
                        || err_txt.starts_with("Cuenta bloqueada");
                    status_banner = Some((
                        format!("{}: {}", cam_label.to_uppercase(), err_txt),
                        is_real_auth_err,
                    ));
                } else {
                    status_banner = Some((
                        format!("CONECTANDO // {} ...", cam_label.to_uppercase()),
                        false,
                    ));
                }
            } else if is_cam_mode {
                status_banner = Some((
                    "ESPERANDO TÚNEL P2P DAHUA...".to_string(),
                    false,
                ));
            }
        } else if is_rtsp_mode {
            video_stream = None;
            status_banner = Some((
                "SIN CÁMARAS RTSP: Copia un enlace rtsp:// y usa Bandeja -> Cámaras RTSP -> + Agregar desde Portapapeles".to_string(),
                true,
            ));
        } else if is_cam_mode {
            video_stream = None;
            status_banner = Some((
                "CONFIGURA NVR P2P: Clic derecho en bandeja -> Editar config.toml (nvr_serial, nvr_user, nvr_password)".to_string(),
                true,
            ));
        } else if is_vid_mode {
            if !cfg.video_path.trim().is_empty() {
                let need_start = match video_stream.as_ref() {
                    Some(vs) => {
                        !vs.matches(
                            &cfg.video_path,
                            canvas_w,
                            canvas_h,
                            stream_fps,
                            cfg.hide_camera_hole,
                            true,
                            aspect,
                        ) || vs.is_stalled()
                    }
                    None => true,
                };
                if need_start && last_stream_attempt.elapsed() >= Duration::from_secs(2) {
                    last_stream_attempt = Instant::now();
                    video_stream = None;
                    if let Ok(vs) = VideoStream::start(
                        &cfg.video_path,
                        canvas_w,
                        canvas_h,
                        stream_fps,
                        cfg.hide_camera_hole,
                        aspect,
                    ) {
                        video_stream = Some(vs);
                    }
                }
            } else {
                video_stream = None;
            }
        } else {
            video_stream = None;
        }

        // Synchronize PC speaker audio in single-camera / non-mosaic modes
        if !is_mosaic_mode {
            for vs in preload_pool.values() {
                vs.set_audio_enabled(false);
            }
            if (is_cam_mode || is_rtsp_mode) && cfg.camera_audio {
                if let Some(vs) = video_stream.as_ref() {
                    vs.set_audio_enabled(true);
                    if let Some((pri, fb)) = vs.rtsp_audio_urls() {
                        stop_all_dahua_audio();
                        rtsp_audio_mon.sync(Some(&pri), fb.as_deref());
                    } else {
                        rtsp_audio_mon.stop();
                    }
                } else {
                    stop_all_dahua_audio();
                    rtsp_audio_mon.stop();
                }
            } else {
                if let Some(vs) = video_stream.as_ref() {
                    vs.set_audio_enabled(false);
                }
                stop_all_dahua_audio();
                rtsp_audio_mon.stop();
            }
        }

        // Maintain background Sub-Stream preload pool exclusively for cameras checked by the user (in x1 mode),
        // waiting until the active camera already has a live frame so background preloads NEVER compete
        // with the foreground camera during initial boot, wake-from-sleep, or P2P relay recovery!
        let active_cam_ready_for_bg_preload = if is_mosaic_mode {
            false
        } else {
            match desired_cam_id.as_ref() {
                None => true,
                Some(dcid) => {
                    video_stream
                        .as_mut()
                        .and_then(|vs| vs.poll_latest_frame())
                        .is_some()
                        || retained_camera_frame
                            .as_ref()
                            .map_or(false, |(rid, _, _, _, t)| rid == dcid && t.elapsed() < Duration::from_secs(5))
                }
            }
        };
        if active_cam_ready_for_bg_preload && preload_sync_timer.elapsed() >= Duration::from_millis(900) {
            preload_sync_timer = Instant::now();
            sync_preload_pool(
                &cfg,
                &cameras,
                p2p_tunnel.as_ref(),
                active_cam_id.as_ref(),
                canvas_w,
                canvas_h,
                stream_fps,
                aspect,
                &mut preload_pool,
                &mut preload_retry_at,
            );
        }

        // Render & encode frame ONLY when video_seq, sensor_seq, config, or keepalive/capture requires it!
        let mut got_live_video = false;
        let mut cur_video_seq: u64 = 0;
        let mut raw_video_frame_for_capture: Option<Vec<u8>> = None;
        let cap_mode_pending = CAPTURE_REQUEST.load(Ordering::Relaxed);
        let force_keepalive = last_usb_keepalive.elapsed() >= Duration::from_millis(900);

        let packet_opt = if is_any_stream_mode {
            let effective_frame: Option<(&[u8], u64)> = if let Some(m_seq) = mosaic_frame_ready {
                Some((mosaic_rgba_buf.as_slice(), m_seq))
            } else {
                let live_frame_opt: Option<(&[u8], u64)> = if let Some(vs) = video_stream.as_mut() {
                    if let Some((v_rgba, v_seq)) = vs.poll_latest_frame() {
                        if let Some(ref cid) = active_cam_id {
                            let should_refresh_cache = match retained_camera_frame.as_ref() {
                                Some((rid, rw, rh, _, t)) => {
                                    rid != cid
                                        || *rw != canvas_w
                                        || *rh != canvas_h
                                        || t.elapsed() >= Duration::from_millis(900)
                                }
                                None => true,
                            };
                            if should_refresh_cache {
                                retained_camera_frame = Some((
                                    cid.clone(),
                                    canvas_w,
                                    canvas_h,
                                    v_rgba.to_vec(),
                                    Instant::now(),
                                ));
                            } else if let Some((_, _, _, _, ref mut ts)) = retained_camera_frame {
                                *ts = Instant::now();
                            }
                        }
                        Some((v_rgba, v_seq))
                    } else {
                        None
                    }
                } else {
                    None
                };

                // Fallback to retained freeze-frame (up to 35s) during silent background P2P reconnects on the SAME camera!
                if live_frame_opt.is_some() {
                    live_frame_opt
                } else if let (Some(ref want_cid), Some((ref rid, rw, rh, ref buf, ts))) =
                    (&desired_cam_id, &retained_camera_frame)
                {
                    if want_cid == rid
                        && *rw == canvas_w
                        && *rh == canvas_h
                        && ts.elapsed() < Duration::from_secs(35)
                    {
                        Some((buf.as_slice(), u64::MAX - 1))
                    } else {
                        None
                    }
                } else {
                    None
                }
            };

            if let Some((v_rgba, v_seq)) = effective_frame {
                if v_seq != u64::MAX - 1 {
                    if let Some((ref sw_id, ref sw_lbl, sw_t0)) = switch_stopwatch {
                        if active_cam_id.as_ref() == Some(sw_id) {
                            log_line(&format!(
                                "✓ Primer cuadro en pantalla para '{}' recibido en {:.0} ms",
                                sw_lbl,
                                sw_t0.elapsed().as_secs_f64() * 1000.0
                            ));
                            switch_stopwatch = None;
                        }
                    }
                }
                got_live_video = true;
                cur_video_seq = v_seq;
                let cur_state = (v_seq, sensor_seq, cfg.mode.clone(), cfg.hud_style.clone());
                if cap_mode_pending == 0 && !force_keepalive && last_sent_state.as_ref() == Some(&cur_state) {
                    None
                } else {
                    let pkt = if !show_hud {
                        let src_rgba = if snapshot.alert_level == hwinfo::AlertLevel::Critical {
                            renderer
                                .render_video_critical_alert_only(v_rgba, &snapshot, canvas_w, canvas_h)
                                .data()
                        } else {
                            v_rgba
                        };
                        if cap_mode_pending != 0 {
                            raw_video_frame_for_capture = Some(src_rgba.to_vec());
                        }
                        ThermalrightUsb::encode_rgba_packet(
                            src_rgba,
                            canvas_w,
                            canvas_h,
                            wire_w,
                            wire_h,
                            pm,
                            sub,
                            cfg.rotation,
                            adaptive_video_q,
                            cfg.brightness,
                            true,
                            &mut rgb_scratch,
                            &mut jpeg_scratch,
                        )
                    } else {
                        let aud_suffix = if cfg.camera_audio && (is_rtsp_mode || is_cam_mode) {
                            " · AUDIO"
                        } else {
                            ""
                        };
                        let badge = if is_mosaic_mode {
                            Some(format!(
                                "MOSAICO x{} CÁMARAS // SUB-STREAM{}",
                                cfg.camera_grid,
                                if cfg.camera_audio { " · AUDIO #1" } else { "" }
                            ))
                        } else if is_rtsp_mode {
                            Some(format!("LIVE // {}{}", rtsp_cam_name.to_uppercase(), aud_suffix))
                        } else if is_cam_mode {
                            Some(format!(
                                "{} // CH{:02}: {}{}",
                                cfg.nvr_label.trim().to_uppercase(),
                                cfg.camera_channel,
                                smartpss_cam_name.to_uppercase(),
                                aud_suffix
                            ))
                        } else {
                            None
                        };
                        let pm_hud = renderer.render_video_hud_cached(
                            v_rgba,
                            &snapshot,
                            canvas_w,
                            canvas_h,
                            cfg.hide_camera_hole,
                            badge.as_deref(),
                            cfg.hud_style_enum(),
                            sensor_seq,
                        );
                        ThermalrightUsb::encode_rgba_packet(
                            pm_hud.data(),
                            canvas_w,
                            canvas_h,
                            wire_w,
                            wire_h,
                            pm,
                            sub,
                            cfg.rotation,
                            adaptive_video_q,
                            cfg.brightness,
                            true,
                            &mut rgb_scratch,
                            &mut jpeg_scratch,
                        )
                    };

                    if let Some(ref p) = pkt {
                        let payload_len = p.len().saturating_sub(64);
                        let max_q = cfg.jpeg_quality.min(62);
                        // Target 50..68 KB per video/camera frame so SSCRM-V3 SRAM never hits its ~93 KB watchdog reboot
                        if payload_len > 68_000 {
                            adaptive_video_q = adaptive_video_q.saturating_sub(3).max(30);
                        } else if payload_len < 50_000 && adaptive_video_q < max_q {
                            adaptive_video_q = (adaptive_video_q + 2).min(max_q);
                        }
                        last_sent_state = Some(cur_state);
                        last_usb_keepalive = Instant::now();
                    }
                    pkt
                }
            } else {
                None
            }
        } else {
            None
        };

        let final_packet = if got_live_video {
            packet_opt
        } else {
            let cur_state = (0u64, sensor_seq, cfg.mode.clone(), cfg.hud_style.clone());
            if cap_mode_pending == 0 && !force_keepalive && last_sent_state.as_ref() == Some(&cur_state) {
                None
            } else {
                let _ = renderer.render(
                    &snapshot,
                    canvas_w,
                    canvas_h,
                    cfg.anti_burn_in,
                    cfg.hud_style_enum(),
                );
                if let Some((msg, warn)) = status_banner.as_ref() {
                    renderer.draw_notice_banner(msg, *warn);
                }
                let pm_dash = renderer.pixmap_ref();
                let pkt = ThermalrightUsb::encode_rgba_packet(
                    pm_dash.data(),
                    canvas_w,
                    canvas_h,
                    wire_w,
                    wire_h,
                    pm,
                    sub,
                    cfg.rotation,
                    cfg.jpeg_quality,
                    cfg.brightness,
                    false,
                    &mut rgb_scratch,
                    &mut jpeg_scratch,
                );
                if pkt.is_some() {
                    last_sent_state = Some(cur_state);
                    last_usb_keepalive = Instant::now();
                }
                let _ = cur_video_seq;
                pkt
            }
        };

        if let Some(pkt) = final_packet {
            let cap_req = CAPTURE_REQUEST.swap(0, Ordering::SeqCst);
            if cap_req != 0 {
                let cap_path = default_capture_path();
                let saved_ok = if let Some(raw_rgba) = raw_video_frame_for_capture {
                    tiny_skia::Pixmap::from_vec(
                        raw_rgba,
                        tiny_skia::IntSize::from_wh(canvas_w, canvas_h).unwrap(),
                    )
                    .map(|pm| pm.save_png(&cap_path).is_ok())
                    .unwrap_or(false)
                } else {
                    renderer.pixmap_ref().save_png(&cap_path).is_ok()
                };
                if saved_ok {
                    log_line(&format!("Captura guardada en {}", cap_path.display()));
                    if cap_req == 2 {
                        unsafe {
                            tray::open_file_in_shell(&cap_path);
                        }
                    }
                }
            }
            let _ = usb_tx.send(pkt);
        }

        let fps_elapsed = fps_timer.elapsed().as_secs_f64();
        if fps_elapsed >= 1.0 {
            let cur_sent = usb_stats.frames_sent.load(Ordering::Relaxed);
            measured_fps = (cur_sent.saturating_sub(prev_sent_count)) as f64 / fps_elapsed;
            prev_sent_count = cur_sent;
            fps_timer = Instant::now();

            if let Ok(mut st) = shared_state.lock() {
                if let Ok(u_txt) = usb_stats.status_text.lock() {
                    st.usb_status = u_txt.clone();
                }
                let fps_badge = if let Some(f3d) = snapshot.fps_3d {
                    let g = snapshot.fps_3d_app.as_deref().unwrap_or("3D");
                    format!(" | {:.0} FPS ({})", f3d, g)
                } else if let Some(hz) = snapshot.main_display_hz {
                    format!(" | {} Hz", hz)
                } else {
                    String::new()
                };
                st.hwinfo_status = if is_rtsp_mode {
                    if got_live_video {
                        format!("EN VIVO RTSP: {}{}", rtsp_cam_name, fps_badge)
                    } else if let Some(err) = video_stream.as_ref().and_then(|v| v.last_error()) {
                        format!("RTSP {}: {}", rtsp_cam_name, err)
                    } else {
                        format!("Conectando RTSP: {}...", rtsp_cam_name)
                    }
                } else if is_cam_mode {
                    let nvr_lbl = cfg.nvr_label.trim();
                    if cfg.nvr_serial.trim().is_empty()
                        || cfg.nvr_user.trim().is_empty()
                        || cfg.nvr_password.trim().is_empty()
                    {
                        format!("{} CH{:02} ({}) - Configurar P2P en config.toml", nvr_lbl, cfg.camera_channel, smartpss_cam_name)
                    } else if got_live_video {
                        format!("EN VIVO {} CH{:02}: {}{}", nvr_lbl, cfg.camera_channel, smartpss_cam_name, fps_badge)
                    } else {
                        format!("Conectando {} CH{:02}: {}...", nvr_lbl, cfg.camera_channel, smartpss_cam_name)
                    }
                } else if snapshot.hwinfo_connected {
                    format!("Sensores OK ({} activos){}", snapshot.sensor_count, fps_badge)
                } else {
                    format!("Modo={}{}", cfg.mode, fps_badge)
                };
                st.measured_fps = measured_fps;
            }
        }

        if heartbeat_timer.elapsed() >= Duration::from_secs(5) {
            let active_label = if is_rtsp_mode {
                rtsp_cam_name
            } else if is_cam_mode {
                smartpss_cam_name
            } else {
                cfg.mode.as_str()
            };
            log_line(&format!(
                "Heartbeat: mode={}, src={}, live_vid={}, usb={}, frames={}, fps={:.1}, kb={:.1}",
                cfg.mode,
                active_label,
                got_live_video,
                usb_stats.is_connected.load(Ordering::Relaxed),
                usb_stats.frames_sent.load(Ordering::Relaxed),
                measured_fps,
                usb_stats.last_frame_bytes.load(Ordering::Relaxed) as f64 / 1024.0
            ));
            heartbeat_timer = Instant::now();
        }

        if tray_timer.elapsed() >= Duration::from_millis(50) {
            if let Some(t) = tray.as_mut() {
                let tip = if is_rtsp_mode {
                    format!("OLED | RTSP: {} | {:.0} FPS", rtsp_cam_name, measured_fps)
                } else if is_cam_mode {
                    format!("OLED | {}: {} | {:.0} FPS", cfg.nvr_label.trim(), smartpss_cam_name, measured_fps)
                } else {
                    format!("OLED | {} | {:.0} FPS", cfg.mode, measured_fps)
                };
                t.pump_messages(&tip);
            }
            tray_timer = Instant::now();
        }

        let target_dur = Duration::from_secs_f64(1.0 / (effective_fps as f64));
        let elapsed = frame_start.elapsed();
        if target_dur > elapsed {
            // timeBeginPeriod(1) gives 1ms sleep precision without burning CPU cycles in spin_loop
            thread::sleep(target_dur - elapsed);
        }
    }

    if let Some(h) = cfg_dir_notify {
        unsafe {
            let _ = FindCloseChangeNotification(h);
        }
    }
    rtsp_audio_mon.stop();
    stop_all_dahua_audio();
    drop(video_stream);
    drop(preload_pool);
    drop(mosaic_pool);
    logout_all_pooled_sessions();
    drop(p2p_tunnel);
    drop(usb_tx);
    let _ = usb_thread.join();
    log_line("Cerrando hwinfo-oled limpiamente.");
    unsafe {
        let _ = timeEndPeriod(1);
    }
}

fn compute_oled_mosaic_viewport(
    canvas_w: u32,
    canvas_h: u32,
    show_hud: bool,
    hud_style: HudStyle,
    hide_hole: bool,
) -> (u32, u32, u32, u32) {
    if !show_hud {
        if canvas_w >= canvas_h && hide_hole {
            return (76, 0, canvas_w.saturating_sub(76).max(120), canvas_h);
        }
        return (0, 0, canvas_w, canvas_h);
    }
    if canvas_w < canvas_h {
        return (0, 0, canvas_w, canvas_h);
    }
    match hud_style {
        HudStyle::Hud4Cockpit => {
            // ONLY Principal HUD 1 ("hud4" Visor Central) frames mosaics inside its open central window
            // (scaled proportionally for any OLED resolution!); HUDs 2..6 overlay translucent glass over full screen.
            let u = (canvas_w as f32 / 1600.0).min(canvas_h as f32 / 720.0).max(0.2);
            let wing_w = ((if hide_hole { 298.0 } else { 315.0 }) * u).round() as u32;
            let left_x = ((if hide_hole { 76.0 } else { 3.0 }) * u).round() as u32;
            let vp_x = left_x + wing_w + 4;
            let right_edge = canvas_w.saturating_sub(((3.0 * u).round() as u32) + wing_w + 4);
            let vp_y = (85.0 * u).round() as u32;
            let bot_edge = canvas_h.saturating_sub((123.0 * u).round() as u32);
            (
                vp_x,
                vp_y,
                right_edge.saturating_sub(vp_x).max(120),
                bot_edge.saturating_sub(vp_y).max(90),
            )
        }
        _ => {
            let x0 = if hide_hole && canvas_w == 1600 && canvas_h == 720 { 76 } else { 0 };
            (x0, 0, canvas_w.saturating_sub(x0).max(120), canvas_h)
        }
    }
}

fn choose_optimal_oled_grid(vis_count: usize, vp_w: u32, vp_h: u32) -> (u32, u32) {
    if vis_count <= 1 {
        return (1, 1);
    }
    let candidates: &[(u32, u32)] = match vis_count {
        2 => &[(2, 1), (1, 2)],
        3 | 4 => &[(2, 2), (4, 1), (1, 4)],
        5 | 6 => &[(3, 2), (2, 3), (6, 1)],
        _ => &[(4, 2), (2, 4), (3, 3)],
    };
    let cam_ar = 1.55f32; // Balanced reference between D1 (1.47) and HD 16:9 (1.78)
    let mut best = candidates[0];
    let mut best_score = -1.0f32;
    for &(cols, rows) in candidates {
        let cw = (vp_w as f32 / cols as f32).max(16.0);
        let ch = (vp_h as f32 / rows as f32).max(16.0);
        let fit_w = cw.min(ch * cam_ar);
        let fit_h = fit_w / cam_ar;
        let empty = (cols * rows).saturating_sub(vis_count as u32);
        let bonus = if empty == 0 { 1.06 } else { 1.0 };
        let score = fit_w * fit_h * bonus;
        if score > best_score {
            best_score = score;
            best = (cols, rows);
        }
    }
    best
}

#[allow(clippy::too_many_arguments)]
fn update_and_composite_oled_mosaic(
    vis_ids: &[CameraId],
    cfg: &AppConfig,
    smartpss_cams: &[CameraChannel],
    p2p_tunnel: Option<&DahuaP2pTunnel>,
    canvas_w: u32,
    canvas_h: u32,
    show_hud: bool,
    stream_fps: u32,
    aspect: AspectMode,
    mosaic_pool: &mut HashMap<CameraId, VideoStream>,
    mosaic_retry_at: &mut HashMap<CameraId, Instant>,
    mosaic_rgba: &mut Vec<u8>,
    renderer: &mut OledRenderer,
    rtsp_audio_mon: &mut RtspPcAudioMonitor,
) -> u64 {
    let vis_count = vis_ids.len().max(1);
    // Multi-camera mosaics NEVER deform/stretch cameras; always preserve native aspect ratio!
    let eff_aspect = if vis_count > 1 && aspect == AspectMode::Stretch {
        AspectMode::Fit
    } else {
        aspect
    };
    let (vp_x, vp_y, vp_w, vp_h) = compute_oled_mosaic_viewport(
        canvas_w,
        canvas_h,
        show_hud,
        cfg.hud_style_enum(),
        cfg.hide_camera_hole,
    );

    let (cols, rows) = choose_optimal_oled_grid(vis_count, vp_w, vp_h);

    let gap = 3u32;
    let max_cell_w = (vp_w.saturating_sub(gap * cols.saturating_sub(1)) / cols).max(32);
    let max_cell_h = (vp_h.saturating_sub(gap * rows.saturating_sub(1)) / rows).max(32);
    // Tight centered block packing in Fit mode so 8 cameras don't leave huge empty gaps between rows
    let (base_cell_w, base_cell_h) = if vis_count > 1 && eff_aspect == AspectMode::Fit {
        let cam_ar = 1.55f32;
        let fw = ((max_cell_h as f32 * cam_ar).round() as u32).clamp(32, max_cell_w);
        let fh = ((max_cell_w as f32 / cam_ar).round() as u32).clamp(32, max_cell_h);
        (fw.min(max_cell_w), fh.min(max_cell_h))
    } else {
        (max_cell_w, max_cell_h)
    };
    let block_w = cols * base_cell_w + gap * cols.saturating_sub(1);
    let block_h = rows * base_cell_h + gap * rows.saturating_sub(1);
    let start_x = vp_x + vp_w.saturating_sub(block_w) / 2;
    let start_y = vp_y + vp_h.saturating_sub(block_h) / 2;
    let tile_fps = stream_fps.clamp(8, 15);

    // Precompute exact cell rectangles `(cx, cy, cw, ch)` for each visible slot
    let mut cell_rects: Vec<(u32, u32, u32, u32)> = Vec::with_capacity(vis_ids.len());
    for idx in 0..vis_ids.len() {
        let r = (idx as u32) / cols;
        let c = (idx as u32) % cols;
        let cx = start_x + c * (base_cell_w + gap);
        let cy = start_y + r * (base_cell_h + gap);
        let cw = base_cell_w;
        let ch = base_cell_h;
        cell_rects.push((cx, cy, cw, ch));
    }

    // Remove streams no longer in visible mosaic or whose tile geometry changed or stalled
    let mut stale_ids = Vec::new();
    for (cid, vs) in mosaic_pool.iter() {
        let Some(pos) = vis_ids.iter().position(|x| x == cid) else {
            stale_ids.push(cid.clone());
            continue;
        };
        let (_, _, exp_w, exp_h) = cell_rects[pos];
        let stalled = vs.is_stalled();
        if vs.width != exp_w || vs.height != exp_h || vs.aspect_mode != eff_aspect || stalled {
            if stalled {
                mosaic_retry_at.insert(cid.clone(), Instant::now() + Duration::from_millis(2800));
            }
            stale_ids.push(cid.clone());
        }
    }
    for cid in stale_ids {
        mosaic_pool.remove(&cid);
    }

    // Start missing mosaic tile streams (always lightweight Sub-Stream!)
    for (idx, cid) in vis_ids.iter().enumerate() {
        if mosaic_pool.contains_key(cid) {
            continue;
        }
        if mosaic_retry_at
            .get(cid)
            .map_or(false, |&next_t| Instant::now() < next_t)
        {
            continue;
        }
        let (_, _, cw, ch) = cell_rects[idx];
        if let Some((url, _sub, label)) =
            resolve_camera_stream_spec(cid, cfg, smartpss_cams, p2p_tunnel, true)
        {
            mosaic_retry_at.insert(cid.clone(), Instant::now() + Duration::from_millis(2800));
            if let Ok(vs) = VideoStream::start_with_options(
                &url,
                cw,
                ch,
                tile_fps,
                false,
                true,
                eff_aspect,
            ) {
                vs.set_audio_enabled(idx == 0 && cfg.camera_audio);
                log_line(&format!(
                    "Mosaico OLED x{} [Celda #{}] -> '{}' [{}]",
                    cfg.camera_grid,
                    idx + 1,
                    label,
                    cid.to_key()
                ));
                mosaic_pool.insert(cid.clone(), vs);
            }
        }
    }

    // Strictly enforce Hector's Audio Rule: in x2/x4/x6/x8 ONLY Camera #1 (index 0) plays audio!
    for (idx, cid) in vis_ids.iter().enumerate() {
        if let Some(vs) = mosaic_pool.get(cid) {
            vs.set_audio_enabled(idx == 0 && cfg.camera_audio);
        }
    }
    if cfg.camera_audio {
        let first_rtsp_urls = vis_ids
            .first()
            .and_then(|c0| mosaic_pool.get(c0))
            .and_then(|vs0| vs0.rtsp_audio_urls());
        if let Some((pri, fb)) = first_rtsp_urls {
            stop_all_dahua_audio();
            rtsp_audio_mon.sync(Some(&pri), fb.as_deref());
        } else {
            rtsp_audio_mon.stop();
        }
    } else {
        stop_all_dahua_audio();
        rtsp_audio_mon.stop();
    }

    // Composite all visible tiles into a pure AMOLED #000000 canvas
    let total_bytes = (canvas_w as usize) * (canvas_h as usize) * 4;
    if mosaic_rgba.len() != total_bytes {
        mosaic_rgba.resize(total_bytes, 0);
    }
    for px in mosaic_rgba.chunks_exact_mut(4) {
        px[0] = 0;
        px[1] = 0;
        px[2] = 0;
        px[3] = 255;
    }

    let resolved = cfg.resolve_cameras(smartpss_cams, true);
    let mut combined_seq: u64 = 1;
    let mut cell_overlays: Vec<(u32, u32, u32, u32, String, bool, bool)> =
        Vec::with_capacity(vis_ids.len());

    let stride_dst = (canvas_w as usize) * 4;
    for (idx, cid) in vis_ids.iter().enumerate() {
        let (cx, cy, cw, ch) = cell_rects[idx];
        let title = resolved
            .iter()
            .find(|r| &r.id == cid)
            .map(|r| r.name.to_uppercase())
            .unwrap_or_else(|| cid.to_key().to_uppercase());

        let mut has_frame = false;
        if let Some(vs) = mosaic_pool.get_mut(cid) {
            let vw = vs.width;
            let vh = vs.height;
            if let Some((tile_buf, t_seq)) = vs.poll_latest_frame() {
                if vw == cw && vh == ch && tile_buf.len() == (cw as usize) * (ch as usize) * 4 {
                    has_frame = true;
                    combined_seq = combined_seq
                        .wrapping_mul(1_099_511_628_211)
                        .wrapping_add(t_seq.wrapping_add((idx as u64) + 1));
                    let row_bytes = (cw as usize) * 4;
                    for ry in 0..(ch as usize) {
                        let dst_y = (cy as usize) + ry;
                        if dst_y >= canvas_h as usize {
                            break;
                        }
                        let dst_off = dst_y * stride_dst + (cx as usize) * 4;
                        let src_off = ry * row_bytes;
                        if dst_off + row_bytes <= mosaic_rgba.len() {
                            mosaic_rgba[dst_off..dst_off + row_bytes]
                                .copy_from_slice(&tile_buf[src_off..src_off + row_bytes]);
                        }
                    }
                }
            }
        }
        cell_overlays.push((
            cx,
            cy,
            cw,
            ch,
            title,
            has_frame,
            idx == 0 && cfg.camera_audio,
        ));
    }

    renderer.decorate_mosaic_rgba(mosaic_rgba, canvas_w, canvas_h, &cell_overlays);
    combined_seq
}

fn resolve_camera_stream_spec(
    cid: &CameraId,
    cfg: &AppConfig,
    smartpss_cams: &[CameraChannel],
    p2p_tunnel: Option<&DahuaP2pTunnel>,
    force_substream: bool,
) -> Option<(String, bool, String)> {
    match *cid {
        CameraId::CustomRtsp(idx) => {
            let rcam = cfg.rtsp_cameras.get(idx.saturating_sub(1))?;
            let sub = if force_substream {
                true
            } else {
                cfg.rtsp_substream
            };
            Some((rcam.url.clone(), sub, rcam.name.clone()))
        }
        CameraId::P2pChannel(ch) => {
            if !cfg.has_p2p_credentials() {
                return None;
            }
            let tun = p2p_tunnel?;
            if !tun.is_listener_ready() {
                return None;
            }
            let sub = if force_substream {
                true
            } else {
                cfg.camera_substream
            };
            let url = if is_dahua_sdk_available() {
                tun.build_dahua_sdk_url(&cfg.nvr_user, &cfg.nvr_password, ch, sub)
            } else {
                tun.build_rtsp_url(&cfg.nvr_user, &cfg.nvr_password, ch, sub)
            };
            let ch_name = smartpss_cams
                .iter()
                .find(|c| c.channel_num == ch)
                .map(|c| c.name.as_str())
                .unwrap_or("Canal");
            let label = format!("{} CH{:02}: {}", cfg.nvr_label.trim(), ch, ch_name);
            Some((url, sub, label))
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn sync_preload_pool(
    cfg: &AppConfig,
    smartpss_cams: &[CameraChannel],
    p2p_tunnel: Option<&DahuaP2pTunnel>,
    active_cam: Option<&CameraId>,
    canvas_w: u32,
    canvas_h: u32,
    stream_fps: u32,
    aspect: AspectMode,
    preload_pool: &mut HashMap<CameraId, VideoStream>,
    preload_retry_at: &mut HashMap<CameraId, Instant>,
) {
    let is_p2p_bg = cfg.mode == "camera" || cfg.mode == "camera_hud";
    let is_rtsp_bg = cfg.mode == "rtsp" || cfg.mode == "rtsp_hud";
    let resolved = cfg.resolve_cameras(smartpss_cams, false);
    let wanted: HashSet<CameraId> = resolved
        .into_iter()
        .filter(|r| {
            r.preloaded
                && match r.id {
                    CameraId::P2pChannel(_) => is_p2p_bg,
                    CameraId::CustomRtsp(_) => is_rtsp_bg,
                }
        })
        .map(|r| r.id)
        .collect();

    let mut to_remove = Vec::new();
    for (cid, vs) in preload_pool.iter() {
        let is_active_now = active_cam == Some(cid);
        let geom_changed = vs.width != canvas_w
            || vs.height != canvas_h
            || vs.hide_left_hole != cfg.hide_camera_hole
            || vs.aspect_mode != aspect;
        let stalled = vs.is_stalled();
        if !wanted.contains(cid) || is_active_now || geom_changed || stalled {
            if stalled && wanted.contains(cid) && !is_active_now {
                preload_retry_at.insert(cid.clone(), Instant::now() + Duration::from_secs(4));
            }
            to_remove.push(cid.clone());
        }
    }
    for cid in to_remove {
        preload_pool.remove(&cid);
    }

    for cid in wanted {
        if active_cam == Some(&cid) || preload_pool.contains_key(&cid) {
            continue;
        }
        if preload_retry_at
            .get(&cid)
            .map_or(false, |&next_t| Instant::now() < next_t)
        {
            continue;
        }
        if let Some((url, _sub, label)) =
            resolve_camera_stream_spec(&cid, cfg, smartpss_cams, p2p_tunnel, true)
        {
            preload_retry_at.insert(cid.clone(), Instant::now() + Duration::from_secs(4));
            if let Ok(vs) = VideoStream::start_with_standby(
                &url,
                canvas_w,
                canvas_h,
                stream_fps,
                cfg.hide_camera_hole,
                true,
                true,
                aspect,
            ) {
                log_line(&format!(
                    "Precargando en Sub-Stream RAM: '{}' [{}]",
                    label,
                    cid.to_key()
                ));
                preload_pool.insert(cid, vs);
            }
        }
    }
}

fn run_rtsp_preview_test(out_png: Option<String>) -> i32 {
    let mut hwinfo = HwInfoReader::new();
    thread::sleep(Duration::from_millis(450));
    let snap = hwinfo.read(false);
    let (cfg, _) = AppConfig::load_or_create();
    let Some(rcam) = cfg.current_rtsp_camera() else {
        println!("ERROR: No hay cámaras en [[rtsp_cameras]]");
        return 1;
    };
    println!("Probando cámara '{}' -> {}", rcam.name, redact_camera_url(&rcam.url));

    let mut renderer = match OledRenderer::new() {
        Ok(r) => r,
        Err(e) => {
            println!("ERROR Renderer: {}", e);
            return 1;
        }
    };
    renderer.record_sample(&snap);

    let mut usb = ThermalrightUsb::new();
    let usb_ok = usb.try_connect();
    let (w, h) = if usb_ok {
        usb.logical_canvas_size(cfg.rotation)
    } else {
        (1600, 720)
    };

    let mut vs = match VideoStream::start_with_options(
        &rcam.url,
        w,
        h,
        15,
        cfg.hide_camera_hole,
        cfg.rtsp_substream,
        cfg.aspect_mode(),
    ) {
        Ok(v) => v,
        Err(e) => {
            println!("ERROR iniciando VideoStream: {}", e);
            return 2;
        }
    };

    let deadline = Instant::now() + Duration::from_secs(8);
    let mut got_frame = None;
    while Instant::now() < deadline {
        if let Some(f) = vs.next_frame(Duration::from_millis(250)) {
            got_frame = Some(f.to_vec());
            break;
        }
        if let Some(err) = vs.last_error() {
            println!("ERROR stream: {}", err);
            return 3;
        }
    }

    let Some(rgba) = got_frame else {
        println!("ERROR: Timeout esperando primer cuadro de cámara");
        return 4;
    };

    let badge = format!("LIVE // {}", rcam.name.to_uppercase());
    let pixmap = renderer.render_video_hud(
        &rgba,
        &snap,
        w,
        h,
        cfg.hide_camera_hole,
        Some(&badge),
        cfg.hud_style_enum(),
    );
    if let Some(path) = out_png {
        let _ = pixmap.save_png(&path);
        println!("Preview guardado en: {}", path);
    }
    if usb_ok {
        let sent = usb.send_rgba_frame(pixmap.data(), w, h, cfg.rotation, 75, cfg.brightness);
        println!("Cuadro enviado a pantalla OLED USB: {}", sent);
    }
    0
}

fn run_self_test(out_png: Option<String>) -> i32 {
    let mut hwinfo = HwInfoReader::new();
    thread::sleep(Duration::from_millis(450));
    let snap = hwinfo.read(false);
    let (serial, _, cams) = load_smartpss_cameras();
    println!("SmartPSS Serial: {} | Cámaras detectadas: {}", serial, cams.len());

    let mut renderer = match OledRenderer::new() {
        Ok(r) => r,
        Err(e) => {
            println!("ERROR Renderer: {}", e);
            return 1;
        }
    };
    renderer.record_sample(&snap);

    let mut usb = ThermalrightUsb::new();
    if !usb.try_connect() {
        println!("ERROR USB: {}", usb.last_status);
        return 2;
    }
    let (cfg, _) = AppConfig::load_or_create();
    let (w, h) = usb.logical_canvas_size(0);
    let _ = renderer.render(&snap, w, h, false, cfg.hud_style_enum());
    let pixmap = renderer.pixmap_ref();
    if let Some(path) = out_png {
        let _ = pixmap.save_png(&path);
    }
    let ok = usb.send_rgba_frame(pixmap.data(), w, h, 0, 85, 100);
    println!("USB test frame sent={}", ok);
    if ok { 0 } else { 3 }
}

fn run_test_all_huds(out_dir: &str) -> i32 {
    let _ = std::fs::create_dir_all(out_dir);
    let mut hwinfo = HwInfoReader::new();
    let _ = hwinfo.read(false);
    thread::sleep(Duration::from_millis(550));
    let snap = hwinfo.read(false);

    let (cfg, _) = AppConfig::load_or_create();
    let mut renderer = match OledRenderer::new() {
        Ok(r) => r,
        Err(e) => {
            println!("ERROR Renderer: {}", e);
            return 1;
        }
    };
    for _ in 0..24 {
        renderer.record_sample(&snap);
    }

    let (w, h) = (1600u32, 720u32);

    // Grab a real background frame from local video or RTSP camera if reachable within 5s
    let mut bg_frame: Option<(Vec<u8>, String)> = None;
    if let Some(rcam) = cfg.current_rtsp_camera() {
        if let Ok(mut vs) = VideoStream::start_with_options(
            &rcam.url,
            w,
            h,
            15,
            cfg.hide_camera_hole,
            cfg.rtsp_substream,
            cfg.aspect_mode(),
        ) {
            let deadline = Instant::now() + Duration::from_secs(5);
            while Instant::now() < deadline {
                if let Some(f) = vs.next_frame(Duration::from_millis(200)) {
                    bg_frame = Some((f.to_vec(), format!("LIVE // {}", rcam.name.to_uppercase())));
                    break;
                }
                if vs.last_error().is_some() {
                    break;
                }
            }
        }
    }
    if bg_frame.is_none() && !cfg.video_path.trim().is_empty() && std::path::Path::new(&cfg.video_path).exists() {
        if let Ok(mut vs) = VideoStream::start(&cfg.video_path, w, h, 15, cfg.hide_camera_hole, cfg.aspect_mode()) {
            let deadline = Instant::now() + Duration::from_secs(3);
            while Instant::now() < deadline {
                if let Some(f) = vs.next_frame(Duration::from_millis(150)) {
                    bg_frame = Some((f.to_vec(), "VIDEO // DEMO STREAM".to_string()));
                    break;
                }
            }
        }
    }

    let base_dir = PathBuf::from(out_dir);
    if let Some((ref rgba, ref badge)) = bg_frame {
        let pm4v = renderer.render_video_hud(rgba, &snap, w, h, cfg.hide_camera_hole, Some(badge), HudStyle::Hud4Cockpit);
        let _ = pm4v.save_png(base_dir.join("hud4_video_preview.png"));
        let pm5v = renderer.render_video_hud(rgba, &snap, w, h, cfg.hide_camera_hole, Some(badge), HudStyle::Hud5MinimalBar);
        let _ = pm5v.save_png(base_dir.join("hud5_video_preview.png"));
        let pm6v = renderer.render_video_hud(rgba, &snap, w, h, cfg.hide_camera_hole, Some(badge), HudStyle::Hud6HumanPro);
        let _ = pm6v.save_png(base_dir.join("hud6_video_preview.png"));
    }

    for (style, fname) in [
        (HudStyle::Hud4Cockpit, "hud4_oled_preview.png"),
        (HudStyle::Hud1Orange, "hud1_preview.png"),
        (HudStyle::Hud2Blueprint, "hud2_preview.png"),
        (HudStyle::Hud3CyberMatrix, "hud3_preview.png"),
        (HudStyle::Hud5MinimalBar, "hud5_preview.png"),
        (HudStyle::Hud6HumanPro, "hud6_preview.png"),
    ] {
        let pm = renderer.render(&snap, w, h, false, style);
        let _ = pm.save_png(base_dir.join(fname));
    }

    println!(
        "Previews generados en {} (CPU={:?}C {:?}% {:?}W | GPU={:?}C {:?}% {:?}W | Disks={} | FPS_Hz={:?})",
        out_dir,
        snap.cpu_temp_c,
        snap.cpu_usage_pct,
        snap.cpu_power_w,
        snap.gpu_temp_c,
        snap.gpu_usage_pct,
        snap.gpu_power_w,
        snap.drive_temps.len(),
        snap.main_display_hz
    );
    0
}

fn run_dump_sensors() -> i32 {
    let mut hwinfo = HwInfoReader::new();
    let snap = hwinfo.read(true);
    let out_path = log_file_path().with_file_name("hwinfo-sensors-dump.txt");
    let mut out = String::new();
    for r in &snap.raw_readings {
        out.push_str(&format!(
            "[{}] {} -> {} = {:.2} {}\n",
            r.reading_type, r.sensor_name, r.label, r.value, r.unit
        ));
    }
    let _ = std::fs::write(&out_path, &out);
    println!("{}", out);
    0
}

const MAX_RAM_LOG_LINES: usize = 300;
static RAM_LOG: OnceLock<Mutex<VecDeque<String>>> = OnceLock::new();
static CAPTURE_REQUEST: AtomicUsize = AtomicUsize::new(0);
static CAMERA_SWITCH_EVENT: AtomicBool = AtomicBool::new(false);

pub fn notify_immediate_camera_switch() {
    CAMERA_SWITCH_EVENT.store(true, Ordering::SeqCst);
}

pub fn default_capture_path() -> PathBuf {
    AppConfig::config_path().with_file_name("captura_pantalla_thermalright.png")
}

pub fn request_live_screenshot(open_after_save: bool) {
    CAPTURE_REQUEST.store(if open_after_save { 2 } else { 1 }, Ordering::SeqCst);
}

fn run_capture_live_frame(out_png: Option<String>) -> i32 {
    let cap_path = default_capture_path();
    let prev_mtime = std::fs::metadata(&cap_path).and_then(|m| m.modified()).ok();

    unsafe {
        let cls = to_wide("ThermalrightOledHudTrayWnd");
        let hwnd = FindWindowW(cls.as_ptr(), std::ptr::null());
        if !hwnd.is_null() {
            let _ = PostMessageW(hwnd, WM_COMMAND, tray::ID_CAPTURE_SILENT, 0);
            let deadline = Instant::now() + Duration::from_secs(3);
            while Instant::now() < deadline {
                thread::sleep(Duration::from_millis(60));
                if let Ok(meta) = std::fs::metadata(&cap_path) {
                    if meta.len() > 1024 {
                        let cur_mtime = meta.modified().ok();
                        if cur_mtime != prev_mtime {
                            if let Some(dest) = out_png {
                                let dest_pb = PathBuf::from(&dest);
                                if dest_pb != cap_path {
                                    let _ = std::fs::copy(&cap_path, &dest_pb);
                                }
                                println!("Captura en vivo guardada en: {}", dest_pb.display());
                            } else {
                                println!("Captura en vivo guardada en: {}", cap_path.display());
                            }
                            return 0;
                        }
                    }
                }
            }
            println!("ERROR: Timeout esperando captura del proceso activo.");
            return 2;
        }
    }

    // Fallback if daemon is not currently running: render one live snapshot directly
    let mut hwinfo = HwInfoReader::new();
    let _ = hwinfo.read(false);
    thread::sleep(Duration::from_millis(500));
    let snap = hwinfo.read(false);
    let (cfg, _) = AppConfig::load_or_create();
    let Ok(mut renderer) = OledRenderer::new() else {
        println!("ERROR: No se pudo iniciar OledRenderer");
        return 1;
    };
    renderer.record_sample(&snap);
    let pm = renderer.render(&snap, 1600, 720, false, cfg.hud_style_enum());
    let dest = out_png.map(PathBuf::from).unwrap_or(cap_path);
    if pm.save_png(&dest).is_ok() {
        println!("Captura guardada en: {}", dest.display());
        0
    } else {
        3
    }
}

fn ram_log_buf() -> &'static Mutex<VecDeque<String>> {
    RAM_LOG.get_or_init(|| Mutex::new(VecDeque::with_capacity(MAX_RAM_LOG_LINES)))
}

fn log_file_path() -> PathBuf {
    AppConfig::config_path().with_file_name("hwinfo-oled.log")
}

/// Stores diagnostic events exclusively in a fixed-size RAM ring buffer (0 bytes written to SSD/HDD during 24/7 operation).
pub fn log_line(msg: &str) {
    let entry = format!("[{}] {}", now_timestamp(), msg);
    if let Ok(mut q) = ram_log_buf().lock() {
        if q.len() >= MAX_RAM_LOG_LINES {
            q.pop_front();
        }
        q.push_back(entry);
    }
}

/// Materializes the in-RAM ring buffer to disk ONLY on explicit user request from the tray menu.
pub fn flush_ram_log_to_file() -> PathBuf {
    let path = log_file_path();
    if let Ok(q) = ram_log_buf().lock() {
        let mut out = String::with_capacity(q.len() * 96);
        out.push_str("# Registro en memoria RAM (cero escrituras continuas a disco)\n");
        for line in q.iter() {
            out.push_str(line);
            out.push('\n');
        }
        let _ = std::fs::write(&path, out);
    }
    path
}

fn now_timestamp() -> String {
    #[repr(C)]
    struct SYSTEMTIME {
        year: u16,
        month: u16,
        day_of_week: u16,
        day: u16,
        hour: u16,
        minute: u16,
        second: u16,
        milliseconds: u16,
    }
    #[link(name = "kernel32")]
    extern "system" {
        fn GetLocalTime(lpSystemTime: *mut SYSTEMTIME);
    }
    unsafe {
        let mut st: SYSTEMTIME = std::mem::zeroed();
        GetLocalTime(&mut st);
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}.{:03}",
            st.year, st.month, st.day, st.hour, st.minute, st.second, st.milliseconds
        )
    }
}
