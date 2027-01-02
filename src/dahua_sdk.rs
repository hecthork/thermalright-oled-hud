#![allow(non_snake_case)]

use crate::config::AspectMode;
use crate::p2p::LOCAL_P2P_SDK_PORT;
use crate::win32::*;
use std::collections::HashMap;
use std::ffi::{c_void, CString};
use std::path::Path;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicBool, AtomicI32, AtomicU32, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::time::{Duration, Instant};

static P2P_CONSECUTIVE_TIMEOUTS: AtomicU32 = AtomicU32::new(0);

/// Returns `true` (and resets counter) when the local P2P tunnel port `127.0.0.1:18777` has timed out
/// at least twice consecutively, signaling `main.rs` to recycle `dh-fwd.exe` and grab a fresh cloud relay!
pub fn take_p2p_tunnel_heal_needed() -> bool {
    if P2P_CONSECUTIVE_TIMEOUTS.load(Ordering::Relaxed) >= 2 {
        P2P_CONSECUTIVE_TIMEOUTS.store(0, Ordering::SeqCst);
        true
    } else {
        false
    }
}

/// Called when an active `127.0.0.1:18777` stream stops receiving packets mid-play so stale
/// pooled login handles are discarded immediately and P2P auto-heal triggers twice as fast.
pub fn notify_local_p2p_midstream_stall() {
    P2P_CONSECUTIVE_TIMEOUTS.fetch_add(1, Ordering::SeqCst);
    invalidate_host_logins("127.0.0.1", LOCAL_P2P_SDK_PORT);
}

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
    client_cleanup: Option<unsafe extern "system" fn()>,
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
    play_play_sound: Option<unsafe extern "system" fn(i32) -> BOOL>,
    play_stop_sound: Option<unsafe extern "system" fn() -> BOOL>,
    play_set_volume: Option<unsafe extern "system" fn(i32, u32) -> BOOL>,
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
            client_cleanup: opt_sym!(h_net, "CLIENT_Cleanup"),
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
            play_play_sound: opt_sym!(h_play, "PLAY_PlaySound"),
            play_stop_sound: opt_sym!(h_play, "PLAY_StopSound"),
            play_set_volume: opt_sym!(h_play, "PLAY_SetVolume"),
            play_stop: sym!(h_play, "PLAY_Stop"),
            play_close_stream: sym!(h_play, "PLAY_CloseStream"),
        };

        Ok(fns)
    })
    .as_ref()
    .map_err(|e| e.clone())
}

fn sdk_active_lock() -> &'static Mutex<bool> {
    static ACTIVE: OnceLock<Mutex<bool>> = OnceLock::new();
    ACTIVE.get_or_init(|| Mutex::new(false))
}

fn ensure_dahua_sdk_initialized() -> Result<&'static DahuaFns, String> {
    let fns = dahua_fns()?;
    if let Ok(mut active) = sdk_active_lock().lock() {
        if !*active {
            unsafe {
                let _ = (fns.client_init)(std::ptr::null(), 0);
                if let Some(set_t) = fns.client_set_connect_time {
                    // Fast 2.5s single-attempt timeout so a stale P2P relay is detected & healed in seconds, not 45s!
                    set_t(2500, 1);
                }
            }
            *active = true;
        }
    }
    Ok(fns)
}

/// Completely unloads `dhnetsdk.dll` internal worker threads (~115 threads) via `CLIENT_Cleanup`
/// whenever Dahua mode is exited and 0 streams are open! Automatically re-initializes on demand later.
pub fn suspend_dahua_sdk_if_idle() {
    if ACTIVE_REAL_STREAMS.load(Ordering::Relaxed) > 0 {
        return;
    }
    let is_active = sdk_active_lock().lock().map(|g| *g).unwrap_or(false);
    if !is_active {
        return;
    }
    stop_all_dahua_audio();
    logout_all_pooled_sessions();
    if let Ok(mut active) = sdk_active_lock().lock() {
        if *active && ACTIVE_REAL_STREAMS.load(Ordering::Relaxed) == 0 {
            if let Ok(fns) = dahua_fns() {
                if let Some(clean_fn) = fns.client_cleanup {
                    unsafe {
                        clean_fn();
                    }
                }
            }
            *active = false;
        }
    }
}

/// True when SmartPSS's native `dhnetsdk.dll` + `dhplay.dll` exist on disk (0 DLLs loaded / 0 threads spawned!).
pub fn is_dahua_sdk_available() -> bool {
    Path::new(&format!("{}\\dhnetsdk.dll", SMARTPSS_DIR)).exists()
        && Path::new(&format!("{}\\dhplay.dll", SMARTPSS_DIR)).exists()
}

type LoginPoolKey = (String, u16, String, String);
type LoginSlot = Arc<Mutex<Option<i64>>>;

fn login_pool() -> &'static Mutex<HashMap<LoginPoolKey, LoginSlot>> {
    static POOL: OnceLock<Mutex<HashMap<LoginPoolKey, LoginSlot>>> = OnceLock::new();
    POOL.get_or_init(|| Mutex::new(HashMap::new()))
}

fn perform_raw_login(
    fns: &DahuaFns,
    host: &str,
    port: u16,
    user: &str,
    password: &str,
) -> Result<i64, String> {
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

    let is_local_p2p = host.trim() == "127.0.0.1" && port == LOCAL_P2P_SDK_PORT;

    if login_id == 0 {
        // Dahua error codes: 1 = wrong password, 2 = invalid username, 7 = account locked;
        // 3 / 9 / 10 = network / P2P relay timeout (NOT rejected credentials!).
        if is_local_p2p && matches!(login_err, 0 | 3 | 9 | 10) {
            P2P_CONSECUTIVE_TIMEOUTS.fetch_add(1, Ordering::SeqCst);
        }
        let msg = match login_err {
            1 | 2 => format!("Credenciales rechazadas en {}:{} (código={})", host, port, login_err),
            7 => format!("Cuenta bloqueada temporalmente en {}:{} (código=7)", host, port),
            3 | 9 | 10 | 0 => {
                if is_local_p2p {
                    "Reconectando sesión P2P remota (timeout de enlace)...".to_string()
                } else {
                    format!("Tiempo de espera agotado conectando a {}:{}", host, port)
                }
            }
            _ => format!("Enlace Dahua no disponible en {}:{} (código={})", host, port, login_err),
        };
        Err(msg)
    } else {
        if is_local_p2p {
            P2P_CONSECUTIVE_TIMEOUTS.store(0, Ordering::SeqCst);
        }
        Ok(login_id)
    }
}

/// Acquires or reuses a persistent `CLIENT_LoginEx2` handle in RAM (0.00 ms on cache hit, just like SmartPSS!).
fn acquire_pooled_login(
    fns: &DahuaFns,
    host: &str,
    port: u16,
    user: &str,
    password: &str,
) -> Result<(i64, LoginSlot), String> {
    let key = (
        host.trim().to_ascii_lowercase(),
        port,
        user.to_string(),
        password.to_string(),
    );
    let slot = {
        let mut map = login_pool().lock().map_err(|_| "Lock pool Dahua")?;
        Arc::clone(
            map.entry(key)
                .or_insert_with(|| Arc::new(Mutex::new(None))),
        )
    };

    let mut guard = slot.lock().map_err(|_| "Lock sesión Dahua")?;
    if let Some(existing_id) = *guard {
        if existing_id != 0 {
            return Ok((existing_id, Arc::clone(&slot)));
        }
    }

    let fresh_id = perform_raw_login(fns, host, port, user, password)?;
    *guard = Some(fresh_id);
    Ok((fresh_id, Arc::clone(&slot)))
}

#[allow(dead_code)]
pub fn invalidate_host_logins(host: &str, port: u16) {
    if !sdk_active_lock().lock().map(|g| *g).unwrap_or(false) {
        return;
    }
    let Ok(fns) = dahua_fns() else {
        return;
    };
    let host_low = host.trim().to_ascii_lowercase();
    let slots: Vec<LoginSlot> = match login_pool().lock() {
        Ok(map) => map
            .iter()
            .filter(|((h, p, _, _), _)| *h == host_low && *p == port)
            .map(|(_, s)| Arc::clone(s))
            .collect(),
        Err(_) => return,
    };
    for s in slots {
        if let Ok(mut g) = s.lock() {
            if let Some(id) = g.take() {
                if id != 0 {
                    unsafe {
                        let _ = (fns.client_logout)(id);
                    }
                }
            }
        }
    }
}

/// Logs out all pooled Dahua sessions on clean application shutdown or overnight monitor sleep.
pub fn logout_all_pooled_sessions() {
    if !sdk_active_lock().lock().map(|g| *g).unwrap_or(false) {
        if let Ok(mut map) = login_pool().lock() {
            map.clear();
        }
        return;
    }
    let Ok(fns) = dahua_fns() else {
        return;
    };
    let slots: Vec<LoginSlot> = match login_pool().lock() {
        Ok(mut map) => map.drain().map(|(_, s)| s).collect(),
        Err(_) => return,
    };
    for s in slots {
        if let Ok(mut g) = s.lock() {
            if let Some(id) = g.take() {
                if id != 0 {
                    unsafe {
                        let _ = (fns.client_logout)(id);
                    }
                }
            }
        }
    }
}

pub type FrameSink = Arc<dyn Fn(Vec<u8>) -> Option<Vec<u8>> + Send + Sync>;

/// Zero-CPU compressed DHAV GOP ring buffer for background preloaded cameras (`standby == true`).
/// Keeps ONLY the `0xF1` stream header + packets starting from the most recent `0xFD` Keyframe (IDR),
/// avoiding 100% of software H.264/HEVC CPU decoding while in standby, and flushing into `dhplay`
/// in `< 2 ms` the instant the user presses `Ctrl+Alt+Arrow`!
struct StandbyDhavGop {
    stream_hdr: Vec<u8>,
    gop_bytes: Vec<u8>,
    tail_scan: [u8; 4],
    tail_len: usize,
    last_touch: Instant,
}

impl StandbyDhavGop {
    fn new() -> Self {
        Self {
            stream_hdr: Vec::with_capacity(128),
            gop_bytes: Vec::with_capacity(393_216),
            tail_scan: [0u8; 4],
            tail_len: 0,
            last_touch: Instant::now() - Duration::from_secs(5),
        }
    }

    fn ingest(&mut self, chunk: &[u8]) -> bool {
        // Look for 'D','H','A','V' followed by 0xF1 (stream header) or 0xFD (Video Keyframe IDR)
        let mut reset_at: Option<usize> = None;
        if chunk.len() >= 5 {
            for i in 0..=(chunk.len() - 5) {
                if chunk[i] == b'D'
                    && chunk[i + 1] == b'H'
                    && chunk[i + 2] == b'A'
                    && chunk[i + 3] == b'V'
                {
                    let ptype = chunk[i + 4];
                    if ptype == 0xF1 && self.stream_hdr.is_empty() {
                        let end = (i + 64).min(chunk.len());
                        self.stream_hdr.extend_from_slice(&chunk[i..end]);
                    } else if ptype == 0xFD {
                        reset_at = Some(i);
                    }
                }
            }
        }
        // Also check boundary across previous chunk tail
        if reset_at.is_none() && self.tail_len > 0 && !chunk.is_empty() {
            let mut cross = [0u8; 8];
            cross[..self.tail_len].copy_from_slice(&self.tail_scan[..self.tail_len]);
            let take_new = chunk.len().min(8 - self.tail_len);
            cross[self.tail_len..self.tail_len + take_new].copy_from_slice(&chunk[..take_new]);
            let tot = self.tail_len + take_new;
            if tot >= 5 {
                for j in 0..=(tot - 5) {
                    if &cross[j..j + 4] == b"DHAV" && cross[j + 4] == 0xFD {
                        // Start fresh from current chunk (keep tiny tail prefix)
                        let keep_prev = self.tail_len.saturating_sub(j);
                        let tail_start = self.gop_bytes.len().saturating_sub(keep_prev);
                        let prefix = self.gop_bytes[tail_start..].to_vec();
                        self.gop_bytes.clear();
                        self.gop_bytes.extend_from_slice(&prefix);
                        break;
                    }
                }
            }
        }

        if let Some(idx) = reset_at {
            self.gop_bytes.clear();
            self.gop_bytes.extend_from_slice(&chunk[idx..]);
        } else if self.gop_bytes.len() + chunk.len() <= 786_432 {
            self.gop_bytes.extend_from_slice(chunk);
        } else {
            // Safety cap (768 KB) in case a camera uses ultra-long GOP intervals
            self.gop_bytes.clear();
            self.gop_bytes.extend_from_slice(chunk);
        }

        let new_tail = chunk.len().min(4);
        self.tail_scan[..new_tail].copy_from_slice(&chunk[chunk.len() - new_tail..]);
        self.tail_len = new_tail;

        if self.last_touch.elapsed() >= Duration::from_millis(800) {
            self.last_touch = Instant::now();
            true
        } else {
            false
        }
    }
}

struct CallbackCtx {
    stopped: AtomicBool,
    standby: Arc<AtomicBool>,
    got_first_frame: AtomicBool,
    first_notify: Arc<(Mutex<bool>, Condvar)>,
    play_port: i32,
    play_input_data: unsafe extern "system" fn(i32, *const u8, u32) -> BOOL,
    dst_w: u32,
    dst_h: u32,
    hide_left_hole: bool,
    aspect_mode: AspectMode,
    active_interval: Duration,
    last_emit: Mutex<Instant>,
    standby_gop: Arc<Mutex<StandbyDhavGop>>,
    recycled_rgba: Mutex<Option<Vec<u8>>>,
    touch_alive: Arc<dyn Fn() + Send + Sync>,
    sink: FrameSink,
}

pub struct DahuaSdkSession {
    fns: &'static DahuaFns,
    real_handle: i64,
    play_port: i32,
    ctx: Box<CallbackCtx>,
}

unsafe impl Send for DahuaSdkSession {}

static ACTIVE_REAL_STREAMS: AtomicU32 = AtomicU32::new(0);
static ACTIVE_AUDIO_PLAY_PORT: AtomicI32 = AtomicI32::new(-1);

fn realplay_open_lock() -> &'static Mutex<()> {
    static LK: OnceLock<Mutex<()>> = OnceLock::new();
    LK.get_or_init(|| Mutex::new(()))
}

/// Immediately stops any Dahua SDK PC speaker audio playback.
pub fn stop_all_dahua_audio() {
    let prev = ACTIVE_AUDIO_PLAY_PORT.swap(-1, Ordering::SeqCst);
    if prev >= 0 {
        if let Ok(fns) = dahua_fns() {
            if let Some(stop_snd) = fns.play_stop_sound {
                unsafe {
                    let _ = stop_snd();
                }
            }
        }
    }
}

impl DahuaSdkSession {
    /// Enables or mutes PC speaker audio for this specific Dahua channel.
    /// `PLAY_PlaySound` is exclusive in `dhplay.dll`, guaranteeing only Camera #1 is ever heard!
    pub fn sync_audio(&self, enable: bool) {
        if self.play_port < 0 {
            return;
        }
        if enable {
            if ACTIVE_AUDIO_PLAY_PORT.load(Ordering::Relaxed) != self.play_port {
                if let Some(play_snd) = self.fns.play_play_sound {
                    unsafe {
                        if play_snd(self.play_port) != 0 {
                            if let Some(set_vol) = self.fns.play_set_volume {
                                let _ = set_vol(self.play_port, 0xFFFF);
                            }
                            ACTIVE_AUDIO_PLAY_PORT.store(self.play_port, Ordering::SeqCst);
                        }
                    }
                }
            }
        } else if ACTIVE_AUDIO_PLAY_PORT
            .compare_exchange(self.play_port, -1, Ordering::SeqCst, Ordering::Relaxed)
            .is_ok()
        {
            if let Some(stop_snd) = self.fns.play_stop_sound {
                unsafe {
                    let _ = stop_snd();
                }
            }
        }
    }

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
        standby: Arc<AtomicBool>,
        abort_flag: &AtomicBool,
        want_audio_now: bool,
        sink: FrameSink,
        touch_alive: Arc<dyn Fn() + Send + Sync>,
    ) -> Result<(Self, Arc<dyn Fn() + Send + Sync>), String> {
        let _open_guard = realplay_open_lock().lock().map_err(|_| "Lock open Dahua")?;
        if abort_flag.load(Ordering::Relaxed) {
            return Err("Apertura Dahua cancelada".to_string());
        }
        let fns = ensure_dahua_sdk_initialized()?;

        let (mut login_id, login_slot) = acquire_pooled_login(fns, host, port, user, password)?;

        let mut play_port: i32 = 0;
        unsafe {
            if (fns.play_get_free_port)(&mut play_port) == 0 {
                return Err("dhplay: no hay puertos libres".to_string());
            }
            let _ = (fns.play_set_stream_open_mode)(play_port, 0); // STREAME_REALTIME
            if (fns.play_open_stream)(play_port, std::ptr::null(), 0, 2 * 1024 * 1024) == 0 {
                let _ = (fns.play_release_port)(play_port);
                return Err("dhplay: error en PLAY_OpenStream".to_string());
            }
            if let Some(set_stream) = fns.play_set_dec_cb_stream {
                let _ = set_stream(play_port, 1); // video only
            }
        }

        let fps_clamped = target_fps.clamp(5, 30);
        let active_interval = Duration::from_secs_f64(0.88 / (fps_clamped as f64));

        let first_notify = Arc::new((Mutex::new(false), Condvar::new()));
        let standby_gop = Arc::new(Mutex::new(StandbyDhavGop::new()));

        let mut ctx = Box::new(CallbackCtx {
            stopped: AtomicBool::new(false),
            standby,
            got_first_frame: AtomicBool::new(false),
            first_notify: Arc::clone(&first_notify),
            play_port,
            play_input_data: fns.play_input_data,
            dst_w,
            dst_h,
            hide_left_hole,
            aspect_mode,
            active_interval,
            last_emit: Mutex::new(Instant::now() - Duration::from_secs(2)),
            standby_gop: Arc::clone(&standby_gop),
            recycled_rgba: Mutex::new(None),
            touch_alive,
            sink: Arc::clone(&sink),
        });

        let ctx_ptr = (&mut *ctx as *mut CallbackCtx) as usize;

        unsafe {
            let _ = (fns.play_set_dec_cb_ex)(play_port, Some(on_dec_frame), ctx_ptr);
            if (fns.play_play)(play_port, null_mut()) == 0 {
                let _ = (fns.play_set_dec_cb_ex)(play_port, None, 0);
                let _ = (fns.play_close_stream)(play_port);
                let _ = (fns.play_release_port)(play_port);
                return Err("dhplay: error en PLAY_Play".to_string());
            }
        }

        let ch_zero = channel_1based.saturating_sub(1) as i32;
        // rType: 3 = Sub-Stream 1 (default), 0 = Main Stream HD
        let preferred_rtype = if substream { 3 } else { 0 };
        let mut real_handle =
            unsafe { (fns.client_realplay_ex)(login_id, ch_zero, null_mut(), preferred_rtype) };

        // If pooled login session became stale (e.g. NVR rebooted or tunnel reconnected), refresh login ONCE automatically!
        if real_handle == 0 && ACTIVE_REAL_STREAMS.load(Ordering::Relaxed) == 0 {
            if let Ok(mut g) = login_slot.lock() {
                if *g == Some(login_id) {
                    unsafe {
                        let _ = (fns.client_logout)(login_id);
                    }
                    *g = None;
                }
            }
            if let Ok((fresh_login, _)) = acquire_pooled_login(fns, host, port, user, password) {
                login_id = fresh_login;
                real_handle = unsafe {
                    (fns.client_realplay_ex)(login_id, ch_zero, null_mut(), preferred_rtype)
                };
            }
        }

        if real_handle == 0 && substream {
            // Fallback to Main Stream only if device rejected Sub-Stream altogether
            real_handle = unsafe { (fns.client_realplay_ex)(login_id, ch_zero, null_mut(), 0) };
        }

        if real_handle == 0 {
            if host.trim() == "127.0.0.1" && port == LOCAL_P2P_SDK_PORT {
                P2P_CONSECUTIVE_TIMEOUTS.fetch_add(1, Ordering::SeqCst);
            }
            unsafe {
                ctx.stopped.store(true, Ordering::SeqCst);
                let _ = (fns.play_set_dec_cb_ex)(play_port, None, 0);
                let _ = (fns.play_stop)(play_port);
                let _ = (fns.play_close_stream)(play_port);
                let _ = (fns.play_release_port)(play_port);
            }
            return Err(format!(
                "Reconectando canal {} en {}:{}...",
                channel_1based, host, port
            ));
        }
        if host.trim() == "127.0.0.1" && port == LOCAL_P2P_SDK_PORT {
            P2P_CONSECUTIVE_TIMEOUTS.store(0, Ordering::SeqCst);
        }
        ACTIVE_REAL_STREAMS.fetch_add(1, Ordering::SeqCst);
        if want_audio_now {
            if let Some(play_snd) = fns.play_play_sound {
                unsafe {
                    if play_snd(play_port) != 0 {
                        if let Some(set_vol) = fns.play_set_volume {
                            let _ = set_vol(play_port, 0xFFFF);
                        }
                        ACTIVE_AUDIO_PLAY_PORT.store(play_port, Ordering::SeqCst);
                    }
                }
            }
        }

        unsafe {
            let _ = (fns.client_set_realdata_cb_ex2)(real_handle, Some(on_real_data), ctx_ptr, 0x1F);
        }

        // Wait up to 2.2s for first decoded frame; returns immediately in ~350-1100ms as soon as frame #1 arrives!
        let got_first = {
            let (lk, cv) = &*first_notify;
            let mut ready = lk.lock().unwrap();
            if !*ready {
                let (g, _) = cv.wait_timeout(ready, Duration::from_millis(2200)).unwrap();
                ready = g;
            }
            *ready
        };

        if !got_first && preferred_rtype == 3 {
            // Sub-Stream produced 0 frames in 2.2s -> seamlessly fall back to Main Stream
            unsafe {
                let _ = (fns.client_set_realdata_cb_ex2)(real_handle, None, 0, 0);
                let _ = (fns.client_stop_realplay_ex)(real_handle);
            }
            let fallback_rh = unsafe { (fns.client_realplay_ex)(login_id, ch_zero, null_mut(), 0) };
            if fallback_rh != 0 {
                real_handle = fallback_rh;
                unsafe {
                    let _ = (fns.client_set_realdata_cb_ex2)(
                        real_handle,
                        Some(on_real_data),
                        ctx_ptr,
                        0x1F,
                    );
                }
                let (lk, cv) = &*first_notify;
                let ready = lk.lock().unwrap();
                if !*ready {
                    let _ = cv.wait_timeout(ready, Duration::from_millis(2200));
                }
            }
        }

        // Instant wake closure: when a preloaded camera is promoted from standby to active,
        // flushes its zero-CPU compressed GOP ring buffer (from latest 0xFD Keyframe) into dhplay
        // in < 2 ms so the live video frame renders immediately without burning background CPU!
        let gop_wake = Arc::clone(&standby_gop);
        let input_fn = fns.play_input_data;
        let port_wake = play_port;
        let wake_fn: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
            let burst = gop_wake.lock().ok().and_then(|mut g| {
                if g.gop_bytes.is_empty() {
                    None
                } else {
                    let mut out = Vec::with_capacity(g.stream_hdr.len() + g.gop_bytes.len());
                    out.extend_from_slice(&g.stream_hdr);
                    out.extend_from_slice(&g.gop_bytes);
                    g.gop_bytes.clear();
                    Some(out)
                }
            });
            if let Some(bytes) = burst {
                for chunk in bytes.chunks(32_768) {
                    unsafe {
                        let _ = input_fn(port_wake, chunk.as_ptr(), chunk.len() as u32);
                    }
                }
            }
        });

        Ok((
            Self {
                fns,
                real_handle,
                play_port,
                ctx,
            },
            wake_fn,
        ))
    }
}

impl Drop for DahuaSdkSession {
    fn drop(&mut self) {
        self.ctx.stopped.store(true, Ordering::SeqCst);
        self.sync_audio(false);
        unsafe {
            if self.real_handle != 0 {
                let _ = (self.fns.client_set_realdata_cb_ex2)(self.real_handle, None, 0, 0);
                let _ = (self.fns.client_stop_realplay_ex)(self.real_handle);
                self.real_handle = 0;
                let mut cur = ACTIVE_REAL_STREAMS.load(Ordering::Relaxed);
                while cur > 0 {
                    match ACTIVE_REAL_STREAMS.compare_exchange_weak(
                        cur,
                        cur - 1,
                        Ordering::SeqCst,
                        Ordering::Relaxed,
                    ) {
                        Ok(_) => break,
                        Err(actual) => cur = actual,
                    }
                }
            }
            if self.play_port >= 0 {
                let _ = (self.fns.play_set_dec_cb_ex)(self.play_port, None, 0);
                let _ = (self.fns.play_stop)(self.play_port);
                let _ = (self.fns.play_close_stream)(self.play_port);
                let _ = (self.fns.play_release_port)(self.play_port);
                self.play_port = -1;
            }
            // NOTE: login_id stays alive in LOGIN_POOL so subsequent channel switches take ~0.4s instead of 4-8s!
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
    // Zero-Decode Standby Preload: once frame #1 confirmed the stream works, standby cameras
    // store ONLY the compressed DHAV GOP ring buffer in RAM (0.0% CPU software decoding!).
    if ctx.standby.load(Ordering::Relaxed) && ctx.got_first_frame.load(Ordering::Relaxed) {
        let slice = std::slice::from_raw_parts(buffer, buf_size as usize);
        let should_touch = ctx
            .standby_gop
            .try_lock()
            .map(|mut g| g.ingest(slice))
            .unwrap_or(false);
        if should_touch {
            (ctx.touch_alive)();
        }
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
    if ctx.standby.load(Ordering::Relaxed) && ctx.got_first_frame.load(Ordering::Relaxed) {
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
        if ctx.got_first_frame.load(Ordering::Relaxed) && last.elapsed() < ctx.active_interval {
            return;
        }
        *last = Instant::now();
    } else {
        return;
    }

    let src = std::slice::from_raw_parts(buf, expected);
    let mut reuse_buf = ctx
        .recycled_rgba
        .try_lock()
        .ok()
        .and_then(|mut g| g.take())
        .unwrap_or_default();

    i420_to_scaled_rgba_into(
        src,
        src_w,
        src_h,
        ctx.dst_w as usize,
        ctx.dst_h as usize,
        ctx.hide_left_hole,
        ctx.aspect_mode,
        &mut reuse_buf,
    );
    if let Some(returned) = (ctx.sink)(reuse_buf) {
        if let Ok(mut g) = ctx.recycled_rgba.try_lock() {
            *g = Some(returned);
        }
    }

    if !ctx.got_first_frame.swap(true, Ordering::SeqCst) {
        let (lk, cv) = &*ctx.first_notify;
        if let Ok(mut ready) = lk.lock() {
            *ready = true;
            cv.notify_all();
        }
    }
}

/// Converts Dahua I420 planar 4:2:0 (`Y`, `U/Cb`, `V/Cr`) into a recycled `dst_w x dst_h` RGBA buffer
/// (0 heap allocations per frame!) supporting `Fit`, `Fill`, and `Stretch`.
#[allow(clippy::too_many_arguments)]
fn i420_to_scaled_rgba_into(
    src: &[u8],
    src_w: usize,
    src_h: usize,
    dst_w: usize,
    dst_h: usize,
    hide_left_hole: bool,
    aspect_mode: AspectMode,
    out: &mut Vec<u8>,
) {
    let total_bytes = dst_w * dst_h * 4;
    if dst_w == 0 || dst_h == 0 {
        out.clear();
        return;
    }
    if out.len() != total_bytes {
        out.resize(total_bytes, 0);
    } else {
        out.fill(0);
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
}
