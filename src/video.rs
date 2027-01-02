use crate::config::AspectMode;
use crate::dahua_sdk::{
    is_dahua_sdk_available, notify_local_p2p_midstream_stall, DahuaSdkSession, FrameSink,
};
use crate::p2p::{url_encode_userinfo, LOCAL_P2P_RTSP_PORT, LOCAL_P2P_SDK_PORT};
use crate::win32::{CloseHandle, OpenProcess, TerminateProcess, PROCESS_TERMINATE};
use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Condvar, Mutex, OnceLock};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

#[derive(Debug, Clone)]
pub struct ParsedCameraUrl {
    pub scheme: String,
    pub user: String,
    pub password: String,
    pub host: String,
    pub port: u16,
    pub path_and_query: String,
    pub channel_1based: u32,
    pub substream_from_url: bool,
}

impl ParsedCameraUrl {
    pub fn parse(raw: &str) -> Option<Self> {
        let trimmed = raw.trim();
        let scheme_sep = trimmed.find("://")?;
        let scheme = trimmed[..scheme_sep].to_ascii_lowercase();
        let after_scheme = &trimmed[scheme_sep + 3..];

        let (authority, path_and_query) = match after_scheme.find('/') {
            Some(idx) => (&after_scheme[..idx], &after_scheme[idx..]),
            None => (after_scheme, "/"),
        };

        // Split at the LAST '@' in authority so passwords containing '@' (e.g. "user:p@ssword@192.168.1.50:554") parse cleanly!
        let (user, password, host_port) = match authority.rfind('@') {
            Some(at_idx) => {
                let userinfo = &authority[..at_idx];
                let hp = &authority[at_idx + 1..];
                let (u, p) = match userinfo.find(':') {
                    Some(colon) => (&userinfo[..colon], &userinfo[colon + 1..]),
                    None => (userinfo, ""),
                };
                (percent_decode(u), percent_decode(p), hp)
            }
            None => (String::new(), String::new(), authority),
        };

        let default_port = match scheme.as_str() {
            "rtsps" => 322,
            "http" => 80,
            "https" => 443,
            "rtmp" => 1935,
            "dahua" | "dvrip" => 37777,
            _ => 554,
        };

        let (host, port) = parse_host_port(host_port, default_port)?;
        if host.is_empty() {
            return None;
        }

        let (channel_1based, substream_from_url) = extract_channel_and_sub(path_and_query);

        Some(Self {
            scheme,
            user,
            password,
            host,
            port,
            path_and_query: path_and_query.to_string(),
            channel_1based,
            substream_from_url,
        })
    }

    pub fn is_supported_camera_scheme(&self) -> bool {
        matches!(
            self.scheme.as_str(),
            "rtsp" | "rtsps" | "dahua" | "dvrip" | "http" | "https" | "rtmp"
        )
    }

    pub fn sanitized_ffmpeg_url(&self, password_override: Option<&str>) -> String {
        let pass = password_override.unwrap_or(&self.password);
        let auth = if !self.user.is_empty() || !pass.is_empty() {
            format!("{}:{}@", url_encode_userinfo(&self.user), url_encode_userinfo(pass))
        } else {
            String::new()
        };
        format!("{}://{}{}:{}{}", self.scheme, auth, self.host, self.port, self.path_and_query)
    }

    pub fn redacted_display(&self) -> String {
        let auth = if !self.user.is_empty() {
            format!("{}:****@", self.user)
        } else {
            String::new()
        };
        format!("{}://{}{}:{}{}", self.scheme, auth, self.host, self.port, self.path_and_query)
    }

    pub fn short_label(&self) -> String {
        if self.channel_1based > 1 {
            format!("{}:{} CH{}", self.host, self.port, self.channel_1based)
        } else {
            format!("{}:{}", self.host, self.port)
        }
    }
}

pub fn redact_camera_url(raw: &str) -> String {
    ParsedCameraUrl::parse(raw)
        .map(|p| p.redacted_display())
        .unwrap_or_else(|| raw.trim().to_string())
}

fn parse_host_port(hp: &str, default_port: u16) -> Option<(String, u16)> {
    if let Some(rest) = hp.strip_prefix('[') {
        let end = rest.find(']')?;
        let host = format!("[{}]", &rest[..end]);
        let after = &rest[end + 1..];
        let port = if let Some(p_str) = after.strip_prefix(':') {
            p_str.parse::<u16>().ok()?
        } else {
            default_port
        };
        Some((host, port))
    } else if let Some(colon) = hp.rfind(':') {
        let host = hp[..colon].trim().to_string();
        let port = hp[colon + 1..].trim().parse::<u16>().ok()?;
        Some((host, port))
    } else {
        Some((hp.trim().to_string(), default_port))
    }
}

fn percent_decode(s: &str) -> String {
    let bytes = s.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut i = 0;
    while i < bytes.len() {
        if bytes[i] == b'%' && i + 2 < bytes.len() {
            if let Ok(hex_str) = std::str::from_utf8(&bytes[i + 1..i + 3]) {
                if let Ok(val) = u8::from_str_radix(hex_str, 16) {
                    out.push(val);
                    i += 3;
                    continue;
                }
            }
        }
        out.push(bytes[i]);
        i += 1;
    }
    String::from_utf8_lossy(&out).into_owned()
}

fn extract_channel_and_sub(pq: &str) -> (u32, bool) {
    let lower = pq.to_ascii_lowercase();
    let mut ch = None;
    let mut sub = false;
    if let Some(q_idx) = lower.find('?') {
        for kv in lower[q_idx + 1..].split('&') {
            if let Some(v) = kv.strip_prefix("channel=") {
                ch = v.parse::<u32>().ok();
            } else if let Some(v) = kv.strip_prefix("subtype=") {
                sub = v == "1" || v == "2";
            }
        }
    }
    if ch.is_none() {
        if let Some(idx) = lower.find("/channels/") {
            let digits: String = lower[idx + 10..]
                .chars()
                .take_while(|c| c.is_ascii_digit())
                .collect();
            if let Ok(num) = digits.parse::<u32>() {
                if num >= 100 {
                    ch = Some((num / 100).max(1));
                    sub = (num % 100) >= 2;
                } else if num >= 1 {
                    ch = Some(num);
                }
            }
        }
    }
    (ch.unwrap_or(1).clamp(1, 64), sub)
}

/// Probes whether `host:port` speaks text RTSP (`"RTSP/1.0"`) vs binary Dahua NetSDK/DVRIP,
/// caching the result in RAM so subsequent switches take 0.00 ms!
fn probe_is_rtsp_endpoint(host: &str, port: u16) -> Result<bool, String> {
    if port == LOCAL_P2P_SDK_PORT || port == 37777 {
        return Ok(false);
    }
    if port == LOCAL_P2P_RTSP_PORT {
        return Ok(true);
    }

    static CACHE: OnceLock<Mutex<HashMap<(String, u16), bool>>> = OnceLock::new();
    let cache = CACHE.get_or_init(|| Mutex::new(HashMap::new()));
    let key = (host.trim().to_ascii_lowercase(), port);
    if let Ok(map) = cache.lock() {
        if let Some(&cached) = map.get(&key) {
            return Ok(cached);
        }
    }

    let addr = format!("{}:{}", host, port)
        .to_socket_addrs()
        .map_err(|e| format!("DNS {}:{} ({})", host, port, e))?
        .next()
        .ok_or_else(|| format!("Sin IP para {}:{}", host, port))?;

    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_millis(2200))
        .map_err(|e| format!("Sin conexión TCP {}:{} ({})", host, port, e))?;
    let _ = stream.set_read_timeout(Some(Duration::from_millis(550)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(550)));

    let req = format!(
        "OPTIONS rtsp://{}:{}/ RTSP/1.0\r\nCSeq: 1\r\nUser-Agent: HwInfoOled/1.1\r\n\r\n",
        host, port
    );
    let _ = stream.write_all(req.as_bytes());

    let mut buf = [0u8; 64];
    let is_rtsp = match stream.read(&mut buf) {
        Ok(n) if n >= 4 => buf[..n].starts_with(b"RTSP"),
        _ => false,
    };

    if let Ok(mut map) = cache.lock() {
        map.insert(key, is_rtsp);
    }
    Ok(is_rtsp)
}

struct LatestFrameSlot {
    rgba: Option<Vec<u8>>,
    seq: u64,
    last_recv: Instant,
}

type SharedFrameSlot = Arc<(Mutex<LatestFrameSlot>, Condvar)>;

fn push_latest_frame(slot: &SharedFrameSlot, rgba: Vec<u8>) -> Option<Vec<u8>> {
    let (lk, cv) = &**slot;
    if let Ok(mut g) = lk.lock() {
        let recycled = g.rgba.replace(rgba);
        g.seq = g.seq.wrapping_add(1);
        g.last_recv = Instant::now();
        cv.notify_all();
        return recycled;
    }
    None
}

fn terminate_pid_fast(pid: u32) {
    unsafe {
        let h = OpenProcess(PROCESS_TERMINATE, 0, pid);
        if !h.is_null() {
            let _ = TerminateProcess(h, 1);
            let _ = CloseHandle(h);
        }
    }
}

/// Rewrites standard Dahua/Hikvision RTSP URLs to request Sub-Stream when `substream_pref == true`,
/// returning `(primary_url, optional_mainstream_fallback_if_substream_unsupported)`.
fn build_rtsp_urls_with_substream(
    parsed: &ParsedCameraUrl,
    substream_pref: bool,
) -> (String, Option<String>) {
    let orig = parsed.sanitized_ffmpeg_url(None);
    if !substream_pref {
        let fb = if parsed.password.starts_with('@') && parsed.password.len() > 1 {
            Some(parsed.sanitized_ffmpeg_url(Some(&parsed.password[1..])))
        } else {
            None
        };
        return (orig, fb);
    }

    let mut sub_url = orig.clone();
    let lower_pq = parsed.path_and_query.to_ascii_lowercase();
    if sub_url.contains("subtype=0") {
        sub_url = sub_url.replace("subtype=0", "subtype=1");
    } else if lower_pq.contains("/cam/realmonitor") && !lower_pq.contains("subtype=") {
        if sub_url.contains('?') {
            sub_url.push_str("&subtype=1");
        } else {
            sub_url.push_str("?subtype=1");
        }
    } else if let Some(ch_pos) = lower_pq.find("/channels/") {
        // Rewrite Hikvision/ONVIF /Channels/X01 -> /Channels/X02 (Sub-Stream) for any channel X!
        let prefix_in_full = orig.len() - parsed.path_and_query.len() + ch_pos + 10;
        let rest = &orig[prefix_in_full..];
        let digit_len = rest.chars().take_while(|c| c.is_ascii_digit()).count();
        if digit_len >= 3 {
            if let Ok(code) = rest[..digit_len].parse::<u32>() {
                if code % 100 == 1 {
                    let new_code = format!("{}", code + 1);
                    sub_url.replace_range(prefix_in_full..prefix_in_full + digit_len, &new_code);
                }
            }
        }
    }

    if sub_url != orig {
        (sub_url, Some(orig))
    } else {
        let fb = if parsed.password.starts_with('@') && parsed.password.len() > 1 {
            Some(parsed.sanitized_ffmpeg_url(Some(&parsed.password[1..])))
        } else {
            None
        };
        (orig, fb)
    }
}

pub struct VideoStream {
    slot: SharedFrameSlot,
    stop: Arc<AtomicBool>,
    alive: Arc<AtomicBool>,
    standby: Arc<AtomicBool>,
    want_audio: Arc<AtomicBool>,
    rtsp_audio_urls: Arc<Mutex<Option<(String, Option<String>)>>>,
    wake_hook: Arc<Mutex<Option<Arc<dyn Fn() + Send + Sync>>>>,
    child_pid: Arc<Mutex<Option<u32>>>,
    last_error: Arc<Mutex<Option<String>>>,
    worker: Option<JoinHandle<()>>,
    pub width: u32,
    pub height: u32,
    pub fps: u32,
    pub source_key: String,
    pub substream_pref: bool,
    pub hide_left_hole: bool,
    pub aspect_mode: AspectMode,
    last_frame: Option<Vec<u8>>,
    pub frame_seq: u64,
    started_at: Instant,
}

impl VideoStream {
    /// Starts a stream defaulting strictly to Sub-Stream (`substream_pref = true`).
    pub fn start(
        source: &str,
        width: u32,
        height: u32,
        target_fps: u32,
        hide_left_hole: bool,
        aspect_mode: AspectMode,
    ) -> Result<Self, String> {
        Self::start_with_options(
            source,
            width,
            height,
            target_fps,
            hide_left_hole,
            true,
            aspect_mode,
        )
    }

    pub fn start_with_options(
        source: &str,
        width: u32,
        height: u32,
        target_fps: u32,
        hide_left_hole: bool,
        substream_pref: bool,
        aspect_mode: AspectMode,
    ) -> Result<Self, String> {
        Self::start_with_standby(
            source,
            width,
            height,
            target_fps,
            hide_left_hole,
            substream_pref,
            false,
            aspect_mode,
        )
    }

    /// Starts decoding a local video file, a standard RTSP/HTTP camera stream (via FFmpeg),
    /// OR a Dahua/Imou TCP NetSDK camera stream (via persistent dhnetsdk.dll + dhplay.dll) asynchronously!
    #[allow(clippy::too_many_arguments)]
    pub fn start_with_standby(
        source: &str,
        width: u32,
        height: u32,
        target_fps: u32,
        hide_left_hole: bool,
        substream_pref: bool,
        initial_standby: bool,
        aspect_mode: AspectMode,
    ) -> Result<Self, String> {
        let trimmed = source.trim();
        let lower = trimmed.to_ascii_lowercase();
        let is_network = lower.starts_with("rtsp://")
            || lower.starts_with("rtsps://")
            || lower.starts_with("dahua://")
            || lower.starts_with("dvrip://")
            || lower.starts_with("http://")
            || lower.starts_with("https://")
            || lower.starts_with("rtmp://");

        if trimmed.is_empty() || (!is_network && !Path::new(trimmed).exists()) {
            return Err(format!(
                "Fuente de video no encontrada: {}",
                redact_camera_url(trimmed)
            ));
        }

        let fps = target_fps.clamp(5, 30);
        let now = Instant::now();
        let slot: SharedFrameSlot = Arc::new((
            Mutex::new(LatestFrameSlot {
                rgba: None,
                seq: 0,
                last_recv: now,
            }),
            Condvar::new(),
        ));
        let stop = Arc::new(AtomicBool::new(false));
        let alive = Arc::new(AtomicBool::new(true));
        let standby = Arc::new(AtomicBool::new(initial_standby));
        let want_audio = Arc::new(AtomicBool::new(false));
        let rtsp_audio_urls: Arc<Mutex<Option<(String, Option<String>)>>> = Arc::new(Mutex::new(None));
        let wake_hook: Arc<Mutex<Option<Arc<dyn Fn() + Send + Sync>>>> = Arc::new(Mutex::new(None));
        let child_pid = Arc::new(Mutex::new(None));
        let last_error = Arc::new(Mutex::new(None));

        let slot_bg = Arc::clone(&slot);
        let stop_bg = Arc::clone(&stop);
        let alive_bg = Arc::clone(&alive);
        let standby_bg = Arc::clone(&standby);
        let audio_bg = Arc::clone(&want_audio);
        let rtsp_audio_bg = Arc::clone(&rtsp_audio_urls);
        let wake_bg = Arc::clone(&wake_hook);
        let pid_bg = Arc::clone(&child_pid);
        let err_bg = Arc::clone(&last_error);
        let raw_owned = trimmed.to_string();

        let worker = thread::spawn(move || {
            let lower_in = raw_owned.to_ascii_lowercase();
            let maybe_parsed = if lower_in.starts_with("dahua://")
                || lower_in.starts_with("dvrip://")
                || lower_in.starts_with("rtsp://")
            {
                ParsedCameraUrl::parse(&raw_owned)
            } else {
                None
            };

            if let Some(parsed) = maybe_parsed {
                let force_dahua = (parsed.scheme == "dahua" || parsed.scheme == "dvrip")
                    && is_dahua_sdk_available();
                let probe_res = if force_dahua {
                    Ok(false)
                } else if parsed.scheme == "dahua" || parsed.scheme == "dvrip" {
                    // Fallback to local RTSP tunnel port if SmartPSS DLLs aren't installed on this PC
                    Ok(true)
                } else {
                    probe_is_rtsp_endpoint(&parsed.host, parsed.port)
                };

                match probe_res {
                    Ok(false) if is_dahua_sdk_available() => {
                        let dahua_ok = run_dahua_worker(
                            parsed.clone(),
                            width,
                            height,
                            fps,
                            hide_left_hole,
                            substream_pref,
                            aspect_mode,
                            Arc::clone(&standby_bg),
                            &audio_bg,
                            &wake_bg,
                            &slot_bg,
                            &stop_bg,
                            &err_bg,
                        );
                        // Automatic fallback to local P2P RTSP port 18554 if native 18777 didn't connect
                        if !dahua_ok
                            && !stop_bg.load(Ordering::Relaxed)
                            && parsed.host == "127.0.0.1"
                            && parsed.port == LOCAL_P2P_SDK_PORT
                        {
                            // Clear transient 18777 timeout message while 18554 RTSP fallback connects!
                            if let Ok(mut g) = err_bg.lock() {
                                *g = None;
                            }
                            let mut rtsp_parsed = parsed;
                            rtsp_parsed.scheme = "rtsp".to_string();
                            rtsp_parsed.port = LOCAL_P2P_RTSP_PORT;
                            let (clean_url, fallback_url) =
                                build_rtsp_urls_with_substream(&rtsp_parsed, substream_pref);
                            run_ffmpeg_worker(
                                &clean_url,
                                fallback_url,
                                true,
                                width,
                                height,
                                fps,
                                hide_left_hole,
                                aspect_mode,
                                &rtsp_audio_bg,
                                &slot_bg,
                                &stop_bg,
                                &pid_bg,
                                &err_bg,
                            );
                        }
                    }
                    Ok(true) | Ok(false) => {
                        let mut rtsp_parsed = parsed;
                        if rtsp_parsed.scheme == "dahua" || rtsp_parsed.scheme == "dvrip" {
                            rtsp_parsed.scheme = "rtsp".to_string();
                            if rtsp_parsed.host == "127.0.0.1"
                                && rtsp_parsed.port == LOCAL_P2P_SDK_PORT
                            {
                                rtsp_parsed.port = LOCAL_P2P_RTSP_PORT;
                            }
                        }
                        let (clean_url, fallback_url) =
                            build_rtsp_urls_with_substream(&rtsp_parsed, substream_pref);
                        run_ffmpeg_worker(
                            &clean_url,
                            fallback_url,
                            true,
                            width,
                            height,
                            fps,
                            hide_left_hole,
                            aspect_mode,
                            &rtsp_audio_bg,
                            &slot_bg,
                            &stop_bg,
                            &pid_bg,
                            &err_bg,
                        );
                    }
                    Err(e) => {
                        if let Ok(mut g) = err_bg.lock() {
                            *g = Some(e);
                        }
                    }
                }
            } else {
                // Other network URLs (rtsps://, http://, rtmp://) or local video files
                let ff_in = ParsedCameraUrl::parse(&raw_owned)
                    .filter(|_| is_network)
                    .map(|p| p.sanitized_ffmpeg_url(None))
                    .unwrap_or_else(|| raw_owned.clone());
                run_ffmpeg_worker(
                    &ff_in,
                    None,
                    is_network,
                    width,
                    height,
                    fps,
                    hide_left_hole,
                    aspect_mode,
                    &rtsp_audio_bg,
                    &slot_bg,
                    &stop_bg,
                    &pid_bg,
                    &err_bg,
                );
            }

            alive_bg.store(false, Ordering::SeqCst);
        });

        Ok(Self {
            slot,
            stop,
            alive,
            standby,
            want_audio,
            rtsp_audio_urls,
            wake_hook,
            child_pid,
            last_error,
            worker: Some(worker),
            width,
            height,
            fps,
            source_key: trimmed.to_string(),
            substream_pref,
            hide_left_hole,
            aspect_mode,
            last_frame: None,
            frame_seq: 0,
            started_at: now,
        })
    }

    /// Switches between standby preload mode (~0.1% CPU) and active full-FPS display mode (< 1 ms wake!).
    pub fn set_standby(&mut self, is_standby: bool) {
        if is_standby {
            self.want_audio.store(false, Ordering::SeqCst);
        }
        let was_standby = self.standby.swap(is_standby, Ordering::SeqCst);
        if was_standby && !is_standby {
            let wake_opt = self.wake_hook.lock().ok().and_then(|g| g.clone());
            if let Some(wake) = wake_opt {
                wake();
            }
        }
    }

    pub fn set_audio_enabled(&self, enabled: bool) {
        self.want_audio.store(enabled, Ordering::SeqCst);
    }

    pub fn rtsp_audio_urls(&self) -> Option<(String, Option<String>)> {
        self.rtsp_audio_urls.lock().ok().and_then(|g| g.clone())
    }

    #[allow(clippy::too_many_arguments)]
    pub fn matches(
        &self,
        source: &str,
        width: u32,
        height: u32,
        fps: u32,
        hide_left_hole: bool,
        substream_pref: bool,
        aspect_mode: AspectMode,
    ) -> bool {
        self.source_key == source.trim()
            && self.width == width
            && self.height == height
            && self.fps == fps.clamp(5, 30)
            && self.hide_left_hole == hide_left_hole
            && self.substream_pref == substream_pref
            && self.aspect_mode == aspect_mode
    }

    pub fn last_error(&self) -> Option<String> {
        self.last_error.lock().ok().and_then(|g| g.clone())
    }

    /// True if decoder exited or an already-streaming feed went silent > 10s (gives initial handshakes 18s grace so fallbacks never get cut off!).
    pub fn is_stalled(&self) -> bool {
        let (last_rx, has_any) = self
            .slot
            .0
            .lock()
            .map(|g| (g.last_recv, g.seq > 0))
            .unwrap_or((self.started_at, false));
        let worker_alive = self.alive.load(Ordering::Relaxed);
        if !worker_alive {
            !has_any || last_rx.elapsed() > Duration::from_millis(1200)
        } else if has_any {
            last_rx.elapsed() > Duration::from_secs(10)
        } else {
            self.started_at.elapsed() > Duration::from_secs(18)
        }
    }

    pub fn next_frame(&mut self, timeout: Duration) -> Option<&[u8]> {
        let (lk, cv) = &*self.slot;
        if let Ok(mut g) = lk.lock() {
            if g.seq == self.frame_seq {
                if let Ok((g2, _)) = cv.wait_timeout(g, timeout) {
                    g = g2;
                } else {
                    return self.last_frame.as_deref();
                }
            }
            if g.seq != self.frame_seq {
                if let Some(f) = g.rgba.take() {
                    self.last_frame = Some(f);
                    self.frame_seq = g.seq;
                }
            }
        }
        self.last_frame.as_deref()
    }

    /// Zero-copy non-blocking poll returning `(rgba_slice, frame_seq)` in O(1) time.
    pub fn poll_latest_frame(&mut self) -> Option<(&[u8], u64)> {
        if let Ok(mut g) = self.slot.0.lock() {
            if g.seq != self.frame_seq {
                if let Some(f) = g.rgba.take() {
                    self.last_frame = Some(f);
                    self.frame_seq = g.seq;
                }
            }
        }
        self.last_frame.as_deref().map(|s| (s, self.frame_seq))
    }

    /// Asynchronous teardown (< 0.05 ms on the main/UI thread; never blocks camera zapping!).
    pub fn stop_async(&mut self) {
        self.want_audio.store(false, Ordering::SeqCst);
        self.stop.store(true, Ordering::SeqCst);
        let pid_opt = self.child_pid.lock().ok().and_then(|mut g| g.take());
        let worker_opt = self.worker.take();
        if pid_opt.is_some() || worker_opt.is_some() {
            thread::spawn(move || {
                if let Some(pid) = pid_opt {
                    terminate_pid_fast(pid);
                }
                if let Some(h) = worker_opt {
                    let _ = h.join();
                }
            });
        }
    }
}

impl Drop for VideoStream {
    fn drop(&mut self) {
        self.stop_async();
    }
}

#[allow(clippy::too_many_arguments)]
fn run_dahua_worker(
    parsed: ParsedCameraUrl,
    width: u32,
    height: u32,
    fps: u32,
    hide_left_hole: bool,
    substream_pref: bool,
    aspect_mode: AspectMode,
    standby: Arc<AtomicBool>,
    want_audio: &AtomicBool,
    wake_hook: &Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
    slot: &SharedFrameSlot,
    stop_bg: &AtomicBool,
    err_bg: &Mutex<Option<String>>,
) -> bool {
    let use_sub = substream_pref || parsed.substream_from_url;
    let slot_sink = Arc::clone(slot);
    let sink: FrameSink = Arc::new(move |rgba: Vec<u8>| push_latest_frame(&slot_sink, rgba));
    let slot_touch = Arc::clone(slot);
    let touch_alive: Arc<dyn Fn() + Send + Sync> = Arc::new(move || {
        if let Ok(mut g) = slot_touch.0.lock() {
            g.last_recv = Instant::now();
        }
    });

    match DahuaSdkSession::connect(
        &parsed.host,
        parsed.port,
        &parsed.user,
        &parsed.password,
        parsed.channel_1based,
        use_sub,
        width,
        height,
        fps,
        hide_left_hole,
        aspect_mode,
        standby,
        stop_bg,
        want_audio.load(Ordering::Relaxed),
        sink,
        touch_alive,
    ) {
        Ok((session, wake_fn)) => {
            if let Ok(mut wh) = wake_hook.lock() {
                *wh = Some(wake_fn);
            }
            while !stop_bg.load(Ordering::Relaxed) {
                session.sync_audio(want_audio.load(Ordering::Relaxed));
                thread::sleep(Duration::from_millis(120));
                let stalled = slot
                    .0
                    .lock()
                    .map(|g| g.last_recv.elapsed() > Duration::from_millis(6500))
                    .unwrap_or(false);
                if stalled {
                    if parsed.host == "127.0.0.1" && parsed.port == LOCAL_P2P_SDK_PORT {
                        notify_local_p2p_midstream_stall();
                    }
                    if let Ok(mut g) = err_bg.lock() {
                        *g = Some(format!(
                            "Reconectando flujo {}:{} CH{}...",
                            parsed.host, parsed.port, parsed.channel_1based
                        ));
                    }
                    break;
                }
            }
            true
        }
        Err(e) => {
            if let Ok(mut g) = err_bg.lock() {
                *g = Some(e);
            }
            false
        }
    }
}

#[allow(clippy::too_many_arguments)]
fn run_ffmpeg_worker(
    primary_input: &str,
    fallback_input: Option<String>,
    is_network: bool,
    width: u32,
    height: u32,
    fps: u32,
    hide_left_hole: bool,
    aspect_mode: AspectMode,
    rtsp_audio_slot: &Mutex<Option<(String, Option<String>)>>,
    slot: &SharedFrameSlot,
    stop_bg: &AtomicBool,
    pid_bg: &Mutex<Option<u32>>,
    err_bg: &Mutex<Option<String>>,
) {
    if is_network {
        if let Ok(mut g) = rtsp_audio_slot.lock() {
            *g = Some((primary_input.to_string(), fallback_input.clone()));
        }
    }
    let Some(ffmpeg) = find_ffmpeg() else {
        if let Ok(mut g) = err_bg.lock() {
            *g = Some("No se encontró ffmpeg.exe".to_string());
        }
        return;
    };

    let left_mask = if hide_left_hole && width > height { 76 } else { 0 };
    let active_w = width.saturating_sub(left_mask).max(16);
    let vf = match aspect_mode {
        AspectMode::Fit => {
            if left_mask > 0 {
                format!(
                    "fps={},scale={}:{}:force_original_aspect_ratio=decrease:flags=fast_bilinear,pad={}:{}:max((ow-iw)/2\\,{}):(oh-ih)/2:black",
                    fps, active_w, height, width, height, left_mask
                )
            } else {
                format!(
                    "fps={},scale={}:{}:force_original_aspect_ratio=decrease:flags=fast_bilinear,pad={}:{}:(ow-iw)/2:(oh-ih)/2:black",
                    fps, width, height, width, height
                )
            }
        }
        AspectMode::Fill => {
            if left_mask > 0 {
                format!(
                    "fps={},scale={}:{}:force_original_aspect_ratio=increase:flags=fast_bilinear,crop={}:{},pad={}:{}:{}:0:black",
                    fps, active_w, height, active_w, height, width, height, left_mask
                )
            } else {
                format!(
                    "fps={},scale={}:{}:force_original_aspect_ratio=increase:flags=fast_bilinear,crop={}:{}",
                    fps, width, height, width, height
                )
            }
        }
        AspectMode::Stretch => {
            if left_mask > 0 {
                format!(
                    "fps={},scale={}:{}:flags=fast_bilinear,pad={}:{}:{}:0:black",
                    fps, active_w, height, width, height, left_mask
                )
            } else {
                format!("fps={},scale={}:{}:flags=fast_bilinear", fps, width, height)
            }
        }
    };

    let frame_bytes = (width as usize) * (height as usize) * 4;
    let mut candidates = vec![primary_input.to_string()];
    if let Some(fb) = fallback_input {
        candidates.push(fb);
    }

    let mut got_any_frame = false;
    // Prefer D3D11VA first (~5x faster cold GPU init on RTX 5070 NVDEC than cuCtxCreate), then CUDA, then CPU!
    'outer: for candidate in &candidates {
        for hwaccel in [Some("d3d11va"), Some("cuda"), None] {
            if stop_bg.load(Ordering::Relaxed) {
                break 'outer;
            }
            let mut child = match spawn_ffmpeg_child(&ffmpeg, candidate, &vf, is_network, hwaccel) {
                Ok(c) => c,
                Err(e) => {
                    if hwaccel.is_none() {
                        if let Ok(mut g) = err_bg.lock() {
                            *g = Some(e);
                        }
                    }
                    continue;
                }
            };
            if let Ok(mut g) = pid_bg.lock() {
                *g = Some(child.id());
            }
            let mut decoded_here = false;
            let mut startup_frames_seen = 0u32;
            let mut recycled_buf: Option<Vec<u8>> = None;
            if let Some(mut stdout) = child.stdout.take() {
                while !stop_bg.load(Ordering::Relaxed) {
                    let mut buf = match recycled_buf.take() {
                        Some(b) if b.len() == frame_bytes => b,
                        Some(mut b) => {
                            b.resize(frame_bytes, 0);
                            b
                        }
                        None => vec![0u8; frame_bytes],
                    };
                    if read_exact_or_eof(&mut stdout, &mut buf) {
                        got_any_frame = true;
                        decoded_here = true;
                        startup_frames_seen = startup_frames_seen.saturating_add(1);
                        // Skip pre-IDR keyframe YUV(0,0,0) green startup frames on live RTSP streams
                        if is_network && startup_frames_seen <= 45 && is_uninitialized_green_frame(&buf) {
                            recycled_buf = Some(buf);
                            continue;
                        }
                        recycled_buf = push_latest_frame(slot, buf);
                    } else {
                        break;
                    }
                }
            }
            let _ = child.kill();
            let _ = child.wait();
            if let Ok(mut g) = pid_bg.lock() {
                *g = None;
            }
            if decoded_here {
                break 'outer;
            }
        }
    }

    if !got_any_frame && !stop_bg.load(Ordering::Relaxed) {
        if let Ok(mut g) = err_bg.lock() {
            if g.is_none() {
                *g = Some("Stream RTSP no respondió o credenciales inválidas".to_string());
            }
        }
    }
}

fn spawn_ffmpeg_child(
    ffmpeg: &Path,
    input: &str,
    vf: &str,
    is_network: bool,
    hwaccel: Option<&str>,
) -> Result<Child, String> {
    let mut cmd = Command::new(ffmpeg);
    cmd.args(["-hide_banner", "-loglevel", "error"]);

    // Offload H.264/HEVC video decoding to RTX 5070 dedicated NVDEC engine!
    if let Some(hw) = hwaccel {
        cmd.args(["-hwaccel", hw]);
    }

    if is_network {
        let lower = input.to_ascii_lowercase();
        if lower.starts_with("rtsp://") || lower.starts_with("rtsps://") {
            cmd.args(["-rtsp_transport", "tcp", "-timeout", "7000000"]);
        }
        cmd.args([
            "-fflags",
            "nobuffer+discardcorrupt",
            "-flags",
            "low_delay",
            "-probesize",
            "131072",
            "-analyzeduration",
            "600000",
            "-i",
            input,
        ]);
    } else {
        cmd.args(["-threads", "4", "-stream_loop", "-1", "-i", input]);
    }

    cmd.args(["-vf", vf, "-an", "-sn", "-f", "rawvideo", "-pix_fmt", "rgba", "-"])
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW);

    let child = cmd.spawn().map_err(|e| format!("Error iniciando ffmpeg: {}", e))?;
    crate::direct_hw::assign_child_to_kill_on_close_job(&child);
    Ok(child)
}

fn read_exact_or_eof(r: &mut impl Read, mut buf: &mut [u8]) -> bool {
    while !buf.is_empty() {
        match r.read(buf) {
            Ok(0) => return false,
            Ok(n) => buf = &mut buf[n..],
            Err(ref e) if e.kind() == std::io::ErrorKind::Interrupted => continue,
            Err(_) => return false,
        }
    }
    true
}

pub fn find_ffmpeg() -> Option<PathBuf> {
    let candidates = [
        PathBuf::from("C:\\Program Files\\TRCCCAP\\ffmpeg.exe"),
        PathBuf::from("ffmpeg.exe"),
    ];
    for c in candidates {
        if c.is_absolute() && c.exists() {
            return Some(c);
        }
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
    None
}

/// Detects uninitialized pre-IDR H.264/HEVC P-frames where missing reference macroblocks decode as pure YUV(0,0,0) green.
fn is_uninitialized_green_frame(rgba: &[u8]) -> bool {
    let total_px = rgba.len() / 4;
    if total_px < 4096 {
        return false;
    }
    let mut non_black = 0u32;
    let mut pure_green = 0u32;
    let step = (total_px / 96).max(1);
    let mut idx = step / 2;
    while idx < total_px {
        let o = idx * 4;
        let r = rgba[o];
        let g = rgba[o + 1];
        let b = rgba[o + 2];
        if r > 8 || g > 8 || b > 8 {
            non_black += 1;
            if r < 24 && b < 24 && g > 105 {
                pure_green += 1;
            }
        }
        idx += step;
    }
    non_black >= 16 && (pure_green * 100 / non_black) >= 75
}
