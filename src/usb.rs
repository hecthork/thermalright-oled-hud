use crate::win32::*;
use jpeg_encoder::{ColorType, Encoder, SamplingFactor};
use std::ffi::c_void;
use std::ptr::{null, null_mut};

const MAX_JPEG_PAYLOAD: usize = 445_000;
const EP_OUT: u8 = 0x01;
const EP_IN: u8 = 0x81;

// Thermalright WinUSB interface GUID {1D4B2365-4749-48EA-B38A-7C6FDDDD7E26}
const GUID_THERMALRIGHT_WINUSB: GUID = GUID {
    Data1: 0x1D4B_2365,
    Data2: 0x4749,
    Data3: 0x48EA,
    Data4: [0xB3, 0x8A, 0x7C, 0x6F, 0xDD, 0xDD, 0x7E, 0x26],
};

// Standard USB Device interface GUID {A5DCBF10-6530-11D2-901F-00C04FB951ED}
const GUID_DEVINTERFACE_USB_DEVICE: GUID = GUID {
    Data1: 0xA5DC_BF10,
    Data2: 0x6530,
    Data3: 0x11D2,
    Data4: [0x90, 0x1F, 0x00, 0xC0, 0x4F, 0xB9, 0x51, 0xED],
};

pub struct ThermalrightUsb {
    file_handle: HANDLE,
    winusb_handle: HANDLE,
    pub is_connected: bool,
    pub firmware_tag: String,
    pub pm_code: u8,
    pub sub_code: u8,
    pub wire_width: u32,
    pub wire_height: u32,
    pub last_status: String,
    pub frames_sent: u64,
    pub last_frame_bytes: usize,
    consecutive_timeouts: u32,
    rgb_buf: Vec<u8>,
    jpeg_buf: Vec<u8>,
    packet_buf: Vec<u8>,
}

// Win32 file/WinUSB handles are thread-safe OS handles exclusively owned by ThermalrightUsb.
unsafe impl Send for ThermalrightUsb {}

impl ThermalrightUsb {
    pub fn new() -> Self {
        Self {
            file_handle: INVALID_HANDLE_VALUE,
            winusb_handle: null_mut(),
            is_connected: false,
            firmware_tag: String::new(),
            pm_code: 0,
            sub_code: 0,
            wire_width: 1600,
            wire_height: 720,
            last_status: "Desconectado".to_string(),
            frames_sent: 0,
            last_frame_bytes: 0,
            consecutive_timeouts: 0,
            rgb_buf: Vec::with_capacity(1600 * 720 * 3),
            jpeg_buf: Vec::with_capacity(196_608),
            packet_buf: Vec::with_capacity(524_288),
        }
    }

    pub fn logical_canvas_size(&self, rotation_deg: u32) -> (u32, u32) {
        if rotation_deg == 90 || rotation_deg == 270 {
            (self.wire_height, self.wire_width)
        } else {
            (self.wire_width, self.wire_height)
        }
    }

    pub fn try_connect(&mut self) -> bool {
        self.close();

        let Some(dev_path) = find_device_path() else {
            self.last_status = "Pantalla 87AD:70DB no detectada".to_string();
            return false;
        };

        unsafe {
            let wide_path = to_wide(&dev_path);
            let h_file = CreateFileW(
                wide_path.as_ptr(),
                GENERIC_READ | GENERIC_WRITE,
                FILE_SHARE_READ | FILE_SHARE_WRITE,
                null(),
                OPEN_EXISTING,
                FILE_ATTRIBUTE_NORMAL | FILE_FLAG_OVERLAPPED,
                null_mut(),
            );
            if h_file == INVALID_HANDLE_VALUE || h_file.is_null() {
                let err = GetLastError();
                self.last_status = format!("No se pudo abrir USB 87AD:70DB (err={}, ¿TRCC abierto?)", err);
                return false;
            }
            self.file_handle = h_file;

            let mut h_usb: HANDLE = null_mut();
            if WinUsb_Initialize(h_file, &mut h_usb) == 0 || h_usb.is_null() {
                let err = GetLastError();
                self.last_status = format!("WinUsb_Initialize falló (err={})", err);
                self.close();
                return false;
            }
            self.winusb_handle = h_usb;

            let auto_clear: u8 = 1;
            let _ = WinUsb_SetPipePolicy(
                h_usb,
                EP_OUT,
                AUTO_CLEAR_STALL,
                1,
                &auto_clear as *const u8 as *const c_void,
            );
            let _ = WinUsb_SetPipePolicy(
                h_usb,
                EP_IN,
                AUTO_CLEAR_STALL,
                1,
                &auto_clear as *const u8 as *const c_void,
            );

            // Match official USBLCDNEW.dll fast 150ms write timeout & 600ms handshake read timeout
            let write_timeout_ms: u32 = 150;
            let read_timeout_ms: u32 = 600;
            let _ = WinUsb_SetPipePolicy(
                h_usb,
                EP_OUT,
                PIPE_TRANSFER_TIMEOUT,
                4,
                &write_timeout_ms as *const u32 as *const c_void,
            );
            let _ = WinUsb_SetPipePolicy(
                h_usb,
                EP_IN,
                PIPE_TRANSFER_TIMEOUT,
                4,
                &read_timeout_ms as *const u32 as *const c_void,
            );

            // Send 64-byte SSCRM_CMD_TYPE_DEV_INFO handshake
            let mut req = [0u8; 64];
            req[0..4].copy_from_slice(&[0x12, 0x34, 0x56, 0x78]);
            req[56] = 0x01;

            let mut written: u32 = 0;
            if WinUsb_WritePipe(h_usb, EP_OUT, req.as_ptr(), 64, &mut written, null()) == 0
                || written != 64
            {
                self.last_status = format!("Error handshake Write (err={})", GetLastError());
                self.close();
                return false;
            }

            let mut resp = [0u8; 1024];
            let mut read_len: u32 = 0;
            if WinUsb_ReadPipe(h_usb, EP_IN, resp.as_mut_ptr(), 1024, &mut read_len, null()) == 0
                || read_len < 64
                || resp[24] == 0
            {
                self.last_status = format!("Error handshake Read (len={}, err={})", read_len, GetLastError());
                self.close();
                return false;
            }

            self.firmware_tag = String::from_utf8_lossy(&resp[4..12])
                .trim_end_matches('\0')
                .to_string();
            self.pm_code = resp[24];
            self.sub_code = resp[28];
            let (ww, wh) = resolve_wire_resolution(self.pm_code, self.sub_code);
            self.wire_width = ww;
            self.wire_height = wh;
            self.consecutive_timeouts = 0;
            self.is_connected = true;
            self.last_status = format!(
                "OLED 87AD:70DB Conectada ({}, PM={}/SUB={}, {}x{})",
                self.firmware_tag, self.pm_code, self.sub_code, ww, wh
            );
            true
        }
    }

    /// Encodes RGBA frame (`src_w x src_h`) in a single SIMD pass into a ready-to-send 64-byte header + JPEG USB packet (`Vec<u8>`).
    /// When `use_420_subsampling` is true (ideal for natural video), uses 4:2:0 chroma subsampling for ~2x faster encoding & smaller frames.
    #[allow(clippy::too_many_arguments)]
    pub fn encode_rgba_packet(
        rgba: &[u8],
        src_w: u32,
        src_h: u32,
        wire_width: u32,
        wire_height: u32,
        pm_code: u8,
        sub_code: u8,
        user_rotation: u32,
        jpeg_quality: u8,
        brightness_pct: u32,
        use_420_subsampling: bool,
        rgb_scratch: &mut Vec<u8>,
        jpeg_scratch: &mut Vec<u8>,
    ) -> Option<Vec<u8>> {
        let ww = wire_width as usize;
        let wh = wire_height as usize;
        let sw = src_w as usize;
        let sh = src_h as usize;

        let invert_base = pm_code == 63 || pm_code == 64 || (pm_code == 1 && sub_code == 48);
        let effective_rot = match (user_rotation, invert_base) {
            (0, true) => 180,
            (180, true) => 0,
            (90, _) => 90,
            (270, _) => 270,
            (0, false) => 0,
            (180, false) => 180,
            _ => if invert_base { 180 } else { 0 },
        };

        rgb_scratch.resize(ww * wh * 3, 0);
        let scale = (brightness_pct.clamp(15, 100) * 256) / 100;

        match effective_rot {
            0 if sw == ww && sh == wh => {
                if scale == 256 {
                    for i in 0..(ww * wh) {
                        let si = i * 4;
                        let di = i * 3;
                        rgb_scratch[di] = rgba[si];
                        rgb_scratch[di + 1] = rgba[si + 1];
                        rgb_scratch[di + 2] = rgba[si + 2];
                    }
                } else {
                    for i in 0..(ww * wh) {
                        let si = i * 4;
                        let di = i * 3;
                        rgb_scratch[di] = ((rgba[si] as u32 * scale) >> 8) as u8;
                        rgb_scratch[di + 1] = ((rgba[si + 1] as u32 * scale) >> 8) as u8;
                        rgb_scratch[di + 2] = ((rgba[si + 2] as u32 * scale) >> 8) as u8;
                    }
                }
            }
            180 if sw == ww && sh == wh => {
                let total = ww * wh;
                if scale == 256 {
                    for i in 0..total {
                        let si = (total - 1 - i) * 4;
                        let di = i * 3;
                        rgb_scratch[di] = rgba[si];
                        rgb_scratch[di + 1] = rgba[si + 1];
                        rgb_scratch[di + 2] = rgba[si + 2];
                    }
                } else {
                    for i in 0..total {
                        let si = (total - 1 - i) * 4;
                        let di = i * 3;
                        rgb_scratch[di] = ((rgba[si] as u32 * scale) >> 8) as u8;
                        rgb_scratch[di + 1] = ((rgba[si + 1] as u32 * scale) >> 8) as u8;
                        rgb_scratch[di + 2] = ((rgba[si + 2] as u32 * scale) >> 8) as u8;
                    }
                }
            }
            90 if sw == wh && sh == ww => {
                for dy in 0..wh {
                    for dx in 0..ww {
                        let sx = dy;
                        let sy = sh - 1 - dx;
                        let si = (sy * sw + sx) * 4;
                        let di = (dy * ww + dx) * 3;
                        rgb_scratch[di] = ((rgba[si] as u32 * scale) >> 8) as u8;
                        rgb_scratch[di + 1] = ((rgba[si + 1] as u32 * scale) >> 8) as u8;
                        rgb_scratch[di + 2] = ((rgba[si + 2] as u32 * scale) >> 8) as u8;
                    }
                }
            }
            270 if sw == wh && sh == ww => {
                for dy in 0..wh {
                    for dx in 0..ww {
                        let sx = sw - 1 - dy;
                        let sy = dx;
                        let si = (sy * sw + sx) * 4;
                        let di = (dy * ww + dx) * 3;
                        rgb_scratch[di] = ((rgba[si] as u32 * scale) >> 8) as u8;
                        rgb_scratch[di + 1] = ((rgba[si + 1] as u32 * scale) >> 8) as u8;
                        rgb_scratch[di + 2] = ((rgba[si + 2] as u32 * scale) >> 8) as u8;
                    }
                }
            }
            _ => return None,
        }

        let mut q = jpeg_quality.clamp(25, 95);
        loop {
            jpeg_scratch.clear();
            let mut enc = Encoder::new(&mut *jpeg_scratch, q);
            if use_420_subsampling {
                enc.set_sampling_factor(SamplingFactor::R_4_2_0);
            }
            if enc
                .encode(rgb_scratch, wire_width as u16, wire_height as u16, ColorType::Rgb)
                .is_err()
            {
                return None;
            }
            // Only retry if exceeding hard hardware 445 KB packet limit
            if jpeg_scratch.len() <= MAX_JPEG_PAYLOAD || q <= 25 {
                break;
            }
            q = q.saturating_sub(15);
        }

        let payload_len = jpeg_scratch.len();
        let total_len = 64 + payload_len;
        let mut packet = vec![0u8; total_len];
        packet[0..4].copy_from_slice(&[0x12, 0x34, 0x56, 0x78]);
        packet[4] = 0x02;
        packet[8..12].copy_from_slice(&wire_width.to_le_bytes());
        packet[12..16].copy_from_slice(&wire_height.to_le_bytes());
        packet[56] = 0x02;
        packet[60..64].copy_from_slice(&(payload_len as u32).to_le_bytes());
        packet[64..total_len].copy_from_slice(jpeg_scratch);
        Some(packet)
    }

    /// Transmits a pre-built 64-byte header + JPEG packet over WinUSB Bulk Ep01.
    pub fn send_prebuilt_packet(&mut self, packet: &[u8]) -> bool {
        if !self.is_connected && !self.try_connect() {
            return false;
        }
        let total_len = packet.len();
        if total_len <= 64 {
            return false;
        }

        unsafe {
            let mut transferred: u32 = 0;
            let ok = WinUsb_WritePipe(
                self.winusb_handle,
                EP_OUT,
                packet.as_ptr(),
                total_len as u32,
                &mut transferred,
                null(),
            );
            if ok == 0 || transferred as usize != total_len {
                let err = GetLastError();
                // CRITICAL (verified from official USBLCDNEW.dll ThreadSendDeviceData):
                // When the SSCRM-V3 MCU skips a frame due to temporary JPEG buffer busy (ERROR_SEM_TIMEOUT = 121),
                // NEVER close the USB handle or re-send 0x01 DEV_INFO handshake! Re-sending 0x01 resets the screen
                // for ~8-9 seconds. Instead, abort/reset EP_OUT in <1ms and drop just that single frame!
                if err == ERROR_SEM_TIMEOUT && self.consecutive_timeouts < 12 {
                    self.consecutive_timeouts += 1;
                    let _ = WinUsb_AbortPipe(self.winusb_handle, EP_OUT);
                    let _ = WinUsb_ResetPipe(self.winusb_handle, EP_OUT);
                    return false;
                }
                self.last_status = format!("Reconectando USB (err={})...", err);
                self.close();
                return false;
            }
            self.consecutive_timeouts = 0;

            if total_len % 512 == 0 {
                let mut zlp: u32 = 0;
                let _ = WinUsb_WritePipe(
                    self.winusb_handle,
                    EP_OUT,
                    packet.as_ptr(),
                    0,
                    &mut zlp,
                    null(),
                );
            }
        }

        self.frames_sent += 1;
        self.last_frame_bytes = total_len - 64;
        true
    }

    /// Convenience single-call RGBA -> JPEG -> USB send
    pub fn send_rgba_frame(
        &mut self,
        rgba: &[u8],
        src_w: u32,
        src_h: u32,
        user_rotation: u32,
        jpeg_quality: u8,
        brightness_pct: u32,
    ) -> bool {
        if !self.is_connected && !self.try_connect() {
            return false;
        }
        let ww = self.wire_width;
        let wh = self.wire_height;
        let pm = self.pm_code;
        let sub = self.sub_code;

        let mut rgb_tmp = std::mem::take(&mut self.rgb_buf);
        let mut jpg_tmp = std::mem::take(&mut self.jpeg_buf);
        let pkt = Self::encode_rgba_packet(
            rgba,
            src_w,
            src_h,
            ww,
            wh,
            pm,
            sub,
            user_rotation,
            jpeg_quality,
            brightness_pct,
            false,
            &mut rgb_tmp,
            &mut jpg_tmp,
        );
        self.rgb_buf = rgb_tmp;
        self.jpeg_buf = jpg_tmp;
        let _ = &self.packet_buf;

        match pkt {
            Some(p) => self.send_prebuilt_packet(&p),
            None => false,
        }
    }

    pub fn close(&mut self) {
        self.is_connected = false;
        unsafe {
            if !self.winusb_handle.is_null() {
                let _ = WinUsb_Free(self.winusb_handle);
                self.winusb_handle = null_mut();
            }
            if self.file_handle != INVALID_HANDLE_VALUE && !self.file_handle.is_null() {
                let _ = CloseHandle(self.file_handle);
                self.file_handle = INVALID_HANDLE_VALUE;
            }
        }
    }
}

impl Drop for ThermalrightUsb {
    fn drop(&mut self) {
        self.close();
    }
}

fn resolve_wire_resolution(pm: u8, sub: u8) -> (u32, u32) {
    if pm == 63 || pm == 64 || (pm == 1 && sub == 48) {
        (1600, 720)
    } else if pm == 65 || pm == 66 || (pm == 1 && sub == 49) {
        (1920, 462)
    } else if pm == 69 {
        (1920, 440)
    } else if pm == 68 {
        (1280, 480)
    } else if pm == 10 || pm == 16 {
        (960, 540)
    } else if pm == 13 || pm == 17 || pm == 18 {
        (960, 320)
    } else if pm == 9 || pm == 11 || pm == 20 {
        (854, 480)
    } else if pm == 12 {
        (800, 480)
    } else if pm == 7 || pm == 14 {
        (640, 480)
    } else if pm == 15 {
        (640, 172)
    } else if pm == 32 {
        (320, 320)
    } else {
        (1600, 720)
    }
}

fn find_device_path() -> Option<String> {
    for guid in [&GUID_THERMALRIGHT_WINUSB, &GUID_DEVINTERFACE_USB_DEVICE] {
        if let Some(path) = find_device_path_by_guid(guid) {
            return Some(path);
        }
    }
    None
}

fn find_device_path_by_guid(guid: &GUID) -> Option<String> {
    unsafe {
        let info_set = SetupDiGetClassDevsW(
            guid,
            null(),
            null_mut(),
            DIGCF_PRESENT | DIGCF_DEVICEINTERFACE,
        );
        if info_set == INVALID_HANDLE_VALUE || info_set.is_null() {
            return None;
        }

        let mut index = 0u32;
        let mut found: Option<String> = None;

        loop {
            let mut if_data = SP_DEVICE_INTERFACE_DATA {
                cbSize: std::mem::size_of::<SP_DEVICE_INTERFACE_DATA>() as u32,
                InterfaceClassGuid: *guid,
                Flags: 0,
                Reserved: 0,
            };

            if SetupDiEnumDeviceInterfaces(info_set, null(), guid, index, &mut if_data) == 0 {
                break;
            }
            index += 1;

            let mut required: u32 = 0;
            let _ = SetupDiGetDeviceInterfaceDetailW(
                info_set,
                &mut if_data,
                null_mut(),
                0,
                &mut required,
                null_mut(),
            );
            if required < 8 || required > 4096 {
                continue;
            }

            let mut buf = vec![0u8; required as usize];
            // On 64-bit Windows, SP_DEVICE_INTERFACE_DETAIL_DATA_W.cbSize is 8
            buf[0..4].copy_from_slice(&8u32.to_le_bytes());

            if SetupDiGetDeviceInterfaceDetailW(
                info_set,
                &mut if_data,
                buf.as_mut_ptr(),
                required,
                null_mut(),
                null_mut(),
            ) != 0
            {
                // DevicePath UTF-16 starts at byte offset 4
                let u16_len = (required as usize - 4) / 2;
                let mut wide = Vec::with_capacity(u16_len);
                for k in 0..u16_len {
                    let ch = u16::from_le_bytes([buf[4 + k * 2], buf[4 + k * 2 + 1]]);
                    if ch == 0 {
                        break;
                    }
                    wide.push(ch);
                }
                let path = String::from_utf16_lossy(&wide);
                let lower = path.to_ascii_lowercase();
                if lower.contains("vid_87ad") && lower.contains("pid_70db") {
                    found = Some(path);
                    break;
                }
            }
        }

        let _ = SetupDiDestroyDeviceInfoList(info_set);
        found
    }
}
