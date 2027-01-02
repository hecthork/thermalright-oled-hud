#![allow(non_snake_case)]

use crate::config::CustomCamera;
use crate::win32::*;
use std::ptr::{null, null_mut};
use std::sync::{Arc, Mutex, OnceLock};

const WS_BORDER_STYLE: u32 = 0x0080_0000;
const WS_VSCROLL_STYLE: u32 = 0x0020_0000;
const WS_EX_CLIENTEDGE_STYLE: u32 = 0x0000_0200;
const ES_AUTOHSCROLL_STYLE: u32 = 0x0080;
const ES_PASSWORD_STYLE: u32 = 0x0020;
const LBS_NOTIFY_STYLE: u32 = 0x0001;
const SS_LEFT_STYLE: u32 = 0x0000;

const WM_CTLCOLOREDIT_MSG: u32 = 0x0133;
const WM_CTLCOLORLISTBOX_MSG: u32 = 0x0134;
const WM_CTLCOLORSTATIC_MSG: u32 = 0x0138;

const EM_SETPASSWORDCHAR_MSG: u32 = 0x00CC;
const LB_ADDSTRING_MSG: u32 = 0x0180;
const LB_RESETCONTENT_MSG: u32 = 0x0184;
const LB_SETCURSEL_MSG: u32 = 0x0186;
const LB_GETCURSEL_MSG: u32 = 0x0188;
const LBN_SELCHANGE_CODE: usize = 1;

const IDC_P2P_LABEL: usize = 2101;
const IDC_P2P_SERIAL: usize = 2102;
const IDC_P2P_USER: usize = 2103;
const IDC_P2P_PASS: usize = 2104;
const IDC_BTN_TOGGLE_PASS: usize = 2105;
const IDC_BTN_CLEAR_P2P: usize = 2106;

const IDC_RTSP_LIST: usize = 2201;
const IDC_RTSP_NAME: usize = 2202;
const IDC_RTSP_URL: usize = 2203;
const IDC_BTN_PASTE_URL: usize = 2204;
const IDC_BTN_ADD_RTSP: usize = 2205;
const IDC_BTN_UPD_RTSP: usize = 2206;
const IDC_BTN_DEL_RTSP: usize = 2207;

const IDC_BTN_SAVE_ALL: usize = 2301;
const IDC_BTN_CANCEL: usize = 2302;

#[link(name = "user32")]
extern "system" {
    fn GetWindowTextLengthW(hWnd: HWND) -> i32;
    fn GetWindowTextW(hWnd: HWND, lpString: *mut u16, nMaxCount: i32) -> i32;
    fn GetDlgItem(hDlg: HWND, nIDDlgItem: i32) -> HWND;
}

#[link(name = "gdi32")]
extern "system" {
    fn SetBkColor(hdc: HANDLE, color: u32) -> u32;
}

const fn rgb(r: u8, g: u8, b: u8) -> u32 {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}

#[derive(Clone)]
pub struct P2pRtspConfigData {
    pub nvr_label: String,
    pub nvr_serial: String,
    pub nvr_user: String,
    pub nvr_password: String,
    pub rtsp_cameras: Vec<CustomCamera>,
}

struct DialogRuntime {
    hwnd: HWND,
    font_title: HANDLE,
    font_ui: HANDLE,
    brush_bg: HANDLE,
    brush_edit: HANDLE,
    show_pass: bool,
    data: P2pRtspConfigData,
    on_save: Arc<dyn Fn(P2pRtspConfigData) + Send + Sync + 'static>,
}

unsafe impl Send for DialogRuntime {}

fn dlg_store() -> &'static Mutex<Option<DialogRuntime>> {
    static ST: OnceLock<Mutex<Option<DialogRuntime>>> = OnceLock::new();
    ST.get_or_init(|| Mutex::new(None))
}

fn redact_url_preview(raw: &str) -> String {
    let trimmed = raw.trim();
    if let Some(sch_idx) = trimmed.find("://") {
        let after = &trimmed[sch_idx + 3..];
        let auth_end = after.find('/').unwrap_or(after.len());
        let auth_host = &after[..auth_end];
        if let Some(at_idx) = auth_host.rfind('@') {
            let userinfo = &auth_host[..at_idx];
            let hostpart = &auth_host[at_idx + 1..];
            let user = userinfo.split(':').next().unwrap_or("user");
            let rest = &after[auth_end..];
            return format!("{}://{}:****@{}{}", &trimmed[..sch_idx], user, hostpart, rest);
        }
    }
    trimmed.to_string()
}

unsafe fn read_ctrl_text(hwnd_parent: HWND, ctrl_id: usize) -> String {
    let h = GetDlgItem(hwnd_parent, ctrl_id as i32);
    if h.is_null() {
        return String::new();
    }
    let len = GetWindowTextLengthW(h);
    if len <= 0 {
        return String::new();
    }
    let mut buf = vec![0u16; (len as usize) + 2];
    let got = GetWindowTextW(h, buf.as_mut_ptr(), buf.len() as i32);
    if got <= 0 {
        String::new()
    } else {
        String::from_utf16_lossy(&buf[..got as usize]).trim().to_string()
    }
}

unsafe fn set_ctrl_text(hwnd_parent: HWND, ctrl_id: usize, text: &str) {
    let h = GetDlgItem(hwnd_parent, ctrl_id as i32);
    if !h.is_null() {
        let w = to_wide(text);
        let _ = SetWindowTextW(h, w.as_ptr());
    }
}

unsafe fn create_ctrl(
    parent: HWND,
    class_name: &str,
    text: &str,
    style: u32,
    ex_style: u32,
    x: i32,
    y: i32,
    w: i32,
    h: i32,
    id: usize,
    font: HANDLE,
) -> HWND {
    let w_cls = to_wide(class_name);
    let w_txt = to_wide(text);
    let h_inst = GetModuleHandleW(null());
    let ctrl = CreateWindowExW(
        ex_style,
        w_cls.as_ptr(),
        w_txt.as_ptr(),
        WS_CHILD | WS_VISIBLE | style,
        x,
        y,
        w,
        h,
        parent,
        id as HMENU,
        h_inst,
        null(),
    );
    if !ctrl.is_null() && !font.is_null() {
        let _ = SendMessageW(ctrl, WM_SETFONT, font as usize, 1);
    }
    ctrl
}

unsafe fn repopulate_rtsp_listbox(hwnd: HWND, cams: &[CustomCamera], select_idx: Option<usize>) {
    let h_list = GetDlgItem(hwnd, IDC_RTSP_LIST as i32);
    if h_list.is_null() {
        return;
    }
    let _ = SendMessageW(h_list, LB_RESETCONTENT_MSG, 0, 0);
    for (i, c) in cams.iter().enumerate() {
        let row = format!("#{:02}  {}   —   {}", i + 1, c.name, redact_url_preview(&c.url));
        let w = to_wide(&row);
        let _ = SendMessageW(h_list, LB_ADDSTRING_MSG, 0, w.as_ptr() as isize);
    }
    if !cams.is_empty() {
        let idx = select_idx.unwrap_or(0).min(cams.len() - 1);
        let _ = SendMessageW(h_list, LB_SETCURSEL_MSG, idx, 0);
        set_ctrl_text(hwnd, IDC_RTSP_NAME, &cams[idx].name);
        set_ctrl_text(hwnd, IDC_RTSP_URL, &cams[idx].url);
    } else {
        set_ctrl_text(hwnd, IDC_RTSP_NAME, "");
        set_ctrl_text(hwnd, IDC_RTSP_URL, "");
    }
}

/// Opens (or brings to front) the visual non-blocking Dahua P2P & RTSP Camera Configurator window.
pub fn open_p2p_rtsp_config_dialog<F>(initial: P2pRtspConfigData, on_save: F)
where
    F: Fn(P2pRtspConfigData) + Send + Sync + 'static,
{
    unsafe {
        if let Ok(guard) = dlg_store().lock() {
            if let Some(ref rt) = *guard {
                if !rt.hwnd.is_null() && IsWindow(rt.hwnd) != 0 {
                    let _ = ShowWindow(rt.hwnd, SW_SHOW);
                    let _ = ShowWindow(rt.hwnd, SW_RESTORE);
                    let _ = SetForegroundWindow(rt.hwnd);
                    return;
                }
            }
        }

        static CLASS_ONCE: OnceLock<()> = OnceLock::new();
        let h_inst = GetModuleHandleW(null());
        let cls_name = to_wide("HudVisualP2pRtspCfgWnd");
        CLASS_ONCE.get_or_init(|| {
            let wc = WNDCLASSW {
                style: 0,
                lpfnWndProc: Some(cfg_dlg_wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: h_inst,
                hIcon: LoadIconW(null_mut(), IDI_APPLICATION),
                hCursor: LoadCursorW(null_mut(), IDC_ARROW),
                hbrBackground: CreateSolidBrush(rgb(13, 21, 38)),
                lpszMenuName: null(),
                lpszClassName: cls_name.as_ptr(),
            };
            let _ = RegisterClassW(&wc);
        });

        let face = to_wide("Segoe UI");
        let font_title = CreateFontW(
            -16,
            0,
            0,
            0,
            FW_BOLD,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            0,
            0,
            CLEARTYPE_QUALITY,
            0,
            face.as_ptr(),
        );
        let font_ui = CreateFontW(
            -14,
            0,
            0,
            0,
            FW_NORMAL,
            0,
            0,
            0,
            DEFAULT_CHARSET,
            0,
            0,
            CLEARTYPE_QUALITY,
            0,
            face.as_ptr(),
        );
        let brush_bg = CreateSolidBrush(rgb(13, 21, 38));
        let brush_edit = CreateSolidBrush(rgb(22, 34, 58));

        let win_w = 720;
        let win_h = 565;
        let scr_w = GetSystemMetrics(SM_CXSCREEN).max(1024);
        let scr_h = GetSystemMetrics(SM_CYSCREEN).max(720);
        let px = ((scr_w - win_w) / 2).max(30);
        let py = ((scr_h - win_h) / 2).max(30);

        let title = to_wide("⚙ Configurar NVR Dahua P2P y Cámaras IP / RTSP (Sin editar .toml)");
        let hwnd = CreateWindowExW(
            0,
            cls_name.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_CLIPCHILDREN,
            px,
            py,
            win_w,
            win_h,
            null_mut(),
            null_mut(),
            h_inst,
            null(),
        );
        if hwnd.is_null() {
            let _ = DeleteObject(font_title);
            let _ = DeleteObject(font_ui);
            let _ = DeleteObject(brush_bg);
            let _ = DeleteObject(brush_edit);
            return;
        }

        // --- SECTION 1: DAHUA P2P / SMARTPSS NVR ---
        create_ctrl(
            hwnd,
            "STATIC",
            "1. CONEXIÓN REMOTA DAHUA P2P / SMARTPSS NVR (Opcional — deja Serial vacío si no usas P2P)",
            SS_LEFT_STYLE,
            0,
            18,
            14,
            668,
            22,
            0,
            font_title,
        );

        create_ctrl(hwnd, "STATIC", "Etiqueta NVR:", SS_LEFT_STYLE, 0, 18, 46, 95, 22, 0, font_ui);
        create_ctrl(
            hwnd,
            "EDIT",
            &initial.nvr_label,
            WS_TABSTOP | WS_BORDER_STYLE | ES_AUTOHSCROLL_STYLE,
            WS_EX_CLIENTEDGE_STYLE,
            116,
            43,
            190,
            26,
            IDC_P2P_LABEL,
            font_ui,
        );

        create_ctrl(hwnd, "STATIC", "Serial P2P:", SS_LEFT_STYLE, 0, 322, 46, 80, 22, 0, font_ui);
        create_ctrl(
            hwnd,
            "EDIT",
            &initial.nvr_serial,
            WS_TABSTOP | WS_BORDER_STYLE | ES_AUTOHSCROLL_STYLE,
            WS_EX_CLIENTEDGE_STYLE,
            404,
            43,
            280,
            26,
            IDC_P2P_SERIAL,
            font_ui,
        );

        create_ctrl(hwnd, "STATIC", "Usuario NVR:", SS_LEFT_STYLE, 0, 18, 82, 95, 22, 0, font_ui);
        create_ctrl(
            hwnd,
            "EDIT",
            &initial.nvr_user,
            WS_TABSTOP | WS_BORDER_STYLE | ES_AUTOHSCROLL_STYLE,
            WS_EX_CLIENTEDGE_STYLE,
            116,
            79,
            190,
            26,
            IDC_P2P_USER,
            font_ui,
        );

        create_ctrl(hwnd, "STATIC", "Contraseña:", SS_LEFT_STYLE, 0, 322, 82, 80, 22, 0, font_ui);
        create_ctrl(
            hwnd,
            "EDIT",
            &initial.nvr_password,
            WS_TABSTOP | WS_BORDER_STYLE | ES_AUTOHSCROLL_STYLE | ES_PASSWORD_STYLE,
            WS_EX_CLIENTEDGE_STYLE,
            404,
            79,
            182,
            26,
            IDC_P2P_PASS,
            font_ui,
        );

        create_ctrl(
            hwnd,
            "BUTTON",
            "👁 Mostrar",
            WS_TABSTOP | BS_PUSHBUTTON,
            0,
            592,
            79,
            92,
            26,
            IDC_BTN_TOGGLE_PASS,
            font_ui,
        );

        create_ctrl(
            hwnd,
            "BUTTON",
            "🗑 Limpiar Campos P2P",
            WS_TABSTOP | BS_PUSHBUTTON,
            0,
            514,
            112,
            170,
            26,
            IDC_BTN_CLEAR_P2P,
            font_ui,
        );

        // --- SECTION 2: CUSTOM IP / RTSP CAMERAS ---
        create_ctrl(
            hwnd,
            "STATIC",
            "2. CÁMARAS IP / RTSP PERSONALIZADAS (rtsp://usuario:clave@ip:554/...)",
            SS_LEFT_STYLE,
            0,
            18,
            152,
            668,
            22,
            0,
            font_title,
        );

        create_ctrl(
            hwnd,
            "LISTBOX",
            "",
            WS_TABSTOP | WS_BORDER_STYLE | WS_VSCROLL_STYLE | LBS_NOTIFY_STYLE,
            WS_EX_CLIENTEDGE_STYLE,
            18,
            178,
            666,
            170,
            IDC_RTSP_LIST,
            font_ui,
        );

        create_ctrl(hwnd, "STATIC", "Nombre Cámara:", SS_LEFT_STYLE, 0, 18, 358, 114, 22, 0, font_ui);
        create_ctrl(
            hwnd,
            "EDIT",
            "",
            WS_TABSTOP | WS_BORDER_STYLE | ES_AUTOHSCROLL_STYLE,
            WS_EX_CLIENTEDGE_STYLE,
            136,
            355,
            360,
            26,
            IDC_RTSP_NAME,
            font_ui,
        );
        create_ctrl(
            hwnd,
            "BUTTON",
            "📋 Pegar URL Portapapeles",
            WS_TABSTOP | BS_PUSHBUTTON,
            0,
            504,
            355,
            180,
            26,
            IDC_BTN_PASTE_URL,
            font_ui,
        );

        create_ctrl(hwnd, "STATIC", "URL RTSP / IP:", SS_LEFT_STYLE, 0, 18, 392, 114, 22, 0, font_ui);
        create_ctrl(
            hwnd,
            "EDIT",
            "",
            WS_TABSTOP | WS_BORDER_STYLE | ES_AUTOHSCROLL_STYLE,
            WS_EX_CLIENTEDGE_STYLE,
            136,
            389,
            548,
            26,
            IDC_RTSP_URL,
            font_ui,
        );

        create_ctrl(
            hwnd,
            "BUTTON",
            "➕ Agregar como Nueva",
            WS_TABSTOP | BS_PUSHBUTTON,
            0,
            136,
            424,
            176,
            28,
            IDC_BTN_ADD_RTSP,
            font_ui,
        );
        create_ctrl(
            hwnd,
            "BUTTON",
            "✎ Actualizar Seleccionada",
            WS_TABSTOP | BS_PUSHBUTTON,
            0,
            320,
            424,
            184,
            28,
            IDC_BTN_UPD_RTSP,
            font_ui,
        );
        create_ctrl(
            hwnd,
            "BUTTON",
            "🗑 Eliminar Seleccionada",
            WS_TABSTOP | BS_PUSHBUTTON,
            0,
            512,
            424,
            172,
            28,
            IDC_BTN_DEL_RTSP,
            font_ui,
        );

        // --- BOTTOM SAVE / CANCEL BAR ---
        create_ctrl(
            hwnd,
            "BUTTON",
            "💾 Guardar y Aplicar Todo",
            WS_TABSTOP | BS_DEFPUSHBUTTON,
            0,
            336,
            476,
            214,
            36,
            IDC_BTN_SAVE_ALL,
            font_title,
        );
        create_ctrl(
            hwnd,
            "BUTTON",
            "Cancelar",
            WS_TABSTOP | BS_PUSHBUTTON,
            0,
            560,
            476,
            124,
            36,
            IDC_BTN_CANCEL,
            font_ui,
        );

        repopulate_rtsp_listbox(hwnd, &initial.rtsp_cameras, Some(0));

        if let Ok(mut guard) = dlg_store().lock() {
            *guard = Some(DialogRuntime {
                hwnd,
                font_title,
                font_ui,
                brush_bg,
                brush_edit,
                show_pass: false,
                data: initial,
                on_save: Arc::new(on_save),
            });
        }

        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = UpdateWindow(hwnd);
        let _ = SetForegroundWindow(hwnd);
    }
}

unsafe fn destroy_dlg(hwnd: HWND) {
    if let Ok(mut guard) = dlg_store().lock() {
        if let Some(rt) = guard.take() {
            let _ = DeleteObject(rt.font_title);
            let _ = DeleteObject(rt.font_ui);
            let _ = DeleteObject(rt.brush_bg);
            let _ = DeleteObject(rt.brush_edit);
        }
    }
    let _ = DestroyWindow(hwnd);
}

unsafe extern "system" fn cfg_dlg_wnd_proc(
    hwnd: HWND,
    msg: u32,
    w_param: usize,
    l_param: isize,
) -> isize {
    match msg {
        WM_CTLCOLORSTATIC_MSG => {
            let hdc = w_param as HANDLE;
            let _ = SetTextColor(hdc, rgb(226, 232, 240));
            let _ = SetBkColor(hdc, rgb(13, 21, 38));
            if let Ok(guard) = dlg_store().lock() {
                if let Some(ref rt) = *guard {
                    return rt.brush_bg as isize;
                }
            }
            0
        }
        WM_CTLCOLOREDIT_MSG | WM_CTLCOLORLISTBOX_MSG => {
            let hdc = w_param as HANDLE;
            let _ = SetTextColor(hdc, rgb(241, 245, 249));
            let _ = SetBkColor(hdc, rgb(22, 34, 58));
            if let Ok(guard) = dlg_store().lock() {
                if let Some(ref rt) = *guard {
                    return rt.brush_edit as isize;
                }
            }
            0
        }
        WM_COMMAND => {
            let id = w_param & 0xFFFF;
            let notif = (w_param >> 16) & 0xFFFF;

            if id == IDC_RTSP_LIST && notif == LBN_SELCHANGE_CODE {
                let h_list = GetDlgItem(hwnd, IDC_RTSP_LIST as i32);
                let sel = SendMessageW(h_list, LB_GETCURSEL_MSG, 0, 0);
                if sel >= 0 {
                    if let Ok(guard) = dlg_store().lock() {
                        if let Some(ref rt) = *guard {
                            if let Some(cam) = rt.data.rtsp_cameras.get(sel as usize) {
                                set_ctrl_text(hwnd, IDC_RTSP_NAME, &cam.name);
                                set_ctrl_text(hwnd, IDC_RTSP_URL, &cam.url);
                            }
                        }
                    }
                }
                return 0;
            }

            match id {
                IDC_BTN_TOGGLE_PASS => {
                    if let Ok(mut guard) = dlg_store().lock() {
                        if let Some(ref mut rt) = *guard {
                            rt.show_pass = !rt.show_pass;
                            let h_pass = GetDlgItem(hwnd, IDC_P2P_PASS as i32);
                            if !h_pass.is_null() {
                                let ch = if rt.show_pass { 0usize } else { 0x25CFusize }; // '●'
                                let _ = SendMessageW(h_pass, EM_SETPASSWORDCHAR_MSG, ch, 0);
                                let _ = InvalidateRect(h_pass, null(), 1);
                            }
                            set_ctrl_text(
                                hwnd,
                                IDC_BTN_TOGGLE_PASS,
                                if rt.show_pass { "🙈 Ocultar" } else { "👁 Mostrar" },
                            );
                        }
                    }
                }
                IDC_BTN_CLEAR_P2P => {
                    set_ctrl_text(hwnd, IDC_P2P_LABEL, "NVR P2P");
                    set_ctrl_text(hwnd, IDC_P2P_SERIAL, "");
                    set_ctrl_text(hwnd, IDC_P2P_USER, "");
                    set_ctrl_text(hwnd, IDC_P2P_PASS, "");
                }
                IDC_BTN_PASTE_URL => {
                    if let Some(clip) = read_clipboard_text(hwnd) {
                        set_ctrl_text(hwnd, IDC_RTSP_URL, clip.trim());
                        let cur_name = read_ctrl_text(hwnd, IDC_RTSP_NAME);
                        if cur_name.is_empty() {
                            let next_n = dlg_store()
                                .lock()
                                .ok()
                                .and_then(|g| g.as_ref().map(|r| r.data.rtsp_cameras.len() + 1))
                                .unwrap_or(1);
                            set_ctrl_text(hwnd, IDC_RTSP_NAME, &format!("Cámara RTSP {}", next_n));
                        }
                    }
                }
                IDC_BTN_ADD_RTSP => {
                    let url = read_ctrl_text(hwnd, IDC_RTSP_URL);
                    if !url.contains("://") {
                        let t = to_wide("URL Inválida");
                        let m = to_wide("Ingresa un enlace válido (ej. rtsp://usuario:clave@ip:554/...).");
                        let _ = MessageBoxW(hwnd, m.as_ptr(), t.as_ptr(), MB_OK | MB_ICONWARNING);
                        return 0;
                    }
                    let mut name = read_ctrl_text(hwnd, IDC_RTSP_NAME);
                    if let Ok(mut guard) = dlg_store().lock() {
                        if let Some(ref mut rt) = *guard {
                            if name.is_empty() {
                                name = format!("Cámara {}", rt.data.rtsp_cameras.len() + 1);
                            }
                            rt.data.rtsp_cameras.push(CustomCamera { name, url });
                            let last = rt.data.rtsp_cameras.len().saturating_sub(1);
                            repopulate_rtsp_listbox(hwnd, &rt.data.rtsp_cameras, Some(last));
                        }
                    }
                }
                IDC_BTN_UPD_RTSP => {
                    let h_list = GetDlgItem(hwnd, IDC_RTSP_LIST as i32);
                    let sel = SendMessageW(h_list, LB_GETCURSEL_MSG, 0, 0);
                    let url = read_ctrl_text(hwnd, IDC_RTSP_URL);
                    if sel < 0 || !url.contains("://") {
                        return 0;
                    }
                    let mut name = read_ctrl_text(hwnd, IDC_RTSP_NAME);
                    if let Ok(mut guard) = dlg_store().lock() {
                        if let Some(ref mut rt) = *guard {
                            let idx = sel as usize;
                            if idx < rt.data.rtsp_cameras.len() {
                                if name.is_empty() {
                                    name = format!("Cámara {}", idx + 1);
                                }
                                rt.data.rtsp_cameras[idx] = CustomCamera { name, url };
                                repopulate_rtsp_listbox(hwnd, &rt.data.rtsp_cameras, Some(idx));
                            }
                        }
                    }
                }
                IDC_BTN_DEL_RTSP => {
                    let h_list = GetDlgItem(hwnd, IDC_RTSP_LIST as i32);
                    let sel = SendMessageW(h_list, LB_GETCURSEL_MSG, 0, 0);
                    if sel >= 0 {
                        if let Ok(mut guard) = dlg_store().lock() {
                            if let Some(ref mut rt) = *guard {
                                let idx = sel as usize;
                                if idx < rt.data.rtsp_cameras.len() {
                                    rt.data.rtsp_cameras.remove(idx);
                                    let next_sel = idx.saturating_sub(1);
                                    repopulate_rtsp_listbox(
                                        hwnd,
                                        &rt.data.rtsp_cameras,
                                        Some(next_sel),
                                    );
                                }
                            }
                        }
                    }
                }
                IDC_BTN_SAVE_ALL => {
                    let mut label = read_ctrl_text(hwnd, IDC_P2P_LABEL);
                    if label.is_empty() {
                        label = "NVR P2P".to_string();
                    }
                    let serial = read_ctrl_text(hwnd, IDC_P2P_SERIAL);
                    let user = read_ctrl_text(hwnd, IDC_P2P_USER);
                    let password = read_ctrl_text(hwnd, IDC_P2P_PASS);

                    // Also auto-save pending typed RTSP camera if list is empty and user typed a URL without clicking "+ Agregar"
                    let typed_url = read_ctrl_text(hwnd, IDC_RTSP_URL);
                    let typed_name = read_ctrl_text(hwnd, IDC_RTSP_NAME);

                    let cb_and_payload = if let Ok(mut guard) = dlg_store().lock() {
                        if let Some(ref mut rt) = *guard {
                            if rt.data.rtsp_cameras.is_empty() && typed_url.contains("://") {
                                rt.data.rtsp_cameras.push(CustomCamera {
                                    name: if typed_name.is_empty() {
                                        "Cámara 1".to_string()
                                    } else {
                                        typed_name
                                    },
                                    url: typed_url,
                                });
                            }
                            let payload = P2pRtspConfigData {
                                nvr_label: label,
                                nvr_serial: serial,
                                nvr_user: user,
                                nvr_password: password,
                                rtsp_cameras: rt.data.rtsp_cameras.clone(),
                            };
                            Some((Arc::clone(&rt.on_save), payload))
                        } else {
                            None
                        }
                    } else {
                        None
                    };

                    if let Some((cb, payload)) = cb_and_payload {
                        cb(payload);
                    }
                    destroy_dlg(hwnd);
                }
                IDC_BTN_CANCEL => {
                    destroy_dlg(hwnd);
                }
                _ => {}
            }
            0
        }
        WM_KEYDOWN => {
            if w_param as u32 == VK_ESCAPE {
                destroy_dlg(hwnd);
                return 0;
            }
            DefWindowProcW(hwnd, msg, w_param, l_param)
        }
        WM_CLOSE => {
            destroy_dlg(hwnd);
            0
        }
        _ => DefWindowProcW(hwnd, msg, w_param, l_param),
    }
}
