use crate::cam_config_dlg::{open_p2p_rtsp_config_dialog, P2pRtspConfigData};
use crate::cam_manager::open_camera_manager;
use crate::config::{AppConfig, CameraId, CustomCamera};
use crate::p2p::CameraChannel;
use crate::video::ParsedCameraUrl;
use crate::win32::*;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

const ID_MODE_DASHBOARD: usize = 51;
const ID_MODE_RTSP_HUD: usize = 52;
const ID_MODE_RTSP: usize = 53;
const ID_MODE_CAMERA_HUD: usize = 54;
const ID_MODE_CAMERA: usize = 55;
const ID_MODE_VIDEO_HUD: usize = 56;
const ID_MODE_VIDEO: usize = 57;
const ID_PICK_VIDEO: usize = 58;
const ID_CAM_SUBSTREAM: usize = 59;
const ID_RTSP_SUBSTREAM: usize = 60;
const ID_ADD_RTSP_CLIPBOARD: usize = 61;
const ID_TOGGLE_HOLE_MASK: usize = 62;
const ID_ASPECT_FIT: usize = 63;
const ID_ASPECT_FILL: usize = 64;
const ID_ASPECT_STRETCH: usize = 65;

const ID_HUD_1: usize = 81;
const ID_HUD_2: usize = 82;
const ID_HUD_3: usize = 83;
const ID_HUD_4: usize = 84;
const ID_HUD_5: usize = 85;
const ID_HUD_6: usize = 86;
const ID_HUD_HIDE_MAX: usize = 87;
const ID_HUD_RESTORE: usize = 88;

const ID_CAROUSEL_OFF: usize = 90;
const ID_CAROUSEL_15: usize = 91;
const ID_CAROUSEL_30: usize = 92;
const ID_CAROUSEL_60: usize = 93;
const ID_CAM_PREV: usize = 94;
const ID_CAM_NEXT: usize = 95;
const ID_OPEN_CAM_MANAGER: usize = 96;
const ID_TOGGLE_CAM_AUDIO: usize = 97;
const ID_GRID_1: usize = 111;
const ID_GRID_2: usize = 112;
const ID_GRID_4: usize = 114;
const ID_GRID_6: usize = 116;
const ID_GRID_8: usize = 118;

const ID_CAM_BASE: usize = 600; // 601..632 => SmartPSS channel 1..32
const ID_RTSP_CAM_BASE: usize = 700; // 701..764 => Custom RTSP camera 1..64
const ID_ORDERED_CAM_BASE: usize = 800; // 801..896 => Custom-ordered camera playlist #1..96

const ID_FPS_15: usize = 101;
const ID_FPS_20: usize = 105;
const ID_FPS_25: usize = 102;
const ID_FPS_30: usize = 103;
const ID_FPS_60: usize = 104;

const ID_ROT_0: usize = 201;
const ID_ROT_90: usize = 202;
const ID_ROT_180: usize = 203;
const ID_ROT_270: usize = 204;

const ID_BRI_100: usize = 301;
const ID_BRI_80: usize = 302;
const ID_BRI_60: usize = 303;
const ID_BRI_40: usize = 304;

const ID_TOGGLE_BURNIN: usize = 401;
const ID_TOGGLE_AUTOSTART: usize = 402;
const ID_TOGGLE_MIRROR_SLEEP: usize = 403;
const ID_TOGGLE_HOTKEYS: usize = 404;
const ID_OPEN_VISUAL_CAM_CFG: usize = 406;
const ID_AUTOGAME_TOGGLE: usize = 410;
const ID_AUTOGAME_OFF: usize = 411;
const ID_AUTOGAME_HUD_1: usize = 421; // "hud4" -> HUD 1: Visor Central
const ID_AUTOGAME_HUD_2: usize = 422; // "hud1" -> HUD 2: Industrial Naranja
const ID_AUTOGAME_HUD_3: usize = 423; // "hud2" -> HUD 3: Técnico Blueprint
const ID_AUTOGAME_HUD_4: usize = 424; // "hud3" -> HUD 4: Cyber Matrix Neón
const ID_AUTOGAME_HUD_5: usize = 425; // "hud5" -> HUD 5: Panorámico Traslúcido
const ID_AUTOGAME_HUD_6: usize = 426; // "hud6" -> HUD 6: Human Pro ★
const ID_OPEN_CONFIG: usize = 501;
const ID_OPEN_LOG: usize = 502;
pub const ID_CAPTURE_OPEN: usize = 503;
pub const ID_CAPTURE_SILENT: usize = 504;
pub const ID_FLUSH_LOG_SILENT: usize = 505;
const ID_EXIT: usize = 999;

#[derive(Debug, Clone)]
pub struct GameSessionOverride {
    /// Active only while `config.auto_game_enabled && auto_game_3d_active`.
    /// Holds the temporary in-RAM `(mode, hud_style, video_aspect)` displayed on the OLED while gaming,
    /// leaving `config.toml` untouched so closing the game restores the exact previous state!
    pub live_mode: String,
    pub live_hud: String,
    pub live_aspect: String,
}

impl GameSessionOverride {
    pub fn from_baseline(cfg: &AppConfig) -> Self {
        let live_mode = match cfg.mode.as_str() {
            "camera" => "camera_hud".to_string(),
            "rtsp" => "rtsp_hud".to_string(),
            "video" => "video_hud".to_string(),
            other => other.to_string(),
        };
        Self {
            live_mode,
            live_hud: AppConfig::normalize_hud_style(&cfg.auto_game_hud, "hud6"),
            live_aspect: cfg.video_aspect.clone(),
        }
    }
}

pub struct SharedStatus {
    pub config: AppConfig,
    pub cameras: Vec<CameraChannel>,
    pub usb_status: String,
    pub hwinfo_status: String,
    pub measured_fps: f64,
    pub auto_game_3d_active: bool,
    pub game_override: Option<GameSessionOverride>,
}

static mut GLOBAL_STATE: Option<Arc<Mutex<SharedStatus>>> = None;
static mut GLOBAL_STOP: Option<Arc<AtomicBool>> = None;

// Tracks Windows Console Display State (0 = Monitor Off, 1/2 = Monitor On/Dimmed)
static CONSOLE_DISPLAY_OFF: AtomicBool = AtomicBool::new(false);
static SAVED_OLED_BEFORE_MAX: std::sync::OnceLock<Mutex<Option<(String, String)>>> =
    std::sync::OnceLock::new();

const HOTKEY_ID_PREV_CAM: i32 = 0x4F01;
const HOTKEY_ID_NEXT_CAM: i32 = 0x4F02;

// GUID_CONSOLE_DISPLAY_STATE {6FE69556-704A-47A0-8F24-C28D936FDA47}
const GUID_CONSOLE_DISPLAY_STATE: GUID = GUID {
    Data1: 0x6FE6_9556,
    Data2: 0x704A,
    Data3: 0x47A0,
    Data4: [0x8F, 0x24, 0xC2, 0x8D, 0x93, 0x6F, 0xDA, 0x47],
};

#[repr(C)]
struct PowerBroadcastSetting {
    power_setting: GUID,
    data_length: u32,
    data: [u8; 4],
}

pub struct SystemTray {
    hwnd: HWND,
    nid: NOTIFYICONDATAW,
    power_notify: HANDLE,
}

impl SystemTray {
    pub fn new(state: Arc<Mutex<SharedStatus>>, stop_flag: Arc<AtomicBool>) -> Option<Self> {
        unsafe {
            GLOBAL_STATE = Some(state);
            GLOBAL_STOP = Some(stop_flag);

            let h_inst = GetModuleHandleW(null());
            let cls_name = to_wide("ThermalrightOledHudTrayWnd");
            let icon = LoadIconW(null_mut(), IDI_APPLICATION);

            let wc = WNDCLASSW {
                style: 0,
                lpfnWndProc: Some(tray_wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: h_inst,
                hIcon: icon,
                hCursor: null_mut(),
                hbrBackground: null_mut(),
                lpszMenuName: null(),
                lpszClassName: cls_name.as_ptr(),
            };
            let _ = RegisterClassW(&wc);

            let title = to_wide("HWiNFO64 + RTSP / SmartPSS -> Thermalright OLED");
            let hwnd = CreateWindowExW(
                0,
                cls_name.as_ptr(),
                title.as_ptr(),
                0,
                0,
                0,
                0,
                0,
                null_mut(),
                null_mut(),
                h_inst,
                null(),
            );
            if hwnd.is_null() {
                return None;
            }

            let mut nid: NOTIFYICONDATAW = std::mem::zeroed();
            nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
            nid.hWnd = hwnd;
            nid.uID = 1;
            nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
            nid.uCallbackMessage = WM_APP_TRAY;
            nid.hIcon = icon;

            copy_wide_fixed(&mut nid.szTip, "Thermalright OLED (HWiNFO64 + RTSP)");
            let _ = Shell_NotifyIconW(NIM_ADD, &nid);

            // Register Windows Monitor Off / On power notification
            let power_notify = RegisterPowerSettingNotification(hwnd, &GUID_CONSOLE_DISPLAY_STATE, 0);

            // Install non-exclusive Ctrl + Alt + Left / Right Arrow hook so BOTH OLED and Modo Smartphone
            // receive Ctrl+Alt+Flecha simultaneously without Win32 RegisterHotKey exclusivity conflicts!
            static HOOK_ONCE: std::sync::OnceLock<()> = std::sync::OnceLock::new();
            HOOK_ONCE.get_or_init(|| {
                crate::pc_audio::spawn_ctrl_alt_arrow_hook(|step| {
                    step_camera_from_global(step);
                });
            });

            Some(Self {
                hwnd,
                nid,
                power_notify,
            })
        }
    }

    pub fn pump_messages(&mut self, tooltip: &str) {
        unsafe {
            copy_wide_fixed(&mut self.nid.szTip, tooltip);
            let _ = Shell_NotifyIconW(NIM_MODIFY, &self.nid);

            let mut msg: MSG = std::mem::zeroed();
            while PeekMessageW(&mut msg, null_mut(), 0, 0, PM_REMOVE) != 0 {
                let _ = TranslateMessage(&msg);
                let _ = DispatchMessageW(&msg);
            }
        }
    }
}

impl Drop for SystemTray {
    fn drop(&mut self) {
        unsafe {
            if !self.power_notify.is_null() {
                let _ = UnregisterPowerSettingNotification(self.power_notify);
            }
            let _ = Shell_NotifyIconW(NIM_DELETE, &self.nid);
            if !self.hwnd.is_null() {
                let _ = DestroyWindow(self.hwnd);
            }
        }
    }
}

unsafe extern "system" fn tray_wnd_proc(
    hwnd: HWND,
    msg: u32,
    w_param: usize,
    l_param: isize,
) -> isize {
    match msg {
        WM_APP_TRAY => {
            let ev = (l_param as u32) & 0xFFFF;
            if ev == WM_RBUTTONUP {
                show_context_menu(hwnd);
            } else if ev == WM_LBUTTONDBLCLK {
                open_file_in_shell(&AppConfig::config_path());
            }
            0
        }
        WM_COMMAND => {
            let cmd = w_param & 0xFFFF;
            handle_menu_command(hwnd, cmd);
            0
        }
        WM_HOTKEY => {
            let hk_id = w_param as i32;
            if hk_id == HOTKEY_ID_PREV_CAM {
                step_camera_from_global(-1);
            } else if hk_id == HOTKEY_ID_NEXT_CAM {
                step_camera_from_global(1);
            }
            0
        }
        WM_POWERBROADCAST => {
            if w_param == PBT_POWERSETTINGCHANGE && l_param != 0 {
                let pbs = &*(l_param as *const PowerBroadcastSetting);
                if pbs.power_setting.Data1 == GUID_CONSOLE_DISPLAY_STATE.Data1 && pbs.data_length >= 1 {
                    // 0 = Display Off, 1 = Display On, 2 = Display Dimmed
                    CONSOLE_DISPLAY_OFF.store(pbs.data[0] == 0, Ordering::SeqCst);
                }
            }
            1
        }
        WM_DESTROY => {
            if let Some(stop) = (*std::ptr::addr_of!(GLOBAL_STOP)).as_ref() {
                stop.store(true, Ordering::SeqCst);
            }
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, w_param, l_param),
    }
}

unsafe fn show_context_menu(hwnd: HWND) {
    let Some(state_arc) = (*std::ptr::addr_of!(GLOBAL_STATE)).as_ref() else {
        return;
    };
    let Ok(st) = state_arc.lock() else {
        return;
    };

    let menu = CreatePopupMenu();
    if menu.is_null() {
        return;
    }

    let hdr1 = to_wide(&format!("{} ({:.1} FPS)", st.usb_status, st.measured_fps));
    let hdr2 = to_wide(&st.hwinfo_status);
    let _ = AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, hdr1.as_ptr());
    let _ = AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, hdr2.as_ptr());
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, null());

    let (eff_mode, eff_hud) = if st.config.auto_game_enabled && st.auto_game_3d_active {
        if let Some(ref ov) = st.game_override {
            (ov.live_mode.as_str(), ov.live_hud.as_str())
        } else {
            (st.config.mode.as_str(), st.config.auto_game_hud.as_str())
        }
    } else {
        (st.config.mode.as_str(), st.config.hud_style.as_str())
    };
    let has_video = !st.config.video_path.trim().is_empty();
    let has_rtsp = !st.config.rtsp_cameras.is_empty();
    let nvr_lbl = st.config.nvr_label.trim();
    let cam_hud_lbl = format!("Modo: Cámara Dahua P2P ({}) + HUD Sensores", nvr_lbl);
    let cam_only_lbl = format!("Modo: Solo Cámara Dahua P2P ({})", nvr_lbl);
    for (id, mode_key, label) in [
        (ID_MODE_DASHBOARD, "dashboard", "Modo: Dashboard OLED Negro Puro"),
        (ID_MODE_RTSP_HUD, "rtsp_hud", "Modo: Cámara RTSP / IP + HUD Sensores"),
        (ID_MODE_RTSP, "rtsp", "Modo: Solo Cámara RTSP / IP"),
        (ID_MODE_CAMERA_HUD, "camera_hud", cam_hud_lbl.as_str()),
        (ID_MODE_CAMERA, "camera", cam_only_lbl.as_str()),
        (ID_MODE_VIDEO_HUD, "video_hud", "Modo: Video Local + HUD Sensores"),
        (ID_MODE_VIDEO, "video", "Modo: Solo Video Local"),
    ] {
        let mut flags = MF_STRING | if eff_mode == mode_key { MF_CHECKED } else { 0 };
        if (mode_key == "video" || mode_key == "video_hud") && !has_video {
            flags |= MF_GRAYED;
        }
        if (mode_key == "rtsp" || mode_key == "rtsp_hud") && !has_rtsp {
            flags |= MF_GRAYED;
        }
        let w = to_wide(label);
        let _ = AppendMenuW(menu, flags, id, w.as_ptr());
    }

    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, null());

    // Submenu 0: 6 Interchangeable HUD Designs (HUD 1 Principal Visor Central + HUDs 2..6 Complete Translucent Glass!)
    let hud_menu = CreatePopupMenu();
    if !hud_menu.is_null() {
        for (id, key, label) in [
            (
                ID_HUD_4,
                "hud4",
                "HUD 1: Visor Táctico Central — Espacio Libre Fondo (Principal)",
            ),
            (
                ID_HUD_1,
                "hud1",
                "HUD 2: Industrial Naranja & Gráficas Radiales (Traslúcido)",
            ),
            (
                ID_HUD_2,
                "hud2",
                "HUD 3: Técnico Blueprint 3 Columnas (Traslúcido)",
            ),
            (
                ID_HUD_3,
                "hud3",
                "HUD 4: Cyber Matrix Neón Cyan/Magenta (Traslúcido)",
            ),
            (
                ID_HUD_5,
                "hud5",
                "HUD 5: Panorámico Completo Traslúcido",
            ),
            (
                ID_HUD_6,
                "hud6",
                "HUD 6: Ergonomía Humana Pro ★ (Comparativa Simétrica Traslúcida)",
            ),
        ] {
            let flags = MF_STRING | if eff_hud == key { MF_CHECKED } else { 0 };
            let w = to_wide(label);
            let _ = AppendMenuW(hud_menu, flags, id, w.as_ptr());
        }
        let _ = AppendMenuW(hud_menu, MF_SEPARATOR, 0, null());
        let w_hide = to_wide("🗖 Ocultar HUD y Maximizar Fondo Proporcional (Ctrl+Alt+Flecha Arriba)");
        let w_rest = to_wide("🗗 Restaurar HUD y Estado Anterior (Ctrl+Alt+Flecha Abajo)");
        let _ = AppendMenuW(hud_menu, MF_STRING, ID_HUD_HIDE_MAX, w_hide.as_ptr());
        let _ = AppendMenuW(hud_menu, MF_STRING, ID_HUD_RESTORE, w_rest.as_ptr());

        let w_hud_root = to_wide("Diseño de HUD Intercambiable (HUD 1 a HUD 6)");
        let _ = AppendMenuW(menu, MF_POPUP, hud_menu as usize, w_hud_root.as_ptr());
    }

    // Submenu 1: Custom RTSP / IP Cameras + Add from Clipboard / config.toml!
    let rtsp_menu = CreatePopupMenu();
    if !rtsp_menu.is_null() {
        if st.config.rtsp_cameras.is_empty() {
            let empty_lbl = to_wide("(Sin cámaras RTSP registradas)");
            let _ = AppendMenuW(rtsp_menu, MF_STRING | MF_GRAYED, 0, empty_lbl.as_ptr());
        } else {
            for (idx, cam) in st.config.rtsp_cameras.iter().take(64).enumerate() {
                let num = idx + 1;
                let checked = (st.config.mode == "rtsp" || st.config.mode == "rtsp_hud")
                    && st.config.active_rtsp_camera == num;
                let flags = MF_STRING | if checked { MF_CHECKED } else { 0 };
                let host_hint = ParsedCameraUrl::parse(&cam.url)
                    .map(|p| p.short_label())
                    .unwrap_or_default();
                let lbl = if host_hint.is_empty() {
                    to_wide(&format!("#{}: {}", num, cam.name))
                } else {
                    to_wide(&format!("#{}: {} ({})", num, cam.name, host_hint))
                };
                let _ = AppendMenuW(rtsp_menu, flags, ID_RTSP_CAM_BASE + num, lbl.as_ptr());
            }
        }
        let _ = AppendMenuW(rtsp_menu, MF_SEPARATOR, 0, null());
        let w_clip = to_wide("+ Agregar cámara RTSP desde el Portapapeles (Ctrl+C)");
        let _ = AppendMenuW(rtsp_menu, MF_STRING, ID_ADD_RTSP_CLIPBOARD, w_clip.as_ptr());
        let w_edit_rtsp = to_wide("+ Agregar / Editar lista de cámaras RTSP (config.toml)");
        let _ = AppendMenuW(rtsp_menu, MF_STRING, ID_OPEN_CONFIG, w_edit_rtsp.as_ptr());
        let _ = AppendMenuW(rtsp_menu, MF_SEPARATOR, 0, null());
        let rsub_flags = MF_STRING | if st.config.rtsp_substream { MF_CHECKED } else { 0 };
        let w_rsub = to_wide("Usar Sub-Stream ligero (Por defecto siempre activo; desmarcar = Main Stream HD)");
        let _ = AppendMenuW(rtsp_menu, rsub_flags, ID_RTSP_SUBSTREAM, w_rsub.as_ptr());

        let w_rtsp_root = to_wide("Cámaras RTSP / IP Personalizadas");
        let _ = AppendMenuW(menu, MF_POPUP, rtsp_menu as usize, w_rtsp_root.as_ptr());
    }

    // Submenu 2: Dahua P2P / SmartPSS NVR Cameras
    let cam_menu = CreatePopupMenu();
    if !cam_menu.is_null() {
        let w_cfg_p2p = to_wide("+ Configurar Serial / Usuario / Clave P2P (config.toml)");
        let _ = AppendMenuW(cam_menu, MF_STRING, ID_OPEN_CONFIG, w_cfg_p2p.as_ptr());
        let _ = AppendMenuW(cam_menu, MF_SEPARATOR, 0, null());
        for cam in &st.cameras {
            let checked = (st.config.mode == "camera" || st.config.mode == "camera_hud")
                && st.config.camera_channel == cam.channel_num;
            let flags = MF_STRING | if checked { MF_CHECKED } else { 0 };
            let pre_tag = if st.config.is_camera_preloaded(&CameraId::P2pChannel(cam.channel_num)) {
                " [⚡ PRECARGADA]"
            } else {
                ""
            };
            let lbl = to_wide(&format!("CH{:02}: {}{}", cam.channel_num, cam.name, pre_tag));
            let _ = AppendMenuW(cam_menu, flags, ID_CAM_BASE + cam.channel_num as usize, lbl.as_ptr());
        }
        let _ = AppendMenuW(cam_menu, MF_SEPARATOR, 0, null());
        let sub_flags = MF_STRING | if st.config.camera_substream { MF_CHECKED } else { 0 };
        let w_sub = to_wide("Usar Sub-Stream ligero (Por defecto siempre activo; desmarcar = Main Stream HD)");
        let _ = AppendMenuW(cam_menu, sub_flags, ID_CAM_SUBSTREAM, w_sub.as_ptr());

        let w_cam_root = to_wide(&format!("Cámaras Dahua P2P / SmartPSS ({})", nvr_lbl));
        let _ = AppendMenuW(menu, MF_POPUP, cam_menu as usize, w_cam_root.as_ptr());
    }

    // Direct 1-click entry to the Camera Order & Sub-Stream Preload Manager GUI!
    let preload_count = st.config.preloaded_cameras.len();
    let mgr_root_lbl = if preload_count > 0 {
        to_wide(&format!(
            "⚡ Configurar Orden, Mosaico y Precarga ({} en Sub-Stream RAM)...",
            preload_count
        ))
    } else {
        to_wide("⚡ Configurar Orden, Mosaico y Precarga (Ctrl+Alt+◄/►)...")
    };
    let _ = AppendMenuW(menu, MF_STRING, ID_OPEN_CAM_MANAGER, mgr_root_lbl.as_ptr());

    // Submenu: Multi-Camera Mosaic on OLED (x1 / x2 / x4 / x6 / x8)
    let grid_menu = CreatePopupMenu();
    if !grid_menu.is_null() {
        for (id, gn, lbl) in [
            (ID_GRID_1, 1u32, "▣ x1 — 1 Cámara (Pantalla Completa)"),
            (ID_GRID_2, 2, "⊞ x2 — 2 Cámaras en Pantalla (2×1)"),
            (ID_GRID_4, 4, "⊞ x4 — 4 Cámaras en Pantalla (2×2)"),
            (ID_GRID_6, 6, "⊞ x6 — 6 Cámaras en Pantalla (3×2)"),
            (ID_GRID_8, 8, "⊞ x8 — 8 Cámaras en Pantalla (4×2)"),
        ] {
            let fl = MF_STRING | if st.config.camera_grid == gn { MF_CHECKED } else { 0 };
            let w = to_wide(lbl);
            let _ = AppendMenuW(grid_menu, fl, id, w.as_ptr());
        }
        let w_grid_root = to_wide(&format!(
            "⊞ Cámaras Simultáneas en Pantalla (Actual: x{})",
            st.config.camera_grid
        ));
        let _ = AppendMenuW(menu, MF_POPUP, grid_menu as usize, w_grid_root.as_ptr());
    }

    // Toggle: Camera Audio through PC Speakers (plays ONLY Camera #1 in x2/x4/x6/x8!)
    let aud_flags = MF_STRING | if st.config.camera_audio { MF_CHECKED } else { 0 };
    let w_aud = to_wide("🔊 Reproducir Audio de Cámara (#1) en Parlantes de PC");
    let _ = AppendMenuW(menu, aud_flags, ID_TOGGLE_CAM_AUDIO, w_aud.as_ptr());

    let w_vis_cfg = to_wide("⚙ Configurar NVR Dahua P2P y Cámaras RTSP (Ventana Visual)...");
    let _ = AppendMenuW(menu, MF_STRING, ID_OPEN_VISUAL_CAM_CFG, w_vis_cfg.as_ptr());

    // Submenu 2b: Camera Switching Hotkeys (Ctrl+Alt+Arrows), Custom Order List & Optional Carousel
    let car_menu = CreatePopupMenu();
    if !car_menu.is_null() {
        let w_mgr_sub = to_wide("⚙ Abrir Gestor de Orden y Precarga Sub-Stream...");
        let _ = AppendMenuW(car_menu, MF_STRING, ID_OPEN_CAM_MANAGER, w_mgr_sub.as_ptr());
        let _ = AppendMenuW(car_menu, MF_SEPARATOR, 0, null());
        let w_prev = to_wide("◄ Cámara Anterior Ahora  (Ctrl+Alt+Flecha Izq)");
        let w_next = to_wide("► Cámara Siguiente Ahora (Ctrl+Alt+Flecha Der)");
        let _ = AppendMenuW(car_menu, MF_STRING, ID_CAM_PREV, w_prev.as_ptr());
        let _ = AppendMenuW(car_menu, MF_STRING, ID_CAM_NEXT, w_next.as_ptr());

        let resolved = st.config.resolve_cameras(&st.cameras, false);
        if !resolved.is_empty() {
            let _ = AppendMenuW(car_menu, MF_SEPARATOR, 0, null());
            let active_id = st.config.active_camera_id();
            for (pos, entry) in resolved.iter().take(96).enumerate() {
                let checked = active_id.as_ref() == Some(&entry.id);
                let flags = MF_STRING | if checked { MF_CHECKED } else { 0 };
                let tags = match (entry.preloaded, entry.in_cycle) {
                    (true, true) => " [⚡ RAM]",
                    (true, false) => " [⚡ RAM | Omitida de giro]",
                    (false, true) => "",
                    (false, false) => " [Omitida de giro]",
                };
                let item_lbl = to_wide(&format!(
                    "#{:02}: {} — {}{}",
                    pos + 1,
                    entry.name,
                    entry.source_tag,
                    tags
                ));
                let _ = AppendMenuW(car_menu, flags, ID_ORDERED_CAM_BASE + pos + 1, item_lbl.as_ptr());
            }
        }

        let _ = AppendMenuW(car_menu, MF_SEPARATOR, 0, null());
        for (id, sec, lbl) in [
            (
                ID_CAROUSEL_OFF,
                0u32,
                "Carrusel: Desactivado - Fijo en cámara actual (Recomendado)",
            ),
            (ID_CAROUSEL_15, 15, "Carrusel: Rotar cada 15 segundos"),
            (ID_CAROUSEL_30, 30, "Carrusel: Rotar cada 30 segundos"),
            (ID_CAROUSEL_60, 60, "Carrusel: Rotar cada 60 segundos"),
        ] {
            let flags = MF_STRING | if st.config.camera_carousel_sec == sec { MF_CHECKED } else { 0 };
            let w = to_wide(lbl);
            let _ = AppendMenuW(car_menu, flags, id, w.as_ptr());
        }
        let w_car_root = to_wide("Secuencia Ctrl+Alt+◄/► & Carrusel");
        let _ = AppendMenuW(menu, MF_POPUP, car_menu as usize, w_car_root.as_ptr());
    }

    let w_pick = to_wide("Seleccionar archivo de video (.mp4 / .gif)...");
    let _ = AppendMenuW(menu, MF_STRING, ID_PICK_VIDEO, w_pick.as_ptr());

    // Submenu 3: Aspect Ratio for Cameras & Video
    let asp_menu = CreatePopupMenu();
    if !asp_menu.is_null() {
        for (id, key, label) in [
            (
                ID_ASPECT_FIT,
                "fit",
                "Ajustar altura máxima + barras negras OLED (Proporcional)",
            ),
            (
                ID_ASPECT_FILL,
                "fill",
                "Rellenar pantalla completa (Zoom con recorte)",
            ),
            (
                ID_ASPECT_STRETCH,
                "stretch",
                "Estirar a todo el ancho (20:9 sin barras)",
            ),
        ] {
            let flags = MF_STRING | if st.config.video_aspect == key { MF_CHECKED } else { 0 };
            let w = to_wide(label);
            let _ = AppendMenuW(asp_menu, flags, id, w.as_ptr());
        }
        let w_asp_root = to_wide("Relación de Aspecto (Cámaras / Video)");
        let _ = AppendMenuW(menu, MF_POPUP, asp_menu as usize, w_asp_root.as_ptr());
    }

    let hole_flags = MF_STRING | if st.config.hide_camera_hole { MF_CHECKED } else { 0 };
    let w_hole = to_wide("Ocultar punto físico izquierdo (Franja OLED #000000)");
    let _ = AppendMenuW(menu, hole_flags, ID_TOGGLE_HOLE_MASK, w_hole.as_ptr());
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, null());

    for (id, val, label) in [
        (ID_FPS_15, 15, "Velocidad: 15 FPS (Recomendado 24/7 sin cortes)"),
        (ID_FPS_20, 20, "Velocidad: 20 FPS"),
        (ID_FPS_25, 25, "Velocidad: 25 FPS"),
        (ID_FPS_30, 30, "Velocidad: 30 FPS"),
        (ID_FPS_60, 60, "Velocidad: 60 FPS (Solo Dashboard)"),
    ] {
        let flags = MF_STRING | if st.config.fps == val { MF_CHECKED } else { 0 };
        let w = to_wide(label);
        let _ = AppendMenuW(menu, flags, id, w.as_ptr());
    }
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, null());

    for (id, val, label) in [
        (ID_ROT_0, 0, "Rotación: 0° (Horizontal)"),
        (ID_ROT_90, 90, "Rotación: 90° (Vertical)"),
        (ID_ROT_180, 180, "Rotación: 180° (Invertido)"),
        (ID_ROT_270, 270, "Rotación: 270° (Vertical Inv.)"),
    ] {
        let flags = MF_STRING | if st.config.rotation == val { MF_CHECKED } else { 0 };
        let w = to_wide(label);
        let _ = AppendMenuW(menu, flags, id, w.as_ptr());
    }
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, null());

    for (id, val, label) in [
        (ID_BRI_100, 100, "Brillo OLED: 100%"),
        (ID_BRI_80, 80, "Brillo OLED: 80%"),
        (ID_BRI_60, 60, "Brillo OLED: 60%"),
        (ID_BRI_40, 40, "Brillo OLED: 40%"),
    ] {
        let flags = MF_STRING | if st.config.brightness == val { MF_CHECKED } else { 0 };
        let w = to_wide(label);
        let _ = AppendMenuW(menu, flags, id, w.as_ptr());
    }

    let burn_flags = MF_STRING | if st.config.anti_burn_in { MF_CHECKED } else { 0 };
    let w_burn = to_wide("Protección Anti Burn-In (±3px)");
    let _ = AppendMenuW(menu, burn_flags, ID_TOGGLE_BURNIN, w_burn.as_ptr());

    let sleep_flags = MF_STRING | if st.config.mirror_monitor_sleep { MF_CHECKED } else { 0 };
    let w_sleep = to_wide("Apagar OLED con Protector / Apagado de Monitores");
    let _ = AppendMenuW(menu, sleep_flags, ID_TOGGLE_MIRROR_SLEEP, w_sleep.as_ptr());

    let hk_flags = MF_STRING | if st.config.hotkeys_enabled { MF_CHECKED } else { 0 };
    let w_hk = to_wide("⌨ Atajos Globales Ctrl+Alt+Flechas Activos en esta App");
    let _ = AppendMenuW(menu, hk_flags, ID_TOGGLE_HOTKEYS, w_hk.as_ptr());

    let ag_menu = CreatePopupMenu();
    if !ag_menu.is_null() {
        let ag_on = st.config.auto_game_enabled;
        let w_on = to_wide("Activar cambio automático al iniciar Juego 3D (restaura al cerrar)");
        let w_off = to_wide("Desactivado (no cambiar HUD automáticamente)");
        let _ = AppendMenuW(
            ag_menu,
            MF_STRING | if ag_on { MF_CHECKED } else { 0 },
            ID_AUTOGAME_TOGGLE,
            w_on.as_ptr(),
        );
        let _ = AppendMenuW(
            ag_menu,
            MF_STRING | if !ag_on { MF_CHECKED } else { 0 },
            ID_AUTOGAME_OFF,
            w_off.as_ptr(),
        );
        let _ = AppendMenuW(ag_menu, MF_SEPARATOR, 0, null());

        let norm_sel = AppConfig::normalize_hud_style(&st.config.auto_game_hud, "hud6");
        for (id, key, label) in [
            (
                ID_AUTOGAME_HUD_1,
                "hud4",
                "Al iniciar juego ver: HUD 1 — Visor Central (Espacio central libre)",
            ),
            (
                ID_AUTOGAME_HUD_2,
                "hud1",
                "Al iniciar juego ver: HUD 2 — Industrial Naranja (Traslúcido)",
            ),
            (
                ID_AUTOGAME_HUD_3,
                "hud2",
                "Al iniciar juego ver: HUD 3 — Técnico Blueprint (Traslúcido)",
            ),
            (
                ID_AUTOGAME_HUD_4,
                "hud3",
                "Al iniciar juego ver: HUD 4 — Cyber Matrix Neón (Traslúcido)",
            ),
            (
                ID_AUTOGAME_HUD_5,
                "hud5",
                "Al iniciar juego ver: HUD 5 — Panorámico Traslúcido",
            ),
            (
                ID_AUTOGAME_HUD_6,
                "hud6",
                "Al iniciar juego ver: HUD 6 — Human Pro ★ (Ergonómico Simétrico)",
            ),
        ] {
            let fl = MF_STRING | if norm_sel == key { MF_CHECKED } else { 0 };
            let w = to_wide(label);
            let _ = AppendMenuW(ag_menu, fl, id, w.as_ptr());
        }

        let ag_summary = if ag_on {
            format!("ACTIVO → {}", AppConfig::hud_display_name(&st.config.auto_game_hud))
        } else {
            "DESACTIVADO".to_string()
        };
        let w_ag_root = to_wide(&format!("🎮 Auto-HUD al Iniciar Juego 3D ({})", ag_summary));
        let _ = AppendMenuW(menu, MF_POPUP, ag_menu as usize, w_ag_root.as_ptr());
    }

    let auto_flags = MF_STRING | if is_windows_autostart_enabled() { MF_CHECKED } else { 0 };
    let w_auto = to_wide("Iniciar automáticamente con Windows");
    let _ = AppendMenuW(menu, auto_flags, ID_TOGGLE_AUTOSTART, w_auto.as_ptr());
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, null());

    let w_cap = to_wide("Capturar imagen actual de pantalla (.png)");
    let w_cfg = to_wide("Editar configuración / Cámaras RTSP (config.toml)");
    let w_log = to_wide("Ver registro (en RAM, 0 desgaste SSD)");
    let w_exit = to_wide("Salir");
    let _ = AppendMenuW(menu, MF_STRING, ID_CAPTURE_OPEN, w_cap.as_ptr());
    let _ = AppendMenuW(menu, MF_STRING, ID_OPEN_CONFIG, w_cfg.as_ptr());
    let _ = AppendMenuW(menu, MF_STRING, ID_OPEN_LOG, w_log.as_ptr());
    let _ = AppendMenuW(menu, MF_SEPARATOR, 0, null());
    let _ = AppendMenuW(menu, MF_STRING, ID_EXIT, w_exit.as_ptr());

    drop(st);

    let mut pt = POINT::default();
    let _ = GetCursorPos(&mut pt);
    let _ = SetForegroundWindow(hwnd);
    let _ = TrackPopupMenu(
        menu,
        TPM_BOTTOMALIGN | TPM_LEFTALIGN | TPM_RIGHTBUTTON,
        pt.x,
        pt.y,
        0,
        hwnd,
        null(),
    );
    let _ = DestroyMenu(menu);
}

unsafe fn handle_menu_command(hwnd: HWND, cmd: usize) {
    if cmd == ID_EXIT {
        if let Some(stop) = (*std::ptr::addr_of!(GLOBAL_STOP)).as_ref() {
            stop.store(true, Ordering::SeqCst);
        }
        return;
    }
    if cmd == ID_OPEN_CONFIG {
        open_file_in_shell(&AppConfig::config_path());
        return;
    }
    if cmd == ID_OPEN_LOG {
        let log_path = crate::flush_ram_log_to_file();
        open_file_in_shell(&log_path);
        return;
    }
    if cmd == ID_FLUSH_LOG_SILENT {
        let _ = crate::flush_ram_log_to_file();
        return;
    }
    if cmd == ID_CAPTURE_OPEN {
        crate::request_live_screenshot(true);
        return;
    }
    if cmd == ID_CAPTURE_SILENT {
        crate::request_live_screenshot(false);
        return;
    }
    if cmd == ID_TOGGLE_AUTOSTART {
        toggle_windows_autostart();
        return;
    }
    if cmd == ID_OPEN_CAM_MANAGER {
        if let Some(state_arc) = (*std::ptr::addr_of!(GLOBAL_STATE)).as_ref() {
            open_camera_manager(Arc::clone(state_arc));
        }
        return;
    }
    if cmd == ID_OPEN_VISUAL_CAM_CFG {
        if let Some(state_arc) = (*std::ptr::addr_of!(GLOBAL_STATE)).as_ref() {
            let init_opt = state_arc.lock().ok().map(|st| P2pRtspConfigData {
                nvr_label: st.config.nvr_label.clone(),
                nvr_serial: st.config.nvr_serial.clone(),
                nvr_user: st.config.nvr_user.clone(),
                nvr_password: st.config.nvr_password.clone(),
                rtsp_cameras: st.config.rtsp_cameras.clone(),
            });
            if let Some(init_data) = init_opt {
                let st_cb = Arc::clone(state_arc);
                open_p2p_rtsp_config_dialog(init_data, move |updated| {
                    if let Ok(mut st) = st_cb.lock() {
                        st.config.nvr_label = updated.nvr_label;
                        st.config.nvr_serial = updated.nvr_serial;
                        st.config.nvr_user = updated.nvr_user;
                        st.config.nvr_password = updated.nvr_password;
                        st.config.rtsp_cameras = updated.rtsp_cameras;
                        if st.config.active_rtsp_camera > st.config.rtsp_cameras.len().max(1) {
                            st.config.active_rtsp_camera = 1;
                        }
                        let cams_clone = st.cameras.clone();
                        let _ = st.config.ensure_camera_order_persisted(&cams_clone);
                        st.config.save();
                    }
                    crate::notify_immediate_camera_switch();
                });
            }
        }
        return;
    }
    if cmd == ID_ADD_RTSP_CLIPBOARD {
        handle_add_rtsp_from_clipboard(hwnd);
        return;
    }
    if cmd == ID_PICK_VIDEO {
        if let Some(picked) = pick_video_dialog(hwnd) {
            if let Some(state_arc) = (*std::ptr::addr_of!(GLOBAL_STATE)).as_ref() {
                if let Ok(mut st) = state_arc.lock() {
                    st.config.video_path = picked;
                    st.config.mode = "video_hud".to_string();
                    if st.config.fps > 30 {
                        st.config.fps = 25;
                    }
                    st.config.save();
                }
            }
            crate::notify_immediate_camera_switch();
        }
        return;
    }

    let Some(state_arc) = (*std::ptr::addr_of!(GLOBAL_STATE)).as_ref() else {
        return;
    };
    let Ok(mut st) = state_arc.lock() else {
        return;
    };

    if cmd > ID_ORDERED_CAM_BASE && cmd <= ID_ORDERED_CAM_BASE + 96 {
        let ord_idx = cmd - ID_ORDERED_CAM_BASE - 1;
        let resolved = st.config.resolve_cameras(&st.cameras, false);
        if let Some(entry) = resolved.get(ord_idx) {
            let keep_hud = !matches!(st.config.mode.as_str(), "camera" | "rtsp" | "video");
            activate_camera_id(&mut st.config, &entry.id, keep_hud);
            st.config.save();
            drop(st);
            crate::notify_immediate_camera_switch();
        }
        return;
    }

    if cmd > ID_RTSP_CAM_BASE && cmd <= ID_RTSP_CAM_BASE + 64 {
        let idx = cmd - ID_RTSP_CAM_BASE;
        if idx >= 1 && idx <= st.config.rtsp_cameras.len() {
            st.config.active_rtsp_camera = idx;
            if st.config.mode != "rtsp" && st.config.mode != "rtsp_hud" {
                st.config.mode = "rtsp_hud".to_string();
            }
            st.config.save();
            drop(st);
            crate::notify_immediate_camera_switch();
        }
        return;
    }

    if cmd > ID_CAM_BASE && cmd <= ID_CAM_BASE + 32 {
        st.config.camera_channel = (cmd - ID_CAM_BASE) as u32;
        if st.config.mode != "camera" && st.config.mode != "camera_hud" {
            st.config.mode = "camera_hud".to_string();
        }
        st.config.save();
        drop(st);
        crate::notify_immediate_camera_switch();
        return;
    }

    match cmd {
        ID_MODE_DASHBOARD => {
            st.config.mode = "dashboard".to_string();
            if let Some(ref mut ov) = st.game_override {
                ov.live_mode = "dashboard".to_string();
            }
        }
        ID_MODE_RTSP_HUD => {
            st.config.mode = "rtsp_hud".to_string();
            if let Some(ref mut ov) = st.game_override {
                ov.live_mode = "rtsp_hud".to_string();
            }
        }
        ID_MODE_RTSP => {
            st.config.mode = "rtsp".to_string();
            if let Some(ref mut ov) = st.game_override {
                ov.live_mode = "rtsp".to_string();
            }
        }
        ID_MODE_CAMERA_HUD => {
            st.config.mode = "camera_hud".to_string();
            if let Some(ref mut ov) = st.game_override {
                ov.live_mode = "camera_hud".to_string();
            }
        }
        ID_MODE_CAMERA => {
            st.config.mode = "camera".to_string();
            if let Some(ref mut ov) = st.game_override {
                ov.live_mode = "camera".to_string();
            }
        }
        ID_MODE_VIDEO_HUD => {
            st.config.mode = "video_hud".to_string();
            if let Some(ref mut ov) = st.game_override {
                ov.live_mode = "video_hud".to_string();
            }
        }
        ID_MODE_VIDEO => {
            st.config.mode = "video".to_string();
            if let Some(ref mut ov) = st.game_override {
                ov.live_mode = "video".to_string();
            }
        }
        ID_CAM_SUBSTREAM => st.config.camera_substream = !st.config.camera_substream,
        ID_RTSP_SUBSTREAM => st.config.rtsp_substream = !st.config.rtsp_substream,
        ID_ASPECT_FIT => {
            st.config.video_aspect = "fit".to_string();
            if let Some(ref mut ov) = st.game_override {
                ov.live_aspect = "fit".to_string();
            }
        }
        ID_ASPECT_FILL => {
            st.config.video_aspect = "fill".to_string();
            if let Some(ref mut ov) = st.game_override {
                ov.live_aspect = "fill".to_string();
            }
        }
        ID_ASPECT_STRETCH => {
            st.config.video_aspect = "stretch".to_string();
            if let Some(ref mut ov) = st.game_override {
                ov.live_aspect = "stretch".to_string();
            }
        }
        ID_HUD_1 | ID_HUD_2 | ID_HUD_3 | ID_HUD_4 | ID_HUD_5 | ID_HUD_6 => {
            let picked_hud = match cmd {
                ID_HUD_1 => "hud1",
                ID_HUD_2 => "hud2",
                ID_HUD_3 => "hud3",
                ID_HUD_5 => "hud5",
                ID_HUD_6 => "hud6",
                _ => "hud4",
            };
            if st.config.auto_game_enabled && st.auto_game_3d_active {
                let mut ov = st
                    .game_override
                    .take()
                    .unwrap_or_else(|| GameSessionOverride::from_baseline(&st.config));
                ov.live_hud = picked_hud.to_string();
                ov.live_mode = match ov.live_mode.as_str() {
                    "camera" => "camera_hud".to_string(),
                    "rtsp" => "rtsp_hud".to_string(),
                    "video" => "video_hud".to_string(),
                    other => other.to_string(),
                };
                st.game_override = Some(ov);
                drop(st);
                crate::notify_immediate_camera_switch();
                return;
            }
            st.config.hud_style = picked_hud.to_string();
            // Ensure HUD overlay is visible if user was on a raw video/camera-only mode
            match st.config.mode.as_str() {
                "camera" => st.config.mode = "camera_hud".to_string(),
                "rtsp" => st.config.mode = "rtsp_hud".to_string(),
                "video" => st.config.mode = "video_hud".to_string(),
                _ => {}
            }
        }
        ID_HUD_HIDE_MAX => {
            if st.config.auto_game_enabled && st.auto_game_3d_active {
                let mut ov = st
                    .game_override
                    .take()
                    .unwrap_or_else(|| GameSessionOverride::from_baseline(&st.config));
                if let Some(nm) = match ov.live_mode.as_str() {
                    "camera_hud" | "camera" => Some("camera"),
                    "rtsp_hud" | "rtsp" => Some("rtsp"),
                    "video_hud" | "video" => Some("video"),
                    _ => None,
                } {
                    ov.live_mode = nm.to_string();
                    ov.live_aspect = "fit".to_string();
                }
                st.game_override = Some(ov);
                drop(st);
                crate::notify_immediate_camera_switch();
                return;
            }
            let _ = apply_oled_hud_maximize_toggle(&mut st.config, true);
        }
        ID_HUD_RESTORE => {
            if st.config.auto_game_enabled && st.auto_game_3d_active {
                let mut ov = st
                    .game_override
                    .take()
                    .unwrap_or_else(|| GameSessionOverride::from_baseline(&st.config));
                ov.live_mode = match ov.live_mode.as_str() {
                    "camera" => "camera_hud".to_string(),
                    "rtsp" => "rtsp_hud".to_string(),
                    "video" => "video_hud".to_string(),
                    other => other.to_string(),
                };
                ov.live_aspect = st.config.video_aspect.clone();
                st.game_override = Some(ov);
                drop(st);
                crate::notify_immediate_camera_switch();
                return;
            }
            let _ = apply_oled_hud_maximize_toggle(&mut st.config, false);
        }
        ID_TOGGLE_HOLE_MASK => st.config.hide_camera_hole = !st.config.hide_camera_hole,
        ID_TOGGLE_CAM_AUDIO => st.config.camera_audio = !st.config.camera_audio,
        ID_GRID_1 | ID_GRID_2 | ID_GRID_4 | ID_GRID_6 | ID_GRID_8 => {
            st.config.camera_grid = match cmd {
                ID_GRID_2 => 2,
                ID_GRID_4 => 4,
                ID_GRID_6 => 6,
                ID_GRID_8 => 8,
                _ => 1,
            };
            if !st.config.is_camera_mode() {
                let resolved = st.config.resolve_cameras(&st.cameras, false);
                if let Some(first) = resolved.iter().find(|r| r.in_cycle).or_else(|| resolved.first()) {
                    activate_camera_id(&mut st.config, &first.id, true);
                } else if st.config.has_p2p_credentials() {
                    st.config.mode = "camera_hud".to_string();
                } else if !st.config.rtsp_cameras.is_empty() {
                    st.config.mode = "rtsp_hud".to_string();
                }
            }
        }
        ID_CAROUSEL_OFF => st.config.camera_carousel_sec = 0,
        ID_CAROUSEL_15 => st.config.camera_carousel_sec = 15,
        ID_CAROUSEL_30 => st.config.camera_carousel_sec = 30,
        ID_CAROUSEL_60 => st.config.camera_carousel_sec = 60,
        ID_CAM_PREV => {
            let cams = st.cameras.clone();
            let _ = cycle_camera_step(&mut st.config, &cams, -1);
        }
        ID_CAM_NEXT => {
            let cams = st.cameras.clone();
            let _ = cycle_camera_step(&mut st.config, &cams, 1);
        }
        ID_FPS_15 => st.config.fps = 15,
        ID_FPS_20 => st.config.fps = 20,
        ID_FPS_25 => st.config.fps = 25,
        ID_FPS_30 => st.config.fps = 30,
        ID_FPS_60 => st.config.fps = 60,
        ID_ROT_0 => st.config.rotation = 0,
        ID_ROT_90 => st.config.rotation = 90,
        ID_ROT_180 => st.config.rotation = 180,
        ID_ROT_270 => st.config.rotation = 270,
        ID_BRI_100 => st.config.brightness = 100,
        ID_BRI_80 => st.config.brightness = 80,
        ID_BRI_60 => st.config.brightness = 60,
        ID_BRI_40 => st.config.brightness = 40,
        ID_TOGGLE_BURNIN => st.config.anti_burn_in = !st.config.anti_burn_in,
        ID_TOGGLE_MIRROR_SLEEP => st.config.mirror_monitor_sleep = !st.config.mirror_monitor_sleep,
        ID_TOGGLE_HOTKEYS => {
            st.config.hotkeys_enabled = !st.config.hotkeys_enabled;
            crate::pc_audio::set_global_hotkeys_enabled(st.config.hotkeys_enabled);
        }
        ID_AUTOGAME_TOGGLE => {
            st.config.auto_game_enabled = !st.config.auto_game_enabled;
            st.config.auto_game_hud = AppConfig::normalize_hud_style(&st.config.auto_game_hud, "hud6");
            if st.config.auto_game_enabled && st.auto_game_3d_active {
                st.game_override = Some(GameSessionOverride::from_baseline(&st.config));
            } else {
                st.game_override = None;
            }
        }
        ID_AUTOGAME_OFF => {
            st.config.auto_game_enabled = false;
            st.game_override = None;
        }
        ID_AUTOGAME_HUD_1
        | ID_AUTOGAME_HUD_2
        | ID_AUTOGAME_HUD_3
        | ID_AUTOGAME_HUD_4
        | ID_AUTOGAME_HUD_5
        | ID_AUTOGAME_HUD_6 => {
            let picked = match cmd {
                ID_AUTOGAME_HUD_1 => "hud4",
                ID_AUTOGAME_HUD_2 => "hud1",
                ID_AUTOGAME_HUD_3 => "hud2",
                ID_AUTOGAME_HUD_4 => "hud3",
                ID_AUTOGAME_HUD_5 => "hud5",
                _ => "hud6",
            };
            st.config.auto_game_hud = picked.to_string();
            st.config.auto_game_enabled = true;
            if st.auto_game_3d_active {
                st.game_override = Some(GameSessionOverride::from_baseline(&st.config));
            }
        }
        _ => return,
    }
    st.config.save();
    drop(st);
    crate::notify_immediate_camera_switch();
}

unsafe fn handle_add_rtsp_from_clipboard(hwnd: HWND) {
    let clip_opt = read_clipboard_text(hwnd);
    let parsed_opt = clip_opt
        .as_deref()
        .and_then(|raw| ParsedCameraUrl::parse(raw).filter(|p| p.is_supported_camera_scheme()).map(|p| (raw.trim().to_string(), p)));

    let Some((raw_url, parsed)) = parsed_opt else {
        let title = to_wide("Agregar Cámara RTSP - Thermalright OLED");
        let body = to_wide(
            "No se detectó un enlace rtsp:// válido en el portapapeles.\n\n\
             Cómo agregar una cámara rápidamente:\n\
             1. Copia cualquier URL RTSP al portapapeles (Ctrl+C), por ejemplo:\n\
                rtsp://admin:clave@ip:554/Streaming/Channels/101\n\
             2. Haz clic derecho en el ícono -> Cámaras RTSP / IP -> '+ Agregar cámara RTSP desde el Portapapeles'.\n\n\
             También puedes agregar o renombrar varias cámaras editando [[rtsp_cameras]] en config.toml.",
        );
        let _ = MessageBoxW(hwnd, body.as_ptr(), title.as_ptr(), MB_OK | MB_ICONWARNING);
        return;
    };

    let Some(state_arc) = (*std::ptr::addr_of!(GLOBAL_STATE)).as_ref() else {
        return;
    };

    let (cam_name, redacted) = {
        let Ok(mut st) = state_arc.lock() else {
            return;
        };
        if let Some(existing_idx) = st
            .config
            .rtsp_cameras
            .iter()
            .position(|c| c.url.trim().eq_ignore_ascii_case(&raw_url))
        {
            st.config.active_rtsp_camera = existing_idx + 1;
            st.config.mode = "rtsp_hud".to_string();
            let nm = st.config.rtsp_cameras[existing_idx].name.clone();
            st.config.save();
            (nm, parsed.redacted_display())
        } else {
            let next_num = st.config.rtsp_cameras.len() + 1;
            let auto_name = format!("Cámara {} ({})", next_num, parsed.host);
            st.config.rtsp_cameras.push(CustomCamera {
                name: auto_name.clone(),
                url: raw_url,
            });
            let new_key = format!("rtsp:{}", next_num);
            if !st.config.camera_order.iter().any(|k| k == &new_key) {
                st.config.camera_order.push(new_key);
            }
            st.config.active_rtsp_camera = next_num;
            st.config.mode = "rtsp_hud".to_string();
            if st.config.fps > 30 {
                st.config.fps = 25;
            }
            st.config.save();
            (auto_name, parsed.redacted_display())
        }
    };
    crate::notify_immediate_camera_switch();

    let title = to_wide("Cámara RTSP Activada - Thermalright OLED");
    let body = to_wide(&format!(
        "Cámara lista y transmitiendo a la pantalla OLED:\n\n\
         Nombre: {}\n\
         URL: {}\n\n\
         (Si deseas cambiarle el nombre, abre config.toml desde el menú.)",
        cam_name, redacted
    ));
    let _ = MessageBoxW(hwnd, body.as_ptr(), title.as_ptr(), MB_OK | MB_ICONINFORMATION);
}

unsafe fn pick_video_dialog(hwnd: HWND) -> Option<String> {
    let filter_raw = "Videos (*.mp4;*.webm;*.mkv;*.gif;*.avi;*.mov)\0*.mp4;*.webm;*.mkv;*.gif;*.avi;*.mov\0Todos (*.*)\0*.*\0\0";
    let filter: Vec<u16> = filter_raw.encode_utf16().collect();
    let title = to_wide("Seleccionar video para pantalla Thermalright OLED");
    let mut file_buf = vec![0u16; 1024];

    let mut ofn: OPENFILENAMEW = std::mem::zeroed();
    ofn.lStructSize = std::mem::size_of::<OPENFILENAMEW>() as u32;
    ofn.hwndOwner = hwnd;
    ofn.lpstrFilter = filter.as_ptr();
    ofn.lpstrFile = file_buf.as_mut_ptr();
    ofn.nMaxFile = file_buf.len() as u32;
    ofn.lpstrTitle = title.as_ptr();
    ofn.Flags = OFN_FILEMUSTEXIST | OFN_PATHMUSTEXIST | OFN_NOCHANGEDIR;

    if GetOpenFileNameW(&mut ofn) != 0 {
        let len = file_buf.iter().position(|&c| c == 0).unwrap_or(file_buf.len());
        Some(String::from_utf16_lossy(&file_buf[..len]))
    } else {
        None
    }
}

pub unsafe fn open_file_in_shell(path: &std::path::Path) {
    let op = to_wide("open");
    let file = to_wide(&path.to_string_lossy());
    let _ = ShellExecuteW(null_mut(), op.as_ptr(), file.as_ptr(), null(), null(), SW_SHOWNORMAL);
}

const RUN_SUBKEY: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";
const RUN_VAL_NAME: &str = "ThermalrightHwInfoOled";

unsafe fn is_windows_autostart_enabled() -> bool {
    let sub = to_wide(RUN_SUBKEY);
    let mut h_key: HKEY = null_mut();
    if RegOpenKeyExW(HKEY_CURRENT_USER, sub.as_ptr(), 0, KEY_READ, &mut h_key) != 0 || h_key.is_null() {
        return false;
    }
    let val_name = to_wide(RUN_VAL_NAME);
    let mut vtype: u32 = 0;
    let mut len: u32 = 0;
    let exists = RegQueryValueExW(h_key, val_name.as_ptr(), null(), &mut vtype, null_mut(), &mut len) == 0 && len > 2;
    let _ = RegCloseKey(h_key);
    exists
}

unsafe fn toggle_windows_autostart() {
    let currently_on = is_windows_autostart_enabled();
    let sub = to_wide(RUN_SUBKEY);
    let mut h_key: HKEY = null_mut();
    if RegOpenKeyExW(HKEY_CURRENT_USER, sub.as_ptr(), 0, KEY_READ | KEY_SET_VALUE, &mut h_key) != 0 || h_key.is_null() {
        return;
    }
    let val_name = to_wide(RUN_VAL_NAME);
    if currently_on {
        let _ = RegDeleteValueW(h_key, val_name.as_ptr());
    } else if let Ok(exe) = std::env::current_exe() {
        let cmd_str = format!("\"{}\"", exe.to_string_lossy());
        let wide = to_wide(&cmd_str);
        let byte_len = (wide.len() * 2) as u32;
        let _ = RegSetValueExW(
            h_key,
            val_name.as_ptr(),
            0,
            REG_SZ,
            wide.as_ptr() as *const u8,
            byte_len,
        );
    }
    let _ = RegCloseKey(h_key);
}

fn activate_camera_id(cfg: &mut AppConfig, cid: &CameraId, keep_hud: bool) {
    match *cid {
        CameraId::P2pChannel(ch) => {
            cfg.camera_channel = ch;
            cfg.mode = if keep_hud { "camera_hud" } else { "camera" }.to_string();
        }
        CameraId::CustomRtsp(idx) => {
            cfg.active_rtsp_camera = idx;
            cfg.mode = if keep_hud { "rtsp_hud" } else { "rtsp" }.to_string();
        }
    }
}

/// Steps to the next (`+1`) or previous (`-1`) camera strictly following the user's custom
/// `camera_order` (and `in_cycle` enabled checkboxes), completely independent of Dahua NVR channel numbering!
pub fn cycle_camera_step(cfg: &mut AppConfig, cameras: &[CameraChannel], step: i32) -> bool {
    let resolved = cfg.resolve_cameras(cameras, false);
    if resolved.is_empty() {
        return false;
    }

    let mut playlist: Vec<CameraId> = resolved
        .iter()
        .filter(|e| e.in_cycle)
        .map(|e| e.id.clone())
        .collect();
    // Safety fallback if user temporarily unchecked every single camera from cycle
    if playlist.is_empty() {
        playlist = resolved.iter().map(|e| e.id.clone()).collect();
    }

    let keep_hud = !matches!(cfg.mode.as_str(), "camera" | "rtsp" | "video");
    let current = cfg.active_camera_id();

    let next_idx = match current.and_then(|cur| playlist.iter().position(|x| *x == cur)) {
        Some(pos) => (pos as isize + step as isize).rem_euclid(playlist.len() as isize) as usize,
        None => 0,
    };

    activate_camera_id(cfg, &playlist[next_idx], keep_hud);
    true
}

fn apply_oled_hud_maximize_toggle(cfg: &mut AppConfig, hide_hud: bool) -> bool {
    let slot = SAVED_OLED_BEFORE_MAX.get_or_init(|| Mutex::new(None));
    if hide_hud {
        let target_no_hud = match cfg.mode.as_str() {
            "camera_hud" | "camera" => Some("camera"),
            "rtsp_hud" | "rtsp" => Some("rtsp"),
            "video_hud" | "video" => Some("video"),
            _ => None,
        };
        let Some(new_mode) = target_no_hud else {
            return false;
        };
        if let Ok(mut g) = slot.lock() {
            if g.is_none() {
                let restore_mode = match cfg.mode.as_str() {
                    "camera" => "camera_hud".to_string(),
                    "rtsp" => "rtsp_hud".to_string(),
                    "video" => "video_hud".to_string(),
                    other => other.to_string(),
                };
                *g = Some((restore_mode, cfg.video_aspect.clone()));
            }
        }
        cfg.mode = new_mode.to_string();
        cfg.video_aspect = "fit".to_string();
        true
    } else {
        let saved = slot.lock().ok().and_then(|mut g| g.take());
        if let Some((prev_mode, prev_aspect)) = saved {
            cfg.mode = prev_mode;
            cfg.video_aspect = prev_aspect;
            true
        } else {
            let next_m = match cfg.mode.as_str() {
                "camera" => Some("camera_hud"),
                "rtsp" => Some("rtsp_hud"),
                "video" => Some("video_hud"),
                _ => None,
            };
            if let Some(m) = next_m {
                cfg.mode = m.to_string();
                true
            } else {
                false
            }
        }
    }
}

unsafe fn step_camera_from_global(step: i32) {
    let Some(state_arc) = (*std::ptr::addr_of!(GLOBAL_STATE)).as_ref() else {
        return;
    };
    if let Ok(mut st) = state_arc.lock() {
        if step == 10 || step == -10 {
            // Ctrl+Alt+Up (hide HUD & maximize proportional background) / Ctrl+Alt+Down (restore HUD)
            let eff_mode = if st.config.auto_game_enabled && st.auto_game_3d_active {
                st.game_override
                    .as_ref()
                    .map(|o| o.live_mode.as_str())
                    .unwrap_or(st.config.mode.as_str())
            } else {
                st.config.mode.as_str()
            };
            if eff_mode == "dashboard"
                && crate::pc_audio::is_named_mutex_present("Global\\ModoSmartphoneHud_PC_Controller")
            {
                return;
            }
            if st.config.auto_game_enabled && st.auto_game_3d_active {
                let mut ov = st
                    .game_override
                    .take()
                    .unwrap_or_else(|| GameSessionOverride::from_baseline(&st.config));
                if step == 10 {
                    if let Some(nm) = match ov.live_mode.as_str() {
                        "camera_hud" | "camera" => Some("camera"),
                        "rtsp_hud" | "rtsp" => Some("rtsp"),
                        "video_hud" | "video" => Some("video"),
                        _ => None,
                    } {
                        ov.live_mode = nm.to_string();
                        ov.live_aspect = "fit".to_string();
                    }
                } else {
                    ov.live_mode = match ov.live_mode.as_str() {
                        "camera" => "camera_hud".to_string(),
                        "rtsp" => "rtsp_hud".to_string(),
                        "video" => "video_hud".to_string(),
                        other => other.to_string(),
                    };
                    ov.live_aspect = st.config.video_aspect.clone();
                }
                st.game_override = Some(ov);
                crate::notify_immediate_camera_switch();
                return;
            }
            if apply_oled_hud_maximize_toggle(&mut st.config, step == 10) {
                st.config.save();
                crate::notify_immediate_camera_switch();
            }
            return;
        }
        // If OLED is currently in Dashboard (HUD Only) or Local Video AND Modo Smartphone is open,
        // let Ctrl+Alt+Flecha control Modo Smartphone without pulling OLED back into Dahua P2P!
        if !st.config.is_camera_mode()
            && crate::pc_audio::is_named_mutex_present("Global\\ModoSmartphoneHud_PC_Controller")
        {
            return;
        }
        let cams = st.cameras.clone();
        if cycle_camera_step(&mut st.config, &cams, step) {
            st.config.save();
            crate::notify_immediate_camera_switch();
        }
    }
}

/// Returns `true` when the Thermalright OLED should automatically mirror Windows monitor blanking:
/// either Windows turned off the monitors (`GUID_CONSOLE_DISPLAY_STATE == 0`) OR the Windows
/// screensaver (`scrnsave.scr` / black screensaver) is currently active!
pub fn should_blank_oled_for_monitor_state(mirror_enabled: bool) -> bool {
    if !mirror_enabled {
        return false;
    }
    if CONSOLE_DISPLAY_OFF.load(Ordering::Relaxed) {
        return true;
    }
    unsafe {
        let mut ss_running: BOOL = 0;
        if SystemParametersInfoW(
            SPI_GETSCREENSAVERRUNNING,
            0,
            &mut ss_running as *mut BOOL as *mut std::ffi::c_void,
            0,
        ) != 0
            && ss_running != 0
        {
            return true;
        }

        let fg = GetForegroundWindow();
        if !fg.is_null() {
            let mut cls_buf = [0u16; 64];
            let n = GetClassNameW(fg, cls_buf.as_mut_ptr(), cls_buf.len() as i32);
            if n > 0 {
                let cls = String::from_utf16_lossy(&cls_buf[..n as usize]);
                if cls == "WindowsScreenSaverClass" {
                    return true;
                }
            }
        }
    }
    false
}
