# Thermalright OLED Telemetry & RTSP/P2P Camera HUD (Rust)

> **Aviso legal:** Proyecto comunitario independiente de código abierto (**MIT**). No está afiliado, patrocinado ni respaldado por Thermalright, NVIDIA, Intel ni Dahua.

Motor nativo ultraligero en **Rust** para controlar pantallas USB **Thermalright AMOLED / LCD (`VID_87AD&PID_70DB`)** en Windows 10/11 — diseñado originalmente para el panel **Wonder Vision 6.67" AMOLED (`2400×1080`, resolución de enlace `1600×720`)** — con **0 escrituras continuas a disco**, **5 diseños de HUD intercambiables**, telemetría directa de kernel/hardware y soporte opcional para **cámaras IP RTSP, túneles P2P Dahua y videos locales** decodificados por GPU.

![HUD 4 - Visor Táctico Central](assets/hud4_preview.png)

<details>
<summary><b>Ver capturas de los demás diseños de HUD incluidos (HUD 1, HUD 2, HUD 3)</b></summary>

### HUD 1 — Industrial Naranja & Gráficas Radiales
![HUD 1](assets/hud1_preview.png)

### HUD 2 — Técnico Blueprint (3 Columnas)
![HUD 2](assets/hud2_preview.png)

### HUD 3 — Cyber Matrix Neón (Cyan / Magenta)
![HUD 3](assets/hud3_preview.png)

</details>

---

## Características principales

- **100% Nativo en Rust (Sin Electron ni .NET):** Consumo mínimo de RAM y CPU, con todos los registros y trazas operando exclusivamente en memoria RAM para proteger tus SSD/NVMe las 24/7.
- **Telemetría Directa 24/7 (Sin depender de licencias de HWiNFO64 Pro):**
  - **FPS en tiempo real + `1% Low (10s)` + `Frametime (ms)`:** Medidos directamente desde el kernel de Windows vía **ETW en memoria RAM** (`Microsoft-Windows-DXGI` / `D3D9`), tanto en juegos 3D como en el compositor del escritorio (`dwm.exe`), con respaldo automático de RivaTuner (`RTSS`) para OpenGL puro.
  - **GPU NVIDIA directa (`nvml.dll` + `nvapi64.dll`):** Temperaturas múltiples lado a lado (`CORE`, `VRAM GDDR`, `HOTSPOT` si el modelo dispone del sensor), Watts reales, `% de uso`, `% Fan`, frecuencia y alertas de *Thermal Throttling*.
  - **CPU, Placa Base, Discos y Red:** Lectura directa de rieles ATX (`+3.3V`, `+5V`, `+12V`, batería `CMOS 3V`, `Vcore`) y potencia Intel RAPL (`Watts` y `PROCHOT`) cuando el driver `PawnIO` (incluido con *FanControl* / *LibreHardwareMonitor*) está presente, además de compatibilidad opcional automática con *FanControl*, *HWiNFO64* y *MSI Afterburner*. Temperaturas NVMe/SSD/HDD, velocidades de lectura/escritura por unidad y tráfico `DATA IN / DATA OUT` directo por Win32.
- **5 Diseños de HUD Intercambiables al 100% del panel:**
  - **`HUD 4` (Predeterminado):** Visor táctico central con espacio abierto para cámaras en vivo o video, números de alta legibilidad y muesca biselada `#000000` discreta alrededor del agujero físico izquierdo (*punch-hole*) del panel OLED.
  - **`HUD 1` a `HUD 5`:** Industrial Naranja, Técnico Blueprint, Cyber Matrix Neón y Barra Inferior Compacta, cambiables al instante desde el ícono de bandeja del sistema.
- **Cámaras IP `RTSP`, Grabadores `Dahua P2P` y Video por Hardware GPU:**
  - Decodificación acelerada por hardware (`CUDA NVDEC` -> `D3D11VA` -> `CPU`) mediante `FFmpeg`.
  - Cambio rápido entre cámaras en cualquier momento con el atajo global **`Ctrl + Alt + Flecha Izquierda / Derecha`** (y modo carrusel opcional, desactivado por defecto).
- **Protección AMOLED Inteligente:**
  - **Espejo automático de monitor y protector de pantalla:** Cuando Windows apaga tus monitores o activa el protector de pantalla, el panel OLED se pone en `#000000` puro (100% de píxeles físicamente apagados) y despierta al instante al mover el mouse.

---

## Instalación rápida (Ejecutable / Instalador)

1. Ve a la sección **Releases** del repositorio y descarga **`Thermalright-OLED-HUD-Setup-v1.0.0.exe`** (o el paquete portable `.zip`).
2. Ejecuta el instalador: creará la carpeta del programa con un archivo **`config.toml` completamente limpio**, accesos directos en Escritorio/Menú Inicio y la opción de autoarranque con Windows.
3. Haz **clic derecho en el ícono de la bandeja del sistema** (junto al reloj de Windows) para cambiar entre los 5 HUDs, ajustar brillo/FPS/rotación o agregar tus propias cámaras.

### Requisitos del sistema
- **Windows 10 / 11 (x64)** con el driver WinUSB de la pantalla Thermalright `87AD:70DB` instalado (se instala automáticamente si alguna vez conectaste/instalaste el driver base de TRCC).
- *(Opcional — para cámaras RTSP o videos)*: Tener **`ffmpeg.exe`** instalado en el `PATH` de Windows o copiado en la misma carpeta del programa.
- *(Opcional — para conexión por número de serie P2P Dahua)*: Colocar `dh-fwd.exe` en la carpeta del programa y rellenar tu propio `nvr_serial`, `nvr_user` y `nvr_password` en `config.toml`.
- *(Opcional — para voltajes Super I/O y Watts RAPL directos)*: Tener instalado el driver firmado `PawnIO` / *FanControl* y ejecutar con privilegios de administrador (necesario también para la sesión Kernel ETW de FPS).

---

## Cómo configurar tus propias cámaras

### Opción A: Cámaras IP / RTSP (Hikvision, Dahua, EZVIZ, Tapo, Reolink, etc.)
1. Copia cualquier enlace `rtsp://usuario:clave@ip:554/...` al portapapeles (`Ctrl + C`).
2. Haz clic derecho en el ícono de la bandeja -> **`Cámaras RTSP / IP Personalizadas`** -> **`+ Agregar cámara RTSP desde el Portapapeles`**.
3. O bien edita `config.toml` agregando tantos bloques `[[rtsp_cameras]]` como necesites:

```toml
[[rtsp_cameras]]
name = "Entrada Principal"
url = "rtsp://usuario:clave@192.168.1.50:554/Streaming/Channels/101"
```

### Opción B: Grabador NVR/DVR Dahua por Serial P2P
Abre `config.toml` desde el menú de bandeja y completa tus propios datos:

```toml
mode = "camera_hud"
nvr_label = "MI NVR"
nvr_serial = "TU_NUMERO_DE_SERIE_P2P"
nvr_user = "tu_usuario"
nvr_password = "tu_contraseña"
camera_channel = 1
```

---

## Compilar desde el código fuente

```powershell
# 1. Clonar el repositorio
git clone https://github.com/hecthork/thermalright-oled-hud.git
cd thermalright-oled-hud

# 2. Copiar la plantilla limpia de configuración
Copy-Item config.example.toml config.toml

# 3. Compilar el ejecutable principal optimizado
cargo build --release --bin hwinfo-oled

# 4. (Opcional) Compilar el instalador autoinstalable de un solo archivo (.exe)
cargo build --release --bin Thermalright-OLED-HUD-Setup
```

## Licencia

Distribuido bajo la licencia **MIT**. Consulta el archivo `LICENSE` para más detalles.
