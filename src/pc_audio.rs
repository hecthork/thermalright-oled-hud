#![allow(non_snake_case, non_camel_case_types)]

use crate::win32::*;
use std::ffi::c_void;
use std::io::Read;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::ptr::{null, null_mut};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
const WH_KEYBOARD_LL: i32 = 13;
const WM_KEYUP: usize = 0x0101;
const WM_SYSKEYUP: usize = 0x0105;
const VK_SHIFT_KEY: i32 = 0x10;
const VK_LWIN_KEY: i32 = 0x5B;
const VK_RWIN_KEY: i32 = 0x5C;

#[repr(C)]
struct KBDLLHOOKSTRUCT {
    vkCode: u32,
    scanCode: u32,
    flags: u32,
    time: u32,
    dwExtraInfo: usize,
}

type HOOKPROC = Option<unsafe extern "system" fn(i32, usize, isize) -> isize>;

#[link(name = "user32")]
extern "system" {
    fn SetWindowsHookExW(idHook: i32, lpfn: HOOKPROC, hmod: HINSTANCE, dwThreadId: u32) -> HANDLE;
    fn UnhookWindowsHookEx(hhk: HANDLE) -> BOOL;
    fn CallNextHookEx(hhk: HANDLE, nCode: i32, wParam: usize, lParam: isize) -> isize;
    fn GetAsyncKeyState(vKey: i32) -> i16;
    fn GetMessageW(lpMsg: *mut MSG, hWnd: HWND, wMsgFilterMin: u32, wMsgFilterMax: u32) -> BOOL;
    fn TranslateMessage(lpMsg: *const MSG) -> BOOL;
    fn DispatchMessageW(lpMsg: *const MSG) -> isize;
}

static HOOK_LEFT_LATCH: AtomicBool = AtomicBool::new(false);
static HOOK_RIGHT_LATCH: AtomicBool = AtomicBool::new(false);
static HOOK_UP_LATCH: AtomicBool = AtomicBool::new(false);
static HOOK_DOWN_LATCH: AtomicBool = AtomicBool::new(false);
static GLOBAL_HOTKEYS_ENABLED: AtomicBool = AtomicBool::new(true);
static HOOK_CALLBACK: OnceLock<Arc<dyn Fn(i32) + Send + Sync + 'static>> = OnceLock::new();

pub fn set_global_hotkeys_enabled(enabled: bool) {
    GLOBAL_HOTKEYS_ENABLED.store(enabled, Ordering::SeqCst);
}

#[allow(dead_code)]
pub fn are_global_hotkeys_enabled() -> bool {
    GLOBAL_HOTKEYS_ENABLED.load(Ordering::Relaxed)
}

unsafe extern "system" fn ctrl_alt_arrow_ll_proc(n_code: i32, w_param: usize, l_param: isize) -> isize {
    if n_code >= 0 && l_param != 0 && GLOBAL_HOTKEYS_ENABLED.load(Ordering::Relaxed) {
        let kb = &*(l_param as *const KBDLLHOOKSTRUCT);
        let vk = kb.vkCode;
        if vk == VK_LEFT || vk == VK_RIGHT || vk == VK_UP || vk == VK_DOWN {
            let is_up = w_param == WM_KEYUP || w_param == WM_SYSKEYUP;
            let is_down = w_param == WM_KEYDOWN as usize || w_param == WM_SYSKEYDOWN as usize;
            if is_up {
                match vk {
                    VK_LEFT => HOOK_LEFT_LATCH.store(false, Ordering::Relaxed),
                    VK_RIGHT => HOOK_RIGHT_LATCH.store(false, Ordering::Relaxed),
                    VK_UP => HOOK_UP_LATCH.store(false, Ordering::Relaxed),
                    VK_DOWN => HOOK_DOWN_LATCH.store(false, Ordering::Relaxed),
                    _ => {}
                }
            } else if is_down {
                let ctrl = (GetAsyncKeyState(VK_CONTROL) as u16 & 0x8000) != 0;
                let alt = (GetAsyncKeyState(VK_MENU) as u16 & 0x8000) != 0;
                let shift = (GetAsyncKeyState(VK_SHIFT_KEY) as u16 & 0x8000) != 0;
                let win = (GetAsyncKeyState(VK_LWIN_KEY) as u16 & 0x8000) != 0
                    || (GetAsyncKeyState(VK_RWIN_KEY) as u16 & 0x8000) != 0;
                if ctrl && alt && !shift && !win {
                    let (already, code) = match vk {
                        VK_LEFT => (HOOK_LEFT_LATCH.swap(true, Ordering::SeqCst), -1),
                        VK_RIGHT => (HOOK_RIGHT_LATCH.swap(true, Ordering::SeqCst), 1),
                        VK_UP => (HOOK_UP_LATCH.swap(true, Ordering::SeqCst), 10),
                        _ => (HOOK_DOWN_LATCH.swap(true, Ordering::SeqCst), -10),
                    };
                    if !already {
                        if let Some(cb) = HOOK_CALLBACK.get() {
                            let cb_clone = Arc::clone(cb);
                            thread::spawn(move || cb_clone(code));
                        }
                    }
                }
            }
        }
    }
    CallNextHookEx(null_mut(), n_code, w_param, l_param)
}

/// Installs a dedicated 0%-CPU non-exclusive `Ctrl + Alt + Left/Right Arrow` listener thread
/// so BOTH `hwinfo-oled.exe` and `modo-smartphone.exe` receive `Ctrl+Alt+Flecha` reliably
/// without Win32 `RegisterHotKey` single-process exclusivity conflicts!
pub fn spawn_ctrl_alt_arrow_hook<F>(on_step: F)
where
    F: Fn(i32) + Send + Sync + 'static,
{
    let _ = HOOK_CALLBACK.set(Arc::new(on_step));
    let _ = thread::Builder::new()
        .name("CtrlAltArrowHook".to_string())
        .spawn(move || unsafe {
            let h_hook = SetWindowsHookExW(WH_KEYBOARD_LL, Some(ctrl_alt_arrow_ll_proc), null_mut(), 0);
            if h_hook.is_null() {
                return;
            }
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, null_mut(), 0, 0) > 0 {
                let _ = TranslateMessage(&msg);
                let _ = DispatchMessageW(&msg);
            }
            let _ = UnhookWindowsHookEx(h_hook);
        });
}

/// Fast ~5 µs kernel check whether another named singleton mutex (e.g. Modo Smartphone) is currently open.
pub fn is_named_mutex_present(mutex_name: &str) -> bool {
    unsafe {
        let w = to_wide(mutex_name);
        let h = OpenMutexW(SYNCHRONIZE, 0, w.as_ptr());
        if !h.is_null() {
            let _ = CloseHandle(h);
            true
        } else {
            false
        }
    }
}

// =============================================================================
// WINMM WAVEOUT + FFMPEG LIVE RTSP AUDIO MONITOR (PC SPEAKERS)
// =============================================================================

const WAVE_MAPPER: u32 = 0xFFFF_FFFF;
const WAVE_FORMAT_PCM: u16 = 1;
const WHDR_DONE: u32 = 0x0000_0001;
const WHDR_PREPARED: u32 = 0x0000_0002;

#[repr(C)]
struct WAVEFORMATEX {
    wFormatTag: u16,
    nChannels: u16,
    nSamplesPerSec: u32,
    nAvgBytesPerSec: u32,
    nBlockAlign: u16,
    wBitsPerSample: u16,
    cbSize: u16,
}

#[repr(C)]
struct WAVEHDR {
    lpData: *mut u8,
    dwBufferLength: u32,
    dwBytesRecorded: u32,
    dwUser: usize,
    dwFlags: u32,
    dwLoops: u32,
    lpNext: *mut WAVEHDR,
    reserved: usize,
}

#[link(name = "winmm")]
extern "system" {
    fn waveOutOpen(
        phwo: *mut HANDLE,
        uDeviceID: u32,
        pwfx: *const WAVEFORMATEX,
        dwCallback: usize,
        dwInstance: usize,
        fdwOpen: u32,
    ) -> u32;
    fn waveOutPrepareHeader(hwo: HANDLE, pwh: *mut WAVEHDR, cbwh: u32) -> u32;
    fn waveOutUnprepareHeader(hwo: HANDLE, pwh: *mut WAVEHDR, cbwh: u32) -> u32;
    fn waveOutWrite(hwo: HANDLE, pwh: *mut WAVEHDR, cbwh: u32) -> u32;
    fn waveOutReset(hwo: HANDLE) -> u32;
    fn waveOutClose(hwo: HANDLE) -> u32;
}

const AUDIO_CHUNK_BYTES: usize = 7056; // ~40 ms @ 44.1 kHz 16-bit stereo
const AUDIO_RING_SLOTS: usize = 14;

struct PinnedAudioBlock {
    buf: Box<[u8; AUDIO_CHUNK_BYTES]>,
    hdr: Box<WAVEHDR>,
    in_flight: bool,
}

impl PinnedAudioBlock {
    fn new() -> Self {
        Self {
            buf: Box::new([0u8; AUDIO_CHUNK_BYTES]),
            hdr: Box::new(WAVEHDR {
                lpData: null_mut(),
                dwBufferLength: 0,
                dwBytesRecorded: 0,
                dwUser: 0,
                dwFlags: 0,
                dwLoops: 0,
                lpNext: null_mut(),
                reserved: 0,
            }),
            in_flight: false,
        }
    }
}

pub struct RtspPcAudioMonitor {
    active_url: String,
    stop_flag: Option<Arc<AtomicBool>>,
    child_pid: Arc<Mutex<Option<u32>>>,
    worker: Option<JoinHandle<()>>,
    finished_flag: Arc<AtomicBool>,
    last_attempt: Instant,
}

impl RtspPcAudioMonitor {
    pub fn new() -> Self {
        Self {
            active_url: String::new(),
            stop_flag: None,
            child_pid: Arc::new(Mutex::new(None)),
            worker: None,
            finished_flag: Arc::new(AtomicBool::new(false)),
            last_attempt: Instant::now() - Duration::from_secs(30),
        }
    }

    pub fn stop(&mut self) {
        self.active_url.clear();
        if let Some(st) = self.stop_flag.take() {
            st.store(true, Ordering::SeqCst);
        }
        let pid_opt = self.child_pid.lock().ok().and_then(|mut g| g.take());
        let worker_opt = self.worker.take();
        if pid_opt.is_some() || worker_opt.is_some() {
            thread::spawn(move || {
                if let Some(pid) = pid_opt {
                    unsafe {
                        let h = OpenProcess(PROCESS_TERMINATE, 0, pid);
                        if !h.is_null() {
                            let _ = TerminateProcess(h, 0);
                            let _ = CloseHandle(h);
                        }
                    }
                }
                if let Some(w) = worker_opt {
                    let _ = w.join();
                }
            });
        }
    }

    /// Synchronizes PC speaker output with `desired_rtsp_url` (`None` = immediately muted!).
    pub fn sync(&mut self, desired_rtsp_url: Option<&str>, fallback_url: Option<&str>) {
        let Some(url) = desired_rtsp_url.map(str::trim).filter(|s| !s.is_empty()) else {
            if self.stop_flag.is_some() || !self.active_url.is_empty() {
                self.stop();
            }
            return;
        };

        if self.active_url == url {
            if !self.finished_flag.load(Ordering::Relaxed) {
                return;
            }
            // If stream had no audio track (or dropped), wait 14s before gently re-probing
            if self.last_attempt.elapsed() < Duration::from_secs(14) {
                return;
            }
        }

        self.stop();
        let Some(ffmpeg) = find_ffmpeg_exe() else {
            return;
        };

        self.active_url = url.to_string();
        self.last_attempt = Instant::now();
        let stop = Arc::new(AtomicBool::new(false));
        let done = Arc::new(AtomicBool::new(false));
        let pid_slot = Arc::new(Mutex::new(None));

        self.stop_flag = Some(Arc::clone(&stop));
        self.finished_flag = Arc::clone(&done);
        self.child_pid = Arc::clone(&pid_slot);

        let primary = url.to_string();
        let fb = fallback_url
            .map(str::trim)
            .filter(|s| !s.is_empty() && *s != url)
            .map(str::to_string);

        self.worker = Some(thread::spawn(move || {
            run_rtsp_waveout_loop(&ffmpeg, &primary, fb.as_deref(), &stop, &pid_slot);
            done.store(true, Ordering::SeqCst);
        }));
    }
}

impl Drop for RtspPcAudioMonitor {
    fn drop(&mut self) {
        self.stop();
    }
}

fn run_rtsp_waveout_loop(
    ffmpeg: &Path,
    primary_url: &str,
    fallback_url: Option<&str>,
    stop: &AtomicBool,
    pid_slot: &Mutex<Option<u32>>,
) {
    let mut candidates = vec![primary_url];
    if let Some(f) = fallback_url {
        candidates.push(f);
    }

    for cand in candidates {
        if stop.load(Ordering::Relaxed) {
            break;
        }
        let mut cmd = Command::new(ffmpeg);
        cmd.args(["-hide_banner", "-loglevel", "error"]);
        let low = cand.to_ascii_lowercase();
        if low.starts_with("rtsp://") || low.starts_with("rtsps://") {
            cmd.args(["-rtsp_transport", "tcp", "-timeout", "7000000"]);
        }
        cmd.args([
            "-fflags",
            "nobuffer+discardcorrupt",
            "-flags",
            "low_delay",
            "-probesize",
            "65536",
            "-analyzeduration",
            "500000",
            "-i",
            cand,
            "-vn",
            "-sn",
            "-ac",
            "2",
            "-ar",
            "44100",
            "-f",
            "s16le",
            "-",
        ])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW);

        let Ok(mut child) = cmd.spawn() else {
            continue;
        };
        crate::direct_hw::assign_child_to_kill_on_close_job(&child);
        if let Ok(mut g) = pid_slot.lock() {
            *g = Some(child.id());
        }

        let mut played_any = false;
        if let Some(mut stdout) = child.stdout.take() {
            let mut hwo: HANDLE = null_mut();
            let wfx = WAVEFORMATEX {
                wFormatTag: WAVE_FORMAT_PCM,
                nChannels: 2,
                nSamplesPerSec: 44100,
                nAvgBytesPerSec: 44100 * 4,
                nBlockAlign: 4,
                wBitsPerSample: 16,
                cbSize: 0,
            };

            let opened = unsafe { waveOutOpen(&mut hwo, WAVE_MAPPER, &wfx, 0, 0, 0) == 0 && !hwo.is_null() };
            if opened {
                let mut ring: Vec<PinnedAudioBlock> = (0..AUDIO_RING_SLOTS)
                    .map(|_| PinnedAudioBlock::new())
                    .collect();
                let mut cursor = 0usize;
                let mut read_buf = [0u8; AUDIO_CHUNK_BYTES];

                while !stop.load(Ordering::Relaxed) {
                    let mut filled = 0usize;
                    while filled < AUDIO_CHUNK_BYTES && !stop.load(Ordering::Relaxed) {
                        match stdout.read(&mut read_buf[filled..]) {
                            Ok(0) => break,
                            Ok(n) => filled += n,
                            Err(ref e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
                            Err(_) => break,
                        }
                    }
                    // Align to 4-byte stereo 16-bit PCM frame boundary
                    filled &= !3;
                    if filled == 0 || stop.load(Ordering::Relaxed) {
                        break;
                    }
                    played_any = true;

                    // Wait up to 120ms for next ring slot to finish playing
                    let mut wait_spins = 0;
                    while !stop.load(Ordering::Relaxed) {
                        let slot = &mut ring[cursor];
                        if !slot.in_flight || (slot.hdr.dwFlags & WHDR_DONE) != 0 {
                            if slot.in_flight {
                                unsafe {
                                    let _ = waveOutUnprepareHeader(
                                        hwo,
                                        &mut *slot.hdr as *mut WAVEHDR,
                                        std::mem::size_of::<WAVEHDR>() as u32,
                                    );
                                }
                                slot.in_flight = false;
                            }
                            slot.buf[..filled].copy_from_slice(&read_buf[..filled]);
                            slot.hdr.lpData = slot.buf.as_mut_ptr();
                            slot.hdr.dwBufferLength = filled as u32;
                            slot.hdr.dwFlags = 0;
                            unsafe {
                                if waveOutPrepareHeader(
                                    hwo,
                                    &mut *slot.hdr as *mut WAVEHDR,
                                    std::mem::size_of::<WAVEHDR>() as u32,
                                ) == 0
                                {
                                    if waveOutWrite(
                                        hwo,
                                        &mut *slot.hdr as *mut WAVEHDR,
                                        std::mem::size_of::<WAVEHDR>() as u32,
                                    ) == 0
                                    {
                                        slot.in_flight = true;
                                    } else {
                                        let _ = waveOutUnprepareHeader(
                                            hwo,
                                            &mut *slot.hdr as *mut WAVEHDR,
                                            std::mem::size_of::<WAVEHDR>() as u32,
                                        );
                                    }
                                }
                            }
                            cursor = (cursor + 1) % AUDIO_RING_SLOTS;
                            break;
                        }
                        wait_spins += 1;
                        if wait_spins > 24 {
                            // Drop 1 chunk rather than building latency if audio device lagged
                            cursor = (cursor + 1) % AUDIO_RING_SLOTS;
                            break;
                        }
                        thread::sleep(Duration::from_millis(5));
                    }
                }

                unsafe {
                    let _ = waveOutReset(hwo);
                    for slot in &mut ring {
                        if slot.in_flight || (slot.hdr.dwFlags & WHDR_PREPARED) != 0 {
                            let _ = waveOutUnprepareHeader(
                                hwo,
                                &mut *slot.hdr as *mut WAVEHDR,
                                std::mem::size_of::<WAVEHDR>() as u32,
                            );
                            slot.in_flight = false;
                        }
                    }
                    let _ = waveOutClose(hwo);
                }
            }
        }

        let _ = child.kill();
        let _ = child.wait();
        if let Ok(mut g) = pid_slot.lock() {
            *g = None;
        }
        if played_any {
            break;
        }
    }
}

fn find_ffmpeg_exe() -> Option<PathBuf> {
    let fixed = PathBuf::from("C:\\Program Files\\TRCCCAP\\ffmpeg.exe");
    if fixed.exists() {
        return Some(fixed);
    }
    if Command::new("ffmpeg")
        .arg("-version")
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
    {
        return Some(PathBuf::from("ffmpeg"));
    }
    let _ = null::<c_void>();
    None
}
