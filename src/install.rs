//! Installs the app for the current user, without a separate setup program: the running
//! binary copies itself to the user's program folder and adds itself to the system's app
//! list. No administrator rights are needed, so the self-update keeps working there.
//!
//! - Windows: `%LOCALAPPDATA%\Programs\nanoMIDIPlayer`, shortcuts in the Start menu and on
//!   the desktop, an entry under "Installed apps" (which runs `--uninstall`).
//! - Linux: `~/.local/bin` and an entry in the app menu.
//! - macOS: nothing to do here, the app bundle is dragged into the Applications folder.
//!
//! Settings and songs are in `Documents/nanoMIDIPlayer` and are never touched.

use std::path::{Path, PathBuf};

use crate::update;

/// Command line switches: remove the app, and do so without asking.
const UNINSTALL: &str = "--uninstall";
const QUIET: &str = "--quiet";

pub const SUPPORTED: bool = cfg!(any(windows, target_os = "linux"));

/// Where the installed app is.
fn installed_exe() -> Option<PathBuf> {
    platform::exe_path()
}

pub fn is_installed() -> bool {
    installed_exe().is_some_and(|p| p.is_file())
}

/// Is this process the installed app (and not a downloaded copy)?
pub fn running_installed() -> bool {
    let Some(installed) = installed_exe() else { return false };
    let Ok(current) = std::env::current_exe() else { return false };
    match (installed.canonicalize(), current.canonicalize()) {
        (Ok(a), Ok(b)) => a == b,
        _ => false,
    }
}

/// Copies this program to its place and registers it. Also replaces an older version.
pub fn install() -> anyhow::Result<()> {
    let target = installed_exe().ok_or_else(|| anyhow::anyhow!("Installing is not supported on this system."))?;
    if !running_installed() {
        copy_program(&std::env::current_exe()?, &target)?;
    }
    platform::register(&target)
}

fn copy_program(from: &Path, to: &Path) -> anyhow::Result<()> {
    if let Some(dir) = to.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let new = update::side_file(to, "new");
    let copy = || -> anyhow::Result<()> {
        // Only the content, not the "downloaded from the internet" mark.
        std::io::copy(&mut std::fs::File::open(from)?, &mut std::fs::File::create(&new)?)?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&new, std::fs::Permissions::from_mode(0o755))?;
        }
        update::swap_in(&new, to)
    };
    copy().inspect_err(|_| {
        let _ = std::fs::remove_file(&new);
    })
}

/// Starts the installed app. The caller quits this process afterwards.
pub fn launch() -> bool {
    installed_exe().is_some_and(|exe| std::process::Command::new(exe).spawn().is_ok())
}

/// Removes the program, its shortcuts and its entry in the app list. On Windows the files
/// of a running program are locked, so they go away right after this process has ended.
pub fn uninstall() -> anyhow::Result<()> {
    let exe = installed_exe().ok_or_else(|| anyhow::anyhow!("Installing is not supported on this system."))?;
    platform::unregister(&exe)
}

/// Startup of the installed app: the app list shows the right version after an update.
pub fn on_startup() {
    #[cfg(windows)]
    if running_installed() {
        if let Some(Err(e)) = installed_exe().map(|exe| platform::write_app_entry(&exe)) {
            log::warn!("could not update the app list entry: {e}");
        }
    }
}

/// Handles `--uninstall`. Returns true if that was the job of this process.
pub fn handle_args() -> bool {
    let args: Vec<String> = std::env::args().skip(1).collect();
    if !args.iter().any(|a| a == UNINSTALL) {
        return false;
    }
    let quiet = args.iter().any(|a| a == QUIET);
    let dialog = |text: &str| rfd::MessageDialog::new().set_title("nanoMIDIPlayer").set_description(text);
    if !quiet {
        let answer = dialog("Uninstall nanoMIDIPlayer?\n\nYour settings and songs in Documents/nanoMIDIPlayer stay.")
            .set_buttons(rfd::MessageButtons::YesNo)
            .show();
        if answer != rfd::MessageDialogResult::Yes {
            return true;
        }
    }
    if let Err(e) = uninstall() {
        log::error!("uninstall failed: {e}");
        if !quiet {
            dialog(&format!("Could not uninstall nanoMIDIPlayer.\n\n{e}")).set_level(rfd::MessageLevel::Error).show();
        }
    }
    true
}

#[cfg(windows)]
mod platform {
    use std::path::{Path, PathBuf};
    use std::process::Stdio;
    use std::time::{Duration, Instant};

    use windows::Win32::Foundation::{CloseHandle, ERROR_FILE_NOT_FOUND, HWND, LPARAM, WPARAM};
    use windows::Win32::System::Com::{
        CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize, IPersistFile,
    };
    use windows::Win32::System::Registry::{HKEY_CURRENT_USER, REG_DWORD, REG_SZ, RegDeleteTreeW, RegSetKeyValueW};
    use windows::Win32::System::Threading::{
        GetCurrentProcessId, OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
    };
    use windows::Win32::UI::Shell::{IShellLinkW, ShellLink};
    use windows::Win32::UI::WindowsAndMessaging::{EnumWindows, GetWindowThreadProcessId, IsWindowVisible, PostMessageW, WM_CLOSE};
    use windows::core::{BOOL, HSTRING, Interface, PWSTR};

    use crate::update;

    const APP_KEY: &str = r"Software\Microsoft\Windows\CurrentVersion\Uninstall\nanoMIDIPlayer";

    pub fn exe_path() -> Option<PathBuf> {
        Some(dirs::data_local_dir()?.join(r"Programs\nanoMIDIPlayer\nanoMIDIPlayer.exe"))
    }

    fn shortcuts() -> Vec<PathBuf> {
        let start_menu = dirs::data_dir().map(|d| d.join(r"Microsoft\Windows\Start Menu\Programs"));
        [start_menu, dirs::desktop_dir()].into_iter().flatten().map(|d| d.join("nanoMIDIPlayer.lnk")).collect()
    }

    pub fn register(exe: &Path) -> anyhow::Result<()> {
        for link in shortcuts() {
            create_shortcut(exe, &link)?;
        }
        write_app_entry(exe)
    }

    fn create_shortcut(exe: &Path, link: &Path) -> anyhow::Result<()> {
        unsafe {
            let initialized = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok();
            let result = (|| -> windows::core::Result<()> {
                let shell: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
                shell.SetPath(&HSTRING::from(exe))?;
                if let Some(dir) = exe.parent() {
                    shell.SetWorkingDirectory(&HSTRING::from(dir))?;
                }
                shell.SetDescription(&HSTRING::from("Plays MIDI songs in your game"))?;
                shell.cast::<IPersistFile>()?.Save(&HSTRING::from(link), true)
            })();
            if initialized {
                CoUninitialize();
            }
            Ok(result?)
        }
    }

    /// The entry under Settings > Apps > Installed apps.
    pub fn write_app_entry(exe: &Path) -> anyhow::Result<()> {
        let path = exe.display();
        let texts = [
            ("DisplayName", "nanoMIDIPlayer".to_string()),
            ("DisplayVersion", env!("CARGO_PKG_VERSION").to_string()),
            ("Publisher", "nanoMIDIPlayer-rs".to_string()),
            ("DisplayIcon", path.to_string()),
            ("InstallLocation", exe.parent().unwrap_or(exe).display().to_string()),
            ("UninstallString", format!("\"{path}\" {}", super::UNINSTALL)),
            ("QuietUninstallString", format!("\"{path}\" {} {}", super::UNINSTALL, super::QUIET)),
        ];
        for (name, value) in texts {
            let wide: Vec<u16> = value.encode_utf16().chain([0]).collect();
            set_value(name, REG_SZ.0, wide.as_ptr().cast(), wide.len() * 2)?;
        }
        let size_kb = std::fs::metadata(exe).map(|m| (m.len() / 1024) as u32).unwrap_or(0);
        for (name, value) in [("NoModify", 1u32), ("NoRepair", 1), ("EstimatedSize", size_kb)] {
            set_value(name, REG_DWORD.0, (&raw const value).cast(), 4)?;
        }
        Ok(())
    }

    fn set_value(name: &str, kind: u32, data: *const core::ffi::c_void, bytes: usize) -> anyhow::Result<()> {
        let (key, name) = (HSTRING::from(APP_KEY), HSTRING::from(name));
        unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &key, &name, kind, Some(data), bytes as u32) }.ok()?;
        Ok(())
    }

    pub fn unregister(exe: &Path) -> anyhow::Result<()> {
        close_running(exe);
        for link in shortcuts() {
            let _ = std::fs::remove_file(link);
        }
        let result = unsafe { RegDeleteTreeW(HKEY_CURRENT_USER, &HSTRING::from(APP_KEY)) };
        if result != ERROR_FILE_NOT_FOUND {
            result.ok()?;
        }
        delete_files_later(exe)
    }

    /// Asks other running copies of the installed app to close and waits a moment for them.
    fn close_running(exe: &Path) {
        unsafe extern "system" fn collect(hwnd: HWND, list: LPARAM) -> BOOL {
            let list = unsafe { &mut *(list.0 as *mut Vec<HWND>) };
            list.push(hwnd);
            true.into()
        }
        let windows_of_app = || {
            let mut all: Vec<HWND> = Vec::new();
            let _ = unsafe { EnumWindows(Some(collect), LPARAM(&raw mut all as isize)) };
            all.retain(|h| unsafe { IsWindowVisible(*h) }.as_bool() && belongs_to(*h, exe));
            all
        };
        let start = Instant::now();
        let mut asked = false;
        while start.elapsed() < Duration::from_secs(5) {
            let open = windows_of_app();
            if open.is_empty() {
                return;
            }
            if !asked {
                asked = true;
                for h in open {
                    let _ = unsafe { PostMessageW(Some(h), WM_CLOSE, WPARAM(0), LPARAM(0)) };
                }
            }
            std::thread::sleep(Duration::from_millis(100));
        }
    }

    /// Does the window belong to another process that runs `exe`?
    fn belongs_to(hwnd: HWND, exe: &Path) -> bool {
        unsafe {
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == 0 || pid == GetCurrentProcessId() {
                return false;
            }
            let Ok(process) = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid) else { return false };
            let mut name = [0u16; 1024];
            let mut len = name.len() as u32;
            let ok = QueryFullProcessImageNameW(process, PROCESS_NAME_WIN32, PWSTR(name.as_mut_ptr()), &mut len).is_ok();
            let _ = CloseHandle(process);
            ok && String::from_utf16_lossy(&name[..len as usize]).eq_ignore_ascii_case(&exe.to_string_lossy())
        }
    }

    /// A hidden command prompt deletes the program as soon as nothing runs it anymore (it
    /// tries for a minute). Only the app's own files are deleted, and the folder if it is
    /// empty then.
    fn delete_files_later(exe: &Path) -> anyhow::Result<()> {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        let script = concat!(
            r#"/D /C "for /L %i in (1,1,60) do @("#,
            r#"del /F /Q "%NMP_EXE%" "%NMP_OLD%" "%NMP_NEW%" 2>nul "#,
            r#"& if exist "%NMP_EXE%" (ping -n 2 127.0.0.1 >nul) else (rmdir "%NMP_DIR%" 2>nul & exit))""#
        );
        std::process::Command::new("cmd")
            .raw_arg(script)
            .env("NMP_EXE", exe)
            .env("NMP_OLD", update::side_file(exe, "old"))
            .env("NMP_NEW", update::side_file(exe, "new"))
            .env("NMP_DIR", exe.parent().unwrap_or(exe))
            // Not in the program folder: the folder could not be deleted then.
            .current_dir(std::env::temp_dir())
            .creation_flags(CREATE_NO_WINDOW)
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()?;
        Ok(())
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use std::path::{Path, PathBuf};

    use crate::update;

    pub fn exe_path() -> Option<PathBuf> {
        Some(dirs::executable_dir()?.join("nanoMIDIPlayer"))
    }

    /// App menu entry (named like the window's app id, so the window gets its icon) and icon.
    fn menu_files() -> Option<(PathBuf, PathBuf)> {
        let data = dirs::data_dir()?;
        Some((data.join("applications/nanoMIDIPlayer.desktop"), data.join("nanoMIDIPlayer/icon.png")))
    }

    pub fn register(exe: &Path) -> anyhow::Result<()> {
        let (entry, icon) = menu_files().ok_or_else(|| anyhow::anyhow!("No home folder found."))?;
        for file in [&entry, &icon] {
            if let Some(dir) = file.parent() {
                std::fs::create_dir_all(dir)?;
            }
        }
        std::fs::write(&icon, include_bytes!("../assets/loadingLogo.png"))?;
        std::fs::write(
            &entry,
            format!(
                "[Desktop Entry]\nType=Application\nName=nanoMIDIPlayer\nComment=Plays MIDI songs in your game\nExec=\"{}\"\nIcon={}\nTerminal=false\nCategories=AudioVideo;Audio;Midi;\nStartupWMClass=nanoMIDIPlayer\n",
                exe.display(),
                icon.display()
            ),
        )?;
        Ok(())
    }

    pub fn unregister(exe: &Path) -> anyhow::Result<()> {
        if let Some((entry, icon)) = menu_files() {
            let _ = std::fs::remove_file(entry);
            let _ = std::fs::remove_file(&icon);
            // Only if it is empty.
            let _ = icon.parent().map(std::fs::remove_dir);
        }
        let _ = std::fs::remove_file(update::side_file(exe, "old"));
        if exe.exists() {
            std::fs::remove_file(exe)?;
        }
        Ok(())
    }
}

#[cfg(not(any(windows, target_os = "linux")))]
mod platform {
    use std::path::{Path, PathBuf};

    pub fn exe_path() -> Option<PathBuf> {
        None
    }

    pub fn register(_exe: &Path) -> anyhow::Result<()> {
        Ok(())
    }

    pub fn unregister(_exe: &Path) -> anyhow::Result<()> {
        Ok(())
    }
}
