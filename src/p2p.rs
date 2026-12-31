use std::fs;
use std::net::{SocketAddr, TcpStream};
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;
pub const LOCAL_P2P_RTSP_PORT: u16 = 18554;

#[derive(Debug, Clone)]
pub struct CameraChannel {
    /// 1-based Dahua RTSP channel number (1..=16)
    pub channel_num: u32,
    pub name: String,
}

pub struct DahuaP2pTunnel {
    child: Option<Child>,
    child_pid: Option<u32>,
    pub serial: String,
    pub local_port: u16,
}

impl DahuaP2pTunnel {
    pub fn start(serial: &str) -> Result<Self, String> {
        let serial = serial.trim();
        if serial.is_empty() {
            return Err("nvr_serial está vacío en config.toml".to_string());
        }

        let exe = find_dh_fwd().ok_or_else(|| "No se encontró dh-fwd.exe junto a hwinfo-oled.exe".to_string())?;

        // Clean up any stale tunnel holding port 18554
        let _ = Command::new("taskkill")
            .args(["/IM", "dh-fwd.exe", "/F"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .status();

        // Prevent dh-fwd.exe from continuously writing dh-fwd.log to SSD/HDD (0-byte read-only guard)
        silence_dh_fwd_disk_log(&exe);

        let port_arg = format!("{}:554", LOCAL_P2P_RTSP_PORT);
        let child = Command::new(&exe)
            .args([serial, "-y", "-p", &port_arg, "--app", "smartpss"])
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .creation_flags(CREATE_NO_WINDOW)
            .spawn()
            .map_err(|e| format!("No se pudo iniciar dh-fwd.exe: {}", e))?;

        let pid = child.id();

        // Wait up to 5 seconds for localhost:18554 to start listening
        let addr: SocketAddr = format!("127.0.0.1:{}", LOCAL_P2P_RTSP_PORT)
            .parse()
            .unwrap();
        let deadline = Instant::now() + Duration::from_secs(5);
        while Instant::now() < deadline {
            if TcpStream::connect_timeout(&addr, Duration::from_millis(200)).is_ok() {
                break;
            }
            std::thread::sleep(Duration::from_millis(150));
        }

        Ok(Self {
            child: Some(child),
            child_pid: Some(pid),
            serial: serial.to_string(),
            local_port: LOCAL_P2P_RTSP_PORT,
        })
    }

    pub fn is_alive(&mut self) -> bool {
        if let Some(c) = self.child.as_mut() {
            matches!(c.try_wait(), Ok(None))
        } else {
            false
        }
    }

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
        if let Some(pid) = self.child_pid.take() {
            let _ = Command::new("taskkill")
                .args(["/PID", &pid.to_string(), "/F"])
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null())
                .creation_flags(CREATE_NO_WINDOW)
                .status();
        }
        if let Some(mut c) = self.child.take() {
            let _ = c.kill();
            let _ = c.wait();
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
