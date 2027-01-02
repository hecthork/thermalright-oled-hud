use std::fs;
use std::net::{SocketAddr, TcpStream};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
/// Puerto local para protocolo binario nativo Dahua NetSDK / SmartPSS (redirigido a 37777 remoto)
pub const LOCAL_P2P_SDK_PORT: u16 = 18777;
/// Puerto local para protocolo RTSP estándar de respaldo (redirigido a 554 remoto)
pub const LOCAL_P2P_RTSP_PORT: u16 = 18554;

#[derive(Debug, Clone)]
pub struct CameraChannel {
    /// 1-based Dahua RTSP channel number (1..=16)
    pub channel_num: u32,
    pub name: String,
}

pub struct DahuaP2pTunnel {
    child: Option<Child>,
    shared_external: bool,
    sdk_ready: AtomicBool,
    pub serial: String,
    pub sdk_port: u16,
    pub local_port: u16,
}

impl DahuaP2pTunnel {
    pub fn start(serial: &str) -> Result<Self, String> {
        let serial = serial.trim();
        if serial.is_empty() {
            return Err("nvr_serial está vacío en config.toml".to_string());
        }

        // First reap any dead-parent orphan dh-fwd.exe left behind by forced restarts/updates!
        crate::direct_hw::cleanup_orphan_dh_fwd_processes();

        // If our companion app (modo-smartphone.exe) already owns an active dh-fwd.exe on 18777,
        // share 18777/18554 peacefully instead of spawning a second conflicting P2P relay!
        let sdk_addr: SocketAddr = format!("127.0.0.1:{}", LOCAL_P2P_SDK_PORT).parse().unwrap();
        if TcpStream::connect_timeout(&sdk_addr, Duration::from_millis(35)).is_ok() {
            return Ok(Self {
                child: None,
                shared_external: true,
                sdk_ready: AtomicBool::new(true),
                serial: serial.to_string(),
                sdk_port: LOCAL_P2P_SDK_PORT,
                local_port: LOCAL_P2P_RTSP_PORT,
            });
        }

        let exe = find_dh_fwd().ok_or_else(|| "No se encontró dh-fwd.exe junto a hwinfo-oled.exe".to_string())?;

        // Prevent dh-fwd.exe from continuously writing dh-fwd.log to SSD/HDD (0-byte read-only guard)
        silence_dh_fwd_disk_log(&exe);

        // Single P2P session (-mt 1) preserves Dahua DVRIP SessionID affinity across multiple concurrent
        // realms, with a fast 6s PTCP heartbeat (-hb 6s) to detect upstream cloud relay drops quickly.
        let port_spec = format!(
            "{},{}:37777,554",
            LOCAL_P2P_SDK_PORT, LOCAL_P2P_RTSP_PORT
        );
        let child = Command::new(&exe)
            .args([
                serial,
                "-y",
                "-hb",
                "6s",
                "-p",
                &port_spec,
                "-mt",
                "1",
                "--app",
                "smartpss",
            ])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| format!("No se pudo iniciar dh-fwd.exe: {}", e))?;

        // Guarantee kernel-enforced termination of dh-fwd.exe if hwinfo-oled ever exits or crashes!
        crate::direct_hw::assign_child_to_kill_on_close_job(&child);

        // Brief non-blocking check (~250ms max) for local listener bind so UI/OLED loop never stalls;
        // background camera workers connect asynchronously as soon as P2P handshake completes.
        let mut initially_ready = false;
        let deadline = Instant::now() + Duration::from_millis(250);
        while Instant::now() < deadline {
            if TcpStream::connect_timeout(&sdk_addr, Duration::from_millis(40)).is_ok() {
                initially_ready = true;
                break;
            }
            std::thread::sleep(Duration::from_millis(40));
        }

        Ok(Self {
            child: Some(child),
            shared_external: false,
            sdk_ready: AtomicBool::new(initially_ready),
            serial: serial.to_string(),
            sdk_port: LOCAL_P2P_SDK_PORT,
            local_port: LOCAL_P2P_RTSP_PORT,
        })
    }

    /// Non-blocking (< 2 ms) check that flips to `true` (and stays cached) as soon as `dh-fwd.exe`
    /// finishes its initial ~2.5s Dahua cloud relay handshake and begins listening on `127.0.0.1:18777`.
    pub fn is_listener_ready(&self) -> bool {
        if self.sdk_ready.load(Ordering::Relaxed) {
            return true;
        }
        let addr: SocketAddr = format!("127.0.0.1:{}", self.sdk_port).parse().unwrap();
        if TcpStream::connect_timeout(&addr, Duration::from_millis(12)).is_ok() {
            self.sdk_ready.store(true, Ordering::SeqCst);
            true
        } else {
            false
        }
    }

    pub fn is_alive(&mut self) -> bool {
        if let Some(c) = self.child.as_mut() {
            matches!(c.try_wait(), Ok(None))
        } else if self.shared_external {
            let addr: SocketAddr = format!("127.0.0.1:{}", self.sdk_port).parse().unwrap();
            TcpStream::connect_timeout(&addr, Duration::from_millis(15)).is_ok()
        } else {
            false
        }
    }

    #[allow(dead_code)]
    pub fn build_dahua_sdk_url(
        &self,
        user: &str,
        password: &str,
        channel_1based: u32,
        substream: bool,
    ) -> String {
        let u = url_encode_userinfo(user);
        let p = url_encode_userinfo(password);
        let ch = channel_1based.clamp(1, 32);
        let sub = if substream { 1 } else { 0 };
        format!(
            "dahua://{}:{}@127.0.0.1:{}/cam/realmonitor?channel={}&subtype={}",
            u, p, self.sdk_port, ch, sub
        )
    }

    /// Standard RTSP fallback URL (`rtsp://...@127.0.0.1:18554/...`) when SmartPSS SDK DLLs are not installed.
    pub fn build_rtsp_url(&self, user: &str, password: &str, channel_1based: u32, substream: bool) -> String {
        let u = url_encode_userinfo(user);
        let p = url_encode_userinfo(password);
        let ch = channel_1based.clamp(1, 32);
        let sub = if substream { 1 } else { 0 };
        format!(
            "rtsp://{}:{}@127.0.0.1:{}/cam/realmonitor?channel={}&subtype={}",
            u, p, self.local_port, ch, sub
        )
    }

    pub fn stop(&mut self) {
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            std::thread::spawn(move || {
                let _ = c.wait();
            });
        }
    }
}

impl Drop for DahuaP2pTunnel {
    fn drop(&mut self) {
        self.stop();
    }
}

fn find_dh_fwd() -> Option<PathBuf> {
    if let Ok(exe) = std::env::current_exe() {
        if let Some(dir) = exe.parent() {
            let p = dir.join("dh-fwd.exe");
            if p.exists() {
                return Some(p);
            }
        }
    }
    if let Ok(cwd) = std::env::current_dir() {
        let p = cwd.join("dh-fwd.exe");
        if p.exists() {
            return Some(p);
        }
    }
    None
}

/// Truncates `dh-fwd.log` to 0 bytes and marks it Read-Only so `dh-fwd.exe` cannot wear the SSD with continuous logs.
fn silence_dh_fwd_disk_log(dh_exe: &Path) {
    let mut log_paths = Vec::new();
    if let Some(dir) = dh_exe.parent() {
        log_paths.push(dir.join("dh-fwd.log"));
    }
    if let Ok(cwd) = std::env::current_dir() {
        let p = cwd.join("dh-fwd.log");
        if !log_paths.contains(&p) {
            log_paths.push(p);
        }
    }
    for lp in log_paths {
        if let Ok(meta) = fs::metadata(&lp) {
            if meta.len() > 0 {
                let mut perms = meta.permissions();
                perms.set_readonly(false);
                let _ = fs::set_permissions(&lp, perms);
                let _ = fs::write(&lp, b"");
            }
        } else {
            let _ = fs::write(&lp, b"");
        }
        if let Ok(meta) = fs::metadata(&lp) {
            let mut perms = meta.permissions();
            perms.set_readonly(true);
            let _ = fs::set_permissions(&lp, perms);
        }
    }
}

pub fn url_encode_userinfo(input: &str) -> String {
    let mut out = String::with_capacity(input.len() + 8);
    for b in input.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'-' | b'_' | b'.' | b'~') {
            out.push(b as char);
        } else {
            out.push_str(&format!("%{:02X}", b));
        }
    }
    out
}

/// Loads camera channels directly from a local SmartPSS `OrganizationChannel.xml` if installed (falling back to 16 generic channels).
pub fn load_smartpss_cameras() -> (String, Option<String>, Vec<CameraChannel>) {
    let dev_xml_path = Path::new("C:\\Users\\Public\\SmartPSS\\Organization\\OrganizationDevice.xml");
    let ch_xml_path = Path::new("C:\\Users\\Public\\SmartPSS\\Organization\\OrganizationChannel.xml");

    let mut serial = String::new();
    let mut org_label = None;
    if let Ok(dev_xml) = fs::read_to_string(dev_xml_path) {
        if let Some(dom) = extract_xml_attr(&dev_xml, "domain") {
            if !dom.is_empty() {
                serial = dom;
            }
        }
        if let Some(nm) = extract_xml_attr(&dev_xml, "name") {
            let trimmed = nm.trim();
            if !trimmed.is_empty() {
                org_label = Some(trimmed.to_string());
            }
        }
    }

    let mut cams = Vec::new();
    if let Ok(ch_xml) = fs::read_to_string(ch_xml_path) {
        for line in ch_xml.lines() {
            let trimmed = line.trim();
            if !trimmed.starts_with("<Channel ") {
                continue;
            }
            // Only video channels have type="1"
            if extract_xml_attr(trimmed, "type").as_deref() != Some("1") {
                continue;
            }
            let Some(no_str) = extract_xml_attr(trimmed, "no") else {
                continue;
            };
            let Ok(no_zero_based) = no_str.parse::<u32>() else {
                continue;
            };
            let name = extract_xml_attr(trimmed, "name")
                .unwrap_or_else(|| format!("Canal {}", no_zero_based + 1));
            cams.push(CameraChannel {
                channel_num: no_zero_based + 1,
                name,
            });
        }
    }

    if cams.is_empty() {
        for ch in 1..=16 {
            cams.push(CameraChannel {
                channel_num: ch,
                name: format!("Canal {}", ch),
            });
        }
    } else {
        cams.sort_by_key(|c| c.channel_num);
    }

    (serial, org_label, cams)
}

fn extract_xml_attr(tag: &str, attr: &str) -> Option<String> {
    let needle = format!("{}=\"", attr);
    let start = tag.find(&needle)? + needle.len();
    let rest = &tag[start..];
    let end = rest.find('"')?;
    Some(rest[..end].to_string())
}
