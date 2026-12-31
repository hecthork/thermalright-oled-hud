use crate::config::AspectMode;
use crate::dahua_sdk::DahuaSdkSession;
use crate::p2p::url_encode_userinfo;
use std::io::{Read, Write};
use std::net::{TcpStream, ToSocketAddrs};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{sync_channel, Receiver, SyncSender};
use std::sync::{Arc, Mutex};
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

/// Probes whether `host:port` speaks text RTSP (`"RTSP/1.0"`) vs binary Dahua NetSDK/DVRIP.
fn probe_is_rtsp_endpoint(host: &str, port: u16) -> Result<bool, String> {
    let addr = format!("{}:{}", host, port)
        .to_socket_addrs()
        .map_err(|e| format!("DNS {}:{} ({})", host, port, e))?
        .next()
        .ok_or_else(|| format!("Sin IP para {}:{}", host, port))?;

    let mut stream = TcpStream::connect_timeout(&addr, Duration::from_millis(2800))
        .map_err(|e| format!("Sin conexión TCP {}:{} ({})", host, port, e))?;
    let _ = stream.set_read_timeout(Some(Duration::from_millis(850)));
    let _ = stream.set_write_timeout(Some(Duration::from_millis(850)));

    let req = format!(
        "OPTIONS rtsp://{}:{}/ RTSP/1.0\r\nCSeq: 1\r\nUser-Agent: HwInfoOled/1.0\r\n\r\n",
        host, port
    );
    let _ = stream.write_all(req.as_bytes());

    let mut buf = [0u8; 64];
    match stream.read(&mut buf) {
        Ok(n) if n >= 4 => Ok(buf[..n].starts_with(b"RTSP")),
        _ => Ok(false),
    }
}

pub struct VideoStream {
    rx: Receiver<Vec<u8>>,
    stop: Arc<AtomicBool>,
    alive: Arc<AtomicBool>,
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
    last_recv_instant: Instant,
}

impl VideoStream {
    pub fn start(
        source: &str,
        width: u32,
        height: u32,
        target_fps: u32,
        hide_left_hole: bool,
        aspect_mode: AspectMode,
    ) -> Result<Self, String> {
        Self::start_with_options(source, width, height, target_fps, hide_left_hole, false, aspect_mode)
    }

    /// Starts decoding a local video file, a standard RTSP/HTTP camera stream (via FFmpeg),
    /// OR a Dahua/Imou TCP NetSDK camera stream (via dhnetsdk.dll + dhplay.dll) asynchronously!
    pub fn start_with_options(
        source: &str,
        width: u32,
        height: u32,
        target_fps: u32,
        hide_left_hole: bool,
        substream_pref: bool,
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
            return Err(format!("Fuente de video no encontrada: {}", redact_camera_url(trimmed)));
        }

        let fps = target_fps.clamp(5, 30);
        let (tx, rx) = sync_channel::<Vec<u8>>(2);
        let stop = Arc::new(AtomicBool::new(false));
        let alive = Arc::new(AtomicBool::new(true));
        let child_pid = Arc::new(Mutex::new(None));
        let last_error = Arc::new(Mutex::new(None));

        let stop_bg = Arc::clone(&stop);
        let alive_bg = Arc::clone(&alive);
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
                let is_local_p2p = parsed.host == "127.0.0.1" && parsed.port == 18554;
                let force_dahua = parsed.scheme == "dahua" || parsed.scheme == "dvrip";
                let probe_res = if force_dahua {
                    Ok(false)
                } else if is_local_p2p {
                    Ok(true)
                } else {
                    probe_is_rtsp_endpoint(&parsed.host, parsed.port)
                };

                match probe_res {
                    Ok(false) => {
                        // Dahua / Imou binary NetSDK TCP port (e.g. 37777 / 40777)
                        run_dahua_worker(
                            parsed,
                            width,
                            height,
                            fps,
                            hide_left_hole,
                            substream_pref,
                            aspect_mode,
                            &tx,
                            &stop_bg,
                            &err_bg,
                        );
                    }
                    Ok(true) => {
                        // Standard RTSP server: percent-encode credentials for FFmpeg
                        let mut clean_url = parsed.sanitized_ffmpeg_url(None);
                        if substream_pref && parsed.path_and_query.contains("subtype=0") {
                            clean_url = clean_url.replace("subtype=0", "subtype=1");
                        } else if substream_pref && parsed.path_and_query.to_ascii_lowercase().ends_with("/channels/101") {
                            let base_len = clean_url.len() - 3;
                            clean_url.replace_range(base_len.., "102");
                        }
                        let fallback_url = if parsed.password.starts_with('@') && parsed.password.len() > 1 {
                            Some(parsed.sanitized_ffmpeg_url(Some(&parsed.password[1..])))
                        } else {
                            None
                        };
                        run_ffmpeg_worker(
                            &clean_url,
                            fallback_url,
                            true,
                            width,
                            height,
                            fps,
                            hide_left_hole,
                            aspect_mode,
                            &tx,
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
                    &tx,
                    &stop_bg,
                    &pid_bg,
                    &err_bg,
                );
            }

            alive_bg.store(false, Ordering::SeqCst);
        });

        Ok(Self {
            rx,
            stop,
            alive,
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
            last_recv_instant: Instant::now(),
        })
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

    /// True if decoder exited or no frame has arrived for > 11 seconds (triggers automatic reconnect).
    pub fn is_stalled(&self) -> bool {
        (!self.alive.load(Ordering::Relaxed)
            && self.rx.try_recv().is_err()
            && self.last_recv_instant.elapsed() > Duration::from_secs(2))
            || self.last_recv_instant.elapsed() > Duration::from_secs(11)
    }

    pub fn next_frame(&mut self, timeout: Duration) -> Option<&[u8]> {
        if let Ok(mut frame) = self.rx.recv_timeout(timeout) {
            while let Ok(newer) = self.rx.try_recv() {
                frame = newer;
            }
            self.last_recv_instant = Instant::now();
            self.frame_seq = self.frame_seq.wrapping_add(1);
            self.last_frame = Some(frame);
        }
        self.last_frame.as_deref()
    }

    /// Non-blocking poll that drains to the newest decoded frame and returns `(rgba_slice, frame_seq)`.
    pub fn poll_latest_frame(&mut self) -> Option<(&[u8], u64)> {
        let mut newest = None;
        while let Ok(frame) = self.rx.try_recv() {
            newest = Some(frame);
        }
        if let Some(f) = newest {
            self.last_recv_instant = Instant::now();
            self.frame_seq = self.frame_seq.wrapping_add(1);
            self.last_frame = Some(f);
        }
        self.last_frame.as_deref().map(|s| (s, self.frame_seq))
    }

    pub fn stop_now(&mut self) {
        self.stop.store(true, Ordering::SeqCst);
        let pid_opt = self.child_pid.lock().ok().and_then(|mut g| g.take());
        if let Some(pid) = pid_opt {
            let _ = Command::new("taskkill")
                .args(["/PID", &pid.to_string(), "/F"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .creation_flags(CREATE_NO_WINDOW)
                .status();
        }
        while self.rx.try_recv().is_ok() {}
        if let Some(h) = self.worker.take() {
            let _ = h.join();
        }
    }
}

impl Drop for VideoStream {
    fn drop(&mut self) {
        self.stop_now();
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
    tx: &SyncSender<Vec<u8>>,
    stop_bg: &AtomicBool,
    err_bg: &Mutex<Option<String>>,
) {
    let (tx_inner, rx_inner) = sync_channel::<Vec<u8>>(2);
    let use_sub = substream_pref || parsed.substream_from_url;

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
        tx_inner,
        &rx_inner,
    ) {
        Ok((_session, first_frame)) => {
            if let Some(f) = first_frame {
                let _ = tx.send(f);
            }
            let mut last_rx = Instant::now();
            while !stop_bg.load(Ordering::Relaxed) {
                match rx_inner.recv_timeout(Duration::from_millis(250)) {
                    Ok(frame) => {
                        last_rx = Instant::now();
                        if tx.send(frame).is_err() {
                            break;
                        }
                    }
                    Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                        if last_rx.elapsed() > Duration::from_secs(10) {
                            if let Ok(mut g) = err_bg.lock() {
                                *g = Some(format!("Stream Dahua sin cuadros en {}:{}", parsed.host, parsed.port));
                            }
                            break;
                        }
                    }
                    Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
                }
            }
        }
        Err(e) => {
            if let Ok(mut g) = err_bg.lock() {
                *g = Some(e);
            }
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
    tx: &SyncSender<Vec<u8>>,
    stop_bg: &AtomicBool,
    pid_bg: &Mutex<Option<u32>>,
    err_bg: &Mutex<Option<String>>,
) {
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
    // Try RTX 5070 hardware decoding first (NVDEC CUDA -> D3D11VA -> CPU fallback) so CPU load stays ~0%!
    'outer: for candidate in &candidates {
        for hwaccel in [Some("cuda"), Some("d3d11va"), None] {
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
            if let Some(mut stdout) = child.stdout.take() {
                while !stop_bg.load(Ordering::Relaxed) {
                    let mut buf = vec![0u8; frame_bytes];
                    if read_exact_or_eof(&mut stdout, &mut buf) {
                        got_any_frame = true;
                        decoded_here = true;
                        startup_frames_seen = startup_frames_seen.saturating_add(1);
                        // Skip pre-IDR keyframe YUV(0,0,0) green startup frames on live RTSP streams
                        if is_network && startup_frames_seen <= 45 && is_uninitialized_green_frame(&buf) {
                            continue;
                        }
                        if tx.send(buf).is_err() {
                            let _ = child.kill();
                            let _ = child.wait();
                            if let Ok(mut g) = pid_bg.lock() {
                                *g = None;
                            }
                            break 'outer;
                        }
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
            "1000000",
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

    cmd.spawn().map_err(|e| format!("Error iniciando ffmpeg: {}", e))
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
