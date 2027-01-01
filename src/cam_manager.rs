use crate::config::{CameraId, ResolvedCameraEntry};
use crate::tray::SharedStatus;
use crate::win32::*;
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread;

static ACTIVE_MANAGER_HWND: AtomicUsize = AtomicUsize::new(0);
static MANAGER_DATA: OnceLock<Mutex<Option<ManagerState>>> = OnceLock::new();

const fn rgb(r: u8, g: u8, b: u8) -> u32 {
    (r as u32) | ((g as u32) << 8) | ((b as u32) << 16)
}

const WIN_W: i32 = 800;
const WIN_H: i32 = 590;

const TABLE_X0: i32 = 16;
const TABLE_X1: i32 = 576;
const TABLE_HDR_Y0: i32 = 82;
const TABLE_HDR_H: i32 = 30;
const TABLE_ROWS_Y0: i32 = TABLE_HDR_Y0 + TABLE_HDR_H;
const ROW_H: i32 = 33;
const MAX_VISIBLE_ROWS: usize = 11;
const TABLE_Y1: i32 = TABLE_ROWS_Y0 + (MAX_VISIBLE_ROWS as i32) * ROW_H;

const COL_ORD_X1: i32 = 68;
const COL_PRE_X1: i32 = 224;
const COL_CYC_X1: i32 = 356;
const COL_SRC_X1: i32 = 450;

const SIDE_X0: i32 = 590;
const SIDE_X1: i32 = 768;

#[derive(Clone, Copy, PartialEq, Eq)]
enum BtnAction {
    MoveUp,
    MoveDown,
    MoveTop,
    MoveBottom,
    TogglePreload,
    ToggleCycle,
    ClearPreloads,
    PreviewOnOled,
    RestoreInitial,
    SaveAndClose,
}

struct UiButton {
    rect: RECT,
    label: &'static str,
    action: BtnAction,
    accent: BtnStyle,
}

#[derive(Clone, Copy)]
enum BtnStyle {
    Neutral,
    Cyan,
    Emerald,
    MutedDanger,
}

struct ManagerState {
    shared: Arc<Mutex<SharedStatus>>,
    rows: Vec<ResolvedCameraEntry>,
    initial_rows: Vec<ResolvedCameraEntry>,
    selected: usize,
    scroll: usize,
    has_edits: bool,
    active_cam: Option<CameraId>,
    status_flash: Option<String>,
}

fn manager_store() -> &'static Mutex<Option<ManagerState>> {
    MANAGER_DATA.get_or_init(|| Mutex::new(None))
}

/// Opens (or brings to foreground if already open) the non-blocking Win32 Camera Order & Preload Manager.
pub fn open_camera_manager(shared: Arc<Mutex<SharedStatus>>) {
    let existing = ACTIVE_MANAGER_HWND.load(Ordering::SeqCst);
    if existing != 0 {
        let hwnd = existing as HWND;
        unsafe {
            if IsWindow(hwnd) != 0 {
                let _ = ShowWindow(hwnd, SW_RESTORE);
                let _ = SetForegroundWindow(hwnd);
                return;
            }
        }
        ACTIVE_MANAGER_HWND.store(0, Ordering::SeqCst);
    }

    thread::spawn(move || unsafe {
        run_manager_thread(shared);
    });
}

fn build_buttons() -> [UiButton; 10] {
    [
        UiButton {
            rect: RECT { left: SIDE_X0, top: 82, right: SIDE_X1, bottom: 116 },
            label: "▲  Subir Posición (Alt+↑)",
            action: BtnAction::MoveUp,
            accent: BtnStyle::Neutral,
        },
        UiButton {
            rect: RECT { left: SIDE_X0, top: 122, right: SIDE_X1, bottom: 156 },
            label: "▼  Bajar Posición (Alt+↓)",
            action: BtnAction::MoveDown,
            accent: BtnStyle::Neutral,
        },
        UiButton {
            rect: RECT { left: SIDE_X0, top: 162, right: SIDE_X1, bottom: 196 },
            label: "⇈  Mover al #01",
            action: BtnAction::MoveTop,
            accent: BtnStyle::Neutral,
        },
        UiButton {
            rect: RECT { left: SIDE_X0, top: 202, right: SIDE_X1, bottom: 236 },
            label: "⇊  Mover al Final",
            action: BtnAction::MoveBottom,
            accent: BtnStyle::Neutral,
        },
        UiButton {
            rect: RECT { left: SIDE_X0, top: 252, right: SIDE_X1, bottom: 286 },
            label: "⚡ Preconectar Sub-Stream (Esp)",
            action: BtnAction::TogglePreload,
            accent: BtnStyle::Emerald,
        },
        UiButton {
            rect: RECT { left: SIDE_X0, top: 292, right: SIDE_X1, bottom: 326 },
            label: "⟳ Incluir en Ctrl+Alt+◄/► (R)",
            action: BtnAction::ToggleCycle,
            accent: BtnStyle::Neutral,
        },
        UiButton {
            rect: RECT { left: SIDE_X0, top: 332, right: SIDE_X1, bottom: 366 },
            label: "✕  Quitar Todas las Precargas",
            action: BtnAction::ClearPreloads,
            accent: BtnStyle::MutedDanger,
        },
        UiButton {
            rect: RECT { left: SIDE_X0, top: 432, right: SIDE_X1, bottom: 475 },
            label: "👁  Ver en OLED Ahora (Enter)",
            action: BtnAction::PreviewOnOled,
            accent: BtnStyle::Cyan,
        },
        UiButton {
            rect: RECT { left: 454, top: 494, right: 592, bottom: 534 },
            label: "↺ Deshacer Cambios",
            action: BtnAction::RestoreInitial,
            accent: BtnStyle::Neutral,
        },
        UiButton {
            rect: RECT { left: 602, top: 494, right: SIDE_X1, bottom: 534 },
            label: "✓ Guardado — Cerrar",
            action: BtnAction::SaveAndClose,
            accent: BtnStyle::Emerald,
        },
    ]
}

unsafe fn run_manager_thread(shared: Arc<Mutex<SharedStatus>>) {
    let (rows, active_cam) = match shared.lock() {
        Ok(st) => {
            let list = st.config.resolve_cameras(&st.cameras, true);
            let act = st.config.active_camera_id();
            (list, act)
        }
        Err(_) => return,
    };

    let initial_sel = active_cam
        .as_ref()
        .and_then(|act| rows.iter().position(|r| &r.id == act))
        .unwrap_or(0);
    let initial_scroll = if initial_sel >= MAX_VISIBLE_ROWS {
        initial_sel + 1 - MAX_VISIBLE_ROWS
    } else {
        0
    };

    if let Ok(mut guard) = manager_store().lock() {
        *guard = Some(ManagerState {
            shared,
            initial_rows: rows.clone(),
            rows,
            selected: initial_sel,
            scroll: initial_scroll,
            has_edits: false,
            active_cam,
            status_flash: None,
        });
    }

    let h_inst = GetModuleHandleW(null());
    let cls_name = to_wide("ThermalrightOledCamOrderWnd");
    let icon = LoadIconW(null_mut(), IDI_APPLICATION);
    let cursor = LoadCursorW(null_mut(), IDC_ARROW);

    let wc = WNDCLASSW {
        style: 0,
        lpfnWndProc: Some(cam_mgr_wnd_proc),
        cbClsExtra: 0,
        cbWndExtra: 0,
        hInstance: h_inst,
        hIcon: icon,
        hCursor: cursor,
        hbrBackground: null_mut(),
        lpszMenuName: null(),
        lpszClassName: cls_name.as_ptr(),
    };
    let _ = RegisterClassW(&wc);

    let scr_w = GetSystemMetrics(SM_CXSCREEN).max(800);
    let scr_h = GetSystemMetrics(SM_CYSCREEN).max(600);
    let pos_x = ((scr_w - WIN_W) / 2).max(20);
    let pos_y = ((scr_h - WIN_H) / 2).max(20);

    let title = to_wide("Orden de Cámaras (Ctrl+Alt+Flechas) y Precarga Sub-Stream — Thermalright OLED");
    let style = WS_OVERLAPPED | WS_CAPTION | WS_SYSMENU | WS_MINIMIZEBOX | WS_CLIPCHILDREN | WS_VISIBLE;

    let hwnd = CreateWindowExW(
        0,
        cls_name.as_ptr(),
        title.as_ptr(),
        style,
        pos_x,
        pos_y,
        WIN_W,
        WIN_H,
        null_mut(),
        null_mut(),
        h_inst,
        null(),
    );
    if hwnd.is_null() {
        return;
    }

    ACTIVE_MANAGER_HWND.store(hwnd as usize, Ordering::SeqCst);
    let _ = ShowWindow(hwnd, SW_SHOW);
    let _ = UpdateWindow(hwnd);
    let _ = SetForegroundWindow(hwnd);
    let _ = SetFocus(hwnd);

    let mut msg: MSG = std::mem::zeroed();
    while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
        let _ = TranslateMessage(&msg);
        let _ = DispatchMessageW(&msg);
    }

    ACTIVE_MANAGER_HWND.store(0, Ordering::SeqCst);
    if let Ok(mut guard) = manager_store().lock() {
        *guard = None;
    }
}

fn ensure_visible(st: &mut ManagerState) {
    if st.rows.is_empty() {
        st.selected = 0;
        st.scroll = 0;
        return;
    }
    if st.selected >= st.rows.len() {
        st.selected = st.rows.len() - 1;
    }
    if st.selected < st.scroll {
        st.scroll = st.selected;
    } else if st.selected >= st.scroll + MAX_VISIBLE_ROWS {
        st.scroll = st.selected + 1 - MAX_VISIBLE_ROWS;
    }
    let max_scroll = st.rows.len().saturating_sub(MAX_VISIBLE_ROWS);
    if st.scroll > max_scroll {
        st.scroll = max_scroll;
    }
}

fn persist_state_to_config(st: &mut ManagerState, activate_selected: bool) {
    if let Ok(mut shared) = st.shared.lock() {
        shared.config.camera_order = st.rows.iter().map(|r| r.key.clone()).collect();
        shared.config.preloaded_cameras = st
            .rows
            .iter()
            .filter(|r| r.preloaded)
            .map(|r| r.key.clone())
            .collect();
        shared.config.disabled_cameras = st
            .rows
            .iter()
            .filter(|r| !r.in_cycle)
            .map(|r| r.key.clone())
            .collect();

        if activate_selected {
            if let Some(sel_row) = st.rows.get(st.selected) {
                let keep_hud = !matches!(shared.config.mode.as_str(), "camera" | "rtsp" | "video");
                match sel_row.id {
                    CameraId::P2pChannel(ch) => {
                        shared.config.camera_channel = ch;
                        shared.config.mode = if keep_hud { "camera_hud" } else { "camera" }.to_string();
                    }
                    CameraId::CustomRtsp(idx) => {
                        shared.config.active_rtsp_camera = idx;
                        shared.config.mode = if keep_hud { "rtsp_hud" } else { "rtsp" }.to_string();
                    }
                }
                st.active_cam = Some(sel_row.id.clone());
                st.status_flash = Some(format!(
                    "✓ Guardado en disco y mostrando ahora en OLED: {}",
                    sel_row.name
                ));
            }
        } else {
            st.status_flash = Some(
                "✓ Orden y precarga guardados automáticamente en config.toml (persiste al reiniciar)."
                    .to_string(),
            );
        }

        shared.config.save();
    }
    crate::notify_immediate_camera_switch();
}

unsafe fn attempt_close_window(hwnd: HWND) {
    if let Ok(mut guard) = manager_store().lock() {
        if let Some(st) = guard.as_mut() {
            persist_state_to_config(st, false);
        }
    }
    let _ = DestroyWindow(hwnd);
}

unsafe fn execute_action(hwnd: HWND, action: BtnAction) {
    if action == BtnAction::SaveAndClose {
        attempt_close_window(hwnd);
        return;
    }

    if let Ok(mut guard) = manager_store().lock() {
        if let Some(st) = guard.as_mut() {
            if action == BtnAction::RestoreInitial {
                st.rows = st.initial_rows.clone();
                st.has_edits = false;
                ensure_visible(st);
                persist_state_to_config(st, false);
                st.status_flash =
                    Some("↺ Se restauró y guardó el orden anterior.".to_string());
                drop(guard);
                let _ = InvalidateRect(hwnd, null(), 0);
                return;
            }

            let len = st.rows.len();
            if len == 0 {
                return;
            }
            let mut changed = false;
            match action {
                BtnAction::MoveUp if st.selected > 0 => {
                    st.rows.swap(st.selected, st.selected - 1);
                    st.selected -= 1;
                    changed = true;
                }
                BtnAction::MoveDown if st.selected + 1 < len => {
                    st.rows.swap(st.selected, st.selected + 1);
                    st.selected += 1;
                    changed = true;
                }
                BtnAction::MoveTop if st.selected > 0 => {
                    let item = st.rows.remove(st.selected);
                    st.rows.insert(0, item);
                    st.selected = 0;
                    changed = true;
                }
                BtnAction::MoveBottom if st.selected + 1 < len => {
                    let item = st.rows.remove(st.selected);
                    st.rows.push(item);
                    st.selected = len - 1;
                    changed = true;
                }
                BtnAction::TogglePreload => {
                    if let Some(r) = st.rows.get_mut(st.selected) {
                        r.preloaded = !r.preloaded;
                        changed = true;
                    }
                }
                BtnAction::ToggleCycle => {
                    if let Some(r) = st.rows.get_mut(st.selected) {
                        r.in_cycle = !r.in_cycle;
                        changed = true;
                    }
                }
                BtnAction::ClearPreloads => {
                    for r in &mut st.rows {
                        if r.preloaded {
                            r.preloaded = false;
                            changed = true;
                        }
                    }
                }
                BtnAction::PreviewOnOled => {
                    persist_state_to_config(st, true);
                }
                _ => {}
            }
            ensure_visible(st);
            if changed {
                st.has_edits = true;
                // Auto-save immediately to disk so camera order & preload survive restarts without extra clicks!
                persist_state_to_config(st, false);
            }
        }
    }
    let _ = InvalidateRect(hwnd, null(), 0);
}

fn pt_in_rect(x: i32, y: i32, r: &RECT) -> bool {
    x >= r.left && x < r.right && y >= r.top && y < r.bottom
}

unsafe extern "system" fn cam_mgr_wnd_proc(
    hwnd: HWND,
    msg: u32,
    w_param: usize,
    l_param: isize,
) -> isize {
    match msg {
        WM_ERASEBKGND => 1,
        WM_SETCURSOR => {
            let mut pt = POINT::default();
            let _ = GetCursorPos(&mut pt);
            // Check client coordinates roughly for pointer hand feedback
            let cursor = LoadCursorW(null_mut(), IDC_ARROW);
            let _ = SetCursor(cursor);
            1
        }
        WM_MOUSEWHEEL => {
            let delta = ((w_param >> 16) as i16) as i32;
            if let Ok(mut guard) = manager_store().lock() {
                if let Some(st) = guard.as_mut() {
                    let max_scroll = st.rows.len().saturating_sub(MAX_VISIBLE_ROWS);
                    if delta < 0 && st.scroll < max_scroll {
                        st.scroll = (st.scroll + 1).min(max_scroll);
                    } else if delta > 0 && st.scroll > 0 {
                        st.scroll = st.scroll.saturating_sub(1);
                    }
                }
            }
            let _ = InvalidateRect(hwnd, null(), 0);
            0
        }
        WM_LBUTTONDOWN => {
            let x = (l_param & 0xFFFF) as i16 as i32;
            let y = ((l_param >> 16) & 0xFFFF) as i16 as i32;

            for btn in build_buttons() {
                if pt_in_rect(x, y, &btn.rect) {
                    execute_action(hwnd, btn.action);
                    return 0;
                }
            }

            if x >= TABLE_X0 && x < TABLE_X1 && y >= TABLE_ROWS_Y0 && y < TABLE_Y1 {
                let rel_row = ((y - TABLE_ROWS_Y0) / ROW_H) as usize;
                if let Ok(mut guard) = manager_store().lock() {
                    if let Some(st) = guard.as_mut() {
                        let idx = st.scroll + rel_row;
                        if idx < st.rows.len() {
                            st.selected = idx;
                            let mut changed = false;
                            if x >= COL_ORD_X1 && x < COL_PRE_X1 {
                                st.rows[idx].preloaded = !st.rows[idx].preloaded;
                                changed = true;
                            } else if x >= COL_PRE_X1 && x < COL_CYC_X1 {
                                st.rows[idx].in_cycle = !st.rows[idx].in_cycle;
                                changed = true;
                            }
                            if changed {
                                st.has_edits = true;
                                persist_state_to_config(st, false);
                            }
                        }
                    }
                }
                let _ = InvalidateRect(hwnd, null(), 0);
            }
            0
        }
        WM_LBUTTONDBLCLK => {
            let x = (l_param & 0xFFFF) as i16 as i32;
            let y = ((l_param >> 16) & 0xFFFF) as i16 as i32;
            if x >= COL_CYC_X1 && x < TABLE_X1 && y >= TABLE_ROWS_Y0 && y < TABLE_Y1 {
                let rel_row = ((y - TABLE_ROWS_Y0) / ROW_H) as usize;
                let mut valid = false;
                if let Ok(mut guard) = manager_store().lock() {
                    if let Some(st) = guard.as_mut() {
                        let idx = st.scroll + rel_row;
                        if idx < st.rows.len() {
                            st.selected = idx;
                            valid = true;
                        }
                    }
                }
                if valid {
                    execute_action(hwnd, BtnAction::PreviewOnOled);
                }
            }
            0
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let vk = w_param as u32;
            let alt_down = (GetKeyState(VK_MENU) as u16 & 0x8000) != 0;
            let ctrl_down = (GetKeyState(VK_CONTROL) as u16 & 0x8000) != 0;

            if vk == VK_ESCAPE {
                attempt_close_window(hwnd);
                return 0;
            }
            if ctrl_down && vk == b'S' as u32 {
                execute_action(hwnd, BtnAction::SaveAndClose);
                return 0;
            }
            if alt_down && vk == VK_UP {
                execute_action(hwnd, BtnAction::MoveUp);
                return 0;
            }
            if alt_down && vk == VK_DOWN {
                execute_action(hwnd, BtnAction::MoveDown);
                return 0;
            }

            match vk {
                VK_UP => {
                    if let Ok(mut guard) = manager_store().lock() {
                        if let Some(st) = guard.as_mut() {
                            if st.selected > 0 {
                                st.selected -= 1;
                                ensure_visible(st);
                            }
                        }
                    }
                    let _ = InvalidateRect(hwnd, null(), 0);
                }
                VK_DOWN => {
                    if let Ok(mut guard) = manager_store().lock() {
                        if let Some(st) = guard.as_mut() {
                            if st.selected + 1 < st.rows.len() {
                                st.selected += 1;
                                ensure_visible(st);
                            }
                        }
                    }
                    let _ = InvalidateRect(hwnd, null(), 0);
                }
                VK_HOME => {
                    if let Ok(mut guard) = manager_store().lock() {
                        if let Some(st) = guard.as_mut() {
                            st.selected = 0;
                            ensure_visible(st);
                        }
                    }
                    let _ = InvalidateRect(hwnd, null(), 0);
                }
                VK_END => {
                    if let Ok(mut guard) = manager_store().lock() {
                        if let Some(st) = guard.as_mut() {
                            st.selected = st.rows.len().saturating_sub(1);
                            ensure_visible(st);
                        }
                    }
                    let _ = InvalidateRect(hwnd, null(), 0);
                }
                VK_SPACE => execute_action(hwnd, BtnAction::TogglePreload),
                VK_RETURN => execute_action(hwnd, BtnAction::PreviewOnOled),
                k if k == b'R' as u32 => execute_action(hwnd, BtnAction::ToggleCycle),
                _ => {}
            }
            0
        }
        WM_PAINT => {
            paint_manager_window(hwnd);
            0
        }
        WM_CLOSE => {
            attempt_close_window(hwnd);
            0
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            0
        }
        _ => DefWindowProcW(hwnd, msg, w_param, l_param),
    }
}

unsafe fn make_font(height: i32, weight: i32) -> HANDLE {
    let face = to_wide("Segoe UI");
    CreateFontW(
        -height,
        0,
        0,
        0,
        weight,
        0,
        0,
        0,
        DEFAULT_CHARSET,
        0,
        0,
        CLEARTYPE_QUALITY,
        0,
        face.as_ptr(),
    )
}

unsafe fn fill_solid(hdc: HANDLE, r: &RECT, color: u32) {
    let br = CreateSolidBrush(color);
    let _ = FillRect(hdc, r, br);
    let _ = DeleteObject(br);
}

unsafe fn fill_framed_box(hdc: HANDLE, r: &RECT, fill_col: u32, border_col: u32) {
    let br_fill = CreateSolidBrush(fill_col);
    let _ = FillRect(hdc, r, br_fill);
    let _ = DeleteObject(br_fill);
    let br_border = CreateSolidBrush(border_col);
    let _ = FrameRect(hdc, r, br_border);
    let _ = DeleteObject(br_border);
}

unsafe fn draw_txt(hdc: HANDLE, text: &str, mut r: RECT, color: u32, flags: u32) {
    let wide = to_wide(text);
    let _ = SetTextColor(hdc, color);
    let len = wide.len().saturating_sub(1) as i32;
    let _ = DrawTextW(hdc, wide.as_ptr(), len, &mut r, flags | DT_NOPREFIX);
}

unsafe fn paint_manager_window(hwnd: HWND) {
    let mut ps: PAINTSTRUCT = std::mem::zeroed();
    let hdc_screen = BeginPaint(hwnd, &mut ps);
    if hdc_screen.is_null() {
        return;
    }

    let mut rc_client = RECT::default();
    let _ = GetClientRect(hwnd, &mut rc_client);
    let cw = (rc_client.right - rc_client.left).max(1);
    let ch = (rc_client.bottom - rc_client.top).max(1);

    let hdc = CreateCompatibleDC(hdc_screen);
    let hbm = CreateCompatibleBitmap(hdc_screen, cw, ch);
    let old_bm = SelectObject(hdc, hbm);
    let _ = SetBkMode(hdc, TRANSPARENT);

    // Background slate
    fill_solid(hdc, &rc_client, rgb(11, 17, 32));

    let f_title = make_font(17, FW_BOLD);
    let f_sub = make_font(12, FW_NORMAL);
    let f_hdr = make_font(11, FW_BOLD);
    let f_row = make_font(13, FW_NORMAL);
    let f_row_b = make_font(13, FW_SEMIBOLD);
    let f_badge = make_font(12, FW_SEMIBOLD);

    // Top Header Banner
    let hdr_box = RECT { left: 16, top: 12, right: SIDE_X1, bottom: 72 };
    fill_framed_box(hdc, &hdr_box, rgb(17, 28, 51), rgb(30, 58, 95));

    let old_f = SelectObject(hdc, f_title);
    draw_txt(
        hdc,
        "Orden Personalizado de Cámaras (Ctrl+Alt+◄/►) y Precarga Sub-Stream",
        RECT { left: 28, top: 18, right: SIDE_X1 - 12, bottom: 42 },
        rgb(241, 245, 249),
        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
    );
    let _ = SelectObject(hdc, f_sub);
    draw_txt(
        hdc,
        "Elige tu secuencia exacta de cámaras y marca solo las que quieras mantener preconectadas en Sub-Stream en RAM (< 50 ms).",
        RECT { left: 28, top: 43, right: SIDE_X1 - 12, bottom: 66 },
        rgb(148, 163, 184),
        DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
    );

    // Snapshot state
    let snapshot = manager_store().lock().ok().and_then(|g| {
        g.as_ref().map(|s| {
            (
                s.rows.clone(),
                s.selected,
                s.scroll,
                s.has_edits,
                s.active_cam.clone(),
                s.status_flash.clone(),
            )
        })
    });

    if let Some((rows, selected, scroll, has_edits, active_cam, status_flash)) = snapshot {
        // Table outer container
        let tbl_box = RECT { left: TABLE_X0, top: TABLE_HDR_Y0, right: TABLE_X1, bottom: TABLE_Y1 + 2 };
        fill_framed_box(hdc, &tbl_box, rgb(15, 23, 42), rgb(38, 58, 89));

        // Table Header Row
        let th_rect = RECT {
            left: TABLE_X0 + 1,
            top: TABLE_HDR_Y0 + 1,
            right: TABLE_X1 - 1,
            bottom: TABLE_ROWS_Y0,
        };
        fill_solid(hdc, &th_rect, rgb(23, 37, 66));

        let _ = SelectObject(hdc, f_hdr);
        let hdr_col = rgb(125, 211, 252);
        draw_txt(
            hdc,
            "ORDEN",
            RECT { left: TABLE_X0 + 6, top: TABLE_HDR_Y0, right: COL_ORD_X1, bottom: TABLE_ROWS_Y0 },
            hdr_col,
            DT_CENTER | DT_VCENTER | DT_SINGLELINE,
        );
        draw_txt(
            hdc,
            "PRECARGA SUB-STREAM",
            RECT { left: COL_ORD_X1 + 4, top: TABLE_HDR_Y0, right: COL_PRE_X1, bottom: TABLE_ROWS_Y0 },
            hdr_col,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
        draw_txt(
            hdc,
            "GIRO CTRL+ALT",
            RECT { left: COL_PRE_X1 + 4, top: TABLE_HDR_Y0, right: COL_CYC_X1, bottom: TABLE_ROWS_Y0 },
            hdr_col,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
        draw_txt(
            hdc,
            "ORIGEN",
            RECT { left: COL_CYC_X1 + 4, top: TABLE_HDR_Y0, right: COL_SRC_X1, bottom: TABLE_ROWS_Y0 },
            hdr_col,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
        draw_txt(
            hdc,
            "NOMBRE DE CÁMARA (Doble clic = Ver ahora)",
            RECT { left: COL_SRC_X1 + 4, top: TABLE_HDR_Y0, right: TABLE_X1 - 8, bottom: TABLE_ROWS_Y0 },
            hdr_col,
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
        );

        if rows.is_empty() {
            let _ = SelectObject(hdc, f_row);
            draw_txt(
                hdc,
                "No hay cámaras detectadas aún. Configura tu NVR P2P o agrega un enlace rtsp:// desde el portapapeles.",
                RECT { left: TABLE_X0 + 16, top: TABLE_ROWS_Y0 + 40, right: TABLE_X1 - 16, bottom: TABLE_ROWS_Y0 + 90 },
                rgb(148, 163, 184),
                DT_CENTER | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
            );
        } else {
            for vis_i in 0..MAX_VISIBLE_ROWS {
                let idx = scroll + vis_i;
                if idx >= rows.len() {
                    break;
                }
                let row = &rows[idx];
                let y0 = TABLE_ROWS_Y0 + (vis_i as i32) * ROW_H;
                let y1 = y0 + ROW_H;
                let is_sel = idx == selected;
                let is_live = active_cam.as_ref() == Some(&row.id);

                let row_bg = if is_sel {
                    rgb(22, 51, 84)
                } else if idx % 2 == 0 {
                    rgb(15, 23, 42)
                } else {
                    rgb(19, 30, 54)
                };
                let r_full = RECT { left: TABLE_X0 + 1, top: y0, right: TABLE_X1 - 1, bottom: y1 };
                fill_solid(hdc, &r_full, row_bg);

                if is_sel {
                    let accent = RECT { left: TABLE_X0 + 1, top: y0, right: TABLE_X0 + 5, bottom: y1 };
                    fill_solid(hdc, &accent, rgb(6, 182, 212));
                }

                // Column 1: #01, #02...
                let _ = SelectObject(hdc, f_row_b);
                let ord_col = if row.in_cycle {
                    rgb(226, 232, 240)
                } else {
                    rgb(100, 116, 139)
                };
                draw_txt(
                    hdc,
                    &format!("#{:02}", idx + 1),
                    RECT { left: TABLE_X0 + 6, top: y0, right: COL_ORD_X1, bottom: y1 },
                    ord_col,
                    DT_CENTER | DT_VCENTER | DT_SINGLELINE,
                );

                // Column 2: Preload Sub-Stream checkbox pill
                let pre_pill = RECT {
                    left: COL_ORD_X1 + 4,
                    top: y0 + 5,
                    right: COL_PRE_X1 - 8,
                    bottom: y1 - 5,
                };
                let _ = SelectObject(hdc, f_badge);
                if row.preloaded {
                    fill_framed_box(hdc, &pre_pill, rgb(6, 78, 59), rgb(16, 185, 129));
                    draw_txt(
                        hdc,
                        " [✓] Preconectada",
                        pre_pill,
                        rgb(167, 243, 208),
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                    );
                } else {
                    fill_framed_box(hdc, &pre_pill, rgb(24, 35, 56), rgb(51, 65, 85));
                    draw_txt(
                        hdc,
                        " [  ] Bajo demanda",
                        pre_pill,
                        rgb(148, 163, 184),
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                    );
                }

                // Column 3: Ctrl+Alt+Arrow cycle checkbox pill
                let cyc_pill = RECT {
                    left: COL_PRE_X1 + 4,
                    top: y0 + 5,
                    right: COL_CYC_X1 - 8,
                    bottom: y1 - 5,
                };
                if row.in_cycle {
                    fill_framed_box(hdc, &cyc_pill, rgb(8, 51, 68), rgb(6, 182, 212));
                    draw_txt(
                        hdc,
                        " [✓] En rotación",
                        cyc_pill,
                        rgb(165, 243, 252),
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                    );
                } else {
                    fill_framed_box(hdc, &cyc_pill, rgb(24, 35, 56), rgb(51, 65, 85));
                    draw_txt(
                        hdc,
                        " [  ] Omitida",
                        cyc_pill,
                        rgb(100, 116, 139),
                        DT_LEFT | DT_VCENTER | DT_SINGLELINE,
                    );
                }

                // Column 4: Source tag (NVR CH01 / RTSP #1)
                let _ = SelectObject(hdc, f_sub);
                draw_txt(
                    hdc,
                    &row.source_tag,
                    RECT { left: COL_CYC_X1 + 4, top: y0, right: COL_SRC_X1 - 4, bottom: y1 },
                    rgb(148, 163, 184),
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                );

                // Column 5: Camera Name (+ EN VIVO tag if currently displayed on OLED)
                let _ = SelectObject(hdc, if is_live || is_sel { f_row_b } else { f_row });
                let nm_label = if is_live {
                    format!("● {} [EN OLED]", row.name)
                } else {
                    row.name.clone()
                };
                let nm_col = if is_live {
                    rgb(56, 189, 248)
                } else if row.in_cycle {
                    rgb(241, 245, 249)
                } else {
                    rgb(120, 134, 155)
                };
                draw_txt(
                    hdc,
                    &nm_label,
                    RECT { left: COL_SRC_X1 + 4, top: y0, right: TABLE_X1 - 10, bottom: y1 },
                    nm_col,
                    DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
                );
            }

            // Subtle scroll indicator if > 11 cameras
            if rows.len() > MAX_VISIBLE_ROWS {
                let _ = SelectObject(hdc, f_sub);
                draw_txt(
                    hdc,
                    &format!(
                        "Mostrando {}-{} de {} (Rueda del ratón para desplazar)",
                        scroll + 1,
                        (scroll + MAX_VISIBLE_ROWS).min(rows.len()),
                        rows.len()
                    ),
                    RECT { left: TABLE_X0, top: TABLE_Y1 + 4, right: TABLE_X1, bottom: TABLE_Y1 + 20 },
                    rgb(125, 211, 252),
                    DT_RIGHT | DT_VCENTER | DT_SINGLELINE,
                );
            }
        }

        // Right-side helper tip card between buttons
        let tip_box = RECT { left: SIDE_X0, top: 374, right: SIDE_X1, bottom: 424 };
        fill_framed_box(hdc, &tip_box, rgb(15, 25, 45), rgb(30, 58, 95));
        let _ = SelectObject(hdc, f_sub);
        draw_txt(
            hdc,
            "Atajos: ↑/↓ elegir  |  Espacio = Precarga",
            RECT { left: SIDE_X0 + 8, top: 378, right: SIDE_X1 - 6, bottom: 399 },
            rgb(148, 163, 184),
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );
        draw_txt(
            hdc,
            "Alt+↑/↓ mover  |  Ctrl+S guardar",
            RECT { left: SIDE_X0 + 8, top: 399, right: SIDE_X1 - 6, bottom: 420 },
            rgb(148, 163, 184),
            DT_LEFT | DT_VCENTER | DT_SINGLELINE,
        );

        // Action & Footer Buttons
        let _ = SelectObject(hdc, f_row_b);
        for btn in build_buttons() {
            let (bg, border, fg) = match btn.accent {
                BtnStyle::Neutral => (rgb(24, 37, 62), rgb(56, 78, 112), rgb(226, 232, 240)),
                BtnStyle::Cyan => (rgb(11, 74, 110), rgb(14, 165, 233), rgb(224, 242, 254)),
                BtnStyle::Emerald => {
                    if btn.action == BtnAction::SaveAndClose && has_edits {
                        (rgb(5, 122, 85), rgb(52, 211, 153), rgb(236, 253, 245))
                    } else {
                        (rgb(6, 78, 59), rgb(16, 185, 129), rgb(209, 250, 229))
                    }
                }
                BtnStyle::MutedDanger => (rgb(45, 26, 38), rgb(127, 49, 71), rgb(253, 164, 175)),
            };
            fill_framed_box(hdc, &btn.rect, bg, border);
            draw_txt(
                hdc,
                btn.label,
                btn.rect,
                fg,
                DT_CENTER | DT_VCENTER | DT_SINGLELINE,
            );
        }

        // Footer summary metrics
        let preload_cnt = rows.iter().filter(|r| r.preloaded).count();
        let cycle_cnt = rows.iter().filter(|r| r.in_cycle).count();

        let _ = SelectObject(hdc, f_row_b);
        let summary_top = format!(
            "Rotación Ctrl+Alt+◄/►: {} cámaras  |  Precarga Sub-Stream: {} cámaras",
            cycle_cnt, preload_cnt
        );
        draw_txt(
            hdc,
            &summary_top,
            RECT { left: 16, top: 492, right: 446, bottom: 514 },
            if preload_cnt > 0 { rgb(110, 231, 183) } else { rgb(226, 232, 240) },
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
        );

        let _ = SelectObject(hdc, f_sub);
        let sub_line = if let Some(flash) = status_flash {
            flash
        } else if preload_cnt == 0 {
            "Auto-guardado en config.toml • 0 en RAM (~1.1s nativo al cambiar, 0 KB/s extra)".to_string()
        } else {
            format!(
                "Auto-guardado en config.toml • {} en RAM (< 20 ms cambio instantáneo)",
                preload_cnt
            )
        };
        draw_txt(
            hdc,
            &sub_line,
            RECT { left: 16, top: 514, right: 446, bottom: 536 },
            rgb(148, 163, 184),
            DT_LEFT | DT_VCENTER | DT_SINGLELINE | DT_END_ELLIPSIS,
        );
    }

    let _ = SelectObject(hdc, old_f);
    let _ = DeleteObject(f_title);
    let _ = DeleteObject(f_sub);
    let _ = DeleteObject(f_hdr);
    let _ = DeleteObject(f_row);
    let _ = DeleteObject(f_row_b);
    let _ = DeleteObject(f_badge);

    let _ = BitBlt(hdc_screen, 0, 0, cw, ch, hdc, 0, 0, SRCCOPY);
    let _ = SelectObject(hdc, old_bm);
    let _ = DeleteObject(hbm);
    let _ = DeleteDC(hdc);
    let _ = EndPaint(hwnd, &ps);
}
