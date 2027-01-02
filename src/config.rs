use crate::p2p::CameraChannel;
use serde::{Deserialize, Serialize};
use std::collections::HashSet;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::PathBuf;
use std::thread;
use std::time::{Duration, SystemTime};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AspectMode {
    /// Mantiene la altura máxima dentro de la pantalla, ancho proporcional y barras negras OLED #000000
    Fit,
    /// Rellena toda la pantalla 20:9 recortando arriba/abajo (zoom)
    Fill,
    /// Estira la imagen para ocupar el ancho 20:9 completo sin barras
    Stretch,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum HudStyle {
    /// Diseño 2 (hud1): Industrial Naranja con anillos radiales y gráficas de rejilla
    Hud1Orange,
    /// Diseño 3 (hud2): Técnico Blueprint de 3 columnas con barras LED segmentadas
    Hud2Blueprint,
    /// Diseño 4 (hud3): Cyber Matrix Neón (Cyan / Magenta) con analizador de red
    Hud3CyberMatrix,
    /// Diseño 1 Principal (hud4): Visor Táctico Central con espacio libre en el centro para Cámara/Video
    Hud4Cockpit,
    /// Diseño 5 (hud5): Panorámico / Barra Superior + Inferior traslúcida completa
    Hud5MinimalBar,
    /// Diseño 6 (hud6): Ergonomía Humana Pro (Comparativa simétrica CPU/GPU + Telemetría completa traslúcida)
    Hud6HumanPro,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq, Eq)]
pub struct CustomCamera {
    /// Nombre visible en el menú y en el badge superior de la pantalla OLED
    pub name: String,
    /// URL RTSP o Dahua/IP (ej. rtsp://usuario:clave@ip:554/Streaming/Channels/101)
    pub url: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct AppConfig {
    /// Modo: "dashboard", "rtsp_hud", "rtsp", "camera_hud", "camera", "video_hud", "video"
    pub mode: String,
    /// Diseño de HUD intercambiable: "hud4" (Visor Central Video), "hud1" (Naranja), "hud2" (Blueprint), "hud3" (Cyber Matrix), "hud5" (Barra Compacta)
    pub hud_style: String,
    /// Índice (1..N) de la cámara activa dentro de [[rtsp_cameras]]
    pub active_rtsp_camera: usize,
    /// true = Sub-Stream ligero por defecto siempre (cambiar manualmente a false solo para Main Stream HD)
    pub rtsp_substream: bool,
    /// Etiqueta visible para el grabador P2P / SmartPSS (ej. "NVR P2P", "OFICINA", "CASA")
    pub nvr_label: String,
    /// Número de serie P2P del grabador Dahua (ej. para túnel dh-fwd / SmartPSS)
    pub nvr_serial: String,
    /// Usuario del grabador Dahua
    pub nvr_user: String,
    /// Contraseña del grabador Dahua (configúrala localmente en tu config.toml)
    pub nvr_password: String,
    /// Canal de cámara activo en el grabador P2P (1 a 32)
    pub camera_channel: u32,
    /// true = Sub-Stream ligero por defecto siempre (cambiar manualmente a false solo para Main Stream HD)
    pub camera_substream: bool,
    /// Cantidad de cámaras simultáneas en pantalla OLED: 1, 2 (2x1), 4 (2x2), 6 (3x2) u 8 (4x2)
    pub camera_grid: u32,
    /// Reproducir pista de audio en vivo por los parlantes de la PC (en x2/x4/x6/x8 reproduce solo la cámara #1)
    pub camera_audio: bool,
    /// Relación de aspecto de cámaras/video: "fit" (proporcional con barras negras), "fill" (zoom/recorte), "stretch" (estirar)
    pub video_aspect: String,
    /// Oculta el agujero físico (punch-hole) con una franja lateral completa de 76px (por defecto false: se usa la muesca discreta integrada al 100% del panel)
    pub hide_camera_hole: bool,
    /// Segundos para rotar cámaras en modo carrusel automático (0 = Desactivado por defecto; también puedes cambiar manual con Ctrl+Alt+Flecha Izq/Der)
    pub camera_carousel_sec: u32,
    /// Apaga automáticamente la pantalla OLED (negro puro #000000) cuando se activa el protector de pantalla o Windows apaga los monitores
    pub mirror_monitor_sleep: bool,
    /// Ruta de archivo de video local (.mp4, .webm, .mkv, .gif) para modos "video" y "video_hud"
    pub video_path: String,
    /// Cuadros por segundo enviados a la pantalla OLED (2 a 60). En cámara/video se limita a máx 30 para no saturar USB.
    pub fps: u32,
    /// Rotación en grados: 0 (Horizontal), 90 (Vertical), 180 (Invertido), 270 (Vertical Inv.)
    pub rotation: u32,
    /// Brillo de la pantalla OLED en porcentaje (15 a 100)
    pub brightness: u32,
    /// Calidad de compresión JPEG (45 a 95)
    pub jpeg_quality: u8,
    /// Desplazamiento sutil de píxeles (±3 px) cada 2 minutos en modo dashboard
    pub anti_burn_in: bool,
    /// Permite activar o pausar los atajos globales Ctrl+Alt+Flechas en esta aplicación independientemente de Modo Smartphone
    pub hotkeys_enabled: bool,
    /// Activa o desactiva el cambio automático de HUD al iniciar un juego 3D (restaura el estado anterior al cerrar el juego)
    pub auto_game_enabled: bool,
    /// Diseño de HUD que se mostrará automáticamente al detectar un juego 3D ("hud4"=HUD 1, "hud1"=HUD 2, "hud2"=HUD 3, "hud3"=HUD 4, "hud5"=HUD 5, "hud6"=HUD 6)
    pub auto_game_hud: String,
    /// Orden personalizado de cámaras al pulsar Ctrl+Alt+Flecha Izq/Der (ej. ["rtsp:1", "p2p:5", "p2p:1"])
    pub camera_order: Vec<String>,
    /// Cámaras que se mantienen preconectadas en Sub-Stream en RAM para cambio instantáneo (< 50 ms)
    pub preloaded_cameras: Vec<String>,
    /// Cámaras omitidas temporalmente de la rotación Ctrl+Alt+Flecha Izq/Der
    pub disabled_cameras: Vec<String>,
    /// Lista de cámaras RTSP / IP personalizadas (puedes agregar tantas bloques [[rtsp_cameras]] como quieras)
    pub rtsp_cameras: Vec<CustomCamera>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            mode: "dashboard".to_string(),
            hud_style: "hud4".to_string(),
            active_rtsp_camera: 1,
            rtsp_substream: true,
            nvr_label: "NVR P2P".to_string(),
            nvr_serial: String::new(),
            nvr_user: String::new(),
            nvr_password: String::new(),
            camera_channel: 1,
            camera_substream: true,
            camera_grid: 1,
            camera_audio: false,
            video_aspect: "fit".to_string(),
            hide_camera_hole: false,
            camera_carousel_sec: 0,
            mirror_monitor_sleep: true,
            video_path: String::new(),
            fps: 15,
            rotation: 0,
            brightness: 80,
            jpeg_quality: 78,
            anti_burn_in: true,
            hotkeys_enabled: true,
            auto_game_enabled: false,
            auto_game_hud: "hud6".to_string(),
            camera_order: Vec::new(),
            preloaded_cameras: Vec::new(),
            disabled_cameras: Vec::new(),
            rtsp_cameras: Vec::new(),
        }
    }
}

impl AppConfig {
    pub fn config_path() -> PathBuf {
        std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.join("config.toml")))
            .unwrap_or_else(|| PathBuf::from("config.toml"))
    }

    pub fn backup_path() -> PathBuf {
        Self::config_path().with_file_name("config.toml.bak")
    }

    pub fn load_or_create() -> (Self, Option<SystemTime>) {
        let (cfg, mtime, _) = Self::load_or_create_checked();
        (cfg, mtime)
    }

    /// Loads `config.toml` with transient lock retries and `.bak` recovery so user camera order
    /// and credentials are NEVER lost across restarts, upgrades, or sudden shutdowns.
    pub fn load_or_create_checked() -> (Self, Option<SystemTime>, bool) {
        let path = Self::config_path();
        if !path.exists() {
            let bak = Self::backup_path();
            if bak.exists() {
                let _ = fs::copy(&bak, &path);
            } else {
                let def = Self::default();
                def.save();
            }
        }

        let mut parsed_opt: Option<AppConfig> = None;
        for attempt in 0..4 {
            if let Ok(txt) = fs::read_to_string(&path) {
                if !txt.trim().is_empty() {
                    if let Ok(mut c) = toml::from_str::<AppConfig>(&txt) {
                        c.migrate_legacy_auto_game_str(&txt);
                        parsed_opt = Some(c.sanitized());
                        break;
                    }
                }
            }
            if attempt < 3 {
                thread::sleep(Duration::from_millis(25));
            }
        }

        // Recover from .bak if main config.toml was ever interrupted mid-write by a power loss
        if parsed_opt.is_none() {
            let bak = Self::backup_path();
            if let Ok(bak_txt) = fs::read_to_string(&bak) {
                if let Ok(mut c) = toml::from_str::<AppConfig>(&bak_txt) {
                    c.migrate_legacy_auto_game_str(&bak_txt);
                    let clean = c.sanitized();
                    clean.save();
                    parsed_opt = Some(clean);
                }
            }
        }

        let loaded_ok = parsed_opt.is_some();
        if loaded_ok {
            let bak = Self::backup_path();
            if !bak.exists() {
                let _ = fs::copy(&path, &bak);
            }
        }
        let cfg = parsed_opt.unwrap_or_else(|| Self::default().sanitized());
        let mtime = fs::metadata(&path).ok().and_then(|m| m.modified().ok());
        (cfg, mtime, loaded_ok)
    }

    pub fn try_reload_if_changed(&mut self, last_mtime: &mut Option<SystemTime>) -> bool {
        let path = Self::config_path();
        let Ok(meta) = fs::metadata(&path) else {
            return false;
        };
        let Ok(mtime) = meta.modified() else {
            return false;
        };
        if Some(mtime) != *last_mtime {
            *last_mtime = Some(mtime);
            for attempt in 0..3 {
                if let Ok(txt) = fs::read_to_string(&path) {
                    if !txt.trim().is_empty() {
                        if let Ok(mut parsed) = toml::from_str::<AppConfig>(&txt) {
                            parsed.migrate_legacy_auto_game_str(&txt);
                            *self = parsed.sanitized();
                            return true;
                        }
                    }
                }
                if attempt < 2 {
                    thread::sleep(Duration::from_millis(15));
                }
            }
        }
        false
    }

    /// Atomically writes and flushes (`sync_all`) `config.toml` + backup `config.toml.bak` to disk
    /// so custom camera order and preload selections survive process restarts and sudden power-offs.
    pub fn save(&self) {
        let c = self.clone().sanitized();
        if let Ok(toml_body) = toml::to_string_pretty(&c) {
            let header = "# Configuración de Thermalright OLED 2400x1080 (87AD:70DB) + HWiNFO64 + Cámaras RTSP / SmartPSS\n\
                          # Modos ('mode'): \"dashboard\", \"rtsp_hud\", \"rtsp\", \"camera_hud\", \"camera\", \"video_hud\", \"video\"\n\
                          #\n\
                          # CÓMO AGREGAR MÁS CÁMARAS RTSP / IP:\n\
                          #   Opción 1: Copia cualquier enlace rtsp://... (Ctrl+C), haz clic derecho en el ícono de bandeja\n\
                          #             -> \"Cámaras RTSP / IP\" -> \"+ Agregar cámara RTSP desde el Portapapeles\".\n\
                          #   Opción 2: Duplica un bloque [[rtsp_cameras]] al final de este archivo con 'name' y 'url' y guarda (Ctrl+S).\n\
                          #             Soporta RTSP estándar (Hikvision, Dahua 554, Tapo, EZVIZ, Reolink) y puertos TCP Dahua/Imou (37777/40777).\n\n";
            let full = format!("{}{}", header, toml_body);
            let target = Self::config_path();
            let tmp = target.with_file_name("config.toml.tmp");
            let bak = Self::backup_path();

            let wrote_tmp = OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .open(&tmp)
                .and_then(|mut f| {
                    f.write_all(full.as_bytes())?;
                    f.sync_all()
                })
                .is_ok();

            if wrote_tmp {
                if fs::rename(&tmp, &target).is_err() {
                    let _ = fs::copy(&tmp, &target);
                    let _ = fs::remove_file(&tmp);
                }
            } else if let Ok(mut f) = OpenOptions::new()
                .create(true)
                .write(true)
                .truncate(true)
                .open(&target)
            {
                let _ = f.write_all(full.as_bytes());
                let _ = f.sync_all();
            }

            let _ = fs::write(&bak, full.as_bytes());
        }
    }

    /// Ensures every detected camera is registered in `camera_order` on disk while strictly
    /// preserving 100% of any user-customized positions already saved in `camera_order`.
    pub fn ensure_camera_order_persisted(&mut self, smartpss_cams: &[CameraChannel]) -> bool {
        let resolved = self.resolve_cameras(smartpss_cams, false);
        if resolved.is_empty() {
            return false;
        }
        let mut merged = self.camera_order.clone();
        let mut changed = false;
        for entry in resolved {
            if !merged.iter().any(|k| k == &entry.key) {
                merged.push(entry.key);
                changed = true;
            }
        }
        if changed {
            self.camera_order = normalize_camera_key_list(&merged);
        }
        changed
    }

    pub fn sanitized(mut self) -> Self {
        self.mode = match self.mode.trim().to_ascii_lowercase().as_str() {
            "rtsp" => "rtsp".to_string(),
            "rtsp_hud" => "rtsp_hud".to_string(),
            "camera" => "camera".to_string(),
            "camera_hud" => "camera_hud".to_string(),
            "video" => "video".to_string(),
            "video_hud" => "video_hud".to_string(),
            _ => "dashboard".to_string(),
        };
        self.hud_style = Self::normalize_hud_style(&self.hud_style, "hud4");
        let raw_ag = self.auto_game_hud.trim().to_ascii_lowercase();
        if raw_ag == "off" || raw_ag == "false" || raw_ag == "none" || raw_ag == "0" {
            self.auto_game_enabled = false;
            self.auto_game_hud = "hud6".to_string();
        } else {
            self.auto_game_hud = Self::normalize_hud_style(&raw_ag, "hud6");
        }
        self.rtsp_cameras.retain(|c| !c.url.trim().is_empty());
        if self.active_rtsp_camera == 0 {
            self.active_rtsp_camera = 1;
        }
        if !self.rtsp_cameras.is_empty() && self.active_rtsp_camera > self.rtsp_cameras.len() {
            self.active_rtsp_camera = self.rtsp_cameras.len();
        }
        if self.nvr_label.trim().is_empty() {
            self.nvr_label = "NVR P2P".to_string();
        }
        self.camera_channel = self.camera_channel.clamp(1, 32);
        self.camera_grid = match self.camera_grid {
            2 => 2,
            4 => 4,
            6 => 6,
            8 => 8,
            _ => 1,
        };
        self.video_aspect = match self.video_aspect.trim().to_ascii_lowercase().as_str() {
            "fill" | "cover" | "crop" => "fill".to_string(),
            "stretch" => "stretch".to_string(),
            _ => "fit".to_string(),
        };
        self.fps = self.fps.clamp(2, 60);
        self.rotation = match self.rotation {
            90 => 90,
            180 => 180,
            270 => 270,
            _ => 0,
        };
        self.brightness = self.brightness.clamp(15, 100);
        self.jpeg_quality = self.jpeg_quality.clamp(45, 95);
        if self.camera_carousel_sec > 0 && self.camera_carousel_sec < 5 {
            self.camera_carousel_sec = 15;
        } else if self.camera_carousel_sec > 3600 {
            self.camera_carousel_sec = 60;
        }
        self.camera_order = normalize_camera_key_list(&self.camera_order);
        self.preloaded_cameras = normalize_camera_key_list(&self.preloaded_cameras);
        self.disabled_cameras = normalize_camera_key_list(&self.disabled_cameras);
        self
    }

    pub fn normalize_hud_style(raw: &str, fallback: &str) -> String {
        match raw.trim().to_ascii_lowercase().as_str() {
            "hud4" | "1" | "visor" | "cockpit" => "hud4".to_string(),
            "hud1" | "2" | "orange" | "industrial" => "hud1".to_string(),
            "hud2" | "3" | "blueprint" => "hud2".to_string(),
            "hud3" | "4" | "cyber" | "matrix" => "hud3".to_string(),
            "hud5" | "5" | "bar" | "minimal" | "panoramico" => "hud5".to_string(),
            "hud6" | "6" | "human" | "pro" => "hud6".to_string(),
            _ => fallback.to_string(),
        }
    }

    pub fn hud_display_name(key: &str) -> &'static str {
        match key.trim().to_ascii_lowercase().as_str() {
            "hud4" => "HUD 1 (Visor Central)",
            "hud1" => "HUD 2 (Industrial)",
            "hud2" => "HUD 3 (Blueprint)",
            "hud3" => "HUD 4 (Cyber Matrix)",
            "hud5" => "HUD 5 (Panorámico)",
            "hud6" => "HUD 6 (Human Pro ★)",
            _ => "HUD 6 (Human Pro ★)",
        }
    }

    fn migrate_legacy_auto_game_str(&mut self, raw_toml: &str) {
        if !raw_toml.contains("auto_game_enabled") {
            let ag = self.auto_game_hud.trim().to_ascii_lowercase();
            if !ag.is_empty() && ag != "off" && ag != "false" && ag != "none" && ag != "0" {
                self.auto_game_enabled = true;
            }
        }
    }

    pub fn has_p2p_credentials(&self) -> bool {
        !self.nvr_serial.trim().is_empty()
            && !self.nvr_user.trim().is_empty()
            && !self.nvr_password.trim().is_empty()
    }

    pub fn active_camera_id(&self) -> Option<CameraId> {
        match self.mode.as_str() {
            "rtsp" | "rtsp_hud" if !self.rtsp_cameras.is_empty() => Some(CameraId::CustomRtsp(
                self.active_rtsp_camera.clamp(1, self.rtsp_cameras.len()),
            )),
            "camera" | "camera_hud" if self.has_p2p_credentials() => {
                Some(CameraId::P2pChannel(self.camera_channel.clamp(1, 32)))
            }
            _ => None,
        }
    }

    pub fn is_camera_mode(&self) -> bool {
        matches!(self.mode.as_str(), "camera" | "camera_hud" | "rtsp" | "rtsp_hud")
    }

    /// Ordered list of 1, 2, 4, 6, or 8 CameraIds currently visible on the OLED panel
    /// (index 0 is always Camera #1 — the primary audio source when `camera_audio` is enabled!).
    pub fn visible_grid_camera_ids(&self, smartpss_cams: &[CameraChannel]) -> Vec<CameraId> {
        if !self.is_camera_mode() {
            return Vec::new();
        }
        let resolved = self.resolve_cameras(smartpss_cams, false);
        if resolved.is_empty() {
            return Vec::new();
        }
        let grid_n = (self.camera_grid as usize).clamp(1, 8);
        if grid_n == 1 {
            return self
                .active_camera_id()
                .or_else(|| Some(resolved[0].id.clone()))
                .into_iter()
                .collect();
        }

        let mut pool: Vec<CameraId> = resolved
            .iter()
            .filter(|e| e.in_cycle)
            .map(|e| e.id.clone())
            .collect();
        if pool.len() < grid_n {
            for e in &resolved {
                if !pool.contains(&e.id) {
                    pool.push(e.id.clone());
                }
            }
        }
        if pool.is_empty() {
            return Vec::new();
        }
        let start = self
            .active_camera_id()
            .and_then(|cid| pool.iter().position(|x| *x == cid))
            .unwrap_or(0);
        let take_n = grid_n.min(pool.len());
        (0..take_n)
            .map(|off| pool[(start + off) % pool.len()].clone())
            .collect()
    }

    /// True ONLY when a camera view is active and at least one visible camera needs the Dahua P2P tunnel!
    pub fn warm_dahua_p2p_needed(&self, smartpss_cams: &[CameraChannel]) -> bool {
        if !self.is_camera_mode() || !self.has_p2p_credentials() {
            return false;
        }
        if matches!(self.mode.as_str(), "camera" | "camera_hud") {
            return true;
        }
        self.visible_grid_camera_ids(smartpss_cams)
            .iter()
            .any(|c| matches!(c, CameraId::P2pChannel(_)))
    }

    pub fn is_camera_preloaded(&self, id: &CameraId) -> bool {
        let k = id.to_key();
        self.preloaded_cameras.iter().any(|x| x == &k)
    }

    /// Resolves all detected cameras (SmartPSS P2P channels + custom RTSP/IP cameras)
    /// sorted strictly by the user's custom `camera_order`, appending any newly added cameras at the end.
    pub fn resolve_cameras(
        &self,
        smartpss_cams: &[CameraChannel],
        include_unauthed_p2p: bool,
    ) -> Vec<ResolvedCameraEntry> {
        let mut available: Vec<(CameraId, String, String)> = Vec::new();
        let allow_p2p = self.has_p2p_credentials()
            || (include_unauthed_p2p && !self.nvr_serial.trim().is_empty());

        if allow_p2p {
            let nvr_lbl = self.nvr_label.trim();
            for cam in smartpss_cams {
                if is_configured_smartpss_channel(&cam.name) || cam.channel_num == self.camera_channel {
                    available.push((
                        CameraId::P2pChannel(cam.channel_num),
                        format!("{} CH{:02}", nvr_lbl, cam.channel_num),
                        cam.name.trim().to_string(),
                    ));
                }
            }
        }

        for (idx, rcam) in self.rtsp_cameras.iter().enumerate() {
            let num = idx + 1;
            let nm = if rcam.name.trim().is_empty() {
                format!("Cámara RTSP #{}", num)
            } else {
                rcam.name.trim().to_string()
            };
            available.push((
                CameraId::CustomRtsp(num),
                format!("RTSP #{}", num),
                nm,
            ));
        }

        let mut ordered = Vec::with_capacity(available.len());
        let mut placed = HashSet::with_capacity(available.len());

        for key in &self.camera_order {
            if let Some(cid) = CameraId::from_key(key) {
                if let Some((_, src_tag, name)) = available.iter().find(|(id, _, _)| *id == cid) {
                    if placed.insert(cid.clone()) {
                        let k = cid.to_key();
                        let in_cycle = !self.disabled_cameras.iter().any(|x| x == &k);
                        let preloaded = self.preloaded_cameras.iter().any(|x| x == &k);
                        ordered.push(ResolvedCameraEntry {
                            id: cid,
                            key: k,
                            source_tag: src_tag.clone(),
                            name: name.clone(),
                            in_cycle,
                            preloaded,
                        });
                    }
                }
            }
        }

        for (cid, src_tag, name) in available {
            if placed.insert(cid.clone()) {
                let k = cid.to_key();
                let in_cycle = !self.disabled_cameras.iter().any(|x| x == &k);
                let preloaded = self.preloaded_cameras.iter().any(|x| x == &k);
                ordered.push(ResolvedCameraEntry {
                    id: cid,
                    key: k,
                    source_tag: src_tag,
                    name,
                    in_cycle,
                    preloaded,
                });
            }
        }

        ordered
    }

    pub fn current_rtsp_camera(&self) -> Option<&CustomCamera> {
        if self.rtsp_cameras.is_empty() {
            None
        } else {
            let idx = self
                .active_rtsp_camera
                .saturating_sub(1)
                .min(self.rtsp_cameras.len() - 1);
            self.rtsp_cameras.get(idx)
        }
    }

    pub fn aspect_mode(&self) -> AspectMode {
        match self.video_aspect.trim().to_ascii_lowercase().as_str() {
            "fill" => AspectMode::Fill,
            "stretch" => AspectMode::Stretch,
            _ => AspectMode::Fit,
        }
    }

    pub fn hud_style_enum(&self) -> HudStyle {
        match self.hud_style.trim().to_ascii_lowercase().as_str() {
            "hud1" => HudStyle::Hud1Orange,
            "hud2" => HudStyle::Hud2Blueprint,
            "hud3" => HudStyle::Hud3CyberMatrix,
            "hud5" => HudStyle::Hud5MinimalBar,
            "hud6" => HudStyle::Hud6HumanPro,
            _ => HudStyle::Hud4Cockpit,
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Hash)]
pub enum CameraId {
    P2pChannel(u32),
    CustomRtsp(usize),
}

impl CameraId {
    pub fn to_key(&self) -> String {
        match self {
            CameraId::P2pChannel(ch) => format!("p2p:{}", ch),
            CameraId::CustomRtsp(idx) => format!("rtsp:{}", idx),
        }
    }

    pub fn from_key(raw: &str) -> Option<Self> {
        let s = raw.trim().to_ascii_lowercase();
        if let Some(rest) = s.strip_prefix("p2p:") {
            let ch = rest.trim().parse::<u32>().ok()?;
            if (1..=64).contains(&ch) {
                return Some(CameraId::P2pChannel(ch));
            }
        } else if let Some(rest) = s.strip_prefix("rtsp:") {
            let idx = rest.trim().parse::<usize>().ok()?;
            if (1..=128).contains(&idx) {
                return Some(CameraId::CustomRtsp(idx));
            }
        }
        None
    }
}

#[derive(Debug, Clone)]
pub struct ResolvedCameraEntry {
    pub id: CameraId,
    pub key: String,
    pub source_tag: String,
    pub name: String,
    pub in_cycle: bool,
    pub preloaded: bool,
}

pub fn is_configured_smartpss_channel(name: &str) -> bool {
    let trimmed = name.trim();
    if trimmed.is_empty() {
        return false;
    }
    if let Some(rest) = trimmed.strip_prefix("Channel") {
        if !rest.is_empty() && rest.chars().all(|c| c.is_ascii_digit()) {
            return false;
        }
    }
    true
}

fn normalize_camera_key_list(list: &[String]) -> Vec<String> {
    let mut seen = HashSet::new();
    let mut out = Vec::with_capacity(list.len());
    for item in list {
        if let Some(cid) = CameraId::from_key(item) {
            let k = cid.to_key();
            if seen.insert(k.clone()) {
                out.push(k);
            }
        }
    }
    out
}
