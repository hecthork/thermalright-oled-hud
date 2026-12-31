#![windows_subsystem = "windows"]

mod config;
mod dahua_sdk;
mod direct_hw;
mod hwinfo;
mod p2p;
mod render;
mod tray;
mod usb;
mod video;
mod win32;

use config::{AppConfig, HudStyle};
use hwinfo::HwInfoReader;
use p2p::{load_smartpss_cameras, DahuaP2pTunnel};
use render::OledRenderer;
use std::collections::VecDeque;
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
    let (mut initial_cfg, mut last_cfg_mtime) = AppConfig::load_or_create();
    let mut dirty_init = false;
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
    if dirty_init {
        initial_cfg.save();
    }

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
    }));

    let mut tray = SystemTray::new(Arc::clone(&shared_state), Arc::clone(&stop_flag));
    let mut hwinfo = HwInfoReader::new();
    let mut p2p_tunnel: Option<DahuaP2pTunnel> = None;
    let mut video_stream: Option<VideoStream> = None;
    let mut last_stream_attempt = Instant::now() - Duration::from_secs(10);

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
            .map(|s| s.config.clone())
            .unwrap_or_default();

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
                    blank_since = None;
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
            if blank_since.map_or(false, |t| t.elapsed() >= Duration::from_secs(900)) {
                video_stream = None;
                p2p_tunnel = None;
            } else if let Some(vs) = video_stream.as_mut() {
                // Drain decoded frames silently without rendering or JPEG encoding so channel doesn't stall
                let _ = vs.poll_latest_frame();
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
        let effective_fps = if is_any_stream_mode {
            cfg.fps.clamp(5, 30)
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

        let mut status_banner: Option<(String, bool)> = None;

        if is_rtsp_mode {
            p2p_tunnel = None;
            if let Some(rcam) = active_rtsp.as_ref() {
                let need_start = match video_stream.as_ref() {
                    Some(vs) => {
                        !vs.matches(
                            &rcam.url,
                            canvas_w,
                            canvas_h,
                            effective_fps,
                            cfg.hide_camera_hole,
                            cfg.rtsp_substream,
                            aspect,
                        ) || vs.is_stalled()
                    }
                    None => true,
                };

                if need_start && last_stream_attempt.elapsed() >= Duration::from_secs(3) {
                    if let Some(old_err) = video_stream.as_ref().and_then(|v| v.last_error()) {
                        log_line(&format!("Reintentando cámara '{}' tras error: {}", rcam.name, old_err));
                    }
                    last_stream_attempt = Instant::now();
                    video_stream = None;
                    log_line(&format!(
                        "Conectando cámara RTSP/IP '{}' -> {} (sub={}, aspect={})...",
                        rcam.name,
                        redact_camera_url(&rcam.url),
                        cfg.rtsp_substream,
                        cfg.video_aspect
                    ));
                    match VideoStream::start_with_options(
                        &rcam.url,
                        canvas_w,
                        canvas_h,
                        effective_fps,
                        cfg.hide_camera_hole,
                        cfg.rtsp_substream,
                        aspect,
                    ) {
                        Ok(vs) => video_stream = Some(vs),
                        Err(e) => log_line(&format!("Error iniciando cámara '{}': {}", rcam.name, e)),
                    }
                }

                let stream_err = video_stream.as_ref().and_then(|v| v.last_error());
                if let Some(err_txt) = stream_err {
                    status_banner = Some((format!("ERROR CÁMARA {}: {}", rcam.name.to_uppercase(), err_txt), true));
                } else {
                    status_banner = Some((
                        format!("CONECTANDO CÁMARA // {} ...", rcam.name.to_uppercase()),
                        false,
                    ));
                }
            } else {
                video_stream = None;
                status_banner = Some((
                    "SIN CÁMARAS RTSP: Copia un enlace rtsp:// y usa Bandeja -> Cámaras RTSP -> + Agregar desde Portapapeles".to_string(),
                    true,
                ));
            }
        } else if is_cam_mode {
            let nvr_lbl = cfg.nvr_label.trim();
            if cfg.nvr_serial.trim().is_empty()
                || cfg.nvr_user.trim().is_empty()
                || cfg.nvr_password.trim().is_empty()
            {
                video_stream = None;
                p2p_tunnel = None;
                status_banner = Some((
                    "CONFIGURA NVR P2P: Clic derecho en bandeja -> Editar config.toml (nvr_serial, nvr_user, nvr_password)".to_string(),
                    true,
                ));
            } else {
                let tunnel_dead = match p2p_tunnel.as_mut() {
                    Some(t) => t.serial != cfg.nvr_serial.trim() || !t.is_alive(),
                    None => true,
                };
                if tunnel_dead && last_stream_attempt.elapsed() >= Duration::from_secs(4) {
                    p2p_tunnel = None;
                    video_stream = None;
                    log_line(&format!("Abriendo túnel P2P Dahua hacia serial {}...", cfg.nvr_serial));
                    match DahuaP2pTunnel::start(&cfg.nvr_serial) {
                        Ok(t) => {
                            log_line(&format!("Túnel P2P listo en 127.0.0.1:{}", t.local_port));
                            p2p_tunnel = Some(t);
                        }
                        Err(e) => {
                            log_line(&format!("Error túnel P2P: {}", e));
                            last_stream_attempt = Instant::now();
                        }
                    }
                }

                if let Some(tun) = p2p_tunnel.as_ref() {
                    let rtsp_url = tun.build_rtsp_url(
                        &cfg.nvr_user,
                        &cfg.nvr_password,
                        cfg.camera_channel,
                        cfg.camera_substream,
                    );
                    let need_start = match video_stream.as_ref() {
                        Some(vs) => {
                            !vs.matches(
                                &rtsp_url,
                                canvas_w,
                                canvas_h,
                                effective_fps,
                                cfg.hide_camera_hole,
                                false,
                                aspect,
                            ) || vs.is_stalled()
                        }
                        None => true,
                    };
                    if need_start && last_stream_attempt.elapsed() >= Duration::from_secs(3) {
                        last_stream_attempt = Instant::now();
                        video_stream = None;
                        log_line(&format!(
                            "Conectando P2P RTSP canal {} ({}) sub={} aspect={}...",
                            cfg.camera_channel, smartpss_cam_name, cfg.camera_substream, cfg.video_aspect
                        ));
                        match VideoStream::start(
                            &rtsp_url,
                            canvas_w,
                            canvas_h,
                            effective_fps,
                            cfg.hide_camera_hole,
                            aspect,
                        ) {
                            Ok(vs) => video_stream = Some(vs),
                            Err(e) => log_line(&format!("Error P2P RTSP: {}", e)),
                        }
                    }
                }

                status_banner = Some((
                    format!(
                        "CONECTANDO {} // CH{:02}: {} ...",
                        nvr_lbl.to_uppercase(),
                        cfg.camera_channel,
                        smartpss_cam_name
                    ),
                    false,
                ));
            }
        } else if is_vid_mode {
            p2p_tunnel = None;
            if !cfg.video_path.trim().is_empty() {
                let need_start = match video_stream.as_ref() {
                    Some(vs) => {
                        !vs.matches(
                            &cfg.video_path,
                            canvas_w,
                            canvas_h,
                            effective_fps,
                            cfg.hide_camera_hole,
                            false,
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
                        effective_fps,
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
            p2p_tunnel = None;
        }

        // Render & encode frame ONLY when video_seq, sensor_seq, config, or keepalive/capture requires it!
        let mut got_live_video = false;
        let mut cur_video_seq: u64 = 0;
        let mut raw_video_frame_for_capture: Option<Vec<u8>> = None;
        let cap_mode_pending = CAPTURE_REQUEST.load(Ordering::Relaxed);
        let force_keepalive = last_usb_keepalive.elapsed() >= Duration::from_millis(900);

        let packet_opt = if is_any_stream_mode {
            if let Some(vs) = video_stream.as_mut() {
                if let Some((v_rgba, v_seq)) = vs.poll_latest_frame() {
                    got_live_video = true;
                    cur_video_seq = v_seq;
                    let cur_state = (v_seq, sensor_seq, cfg.mode.clone(), cfg.hud_style.clone());
                    if cap_mode_pending == 0 && !force_keepalive && last_sent_state.as_ref() == Some(&cur_state) {
                        None
                    } else {
                        let pkt = if !show_hud {
                            if cap_mode_pending != 0 {
                                raw_video_frame_for_capture = Some(v_rgba.to_vec());
                            }
                            ThermalrightUsb::encode_rgba_packet(
                                v_rgba,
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
                            let badge = if is_rtsp_mode {
                                Some(format!("LIVE // {}", rtsp_cam_name.to_uppercase()))
                            } else if is_cam_mode {
                                Some(format!(
                                    "{} // CH{:02}: {}",
                                    cfg.nvr_label.trim().to_uppercase(),
                                    cfg.camera_channel,
                                    smartpss_cam_name.to_uppercase()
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
    drop(video_stream);
    drop(p2p_tunnel);
    drop(usb_tx);
    let _ = usb_thread.join();
    log_line("Cerrando hwinfo-oled limpiamente.");
    unsafe {
        let _ = timeEndPeriod(1);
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
    }

    for (style, fname) in [
        (HudStyle::Hud4Cockpit, "hud4_oled_preview.png"),
        (HudStyle::Hud1Orange, "hud1_preview.png"),
        (HudStyle::Hud2Blueprint, "hud2_preview.png"),
        (HudStyle::Hud3CyberMatrix, "hud3_preview.png"),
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
