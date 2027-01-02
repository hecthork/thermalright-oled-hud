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
    let title = "Setup - Thermalright OLED Telemetry & Camera HUD v1.3.0";
    let dest_dir = install_target_dir();
    let exe_path = dest_dir.join("thermalright-oled-hud.exe");
    let cfg_path = dest_dir.join("config.toml");

    let welcome = format!(
        "Welcome to the Thermalright OLED Telemetry & Camera HUD v1.3.0 Setup.\n\n\
         Destination folder:\n\
         {}\n\n\
         • Installs the native Rust engine v1.3.0 (clean default dashboard mode)\n\
         • NEW: HUD 6 'Human Pro ★' + Unified Complete Telemetry & Smoked-Glass Translucency across HUDs 1–6\n\
         • NEW: Ctrl+Alt+Up/Down Global Hotkey to Hide/Restore HUD & Maximize Undistorted Background / 8-Camera Mosaics\n\
         • NEW: Universal Multi-PC Hardware (NVIDIA/AMD/Intel GPUs, Intel/AMD CPUs, SMBIOS DDR4/DDR5, Drive Letters) & Multi-Resolution Panel Scaling\n\
         • x1 / x2 / x4 / x6 / x8 Live Multi-Camera CCTV Mosaic + Live Camera #1 PC Speaker Audio + On-Demand Dahua P2P Closure\n\
         • Preserves your existing config.toml & saved camera order on upgrades (or creates a clean template on fresh install)\n\n\
         Do you want to install Thermalright OLED HUD v1.3.0 now?",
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
            &format!("Could not create installation directory:\n{}\n\nError: {}", dest_dir.display(), e),
            MB_OK | MB_ICONERROR,
        );
        return;
    }

    if let Err(e) = fs::write(&exe_path, APP_BYTES) {
        msg_box(
            title,
            &format!(
                "Could not write executable to:\n{}\n\nPlease close any running instance and try again.\nError: {}",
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
        title Uninstall Thermalright OLED HUD\r\n\
        echo Stopping Thermalright OLED HUD service...\r\n\
        taskkill /F /IM thermalright-oled-hud.exe >nul 2>&1\r\n\
        schtasks /Delete /TN \"ThermalrightOledHudAutostart\" /F >nul 2>&1\r\n\
        reg delete \"HKCU\\Software\\Microsoft\\Windows\\CurrentVersion\\Run\" /v \"ThermalrightOledHud\" /f >nul 2>&1\r\n\
        del /F /Q \"%USERPROFILE%\\Desktop\\Thermalright OLED HUD.lnk\" >nul 2>&1\r\n\
        del /F /Q \"%APPDATA%\\Microsoft\\Windows\\Start Menu\\Programs\\Thermalright OLED HUD.lnk\" >nul 2>&1\r\n\
        echo.\r\n\
        echo Shortcuts and startup entries removed.\r\n\
        echo Removing installation folder...\r\n\
        cd /d \"%TEMP%\"\r\n\
        start /b \"\" cmd /c \"ping 127.0.0.1 -n 2 >nul & rmdir /S /Q \\\"%~dp0\\\"\"\r\n\
        exit\r\n";
    let _ = fs::write(dest_dir.join("Uninstall.bat"), uninstaller_bat);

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
    let ask_autostart = "Would you like Thermalright OLED HUD to start automatically when Windows logs in?\n\n\
                         (If running Setup as Administrator, this also configures UAC-free elevated startup for full Kernel ETW FPS & direct hardware sensor support.)";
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
        "Installation completed successfully!\n\n\
         • Location: {}\n\
         • The app is now running in your Windows System Tray (next to the clock).\n\n\
         Would you like to open config.toml now to customize options or add RTSP / P2P cameras?",
        dest_dir.display()
    );
    if msg_box(title, &done_msg, MB_YESNO | MB_ICONINFORMATION) == IDYES {
        open_in_shell(&cfg_path);
    }
}
