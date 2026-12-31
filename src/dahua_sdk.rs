#![allow(non_snake_case)]

use crate::config::AspectMode;
use crate::win32::*;
use std::ffi::{c_void, CString};
use std::path::Path;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{Receiver, SyncSender};
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

const SMARTPSS_DIR: &str = "C:\\Program Files\\Smart Professional Surveillance System\\SmartPSS";

#[repr(C)]
struct FrameInfo {
    width: i32,
    height: i32,
    stamp: i32,
    frame_type: i32, // 3 == T_IYUV/I420 planar 4:2:0 (Y, Cb/U, Cr/V)
    frame_rate: i32,
    frame_num: u32,
}

type RealDataCb = unsafe extern "system" fn(
    lRealHandle: i64,
    dwDataType: u32,
    pBuffer: *const u8,
    dwBufSize: u32,
    param: isize,
    dwUser: usize,
);

type DecCb = unsafe extern "system" fn(
    nPort: i32,
    pBuf: *const u8,
    nSize: i32,
    pFrameInfo: *const FrameInfo,
    pUser: usize,
    nReserved2: i32,
);

struct DahuaFns {
    client_init: unsafe extern "system" fn(*const c_void, usize) -> BOOL,
    client_set_connect_time: Option<unsafe extern "system" fn(i32, i32)>,
    client_login_ex2: unsafe extern "system" fn(
        *const u8,
        u16,
        *const u8,
        *const u8,
        i32,
        *const c_void,
        *mut u8,
        *mut i32,
    ) -> i64,
    client_logout: unsafe extern "system" fn(i64) -> BOOL,
    client_realplay_ex: unsafe extern "system" fn(i64, i32, HWND, i32) -> i64,
    client_set_realdata_cb_ex2: unsafe extern "system" fn(i64, Option<RealDataCb>, usize, u32) -> BOOL,
    client_stop_realplay_ex: unsafe extern "system" fn(i64) -> BOOL,

    play_get_free_port: unsafe extern "system" fn(*mut i32) -> BOOL,
    play_release_port: unsafe extern "system" fn(i32) -> BOOL,
    play_set_stream_open_mode: unsafe extern "system" fn(i32, u32) -> BOOL,
    play_open_stream: unsafe extern "system" fn(i32, *const u8, u32, u32) -> BOOL,
    play_set_dec_cb_stream: Option<unsafe extern "system" fn(i32, u32) -> BOOL>,
    play_set_dec_cb_ex: unsafe extern "system" fn(i32, Option<DecCb>, usize) -> BOOL,
    play_play: unsafe extern "system" fn(i32, HWND) -> BOOL,
    play_input_data: unsafe extern "system" fn(i32, *const u8, u32) -> BOOL,
    play_stop: unsafe extern "system" fn(i32) -> BOOL,
    play_close_stream: unsafe extern "system" fn(i32) -> BOOL,
}

unsafe impl Send for DahuaFns {}
unsafe impl Sync for DahuaFns {}

fn dahua_fns() -> Result<&'static DahuaFns, String> {
    static SDK: OnceLock<Result<DahuaFns, String>> = OnceLock::new();
    SDK.get_or_init(|| unsafe {
        let dir_path = Path::new(SMARTPSS_DIR);
        if !dir_path.exists() {
            return Err("No se encontró SmartPSS instalado para cargar dhnetsdk.dll".to_string());
        }

        let wide_dir = to_wide(SMARTPSS_DIR);
        let _ = SetDllDirectoryW(wide_dir.as_ptr());

        let net_path = to_wide(&format!("{}\\dhnetsdk.dll", SMARTPSS_DIR));
        let play_path = to_wide(&format!("{}\\dhplay.dll", SMARTPSS_DIR));

        let h_net = LoadLibraryExW(net_path.as_ptr(), null_mut(), LOAD_WITH_ALTERED_SEARCH_PATH);
        if h_net.is_null() {
            return Err(format!("No se pudo cargar dhnetsdk.dll (err={})", GetLastError()));
        }
        let h_play = LoadLibraryExW(play_path.as_ptr(), null_mut(), LOAD_WITH_ALTERED_SEARCH_PATH);
        if h_play.is_null() {
            return Err(format!("No se pudo cargar dhplay.dll (err={})", GetLastError()));
        }

        macro_rules! sym {
            ($h:expr, $name:literal) => {{
                let p = GetProcAddress($h, concat!($name, "\0").as_ptr());
                if p.is_null() {
                    return Err(concat!("Símbolo faltante en SDK Dahua: ", $name).to_string());
                }
                std::mem::transmute(p)
            }};
        }
        macro_rules! opt_sym {
            ($h:expr, $name:literal) => {{
                let p = GetProcAddress($h, concat!($name, "\0").as_ptr());
                if p.is_null() {
                    None
                } else {
                    Some(std::mem::transmute(p))
                }
            }};
        }

        let fns = DahuaFns {
            client_init: sym!(h_net, "CLIENT_Init"),
            client_set_connect_time: opt_sym!(h_net, "CLIENT_SetConnectTime"),
            client_login_ex2: sym!(h_net, "CLIENT_LoginEx2"),
            client_logout: sym!(h_net, "CLIENT_Logout"),
            client_realplay_ex: sym!(h_net, "CLIENT_RealPlayEx"),
            client_set_realdata_cb_ex2: sym!(h_net, "CLIENT_SetRealDataCallBackEx2"),
            client_stop_realplay_ex: sym!(h_net, "CLIENT_StopRealPlayEx"),

            play_get_free_port: sym!(h_play, "PLAY_GetFreePort"),
            play_release_port: sym!(h_play, "PLAY_ReleasePort"),
            play_set_stream_open_mode: sym!(h_play, "PLAY_SetStreamOpenMode"),
            play_open_stream: sym!(h_play, "PLAY_OpenStream"),
            play_set_dec_cb_stream: opt_sym!(h_play, "PLAY_SetDecCBStream"),
            play_set_dec_cb_ex: sym!(h_play, "PLAY_SetDecCallBackEx"),
            play_play: sym!(h_play, "PLAY_Play"),
            play_input_data: sym!(h_play, "PLAY_InputData"),
            play_stop: sym!(h_play, "PLAY_Stop"),
            play_close_stream: sym!(h_play, "PLAY_CloseStream"),
        };

        let _ = (fns.client_init)(std::ptr::null(), 0);
        if let Some(set_t) = fns.client_set_connect_time {
            set_t(4500, 2);
        }

        Ok(fns)
    })
    .as_ref()
    .map_err(|e| e.clone())
}

struct CallbackCtx {
    stopped: AtomicBool,
    play_port: i32,
    play_input_data: unsafe extern "system" fn(i32, *const u8, u32) -> BOOL,
    dst_w: u32,
    dst_h: u32,
    hide_left_hole: bool,
    aspect_mode: AspectMode,
    min_interval: Duration,
    last_emit: Mutex<Instant>,
    tx: SyncSender<Vec<u8>>,
}

pub struct DahuaSdkSession {
    fns: &'static DahuaFns,
    login_id: i64,
    real_handle: i64,
    play_port: i32,
    ctx: Box<CallbackCtx>,
}

unsafe impl Send for DahuaSdkSession {}

impl DahuaSdkSession {
    #[allow(clippy::too_many_arguments)]
    pub fn connect(
        host: &str,
        port: u16,
        user: &str,
        password: &str,
        channel_1based: u32,
        substream: bool,
        dst_w: u32,
        dst_h: u32,
        target_fps: u32,
        hide_left_hole: bool,
        aspect_mode: AspectMode,
        tx: SyncSender<Vec<u8>>,
        rx_probe: &Receiver<Vec<u8>>,
    ) -> Result<(Self, Option<Vec<u8>>), String> {
        let fns = dahua_fns()?;

        let c_host = CString::new(host).map_err(|_| "Host inválido")?;
        let c_user = CString::new(user).map_err(|_| "Usuario inválido")?;
        let c_pass = CString::new(password).map_err(|_| "Clave inválida")?;

        let mut dev_info = [0u8; 256];
        let mut login_err: i32 = 0;

        let mut login_id = unsafe {
            (fns.client_login_ex2)(
                c_host.as_ptr() as *const u8,
                port,
                c_user.as_ptr() as *const u8,
                c_pass.as_ptr() as *const u8,
                0,
                std::ptr::null(),
                dev_info.as_mut_ptr(),
                &mut login_err,
            )
        };

        // Tolerate accidental leading '@' in RTSP URL userinfo (e.g. "rtsp://admin:@PASS@host:port/...")
        if login_id == 0 && password.starts_with('@') && password.len() > 1 {
            if let Ok(c_pass_trimmed) = CString::new(&password[1..]) {
                login_err = 0;
                login_id = unsafe {
                    (fns.client_login_ex2)(
                        c_host.as_ptr() as *const u8,
                        port,
                        c_user.as_ptr() as *const u8,
                        c_pass_trimmed.as_ptr() as *const u8,
                        0,
                        std::ptr::null(),
                        dev_info.as_mut_ptr(),
                        &mut login_err,
                    )
                };
            }
        }

        if login_id == 0 {
            return Err(format!(
                "Login Dahua SDK rechazado en {}:{} (código={})",
                host, port, login_err
            ));
        }

        let mut play_port: i32 = 0;
        unsafe {
            if (fns.play_get_free_port)(&mut play_port) == 0 {
                let _ = (fns.client_logout)(login_id);
                return Err("dhplay: no hay puertos libres".to_string());
            }
            let _ = (fns.play_set_stream_open_mode)(play_port, 0); // STREAME_REALTIME
            if (fns.play_open_stream)(play_port, std::ptr::null(), 0, 2 * 1024 * 1024) == 0 {
                let _ = (fns.play_release_port)(play_port);
                let _ = (fns.client_logout)(login_id);
                return Err("dhplay: error en PLAY_OpenStream".to_string());
            }
            if let Some(set_stream) = fns.play_set_dec_cb_stream {
                let _ = set_stream(play_port, 1); // video only
            }
        }

        let fps_clamped = target_fps.clamp(5, 30);
        let min_interval = Duration::from_secs_f64(0.88 / (fps_clamped as f64));

        let mut ctx = Box::new(CallbackCtx {
            stopped: AtomicBool::new(false),
            play_port,
            play_input_data: fns.play_input_data,
            dst_w,
            dst_h,
            hide_left_hole,
            aspect_mode,
            min_interval,
            last_emit: Mutex::new(Instant::now() - Duration::from_secs(1)),
            tx,
        });

        let ctx_ptr = (&mut *ctx as *mut CallbackCtx) as usize;

        unsafe {
            let _ = (fns.play_set_dec_cb_ex)(play_port, Some(on_dec_frame), ctx_ptr);
            if (fns.play_play)(play_port, null_mut()) == 0 {
                let _ = (fns.play_set_dec_cb_ex)(play_port, None, 0);
                let _ = (fns.play_close_stream)(play_port);
                let _ = (fns.play_release_port)(play_port);
                let _ = (fns.client_logout)(login_id);
                return Err("dhplay: error en PLAY_Play".to_string());
            }
        }

        let ch_zero = channel_1based.saturating_sub(1) as i32;
        // rType: 0 = Main Stream HD, 3 = Sub-Stream 1
        let preferred_rtype = if substream { 3 } else { 0 };
        let mut real_handle = unsafe { (fns.client_realplay_ex)(login_id, ch_zero, null_mut(), preferred_rtype) };

        if real_handle == 0 && substream {
            // Fallback to main stream if sub-stream is unsupported
            real_handle = unsafe { (fns.client_realplay_ex)(login_id, ch_zero, null_mut(), 0) };
        }

        if real_handle == 0 {
            unsafe {
                ctx.stopped.store(true, Ordering::SeqCst);
                let _ = (fns.play_set_dec_cb_ex)(play_port, None, 0);
                let _ = (fns.play_stop)(play_port);
                let _ = (fns.play_close_stream)(play_port);
                let _ = (fns.play_release_port)(play_port);
                let _ = (fns.client_logout)(login_id);
            }
            return Err(format!(
                "CLIENT_RealPlayEx falló en {}:{} canal {}",
                host, port, channel_1based
            ));
        }

        unsafe {
            let _ = (fns.client_set_realdata_cb_ex2)(real_handle, Some(on_real_data), ctx_ptr, 0x1F);
        }

        // Wait up to 3.5s for first decoded frame; if substream produced nothing, fall back to main stream!
        let mut first_frame = rx_probe.recv_timeout(Duration::from_millis(3500)).ok();
        if first_frame.is_none() && preferred_rtype == 3 {
            unsafe {
                let _ = (fns.client_set_realdata_cb_ex2)(real_handle, None, 0, 0);
                let _ = (fns.client_stop_realplay_ex)(real_handle);
            }
            let fallback_rh = unsafe { (fns.client_realplay_ex)(login_id, ch_zero, null_mut(), 0) };
            if fallback_rh != 0 {
                real_handle = fallback_rh;
                unsafe {
                    let _ = (fns.client_set_realdata_cb_ex2)(real_handle, Some(on_real_data), ctx_ptr, 0x1F);
                }
                first_frame = rx_probe.recv_timeout(Duration::from_millis(3500)).ok();
            }
        }

        Ok((
            Self {
                fns,
                login_id,
                real_handle,
                play_port,
                ctx,
            },
            first_frame,
        ))
    }
}

impl Drop for DahuaSdkSession {
    fn drop(&mut self) {
        self.ctx.stopped.store(true, Ordering::SeqCst);
        unsafe {
            if self.real_handle != 0 {
                let _ = (self.fns.client_set_realdata_cb_ex2)(self.real_handle, None, 0, 0);
                let _ = (self.fns.client_stop_realplay_ex)(self.real_handle);
                self.real_handle = 0;
            }
            if self.play_port >= 0 {
                let _ = (self.fns.play_set_dec_cb_ex)(self.play_port, None, 0);
                let _ = (self.fns.play_stop)(self.play_port);
                let _ = (self.fns.play_close_stream)(self.play_port);
                let _ = (self.fns.play_release_port)(self.play_port);
                self.play_port = -1;
            }
            if self.login_id != 0 {
                let _ = (self.fns.client_logout)(self.login_id);
                self.login_id = 0;
            }
        }
    }
}

unsafe extern "system" fn on_real_data(
    _real_handle: i64,
    data_type: u32,
    buffer: *const u8,
    buf_size: u32,
    _param: isize,
    user_ptr: usize,
) {
    if user_ptr == 0 || buffer.is_null() || buf_size == 0 || data_type != 0 {
        return;
    }
    let ctx = &*(user_ptr as *const CallbackCtx);
    if ctx.stopped.load(Ordering::Relaxed) {
        return;
    }
    let _ = (ctx.play_input_data)(ctx.play_port, buffer, buf_size);
}

unsafe extern "system" fn on_dec_frame(
    _port: i32,
    buf: *const u8,
    size: i32,
    frame_info: *const FrameInfo,
    user_ptr: usize,
    _reserved2: i32,
) {
    if user_ptr == 0 || buf.is_null() || frame_info.is_null() || size <= 0 {
        return;
    }
    let ctx = &*(user_ptr as *const CallbackCtx);
    if ctx.stopped.load(Ordering::Relaxed) {
        return;
    }

    let fi = &*frame_info;
    // nType == 3 is Dahua's planar 4:2:0 I420 (Y plane, then Cb/U plane, then Cr/V plane)
    if fi.frame_type != 3 || fi.width <= 16 || fi.height <= 16 {
        return;
    }
    let src_w = fi.width as usize;
    let src_h = fi.height as usize;
    let expected = src_w * src_h * 3 / 2;
    if (size as usize) < expected {
        return;
    }

    if let Ok(mut last) = ctx.last_emit.try_lock() {
        if last.elapsed() < ctx.min_interval {
            return;
        }
        *last = Instant::now();
    } else {
        return;
    }

    let src = std::slice::from_raw_parts(buf, expected);
    let rgba = i420_to_scaled_rgba(
        src,
        src_w,
        src_h,
        ctx.dst_w as usize,
        ctx.dst_h as usize,
        ctx.hide_left_hole,
        ctx.aspect_mode,
    );
    let _ = ctx.tx.try_send(rgba);
}

/// Converts Dahua I420 planar 4:2:0 (`Y`, `U/Cb`, `V/Cr`) into `dst_w x dst_h` RGBA
/// supporting `Fit` (full height + proportional width + pure `#000000` black bars), `Fill` (crop), and `Stretch`.
fn i420_to_scaled_rgba(
    src: &[u8],
    src_w: usize,
    src_h: usize,
    dst_w: usize,
    dst_h: usize,
    hide_left_hole: bool,
    aspect_mode: AspectMode,
) -> Vec<u8> {
    let mut out = vec![0u8; dst_w * dst_h * 4];
    if dst_w == 0 || dst_h == 0 {
        return out;
    }

    // Initialize entire background to pure AMOLED black (#000000, alpha=255) for pillarbox/letterbox bars
    for px in out.chunks_exact_mut(4) {
        px[3] = 255;
    }

    let left_mask = if hide_left_hole && dst_w > dst_h {
        76.min(dst_w.saturating_sub(16))
    } else {
        0
    };
    let avail_w = dst_w.saturating_sub(left_mask).max(1);

    let (dst_x0, dst_y0, draw_w, draw_h, crop_w, crop_h, off_x, off_y) = match aspect_mode {
        AspectMode::Fit => {
            let (fw, fh) = if src_w * dst_h <= avail_w * src_h {
                // Height-constrained (16:9, 4:3, etc.): full screen height, proportional width + side black bars
                let w = ((src_w * dst_h) / src_h).clamp(1, avail_w);
                (w, dst_h)
            } else {
                // Ultrawide (> 20:9): width-constrained, proportional height + top/bottom black bars
                let h = ((src_h * avail_w) / src_w).clamp(1, dst_h);
                (avail_w, h)
            };
            let x0 = ((dst_w.saturating_sub(fw)) / 2).max(left_mask);
            let y0 = (dst_h.saturating_sub(fh)) / 2;
            (x0, y0, fw, fh, src_w, src_h, 0, 0)
        }
        AspectMode::Fill => {
            let (cw, ch, ox, oy) = if src_w * dst_h > avail_w * src_h {
                let cw = (src_h * avail_w / dst_h).clamp(1, src_w);
                (cw, src_h, (src_w - cw) / 2, 0)
            } else {
                let ch = (src_w * dst_h / avail_w).clamp(1, src_h);
                (src_w, ch, 0, (src_h - ch) / 2)
            };
            (left_mask, 0, avail_w, dst_h, cw, ch, ox, oy)
        }
        AspectMode::Stretch => (left_mask, 0, avail_w, dst_h, src_w, src_h, 0, 0),
    };

    let y_plane = &src[0..src_w * src_h];
    let uv_stride = src_w / 2;
    let uv_size = uv_stride * (src_h / 2);
    let u_plane = &src[src_w * src_h..src_w * src_h + uv_size];
    let v_plane = &src[src_w * src_h + uv_size..src_w * src_h + uv_size * 2];

    let mut sx_map = Vec::with_capacity(draw_w);
    for ax in 0..draw_w {
        sx_map.push((off_x + (ax * crop_w) / draw_w).min(src_w - 1));
    }

    for ry in 0..draw_h {
        let dy = dst_y0 + ry;
        if dy >= dst_h {
            break;
        }
        let sy = (off_y + (ry * crop_h) / draw_h).min(src_h - 1);
        let y_row = &y_plane[sy * src_w..(sy + 1) * src_w];
        let uv_y = (sy / 2).min((src_h / 2).saturating_sub(1));
        let u_row = &u_plane[uv_y * uv_stride..(uv_y + 1) * uv_stride];
        let v_row = &v_plane[uv_y * uv_stride..(uv_y + 1) * uv_stride];

        let dst_row_start = dy * dst_w * 4;

        for (ax, &sx) in sx_map.iter().enumerate() {
            let dx = dst_x0 + ax;
            if dx >= dst_w {
                break;
            }
            let y_val = y_row[sx] as i32;
            let uv_x = sx >> 1;
            let u_val = u_row[uv_x] as i32;
            let v_val = v_row[uv_x] as i32;

            let c = (y_val - 16).max(0) * 298;
            let d = u_val - 128;
            let e = v_val - 128;

            let r = ((c + 409 * e + 128) >> 8).clamp(0, 255) as u8;
            let g = ((c - 100 * d - 208 * e + 128) >> 8).clamp(0, 255) as u8;
            let b = ((c + 516 * d + 128) >> 8).clamp(0, 255) as u8;

            let idx = dst_row_start + dx * 4;
            out[idx] = r;
            out[idx + 1] = g;
            out[idx + 2] = b;
            out[idx + 3] = 255;
        }
    }

    out
}
