# Thermalright OLED Telemetry & RTSP/P2P Camera HUD (`87AD:70DB`)

> **Aviso legal:** Proyecto comunitario independiente de código abierto (**Licencia MIT**). No está afiliado, patrocinado ni respaldado por Thermalright, NVIDIA, Intel ni Dahua.

Motor nativo ultraligero escrito 100% en **Rust** para controlar pantallas USB **Thermalright AMOLED / LCD (`USB\VID_87AD&PID_70DB`)** en Windows 10/11 — optimizado especialmente para el panel curvo **Thermalright Wonder Vision 6.67" AMOLED (`2400×1080` a 60 Hz, protocolo USB 2.0 `SSCRM-V3` a `1600×720`)** — reemplazando por completo el software oficial *TRCC* con **telemetría directa de silicio y kernel las 24/7**, **5 diseños de HUD intercambiables**, **videovigilancia IP en vivo (`RTSP` / `Dahua P2P`) o videos locales acelerados por GPU**, y **0 bytes de escritura continua en disco**.

![Vista en vivo del HUD 4 con transmisión de fondo](assets/hud4_live_showcase.png)

---

## Tabla de Contenidos

1. [¿Por qué existe este proyecto? (Ingeniería sobre el protocolo USB `87AD:70DB`)](#1-por-qué-existe-este-proyecto-ingeniería-sobre-el-protocolo-usb-87ad70db)
2. [Anatomía Completa de la Pantalla y Sensores Utilizados (`①` a `⑫`)](#2-anatomía-completa-de-la-pantalla-y-sensores-utilizados--a-)
3. [Sistema Inteligente de Diagnóstico y Alertas (`STATES`)](#3-sistema-inteligente-de-diagnóstico-y-alertas-states)
4. [Los 5 Diseños de HUD Intercambiables](#4-los-5-diseños-de-hud-intercambiables)
5. [Los 7 Modos de Operación y Fuentes de Video / Cámaras](#5-los-7-modos-de-operación-y-fuentes-de-video--cámaras)
6. [Funciones Extra, Protección OLED y Controles Avanzados](#6-funciones-extra-protección-oled-y-controles-avanzados)
7. [Menú Interactivo de la Bandeja del Sistema (Clic Derecho)](#7-menú-interactivo-de-la-bandeja-del-sistema-clic-derecho)
8. [Instalación Rápida y Requisitos](#8-instalación-rápida-y-requisitos)
9. [Referencia Completa de `config.toml` y Comandos CLI](#9-referencia-completa-de-configtoml-y-comandos-cli)
10. [Compilación desde el Código Fuente](#10-compilación-desde-el-código-fuente)

---

## 1. ¿Por qué existe este proyecto? (Ingeniería sobre el protocolo USB `87AD:70DB`)

Aunque el panel **Thermalright Wonder Vision** monta una excelente pantalla **AMOLED 2K (`2400×1080`, 60 Hz)**, su controlador interno (`SSCRM-V3`, `PM=64 / SUB=32`) se comunica por **USB 2.0 High-Speed** recibiendo tramas JPEG precedidas por una cabecera binaria de `64 bytes` a resolución de enlace **`1600×720`**:

- **Prevención de reinicios por desbordamiento de SRAM (`Watchdog Reset`):** Si el microcontrolador de la pantalla recibe fotogramas JPEG continuos mayores a `~93 KB` a alta tasa de refresco, su memoria SRAM interna se satura y el panel se reinicia durante 2 segundos. Este motor regula dinámicamente la cuantización JPEG (`4:2:0` SIMD) cuadro a cuadro para mantener cada paquete de video/cámara en la ventana segura de **`50–68 KB`** y respeta el ciclo mínimo de `16 ms` por transferencia WinUSB, logrando **estabilidad ininterrumpida 24/7**.
- **Caché vectorial transparente del HUD a `2 Hz`:** En lugar de redibujar vectores y tipografías 15 o 30 veces por segundo encima del video, los paneles del HUD se rasterizan en una capa `RGBA` premultiplicada únicamente cuando cambian los sensores (`2 Hz`) y se componen en `< 0.4 ms` sobre el video decodificado en la GPU.
- **Cero desgaste de SSD / NVMe (`0 bytes` a disco):** Todos los logs internos (`RAM_LOG`), las trazas de FPS del kernel (`EVENT_TRACE_REAL_TIME_MODE`), las lecturas de rendimiento de disco y las tuberías de video operan **100% en memoria RAM**.
- **Sin límites de 12 horas ni licencias de pago:** No requiere *AIDA64* ni *HWiNFO64 Pro* (cuya memoria compartida gratuita caduca cada 12 horas); extrae la telemetría directamente de los drivers oficiales, registros MSR/LPC del hardware y APIs del kernel de Windows.

---

## 2. Anatomía Completa de la Pantalla y Sensores Utilizados (`①` a `⑫`)

El siguiente diagrama detalla cada una de las **12 zonas funcionales** del **`HUD 4` (Visor Táctico Central)**, qué información presenta y de qué fuente exacta de hardware o kernel obtiene los datos:

![Guía anatómica numerada del HUD 4](assets/hud4_annotated_guide.png)

### `①` Módulo de Fuente Activa y Rieles de Voltaje de Placa Base (Arriba a la Izquierda)
- **Qué muestra:**
  - Indicador LED verde en vivo con el nombre de la cámara `RTSP`, canal `NVR P2P`, archivo de video o modo `KERNEL TELEMETRY // 24/7`.
  - **Línea 1 de voltajes:** Rieles principales de la fuente y placa base **`+3.3V`**, **`+5V`** y **`+12V`** en tiempo real.
  - **Línea 2 de salud de placa:** Voltaje de la pila **`BAT CMOS` (`3V`)** y temperatura física de la placa base (**`MB °C`**).
- **Sensores y fuentes que usa:**
  - **Lectura directa de silicio Super I/O:** Consulta directamente el chip controlador **Nuvoton `NCT6798D`** (Banco 4 en puertos LPC `0x0295 / 0x0296`, sincronizado mediante el mutex global `Global\Access_ISABUS.HTP.Method`) a través del driver firmado `\\.\PawnIO` (`LpcIO.bin`), aplicando los divisores exactos de cada riel (`0x83` `+3.3V`, `0x81` `+5V`, `0x84` `+12V`, `0x88` `VBAT CMOS 3V`).
  - **Respaldo automático:** Si la placa usa otro Super I/O, fusiona automáticamente lecturas desde *FanControl* (`\\.\pipe\FanControl`) o *HWiNFO64* (Memoria Compartida / Registro Gadget `HKCU\Software\HWiNFO64\VSB`).

### `②` Caja Dinámica de Estado del Sistema (`STATES: OK`)
- **Qué muestra:** Recuadro de diagnóstico inmediato integrado a la derecha del primer módulo. Permanece en verde esmeralda (**`OK`**) cuando todos los parámetros eléctricos y térmicos son nominales, y cambia automáticamente de color, borde y texto a **Ámbar (Advertencia)** o **Rojo Coral (Crítico)** indicando exactamente el componente afectado *(ver tabla completa en la [Sección 3](#3-sistema-inteligente-de-diagnóstico-y-alertas-states))*.

### `③` Memoria RAM del Sistema (Mitad Izquierda del Trapecio Superior)
- **Qué muestra:** Memoria física utilizada en `GB` en tamaño grande (`31 px`), capacidad total instalada, porcentaje exacto de ocupación y una barra LED segmentada de 24 bloques con degradado cian-violeta.
- **Sensores y fuentes que usa:** API nativa del kernel Win32 `GlobalMemoryStatusEx` (`ullTotalPhys`, `ullAvailPhys`, `dwMemoryLoad`).

### `④` Monitor Principal (`Hz`) y Contador Gigante de `FPS` 3D (`60 px`)
- **Qué muestra:**
  - **En Escritorio (sin juego 3D activo):** Muestra en blanco/cian la tasa de refresco real configurada en tu monitor principal (ej. **`240 Hz` · `MONITOR 2K`**).
  - **Al abrir cualquier Juego 3D:** Conmuta automáticamente a **color Dorado (`Gold`)** mostrando los **FPS instantáneos en tiempo real** y el nombre limpio del proceso 3D activo (ej. `3D · CYBERPUNK`, `3D · ZENLESSZONE`), filtrando navegadores, escritorios y procesos auxiliares.
- **Sensores y fuentes que usa:**
  - **Kernel ETW directo en RAM:** Sesión en tiempo real suscrita a los proveedores del kernel gráfico de Windows `Microsoft-Windows-DXGI` (`Event 42: Present::Start`, ignorando llamadas de prueba `DXGI_PRESENT_TEST`) y `Microsoft-Windows-D3D9` (`Event 1: Present::Start`), aislando el `IDXGISwapChain` primario de mayor caudal del juego sin inyectar DLLs ni activar bloqueos *anti-cheat*.
  - **Respaldo OpenGL:** Lectura automática de `RTSSSharedMemoryV2` (*RivaTuner Statistics Server*) únicamente si se ejecuta un juego antiguo en OpenGL puro que no pase por DXGI.
  - **Refresco de escritorio:** `EnumDisplaySettingsW(ENUM_CURRENT_SETTINGS)`.

### `⑤` Módulo de Fluidez de Cuadro: `FRAMETIME (ms)` + `1% LOW (10s)` Lado a Lado (`36 px`)
- **Qué muestra:** Dos columnas alineadas a la derecha con el **mismo tamaño protagonista (`36 px`)**:
  1. **`FRAMETIME` (`ms`):** Tiempo real de entrega entre cuadros en milisegundos (ej. `4.2 ms` a 240 FPS, `7.7 ms` a 130 FPS, `16.7 ms` a 60 FPS).
  2. **`1% LOW · 10s` (en juego) / `1% LOW · DWM` (en escritorio):** Promedio real del **1% de cuadros más lentos renderizados durante los últimos 10 segundos** (estándar por conteo de cuadros de *MSI Afterburner / RTSS*, ordenando cronológicamente por `QueryPerformanceCounter` los buffers multinúcleo de todos los hilos del CPU).
  - **Semáforo dinámico de fluidez:** El número de `1% LOW` se pinta en **Verde Menta** si supera el `78%` de los FPS actuales (fluidez total), **Ámbar** entre `55%–78%`, y **Rojo Coral** por debajo del `55%` (*micro-stuttering* perceptible).
  - **Modo Escritorio activo (`DWM`):** Cuando no hay ningún juego abierto, mide la fluidez real de composición del escritorio de Windows 11 (`dwm.exe`) descartando pausas estáticas de VSync.

### `⑥` Potencia PWM de Ventiladores en Porcentaje (Arriba a la Derecha)
- **Qué muestra:** Porcentaje real de potencia (`0%–100%`) y barras segmentadas individuales para los tres canales térmicos clave del equipo:
  - **`CPU`** (Ventilador de procesador / bomba AIO) en cian.
  - **`CHA`** (Ventiladores de chasis / gabinete) en verde esmeralda.
  - **`GPU`** (Ventiladores de la tarjeta de video) en magenta.
- **Sensores y fuentes que usa:**
  - **`GPU %`:** Directo de `nvml.dll` (`nvmlDeviceGetFanSpeed_v2`).
  - **`CPU %` y `CHA %`:** Directo del canal IPC en RAM de *FanControl* (`\\.\pipe\FanControl` -> controladores PWM del `NCT6798D`), con respaldo por curva de tacómetro RPM si solo se dispone de RPM en *HWiNFO64*.

### `⑦` Ala Principal Izquierda: `[01] CPU` (Temperatura, `% Uso`, `Watts`, `Vcore` y Frecuencia)
- **Qué muestra:** Modelo limpio del procesador, reloj turbo actual en **`GHz`**, y tres bloques de alta visibilidad con barras LED de 24 segmentos + gráfico histórico inferior:
  - **`TEMP` (`53 px`):** Temperatura del encapsulado de silicio en `°C` (cambia a ámbar `≥ 73 °C` y rojo `≥ 85 °C`).
  - **`USO %` (`51 px`):** Carga global real de todos los hilos lógicos.
  - **`WATTS` (`49 px`) + `Vcore`:** Consumo eléctrico real del paquete en Watts y, justo debajo de la etiqueta, el voltaje real del núcleo (**`Vcore`**, ej. `1.016V`).
- **Sensores y fuentes que usa:**
  - **Potencia RAPL y Temperatura de Silicio:** Registros internos del procesador Intel (`MSR 0x606` unidad de energía, `MSR 0x611` acumulador `MSR_PKG_ENERGY_STATUS`, `MSR 0x1A2` `TjMax` y `MSR 0x19C` `IA32_THERM_STATUS` + bandera de *Thermal Throttling* `PROCHOT`) leídos directamente vía `\\.\PawnIO` (`IntelMSR.bin`).
  - **`Vcore`:** Registro `0x80` del Banco 4 del Super I/O `NCT6798D` (`× 0.008 V`).
  - **`% Uso`:** Tiempos del planificador del kernel de Windows (`GetSystemTimes`).

### `⑧` Muesca Biselada `#000000` Anti-Agujero (*Discreet Punch-Hole Stealth Cove*)
- **Qué hace:** El panel físico AMOLED de 6.67" del Thermalright Wonder Vision proviene de un sustrato móvil con un **orificio circular negro físico (*punch-hole*)** en el borde izquierdo (centrado en coordenadas de enlace `x ≈ 36, y = 360, radio ≈ 25 px`).
- En lugar de desperdiciar una franja negra vertical de `76 px` de arriba abajo (como hace TRCC reduciendo el área útil), el panel `[01] CPU` **esculpe una hendidura biselada a `45°` en negro puro `#000000` exactamente en `x = 0..71, y = 322..404`** (justo debajo de la barra de `WATTS`) e indenta limpiamente la gráfica histórica de CPU a su derecha. Así **se aprovecha el 100% de los píxeles del panel** sin que ningún número ni barra quede jamás pisado por el agujero físico *(también existe la opción `hide_camera_hole = true` si se prefiere una máscara lateral completa)*.

### `⑨` Ala Principal Derecha: `[02] GPU` con Sensores Térmicos Múltiples Lado a Lado
- **Qué muestra:** Modelo de GPU, frecuencia actual del núcleo en **`GHz`**, y:
  - **Fila `TEMP` Multi-Sensor Paralela:** Aprovecha el ancho completo del módulo para mostrar **simultáneamente todos los diodos térmicos físicos que exponga la tarjeta gráfica uno al costado del otro**:
    - En tarjetas **NVIDIA RTX serie 50 (Blackwell)** (donde NVIDIA eliminó el sensor *HotSpot* legacy reportando centinela `255 °C`), muestra lado a lado **`VRAM °C` (memoria GDDR7)** y **`CORE °C` (núcleo)**.
    - En tarjetas **RTX serie 30/40 o GPUs con 3 diodos activos**, muestra automáticamente las **3 columnas paralelas**: **`VRAM °C` + `HOT °C` (HotSpot) + `CORE °C`**.
  - **`USO %` (`51 px`):** Carga del motor 3D.
  - **`WATTS` (`49 px`):** Consumo total de placa (*Board Power*) con precisión de miliwatts + gráfico histórico inferior.
- **Sensores y fuentes que usa:** Invocación directa en memoria a las librerías oficiales del driver NVIDIA:
  - **`nvml.dll`:** `nvmlDeviceGetTemperature`, `nvmlDeviceGetPowerUsage`, `nvmlDeviceGetUtilizationRates`, `nvmlDeviceGetClockInfo`, `nvmlDeviceGetMemoryInfo` y `nvmlDeviceGetCurrentClocksThrottleReasons` (máscara `0x60` para *Hardware Thermal Slowdown*).
  - **`nvapi64.dll`:** `NvAPI_QueryInterface(0x65FE3AAD)` (`NvAPI_GPU_ThermalGetSensors`) para extraer los diodos térmicos internos de memoria VRAM GDDR y HotSpot directo del bus I2C interno de la GPU.

### `⑩` Módulos Inferiores Laterales: `[03] DISCOS // NVMe & SSD` y `[04] DISCOS // SECUNDARIOS`
- **Qué muestra:** Hasta **4 unidades físicas de almacenamiento** clasificadas automáticamente por tecnología (**NVMe -> SSD SATA -> HDD**), mostrando para cada disco:
  - Índice físico, tipo (`[NVMe]`, `[SSD]`, `[HDD]`) y modelo limpio.
  - **Temperatura actual en `°C`** con alerta cromática según el umbral térmico propio del fabricante del disco (o `OK` en verde si un HDD secundario no reporta atributo térmico).
  - **Velocidad de Lectura (`R:`) y Escritura (`W:`) en tiempo real** para cada unidad física por separado, escalando dinámicamente entre `KB/s` y `MB/s`, más barra de actividad/temperatura.
- **Sensores y fuentes que usa:** Consultas directas `DeviceIoControl` del kernel de Windows sobre `\\.\PhysicalDrive0..7` con privilegios de solo consulta (`dwDesiredAccess = 0`, **no despierta discos mecánicos en reposo**):
  - `IOCTL_DISK_PERFORMANCE` (contadores en RAM del gestor de particiones de Windows).
  - `IOCTL_STORAGE_QUERY_PROPERTY` (`StorageDeviceTemperatureProperty = 52` y `StorageAdapterProtocolSpecificProperty` NVMe/S.M.A.R.T. cada 5 s).

### `⑪` Trapecio Inferior Central: `[05] RED EN TIEMPO REAL // DATA IN & DATA OUT`
- **Qué muestra:** Tasas reales instantáneas de descarga (**`↓ DATA IN`** en cian) y subida (**`↑ DATA OUT`** en violeta) con auto-escala dinámica (`KB/s` <-> `MB/s`) y dos osciloscopios de historial independientes.
- **Sensores y fuentes que usa:** `GetIfTable` (`iphlpapi.dll`), filtrando exclusivamente adaptadores físicos activos Ethernet (`IF_TYPE_ETHERNET_CSMACD = 6`) y Wi-Fi (`IF_TYPE_IEEE80211 = 71`) y **deduplicando subcapas virtuales de Windows WFP/QoS por dirección física MAC de 6 bytes** para que el tráfico nunca se duplique ni cuente tráfico loopback local (`127.0.0.1` de túneles RTSP/P2P).

### `⑫` Visor Táctico Central Abierto (`964 × 518 px` Libres para Cámara IP o Video)
- **Qué muestra:** Retícula HUD sutil en los bordes interiores que deja completamente despejado el centro de la pantalla para visualizar en vivo **cámaras de seguridad `RTSP`**, canales remotos **`Dahua P2P / SmartPSS`**, **videos locales a 60 fps** o negro puro `#000000` AMOLED en modo solo sensores.

---

## 3. Sistema Inteligente de Diagnóstico y Alertas (`STATES`)

El recuadro **`STATES`** (presente en los 5 HUDs) audita continuamente la salud eléctrica y térmica del PC cada `500 ms` aplicando la siguiente jerarquía de reglas:

| Estado | Código en Pantalla | Condición que lo Dispara |
| :--- | :--- | :--- |
| **Nominal (Verde)** | `OK` | Todos los voltajes ATX, batería CMOS, ventiladores y temperaturas dentro de rango seguro. |
| **Crítico (Rojo)** | `THROTTLE!` / `GPU LIMIT!` | El procesador activó la señal física `PROCHOT` (`MSR 0x19C`) o la GPU activó *Hardware Thermal Slowdown* (`NVML`). |
| **Crítico (Rojo)** | `12V CRIT!` / `5V CRIT!` / `3.3V CRIT!` | Riel ATX fuera de `±8%` (`12V` fuera de `11.04–12.96V`, `5V` fuera de `4.60–5.40V`, `3.3V` fuera de `3.04–3.56V`). |
| **Advertencia (Ámbar)** | `12V ALERTA` / `5V ALERTA` / `3.3V ALERTA` | Riel ATX fuera de `±5%` estándar ATX (`12V` fuera de `11.40–12.60V`, `5V` fuera de `4.75–5.25V`, `3.3V` fuera de `3.135–3.465V`). |
| **Crítico / Ámbar** | `BAT 3V!` / `BAT 3V` | Batería `CMOS CR2032` agotándose (`< 2.75V` advertencia, `< 2.55V` crítico). |
| **Crítico / Ámbar** | `CPU TEMP!` / `CPU ALTA` | Temperatura de CPU `≥ 85 °C` (advertencia) o `≥ 92 °C` (crítico). |
| **Crítico / Ámbar** | `GPU TEMP!` / `GPU ALTA` | Temperatura de GPU Core `≥ 83 °C` (advertencia) o `≥ 88 °C` / HotSpot `≥ 100 °C` (crítico). |
| **Crítico / Ámbar** | `NVMe / HDD TEMP` | Cualquier unidad supera el umbral `Warning` o `Critical` reportado por su controlador NVMe/S.M.A.R.T. (`60 °C / 70 °C` por defecto). |
| **Advertencia** | `FAN ALERT` / `RAM > 95%` | Ventilador de CPU en `0 RPM` con CPU `> 65 °C`, o memoria RAM física saturada por encima del `95%`. |

---

## 4. Los 5 Diseños de HUD Intercambiables

Puedes alternar en vivo entre **5 estilos visuales completos** desde el menú de bandeja (`Diseño de HUD Intercambiable`) o editando `hud_style` en `config.toml`:

### `hud4` — Visor Táctico Central *(Predeterminado y recomendado para Cámaras / Video)*
Diseñado específicamente para enmarcar cámaras en vivo o video en el centro sin tapar la imagen, con números gigantes y muesca discreta integrada para el *punch-hole*.
![HUD 4 en modo OLED Negro Puro](assets/hud4_preview.png)

### `hud1` — Industrial Naranja & Anillos Radiales
Inspirado en paneles industriales de telemetría con medidores circulares de carga/potencia, curvas históricas sombreadas, rieles de voltaje ATX/CMOS y barras PWM de ventiladores.
![HUD 1 Industrial Naranja](assets/hud1_preview.png)

### `hud2` — Técnico Blueprint (3 Columnas)
Arquitectura limpia de tres columnas simétricas (`CPU + RAM` | `GPU + Analizador de Red` | `4 Discos + FPS/1% Low + Ventiladores`) con indicadores LED cian y esmeralda.
![HUD 2 Blueprint](assets/hud2_preview.png)

### `hud3` — Cyber Matrix Neón (Cyan & Magenta)
 Cámaras de telemetría diferenciadas por color para CPU (`Cyan`), GPU (`Magenta`), VRAM (`Violeta`), analizador dual de flujo de red y matriz térmica de discos.
![HUD 3 Cyber Matrix](assets/hud3_preview.png)

### `hud5` — Barra Inferior Compacta (*Minimal Dock*)
Deja casi el `85%` superior de la pantalla completamente libre para ver la cámara o el video a gran tamaño, concentrando las 8 métricas esenciales + `STATES` en un dock inferior translúcido.
![HUD 5 Barra Inferior Compacta](assets/hud5_preview.png)

---

## 5. Los 7 Modos de Operación y Fuentes de Video / Cámaras

Configurables en tiempo real desde el menú de clic derecho o mediante `mode` en `config.toml`:

1. **`dashboard`** — Solo telemetría sobre fondo **`#000000` negro puro AMOLED** (los píxeles negros permanecen físicamente apagados, consumo mínimo y máximo contraste).
2. **`rtsp_hud`** — Cámara IP `RTSP` en vivo de fondo + el HUD de sensores elegido superpuesto.
3. **`rtsp`** — Solo Cámara IP `RTSP` limpia (sin paneles de sensores).
4. **`camera_hud`** — Canal de grabador `Dahua P2P / SmartPSS` en vivo de fondo + HUD de sensores superpuesto.
5. **`camera`** — Solo Canal de grabador `Dahua P2P / SmartPSS` limpio.
6. **`video_hud`** — Archivo de video local (`.mp4`, `.mkv`, `.webm`, `.avi`, `.mov`, `.gif`) en bucle infinito + HUD de sensores superpuesto.
7. **`video`** — Solo archivo de video local en bucle.

> **Compatibilidad universal de URLs de cámaras:** El analizador integrado (`src/video.rs` y `src/dahua_sdk.rs`) soporta tanto **RTSP estándar** (`rtsp://`, `rtsps://`, Hikvision `/Streaming/Channels/101`, Dahua `/cam/realmonitor`, Tapo, EZVIZ, Reolink, Amcrest), incluyendo contraseñas complejas con caracteres `@`, como **puertos propietarios TCP Dahua/Imou** (`37777` / `40777` vía `dhnetsdk.dll` + `dhplay.dll` si SmartPSS está instalado) y cambio automático entre *Main Stream HD* y *Sub-Stream* ligero.

---

## 6. Funciones Extra, Protección OLED y Controles Avanzados

- **Decodificación de Video por Hardware GPU (`RTX / Radeon / Intel`):**
  - `FFmpeg` intenta automáticamente la cadena **`-hwaccel cuda` (motor dedicado NVDEC NVIDIA) -> `-hwaccel d3d11va` (Direct3D 11 Video Acceleration para NVIDIA/AMD/Intel) -> `CPU`**, descargando por completo al procesador mientras juegas.
  - Incluye **filtro inteligente anti-cuadro verde (*pre-IDR filter*)**: al conectar o cambiar de cámara RTSP a mitad de un GOP, descarta los cuadros P incompletos (`YUV 0,0,0`) hasta recibir el primer *keyframe* limpio.
- **Continuidad de Cámaras en Juegos:** Abrir un juego 3D **nunca detiene ni pausa tus cámaras de vigilancia**; la cámara sigue transmitiendo en segundo plano acelerada por el motor NVDEC independiente de la GPU mientras el HUD conmuta automáticamente a modo FPS 3D en dorado.
- **Atajos Globales de Teclado (`Ctrl + Alt + Flecha Izquierda / Derecha`):**
  - Registrados a nivel de sistema (`RegisterHotKey`): puedes cambiar a la cámara anterior o siguiente en cualquier momento (incluso desde dentro de un juego a pantalla completa) recorriendo todos tus canales P2P activos y tus cámaras `[[rtsp_cameras]]`.
- **Modo Carrusel de Cámaras Opcional:**
  - **Desactivado por defecto (`camera_carousel_sec = 0`)** para no cambiarte la cámara mientras vigilas algo importante, con opción de activarlo a **`15 s`**, **`30 s`** o **`60 s`** desde el menú de bandeja.
- **Espejo Automático de Apagado de Monitores y Protector de Pantalla de Windows (`mirror_monitor_sleep`):**
  - Escucha eventos de energía del kernel (`GUID_CONSOLE_DISPLAY_STATE`) y detecta cuando Windows activa el protector de pantalla (`scrnsave.scr`, ignorando mini-vistas previas `/p` del Panel de Control).
  - Cuando tus monitores principales se apagan o entra el protector de pantalla negro, la pantalla Thermalright pasa automáticamente a **`#000000` negro puro (100% píxeles OLED apagados)** manteniendo el stream tibio en reposo para **despertar en `< 50 ms`** apenas muevas el mouse (y pausando el stream solo si los monitores permanecen apagados más de 15 minutos seguidos durante la noche).
- **3 Modos de Relación de Aspecto (`video_aspect`):**
  - **`fit` (Predeterminado):** Mantiene la altura máxima dentro del panel con ancho proporcional `16:9` / `4:3` sin deformar la imagen, rellenando los laterales con barras negras `#000000` (donde se alojan perfectamente las alas laterales del `HUD 4`).
  - **`fill`:** Rellena el formato `20:9` completo haciendo zoom proporcional con recorte superior/inferior.
  - **`stretch`:** Estira horizontalmente el video a `1600×720`.
- **Anti-Burn-In Orbital (`anti_burn_in`):** Desplazamiento sinusoidal imperceptible de `±3 px` cada 2 minutos en modo `dashboard` estático para distribuir el desgaste de subpíxeles orgánicos.
- **Rotación en 4 Orientaciones (`0°`, `90°`, `180°`, `270°`)** *(incluye layout vertical dedicado para `90° / 270°`)* y **Control de Brillo por Software (`15%–100%`)**.
- **Recarga en Caliente sin Lecturas de Disco:** Vigila cambios en `config.toml` mediante notificaciones de kernel `FindFirstChangeNotificationW`: cualquier cambio que guardes con `Ctrl + S` en `config.toml` se aplica en vivo en `< 1 s` sin reiniciar el programa.

---

## 7. Menú Interactivo de la Bandeja del Sistema (Clic Derecho)

Al ejecutarse, el programa crea un ícono junto al reloj de Windows con el estado USB y FPS actuales. Al hacer **clic derecho** accedes a todas las funciones sin tocar código:

- **Selector de Modo Principal:** Dashboard OLED Negro Puro / Cámara RTSP + HUD / Solo RTSP / Cámara Dahua P2P + HUD / Solo P2P / Video Local + HUD / Solo Video.
- **`Diseño de HUD Intercambiable`:** Cambio instantáneo entre `HUD 4`, `HUD 1`, `HUD 2`, `HUD 3` y `HUD 5`.
- **`Cámaras RTSP / IP Personalizadas`:**
  - Lista de todas tus cámaras registradas para cambiar con un clic.
  - **`+ Agregar cámara RTSP desde el Portapapeles (Ctrl+C)`:** Copia cualquier enlace `rtsp://...`, haz clic aquí y el programa valida la URL, la agrega a `config.toml` y la pone en pantalla al instante.
  - Selector *Main Stream HD* vs *Sub-Stream ligero*.
- **`Cámaras Dahua P2P / SmartPSS`:** Acceso directo para configurar tu Serial/Usuario/Clave P2P, lista de canales `CH01..CH16+` (con lectura automática de nombres si tienes *SmartPSS* instalado) y toggle de *Sub-Stream*.
- **`Cambio de Cámaras & Modo Carrusel`:** Botones `◄ Cámara Anterior` / `► Cámara Siguiente` (`Ctrl+Alt+Flechas`) y temporizador de Carrusel (`Desactivado` / `15 s` / `30 s` / `60 s`).
- **`Elegir archivo de Video / GIF (.mp4, .mkv, .gif)...`:** Selector nativo de archivos de Windows.
- **`Relación de Aspecto (Cámaras / Video)`:** `Ajustar altura proporcional + barras negras`, `Rellenar toda la pantalla (Zoom)` o `Estirar 20:9`.
- **Opciones de Pantalla:** `Velocidad FPS` (`15 / 20 / 25 / 30 / 60 FPS`), `Rotación` (`0° / 90° / 180° / 270°`), `Brillo OLED` (`100% / 80% / 60% / 40%`), `Ocultar agujero lateral izquierdo con franja completa`, `Protección Anti-Burn-In`, **`Apagar OLED con monitor / protector de pantalla`** e **`Iniciar automáticamente con Windows`**.
- **Herramientas Integradas:**
  - **`Capturar imagen actual de pantalla (.png)`:** Guarda exactamente el fotograma `1600×720` que se está enviando al panel OLED en `captura_pantalla_thermalright.png` y lo abre al instante.
  - **`Editar configuración (config.toml)`** *(también accesible con doble clic izquierdo en el ícono de bandeja)*.
  - **`Ver registro de diagnóstico (desde RAM)`:** Vuelca bajo demanda el buffer circular en memoria RAM a `hwinfo-oled.log` únicamente cuando tú lo solicitas.

---

## 8. Instalación Rápida y Requisitos

### Opción 1: Instalador Autoinstalable de Windows (Recomendado)
1. Descarga **[`Thermalright-OLED-HUD-Setup-v1.0.0.exe`](https://github.com/hecthork/thermalright-oled-hud/releases/latest)** desde la sección **Releases** *(también tienes disponible la edición `Portable .zip`)*.
2. Ejecútalo *(recomendado: clic derecho -> **Ejecutar como administrador** para habilitar el autoarranque elevado sin UAC, necesario para la sesión Kernel ETW de FPS y lectura directa `PawnIO`)*.
3. El asistente instalará el ejecutable limpio en `%LOCALAPPDATA%\Programs\Thermalright-OLED-HUD`, creará un **`config.toml` en blanco** (sin cámaras ni datos precargados), accesos directos en Escritorio/Menú Inicio y `Desinstalar.bat`.

### Requisitos y componentes opcionales
- **Sistema Operativo:** Windows 10 o Windows 11 (`x64`).
- **Driver USB del panel:** Driver WinUSB de Thermalright para `VID_87AD&PID_70DB` *(queda instalado automáticamente si alguna vez instalaste el paquete base de TRCC; recuerda mantener TRCC cerrado para que no bloquee el puerto USB)*.
- **`ffmpeg.exe` *(solo si usas cámaras RTSP o videos locales)*:** Coloca `ffmpeg.exe` en la carpeta del programa o tenlo disponible en el `PATH` de Windows (también detecta automáticamente `C:\Program Files\TRCCCAP\ffmpeg.exe` si estaba presente).
- **Driver `PawnIO` / *FanControl* *(opcional, recomendado para telemetría directa de placa 24/7)*:** Si tienes instalado [*FanControl*](https://getfancontrol.com/) o [*PawnIO*](https://pawnio.eu/), el programa utiliza automáticamente sus módulos firmados para leer voltajes Super I/O y Watts RAPL del silicio sin necesidad de HWiNFO64.
- **`dh-fwd.exe` *(solo si deseas conectarte a un NVR Dahua remoto mediante número de serie P2P)*:** Coloca `dh-fwd.exe` junto al ejecutable (el programa bloquea automáticamente su `dh-fwd.log` en `0 bytes` de solo lectura para no escribir en tu SSD).

---

## 9. Referencia Completa de `config.toml` y Comandos CLI

### Parámetros de `config.toml`

| Clave | Valores | Por Defecto | Descripción |
| :--- | :--- | :--- | :--- |
| `mode` | `"dashboard"`, `"rtsp_hud"`, `"rtsp"`, `"camera_hud"`, `"camera"`, `"video_hud"`, `"video"` | `"dashboard"` | Fuente visual activa y visibilidad del HUD. |
| `hud_style` | `"hud4"`, `"hud1"`, `"hud2"`, `"hud3"`, `"hud5"` | `"hud4"` | Plantilla de HUD seleccionada. |
| `active_rtsp_camera` | `1..N` | `1` | Cámara activa dentro de la lista `[[rtsp_cameras]]`. |
| `rtsp_substream` | `true` / `false` | `false` | Solicita Sub-Stream ligero (`true`) o Main Stream HD (`false`) en URLs compatibles. |
| `nvr_label` | Texto libre | `"NVR P2P"` | Etiqueta mostrada en el HUD y menú para tu grabador P2P. |
| `nvr_serial` | Serial P2P | `""` | Número de serie P2P de tu grabador Dahua *(vacío por defecto)*. |
| `nvr_user` | Usuario | `""` | Usuario de tu grabador Dahua *(vacío por defecto)*. |
| `nvr_password` | Contraseña | `""` | Contraseña local de tu grabador *(vacía por defecto)*. |
| `camera_channel` | `1..32` | `1` | Número de canal del grabador P2P a visualizar. |
| `camera_substream` | `true` / `false` | `true` | Usa Sub-Stream para fluidez en conexiones remotas por Internet. |
| `video_aspect` | `"fit"`, `"fill"`, `"stretch"` | `"fit"` | Relación de aspecto de cámaras y videos. |
| `hide_camera_hole` | `true` / `false` | `false` | `false` usa la muesca discreta integrada al 100% del panel; `true` recorta una franja izquierda de `76 px`. |
| `camera_carousel_sec` | `0` o `5..3600` | `0` | Segundos entre rotaciones automáticas de cámara (`0` = desactivado). |
| `mirror_monitor_sleep` | `true` / `false` | `true` | Apaga el panel OLED (`#000000`) cuando Windows apaga monitores o activa el protector de pantalla. |
| `video_path` | Ruta local | `""` | Ruta a archivo `.mp4 / .mkv / .webm / .gif` para modos `video_hud` y `video`. |
| `fps` | `2..60` | `15` | FPS objetivo (limitado automáticamente a máx `30` en modos de video/cámara para estabilidad USB 2.0). |
| `rotation` | `0`, `90`, `180`, `270` | `0` | Orientación física de la pantalla. |
| `brightness` | `15..100` | `80` | Nivel de brillo en porcentaje. |
| `jpeg_quality` | `45..95` | `78` | Calidad base JPEG (autoajustada en video para mantenerse bajo el techo SRAM de `68 KB`). |
| `anti_burn_in` | `true` / `false` | `true` | Desplazamiento orbital de píxeles (`±3 px`) en modo `dashboard`. |

### Ejemplo para agregar múltiples cámaras IP / RTSP
```toml
[[rtsp_cameras]]
name = "Entrada Principal"
url = "rtsp://admin:tu_clave@192.168.1.50:554/Streaming/Channels/101"

[[rtsp_cameras]]
name = "Cochera"
url = "rtsp://admin:tu_clave@192.168.1.51:554/cam/realmonitor?channel=1&subtype=0"
```

### Comandos de Línea de Comandos (CLI)
El ejecutable soporta banderas de diagnóstico y automatización:
- `thermalright-oled-hud.exe --capture [ruta_opcional.png]` — Solicita al servicio activo guardar instantáneamente una captura PNG exacta de lo que se muestra en la pantalla OLED.
- `thermalright-oled-hud.exe --self-test [salida.png]` — Prueba la conexión WinUSB `87AD:70DB`, renderiza un cuadro con sensores reales y lo envía a la pantalla.
- `thermalright-oled-hud.exe --test-rtsp-preview [salida.png]` — Verifica la conexión con la primera cámara de `[[rtsp_cameras]]` y envía un cuadro de prueba con HUD.
- `thermalright-oled-hud.exe --test-all-huds <carpeta_destino>` — Genera vistas previas `.png` de los 5 diseños de HUD con la telemetría actual del equipo.
- `thermalright-oled-hud.exe --dump-sensors` — Vuelca todos los sensores crudos detectados a `hwinfo-sensors-dump.txt` y consola.

---

## 10. Compilación desde el Código Fuente

Requiere [Rust](https://rustup.rs/) en Windows (`x86_64-pc-windows-msvc` o `x86_64-pc-windows-gnu`):

```powershell
# 1. Clonar el repositorio
git clone https://github.com/hecthork/thermalright-oled-hud.git
cd thermalright-oled-hud

# 2. Crear tu configuración local a partir de la plantilla limpia
Copy-Item config.example.toml config.toml

# 3. Compilar el ejecutable principal optimizado
cargo build --release --bin hwinfo-oled

# 4. (Opcional) Compilar el instalador autoinstalable de un solo archivo (.exe)
cargo build --release --bin Thermalright-OLED-HUD-Setup
```

---

## Licencia

Distribuido bajo la **Licencia MIT**. Consulta el archivo [`LICENSE`](LICENSE) para el texto legal completo.
