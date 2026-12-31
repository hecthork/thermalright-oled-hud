#![windows_subsystem = "windows"]

use std::env;
use std::ffi::c_void;
use std::fs;
use std::os::windows::process::CommandExt;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::ptr::{null, null_mut};

const CREATE_NO_WINDOW: u32 = 0x0800_0000;

const MB_OK: u32 = 0x0000_0000;
const MB_YESNO: u32 = 0x0000_0004;
const MB_ICONINFORMATION: u32 = 0x0000_0040;
const MB_ICONQUESTION: u32 = 0x0000_0020;
const MB_ICONERROR: u32 = 0x0000_0010;
const IDYES: i32 = 6;
const SW_SHOWNORMAL: i32 = 1;

// Embeds the freshly compiled, 100% sanitized release binary & clean template files
const APP_BYTES: &[u8] = include_bytes!("../../target/x86_64-pc-windows-gnu/release/hwinfo-oled.exe");
const CLEAN_CONFIG_TOML: &str = include_str!("../../config.example.toml");
const README_CONTENT: &str = include_str!("../../README.md");
const LICENSE_CONTENT: &str = include_str!("../../LICENSE");

#[link(name = "user32")]
extern "system" {
    fn MessageBoxW(hwnd: *mut c_void, text: *const u16, caption: *const u16, utype: u32) -> i32;
}

#[link(name = "shell32")]
extern "system" {
    fn ShellExecuteW(
        hwnd: *mut c_void,
        op: *const u16,
        file: *const u16,
        params: *const u16,
        dir: *const u16,
        show: i32,
    ) -> *mut c_void;
}

fn to_wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn msg_box(title: &str, body: &str, flags: u32) -> i32 {
    let w_title = to_wide(title);
    let w_body = to_wide(body);
    unsafe { MessageBoxW(null_mut(), w_body.as_ptr(), w_title.as_ptr(), flags) }
}

fn open_in_shell(path: &Path) {
    let op = to_wide("open");
    let file = to_wide(&path.to_string_lossy());
    unsafe {
        let _ = ShellExecuteW(null_mut(), op.as_ptr(), file.as_ptr(), null(), null(), SW_SHOWNORMAL);
    }
}

fn install_target_dir() -> PathBuf {
    let base = env::var("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from("C:\\ProgramData"));
    base.join("Programs").join("Thermalright-OLED-HUD")
}

fn run_ps_hidden(script: &str) -> bool {
    Command::new("powershell.exe")
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command", script])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .status()
        .map(|s| s.success())
        .unwrap_or(false)
}

fn main() {
    let title = "Instalador - Thermalright OLED Telemetry & Camera HUD v1.0.0";
    let dest_dir = install_target_dir();
    let exe_path = dest_dir.join("thermalright-oled-hud.exe");
    let cfg_path = dest_dir.join("config.toml");

    let welcome = format!(
        "Bienvenido al instalador de Thermalright OLED Telemetry & Camera HUD v1.0.0.\n\n\
         Carpeta de instalación:\n\
         {}\n\n\
         • Instala el ejecutable nativo limpio (sin datos ni cámaras precargadas)\n\
         • Crea tu archivo config.toml listo para personalizar HUDs y cámaras RTSP / P2P\n\
         • Crea accesos directos en el Escritorio y Menú Inicio\n\
         • Incluye desinstalador automático (Desinstalar.bat)\n\n\
         ¿Deseas instalar Thermalright OLED HUD ahora?",
        dest_dir.display()
    );

    if msg_box(title, &welcome, MB_YESNO | MB_ICONQUESTION) != IDYES {
        return;
    }

    // Stop any previous installed instance cleanly before replacing the binary
    let _ = Command::new("taskkill.exe")
        .args(["/F", "/IM", "thermalright-oled-hud.exe"])
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .creation_flags(CREATE_NO_WINDOW)
        .status();
    std::thread::sleep(std::time::Duration::from_millis(350));

    if let Err(e) = fs::create_dir_all(&dest_dir) {
        msg_box(
            title,
            &format!("No se pudo crear la carpeta de instalación:\n{}\n\nError: {}", dest_dir.display(), e),
            MB_OK | MB_ICONERROR,
        );
        return;
    }

    if let Err(e) = fs::write(&exe_path, APP_BYTES) {
        msg_box(
            title,
            &format!(
                "No se pudo escribir el ejecutable en:\n{}\n\nCierra cualquier instancia abierta e inténtalo de nuevo.\nError: {}",
                exe_path.display(),
                e
            ),
            MB_OK | MB_ICONERROR,
        );
        return;
    }

    // Preserve user's existing config.toml on upgrade; write clean blank config on fresh install!
    if !cfg_path.exists() {
        let _ = fs::write(&cfg_path, CLEAN_CONFIG_TOML);
    }
    let _ = fs::write(dest_dir.join("config.example.toml"), CLEAN_CONFIG_TOML);
    let _ = fs::write(dest_dir.join("README.md"), README_CONTENT);
    let _ = fs::write(dest_dir.join("LICENSE.txt"), LICENSE_CONTENT);

    let uninstaller_bat = "@echo off\r\n\
        title Desinstalar Thermalright OLED HUD\r\n\
        echo Deteniendo servicio Thermalright OLED HUD...\r\n\
        taskkill /F /IM thermalright-oled-hud.exe >nul 2>&1\r\n\
        schtasks /Delete /TN \"ThermalrightOledHudAutostart\" /F >nul 2>&1\r\n\
        reg delete \"HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run\" /v \"ThermalrightOledHud\" /f >nul 2>&1\r\n\
        del /F /Q \"%USERPROFILE%\\Desktop\\Thermalright OLED HUD.lnk\" >nul 2>&1\r\n\
        del /F /Q \"%APPDATA%\\Microsoft\\Windows\\Start Menu\\Programs\\Thermalright OLED HUD.lnk\" >nul 2>&1\r\n\
        echo.\r\n\
        echo Accesos directos y autoarranque eliminados.\r\n\
        echo Eliminando carpeta de instalacion...\r\n\
        cd /d \"%TEMP%\"\r\n\
        start /b \"\" cmd /c \"ping 127.0.0.1 -n 2 >nul & rmdir /S /Q \\\"%~dp0\\\"\"\r\n\
        exit\r\n";
    let _ = fs::write(dest_dir.join("Desinstalar.bat"), uninstaller_bat);

    // Create Desktop and Start Menu shortcuts
    let ps_shortcuts = format!(
        "$ws = New-Object -ComObject WScript.Shell; \
         $dirs = @([Environment]::GetFolderPath('Desktop'), [Environment]::GetFolderPath('Programs')); \
         foreach ($d in $dirs) {{ \
             if ($d -and (Test-Path $d)) {{ \
                 $lnk = $ws.CreateShortcut((Join-Path $d 'Thermalright OLED HUD.lnk')); \
                 $lnk.TargetPath = '{}'; \
                 $lnk.WorkingDirectory = '{}'; \
                 $lnk.Description = 'Thermalright OLED Telemetry & RTSP Camera HUD'; \
                 $lnk.Save(); \
             }} \
         }}",
        exe_path.to_string_lossy().replace('\'', "''"),
        dest_dir.to_string_lossy().replace('\'', "''")
    );
    let _ = run_ps_hidden(&ps_shortcuts);

    // Optional Windows Autostart configuration
    let ask_autostart = "¿Deseas iniciar Thermalright OLED HUD automáticamente al encender Windows?\n\n\
                         (Si ejecutas este instalador como Administrador, se registrará además con soporte completo de sensores de kernel y FPS ETW sin ventana UAC.)";
    if msg_box(title, ask_autostart, MB_YESNO | MB_ICONQUESTION) == IDYES {
        let ps_autostart = format!(
            "$exe = '{}'; $dir = '{}'; \
             $okTask = $false; \
             try {{ \
                 $act = New-ScheduledTaskAction -Execute $exe -WorkingDirectory $dir; \
                 $trig = New-ScheduledTaskTrigger -AtLogOn -User $env:USERNAME; \
                 $prin = New-ScheduledTaskPrincipal -UserId \"$env:USERDOMAIN\\$env:USERNAME\" -LogonType Interactive -RunLevel Highest; \
                 $set = New-ScheduledTaskSettingsSet -AllowStartIfOnBatteries -DontStopIfGoingOnBatteries -ExecutionTimeLimit ([TimeSpan]::Zero); \
                 Register-ScheduledTask -TaskName 'ThermalrightOledHudAutostart' -Action $act -Trigger $trig -Principal $prin -Settings $set -Force -ErrorAction Stop | Out-Null; \
                 $okTask = $true; \
             }} catch {{}} \
             if (-not $okTask) {{ \
                 Set-ItemProperty -Path 'HKCU:\\Software\\Microsoft\\Windows\\CurrentVersion\\Run' -Name 'ThermalrightOledHud' -Value ('\"' + $exe + '\"'); \
             }}",
            exe_path.to_string_lossy().replace('\'', "''"),
            dest_dir.to_string_lossy().replace('\'', "''")
        );
        let _ = run_ps_hidden(&ps_autostart);
    }

    // Launch the newly installed clean app
    let _ = Command::new(&exe_path)
        .current_dir(&dest_dir)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn();

    let done_msg = format!(
        "¡Instalación completada con éxito!\n\n\
         • Ubicación: {}\n\
         • El programa ya está activo en la bandeja del sistema (junto al reloj).\n\n\
         ¿Deseas abrir config.toml ahora para personalizar tus opciones o agregar tus propias cámaras RTSP / P2P?",
        dest_dir.display()
    );
    if msg_box(title, &done_msg, MB_YESNO | MB_ICONINFORMATION) == IDYES {
        open_in_shell(&cfg_path);
    }
}
