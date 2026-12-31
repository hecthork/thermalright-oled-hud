use serde::{Deserialize, Serialize};
use std::fs;
use std::path::PathBuf;
use std::time::SystemTime;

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
    /// Ref 1: Industrial Naranja con anillos radiales y gráficas de rejilla
    Hud1Orange,
    /// Ref 2: Técnico Blueprint de 3 columnas con barras LED segmentadas
    Hud2Blueprint,
    /// Ref 3: Cyber Matrix Neón (Cyan / Magenta) con analizador de red
    Hud3CyberMatrix,
    /// Ref 4 (Principal): Visor Táctico Central con espacio libre en el centro para Cámara/Video
    Hud4Cockpit,
    /// Barra inferior compacta minimalista
    Hud5MinimalBar,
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
    /// false = Main Stream HD (1080p nítido), true = Sub-Stream ligero en cámaras RTSP/Dahua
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
    /// true = Sub-Stream (fluido por Internet remoto, 15-25 FPS), false = Main Stream HD
    pub camera_substream: bool,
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
    /// Lista de cámaras RTSP / IP personalizadas (puedes agregar tantas bloques [[rtsp_cameras]] como quieras)
    pub rtsp_cameras: Vec<CustomCamera>,
}

impl Default for AppConfig {
    fn default() -> Self {
        Self {
            mode: "dashboard".to_string(),
            hud_style: "hud4".to_string(),
            active_rtsp_camera: 1,
            rtsp_substream: false,
            nvr_label: "NVR P2P".to_string(),
            nvr_serial: String::new(),
            nvr_user: String::new(),
            nvr_password: String::new(),
            camera_channel: 1,
            camera_substream: true,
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

    pub fn load_or_create() -> (Self, Option<SystemTime>) {
        let path = Self::config_path();
        if !path.exists() {
            let def = Self::default();
            def.save();
        }
        let cfg = fs::read_to_string(&path)
            .ok()
            .and_then(|s| toml::from_str::<AppConfig>(&s).ok())
            .unwrap_or_default()
            .sanitized();
        let mtime = fs::metadata(&path).ok().and_then(|m| m.modified().ok());
        (cfg, mtime)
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
            if let Ok(txt) = fs::read_to_string(&path) {
                if let Ok(parsed) = toml::from_str::<AppConfig>(&txt) {
                    *self = parsed.sanitized();
                    return true;
                }
            }
        }
        false
    }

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
            let _ = fs::write(Self::config_path(), format!("{}{}", header, toml_body));
        }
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
        self.hud_style = match self.hud_style.trim().to_ascii_lowercase().as_str() {
            "hud1" | "1" | "orange" => "hud1".to_string(),
            "hud2" | "2" | "blueprint" => "hud2".to_string(),
            "hud3" | "3" | "cyber" | "matrix" => "hud3".to_string(),
            "hud5" | "5" | "bar" | "minimal" => "hud5".to_string(),
            _ => "hud4".to_string(),
        };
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
        self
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
            _ => HudStyle::Hud4Cockpit,
        }
    }
}
