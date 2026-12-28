//! Windows system services: rotating diagnostic logs, HKCU autostart, Win32 SetWinEventHook,
//! RegisterHotKey (working without WebView2), and native Shell_NotifyIconW toast notifications.

use crate::autoprofiles::HotkeyBindings;
use crate::hotkeys::{validate_hotkey_bindings, HotkeyAction};
use crate::state::AppStateSnapshot;
use std::fs::{self, OpenOptions};
use std::io::Write;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock};
use std::time::{SystemTime, UNIX_EPOCH};

pub const MAX_LOG_FILE_BYTES: u64 = 1024 * 1024; // 1 MiB
pub const AUTOSTART_VALUE_NAME: &str = "G6Renovation";

static LOG_LOCK: OnceLock<Mutex<()>> = OnceLock::new();

fn log_mutex() -> &'static Mutex<()> {
    LOG_LOCK.get_or_init(|| Mutex::new(()))
}

pub fn default_logs_dir() -> PathBuf {
    if let Ok(appdata) = std::env::var("APPDATA") {
        PathBuf::from(appdata).join("G6Renovation").join("logs")
    } else {
        PathBuf::from("G6Renovation").join("logs")
    }
}

pub fn default_log_file_path() -> PathBuf {
    default_logs_dir().join("g6-renovation.log")
}

fn epoch_secs() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map(|d| d.as_secs())
        .unwrap_or(0)
}

/// Append a log line to `path`, rotating to `*.log.1` when size exceeds `max_bytes`.
pub fn append_log_line_to(path: &Path, level: &str, message: &str, max_bytes: u64) {
    let _g = log_mutex().lock().unwrap();
    if let Some(parent) = path.parent() {
        let _ = fs::create_dir_all(parent);
    }
    if let Ok(meta) = fs::metadata(path) {
        if meta.len() >= max_bytes {
            let rotated = path.with_extension("log.1");
            let _ = fs::remove_file(&rotated);
            let _ = fs::rename(path, rotated);
        }
    }
    if let Ok(mut file) = OpenOptions::new().create(true).append(true).open(path) {
        let ts = epoch_secs();
        let clean = message.replace(['\r', '\n'], " ");
        let _ = writeln!(file, "[{ts}] [{level}] {clean}");
    }
}

pub fn log_info(message: &str) {
    append_log_line_to(&default_log_file_path(), "INFO", message, MAX_LOG_FILE_BYTES);
}

pub fn log_warn(message: &str) {
    append_log_line_to(&default_log_file_path(), "WARN", message, MAX_LOG_FILE_BYTES);
}

pub fn read_recent_logs(path: &Path, max_lines: usize) -> Vec<String> {
    let Ok(raw) = fs::read_to_string(path) else {
        return Vec::new();
    };
    let lines: Vec<&str> = raw.lines().collect();
    let start = lines.len().saturating_sub(max_lines);
    lines[start..].iter().map(|s| (*s).to_string()).collect()
}

pub fn format_diagnostic_report(
    snapshot: &AppStateSnapshot,
    autostart_enabled: bool,
    recent_logs: &[String],
) -> String {
    let mut out = String::new();
    out.push_str("G6 Renovation Diagnostic Report\n");
    out.push_str(&format!("version: {}\n", env!("CARGO_PKG_VERSION")));
    out.push_str(&format!("os: {}\n", std::env::consts::OS));
    out.push_str(&format!("connection: {:?}\n", snapshot.hid.connection));
    out.push_str(&format!(
        "firmware: {}\n",
        snapshot.hid.firmware.as_deref().unwrap_or("unknown")
    ));
    out.push_str(&format!(
        "serial: {}\n",
        snapshot.hid.serial.as_deref().unwrap_or("unknown")
    ));
    out.push_str(&format!("output: {:?}\n", snapshot.hid.output));
    out.push_str(&format!("direct_mode: {}\n", snapshot.hid.direct_mode));
    out.push_str(&format!("dac_filter: {:?}\n", snapshot.hid.dac_filter));
    out.push_str(&format!("spdif_mode: {:?}\n", snapshot.hid.spdif_mode));
    out.push_str(&format!("decoder_mode: {:?}\n", snapshot.hid.decoder_mode));
    out.push_str(&format!(
        "lighting: enabled={} mode={:?} color={}\n",
        snapshot.hid.lighting.enabled,
        snapshot.hid.lighting.mode,
        snapshot.hid.lighting.color.to_hex()
    ));
    out.push_str(&format!(
        "voice: nr={} nr_lvl={} smart_vol={} aec={} mic_boost={}dB\n",
        snapshot.hid.voice.noise_reduction_enabled,
        snapshot.hid.voice.noise_reduction_level,
        snapshot.hid.voice.smart_volume_enabled,
        snapshot.hid.voice.aec_enabled,
        snapshot.hid.voice.mic_boost_db
    ));
    out.push_str(&format!(
        "audio: found={} vol={} muted={} balance={} fmt={}Hz/{}bit/{}ch\n",
        snapshot.audio.endpoint_found,
        snapshot.audio.volume,
        snapshot.audio.muted,
        snapshot.audio.balance,
        snapshot.audio.sample_rate,
        snapshot.audio.bits_per_sample,
        snapshot.audio.channels
    ));
    out.push_str(&format!("sb_command_running: {}\n", snapshot.sb_command_running));
    out.push_str(&format!(
        "active_profile: {}\n",
        snapshot.active_profile_id.as_deref().unwrap_or("none")
    ));
    out.push_str(&format!("autoprofile_rules: {}\n", snapshot.autoprofiles.rules.len()));
    out.push_str(&format!("autostart_enabled: {}\n", autostart_enabled));
    out.push_str(&format!(
        "close_behavior: {:?}\n",
        snapshot.output_memory.close_behavior
    ));
    out.push_str(&format!(
        "notifications_enabled: {}\n",
        snapshot.output_memory.notifications_enabled
    ));
    out.push_str(&format!(
        "hotkeys: output={} direct={} mic={}\n",
        snapshot.autoprofiles.hotkeys.toggle_output,
        snapshot.autoprofiles.hotkeys.toggle_direct,
        snapshot.autoprofiles.hotkeys.toggle_mic_mute
    ));
    out.push_str(&format!(
        "software_dsp: installed={} connected={} enabled={} peq={} crossfeed={:?} opt_vol={} opt_vol_db={:.1}\n",
        snapshot.software_dsp_status.apo_installed,
        snapshot.software_dsp_status.apo_connected,
        snapshot.output_memory.software_dsp.enabled,
        snapshot.output_memory.software_dsp.peq_enabled,
        snapshot.output_memory.software_dsp.crossfeed,
        snapshot.output_memory.software_dsp.optical_volume_enabled,
        snapshot.output_memory.software_dsp.optical_volume_db
    ));
    if !recent_logs.is_empty() {
        out.push_str("\n--- Recent Logs ---\n");
        for line in recent_logs {
            out.push_str(line);
            out.push('\n');
        }
    }
    out
}

pub fn export_logs_bundle(
    snapshot: &AppStateSnapshot,
    autostart_enabled: bool,
) -> Result<String, String> {
    let logs_dir = default_logs_dir();
    let _ = fs::create_dir_all(&logs_dir);
    let recent = read_recent_logs(&default_log_file_path(), 200);
    let report = format_diagnostic_report(snapshot, autostart_enabled, &recent);

    let target_dir = std::env::var("USERPROFILE")
        .map(|p| PathBuf::from(p).join("Downloads"))
        .ok()
        .filter(|p| p.is_dir())
        .unwrap_or(logs_dir);
    let filename = format!("g6-renovation-logs-{}.txt", epoch_secs());
    let dest = target_dir.join(filename);
    fs::write(&dest, report).map_err(|e| e.to_string())?;
    Ok(dest.to_string_lossy().into_owned())
}

pub fn open_logs_folder() -> Result<(), String> {
    let dir = default_logs_dir();
    fs::create_dir_all(&dir).map_err(|e| e.to_string())?;
    #[cfg(windows)]
    {
        std::process::Command::new("explorer.exe")
            .arg(&dir)
            .spawn()
            .map_err(|e| e.to_string())?;
        return Ok(());
    }
    #[cfg(not(windows))]
    {
        Err("Opening logs folder is supported on Windows".to_string())
    }
}

pub fn open_external_url(url: &str) -> Result<(), String> {
    #[cfg(windows)]
    {
        std::process::Command::new("explorer.exe")
            .arg(url)
            .spawn()
            .map_err(|e| e.to_string())?;
        return Ok(());
    }
    #[cfg(not(windows))]
    {
        let _ = url;
        Err("Opening external URLs is supported on Windows".to_string())
    }
}

pub fn parse_light_theme_dword(val: u32) -> bool {
    val != 0
}

#[derive(Debug, Clone)]
pub enum SystemEvent {
    ForegroundChanged(Option<String>),
    HotkeyPressed(HotkeyAction),
    ActivateMainWindow,
}

#[cfg(windows)]
mod platform {
    use super::*;
    use std::ffi::c_void;
    use std::ptr;
    use std::sync::mpsc;
    use std::thread;
    use windows::Win32::Foundation::{
        CloseHandle, GetLastError, ERROR_ALREADY_EXISTS, HANDLE, HWND, LPARAM, LRESULT, WPARAM,
    };
    use windows::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows::Win32::System::Registry::{
        RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY,
        HKEY_CURRENT_USER, KEY_QUERY_VALUE, KEY_SET_VALUE, REG_SZ,
    };
    use windows::Win32::System::Threading::{
        CreateMutexW, GetCurrentThreadId, OpenProcess, QueryFullProcessImageNameW,
        PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows::Win32::UI::Accessibility::{SetWinEventHook, UnhookWinEvent};
    use windows::Win32::UI::Input::KeyboardAndMouse::{
        RegisterHotKey, UnregisterHotKey, HOT_KEY_MODIFIERS,
    };
    use windows::Win32::UI::Shell::{
        Shell_NotifyIconW, NIF_INFO, NIF_MESSAGE, NIF_TIP, NIIF_INFO, NIIF_NOSOUND, NIM_ADD,
        NIM_DELETE, NIM_MODIFY, NOTIFYICONDATAW,
    };
    use windows::Win32::UI::WindowsAndMessaging::{
        AllowSetForegroundWindow, CreateWindowExW, DefWindowProcW, DestroyWindow,
        DispatchMessageW, FindWindowW, GetMessageW, GetWindowThreadProcessId, KillTimer,
        PostMessageW, PostQuitMessage, PostThreadMessageW, RegisterClassW, SetTimer,
        TranslateMessage, EVENT_SYSTEM_FOREGROUND, MSG, WINEVENT_OUTOFCONTEXT,
        WINEVENT_SKIPOWNPROCESS, WM_APP, WM_CLOSE, WM_DESTROY, WM_HOTKEY, WM_QUIT, WM_TIMER,
        WNDCLASSW,
    };
    use windows_core::{HSTRING, PCWSTR, PWSTR};

    const SINGLE_INSTANCE_MUTEX: &str = r"Local\G6RenovationSingleInstance";
    const EVENT_WINDOW_CLASS: &str = "G6RenovationEventWindow";
    const RUN_KEY_PATH: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
    const PERSONALIZE_KEY_PATH: &str =
        r"Software\Microsoft\Windows\CurrentVersion\Themes\Personalize";
    const TASKBAR_LIGHT_VALUE: &str = "SystemUsesLightTheme";
    const WM_APP_REBIND_HOTKEYS: u32 = WM_APP + 1;
    const WM_APP_SHOW_TOAST: u32 = WM_APP + 2;
    const WM_APP_TRAY_CB: u32 = WM_APP + 3;
    const WM_APP_ACTIVATE_MAIN: u32 = WM_APP + 4;
    const TIMER_CLEAR_TOAST: usize = 1001;
    const TOAST_ICON_ID: u32 = 4201;
    const NIN_BALLOONHIDE_MSG: u32 = 0x0403;
    const NIN_BALLOONTIMEOUT_MSG: u32 = 0x0404;
    const NIN_BALLOONUSERCLICK_MSG: u32 = 0x0405;

    pub struct SingleInstanceGuard(HANDLE);

    unsafe impl Send for SingleInstanceGuard {}
    unsafe impl Sync for SingleInstanceGuard {}

    impl Drop for SingleInstanceGuard {
        fn drop(&mut self) {
            unsafe {
                let _ = CloseHandle(self.0);
            }
        }
    }

    /// Try to acquire a named Win32 mutex exclusively without blocking.
    /// Returns `None` if another holder already owns it.
    pub fn try_acquire_named_mutex(name: &str) -> Option<SingleInstanceGuard> {
        unsafe {
            let wide = HSTRING::from(name);
            let handle = CreateMutexW(None, false, PCWSTR(wide.as_ptr())).ok()?;
            if GetLastError() == ERROR_ALREADY_EXISTS {
                let _ = CloseHandle(handle);
                return None;
            }
            Some(SingleInstanceGuard(handle))
        }
    }

    pub fn acquire_single_instance_or_activate() -> Option<SingleInstanceGuard> {
        if let Some(guard) = try_acquire_named_mutex(SINGLE_INSTANCE_MUTEX) {
            return Some(guard);
        }
        unsafe {
            let class_name = HSTRING::from(EVENT_WINDOW_CLASS);
            if let Ok(hwnd) = FindWindowW(PCWSTR(class_name.as_ptr()), PCWSTR::null()) {
                if !hwnd.is_invalid() {
                    let mut pid = 0u32;
                    GetWindowThreadProcessId(hwnd, Some(&mut pid));
                    if pid != 0 {
                        let _ = AllowSetForegroundWindow(pid);
                    }
                    let _ = PostMessageW(Some(hwnd), WM_APP_ACTIVATE_MAIN, WPARAM(0), LPARAM(0));
                }
            }
        }
        None
    }

    type EventSender = Arc<dyn Fn(SystemEvent) + Send + Sync>;

    static EVENT_CB: OnceLock<Mutex<Option<EventSender>>> = OnceLock::new();
    static PENDING_HOTKEYS: OnceLock<Mutex<HotkeyBindings>> = OnceLock::new();
    static PENDING_HOTKEY_REPLY: OnceLock<Mutex<Option<mpsc::Sender<Vec<String>>>>> =
        OnceLock::new();
    static PENDING_TOAST: OnceLock<Mutex<Option<(String, String)>>> = OnceLock::new();
    static TOAST_ACTIVE: OnceLock<Mutex<bool>> = OnceLock::new();

    fn copy_utf16_z(dst: &mut [u16], text: &str) {
        dst.fill(0);
        if dst.is_empty() {
            return;
        }
        let max_len = dst.len() - 1;
        for (i, ch) in text.encode_utf16().take(max_len).enumerate() {
            dst[i] = ch;
        }
    }

    pub fn is_system_taskbar_light() -> bool {
        unsafe {
            let subkey = HSTRING::from(PERSONALIZE_KEY_PATH);
            let name = HSTRING::from(TASKBAR_LIGHT_VALUE);
            let mut hkey = HKEY::default();
            if RegOpenKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(subkey.as_ptr()),
                Some(0),
                KEY_QUERY_VALUE,
                &mut hkey,
            )
            .is_err()
            {
                return false;
            }
            let mut data: u32 = 0;
            let mut size = std::mem::size_of::<u32>() as u32;
            let status = RegQueryValueExW(
                hkey,
                PCWSTR(name.as_ptr()),
                None,
                None,
                Some((&mut data as *mut u32).cast::<u8>()),
                Some(&mut size),
            );
            let _ = RegCloseKey(hkey);
            if status.is_ok() && size >= 4 {
                parse_light_theme_dword(data)
            } else {
                false
            }
        }
    }

    pub fn get_autostart_enabled() -> bool {
        unsafe {
            let subkey = HSTRING::from(RUN_KEY_PATH);
            let name = HSTRING::from(AUTOSTART_VALUE_NAME);
            let mut hkey = HKEY::default();
            if RegOpenKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(subkey.as_ptr()),
                Some(0),
                KEY_QUERY_VALUE,
                &mut hkey,
            )
            .is_err()
            {
                return false;
            }
            let mut size = 0u32;
            let status = RegQueryValueExW(
                hkey,
                PCWSTR(name.as_ptr()),
                None,
                None,
                None,
                Some(&mut size),
            );
            let _ = RegCloseKey(hkey);
            status.is_ok() && size > 2
        }
    }

    pub fn set_autostart_enabled(enabled: bool) -> Result<(), String> {
        unsafe {
            let subkey = HSTRING::from(RUN_KEY_PATH);
            let name = HSTRING::from(AUTOSTART_VALUE_NAME);
            let mut hkey = HKEY::default();
            let err = RegOpenKeyExW(
                HKEY_CURRENT_USER,
                PCWSTR(subkey.as_ptr()),
                Some(0),
                KEY_SET_VALUE,
                &mut hkey,
            );
            if err.is_err() {
                return Err(format!("Cannot open HKCU Run key: {:?}", err));
            }
            let res = if enabled {
                let exe = std::env::current_exe().map_err(|e| e.to_string())?;
                let quoted = format!("\"{}\"", exe.to_string_lossy());
                let mut wide: Vec<u16> = quoted.encode_utf16().collect();
                wide.push(0);
                let bytes = std::slice::from_raw_parts(wide.as_ptr() as *const u8, wide.len() * 2);
                RegSetValueExW(hkey, PCWSTR(name.as_ptr()), Some(0), REG_SZ, Some(bytes))
                    .ok()
                    .map_err(|e| e.to_string())
            } else {
                let del = RegDeleteValueW(hkey, PCWSTR(name.as_ptr()));
                if del.is_ok() || del.0 == 2 {
                    Ok(())
                } else {
                    Err(format!("RegDeleteValueW failed: {:?}", del))
                }
            };
            let _ = RegCloseKey(hkey);
            res
        }
    }

    fn resolve_exe_for_hwnd(hwnd: HWND) -> Option<String> {
        unsafe {
            let mut pid = 0u32;
            GetWindowThreadProcessId(hwnd, Some(&mut pid));
            if pid == 0 {
                return None;
            }
            let proc = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?;
            let mut buf = [0u16; 520];
            let mut len = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(
                proc,
                PROCESS_NAME_WIN32,
                PWSTR(buf.as_mut_ptr()),
                &mut len,
            )
            .is_ok();
            let _ = CloseHandle(proc);
            if !ok || len == 0 {
                return None;
            }
            let full = String::from_utf16_lossy(&buf[..len as usize]);
            full.rsplit(['\\', '/'])
                .next()
                .map(|s| s.to_ascii_lowercase())
        }
    }

    unsafe extern "system" fn win_event_proc(
        _hook: windows::Win32::UI::Accessibility::HWINEVENTHOOK,
        event: u32,
        hwnd: HWND,
        id_object: i32,
        _id_child: i32,
        _event_thread: u32,
        _event_time: u32,
    ) {
        if event != EVENT_SYSTEM_FOREGROUND || id_object != 0 || hwnd.is_invalid() {
            return;
        }
        let exe = resolve_exe_for_hwnd(hwnd);
        if let Some(cb) = EVENT_CB.get().and_then(|m| m.lock().unwrap().clone()) {
            cb(SystemEvent::ForegroundChanged(exe));
        }
    }

    unsafe fn remove_toast_icon(hwnd: HWND) {
        let active_mutex = TOAST_ACTIVE.get_or_init(|| Mutex::new(false));
        let mut active = active_mutex.lock().unwrap();
        if *active {
            let nid = NOTIFYICONDATAW {
                cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
                hWnd: hwnd,
                uID: TOAST_ICON_ID,
                ..Default::default()
            };
            let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            *active = false;
        }
        let _ = KillTimer(Some(hwnd), TIMER_CLEAR_TOAST);
    }

    unsafe fn show_balloon_toast(hwnd: HWND, title: &str, body: &str) {
        let active_mutex = TOAST_ACTIVE.get_or_init(|| Mutex::new(false));
        let mut active = active_mutex.lock().unwrap();
        let mut nid = NOTIFYICONDATAW {
            cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
            hWnd: hwnd,
            uID: TOAST_ICON_ID,
            uFlags: NIF_MESSAGE | NIF_TIP | NIF_INFO,
            uCallbackMessage: WM_APP_TRAY_CB,
            dwInfoFlags: NIIF_INFO | NIIF_NOSOUND,
            ..Default::default()
        };
        copy_utf16_z(&mut nid.szTip, "G6 Renovation");
        copy_utf16_z(&mut nid.szInfoTitle, title);
        copy_utf16_z(&mut nid.szInfo, body);
        let cmd = if *active { NIM_MODIFY } else { NIM_ADD };
        if Shell_NotifyIconW(cmd, &nid).as_bool() {
            *active = true;
            let _ = SetTimer(Some(hwnd), TIMER_CLEAR_TOAST, 6000, None);
        }
    }

    unsafe fn rebind_hotkeys(hwnd: HWND, bindings: &HotkeyBindings) -> Vec<String> {
        for id in [1, 2, 3] {
            let _ = UnregisterHotKey(Some(hwnd), id);
        }
        let mut errors = Vec::new();
        let (specs, _) = match validate_hotkey_bindings(bindings) {
            Ok(v) => v,
            Err(e) => return vec![e],
        };
        for (action, spec) in specs {
            if RegisterHotKey(
                Some(hwnd),
                action.id(),
                HOT_KEY_MODIFIERS(spec.modifiers),
                spec.vk,
            )
            .is_err()
            {
                errors.push(format!("{:?}: {} already in use", action, spec.canonical));
            }
        }
        errors
    }

    unsafe extern "system" fn wnd_proc(
        hwnd: HWND,
        msg: u32,
        wparam: WPARAM,
        lparam: LPARAM,
    ) -> LRESULT {
        match msg {
            WM_HOTKEY => {
                if let Some(action) = HotkeyAction::from_id(wparam.0 as i32) {
                    if let Some(cb) = EVENT_CB.get().and_then(|m| m.lock().unwrap().clone()) {
                        cb(SystemEvent::HotkeyPressed(action));
                    }
                }
                LRESULT(0)
            }
            WM_APP_REBIND_HOTKEYS => {
                let bindings = PENDING_HOTKEYS
                    .get_or_init(|| Mutex::new(HotkeyBindings::default()))
                    .lock()
                    .unwrap()
                    .clone();
                let errors = rebind_hotkeys(hwnd, &bindings);
                if let Some(tx) = PENDING_HOTKEY_REPLY
                    .get_or_init(|| Mutex::new(None))
                    .lock()
                    .unwrap()
                    .take()
                {
                    let _ = tx.send(errors);
                }
                LRESULT(0)
            }
            WM_APP_SHOW_TOAST => {
                if let Some((title, body)) = PENDING_TOAST
                    .get_or_init(|| Mutex::new(None))
                    .lock()
                    .unwrap()
                    .take()
                {
                    show_balloon_toast(hwnd, &title, &body);
                }
                LRESULT(0)
            }
            WM_APP_TRAY_CB => {
                let cb_msg = (lparam.0 & 0xFFFF) as u32;
                if cb_msg == NIN_BALLOONHIDE_MSG
                    || cb_msg == NIN_BALLOONTIMEOUT_MSG
                    || cb_msg == NIN_BALLOONUSERCLICK_MSG
                {
                    remove_toast_icon(hwnd);
                }
                LRESULT(0)
            }
            WM_APP_ACTIVATE_MAIN => {
                if let Some(cb) = EVENT_CB.get().and_then(|m| m.lock().unwrap().clone()) {
                    cb(SystemEvent::ActivateMainWindow);
                }
                LRESULT(0)
            }
            WM_TIMER if wparam.0 == TIMER_CLEAR_TOAST => {
                remove_toast_icon(hwnd);
                LRESULT(0)
            }
            WM_CLOSE => {
                let _ = DestroyWindow(hwnd);
                LRESULT(0)
            }
            WM_DESTROY => {
                remove_toast_icon(hwnd);
                PostQuitMessage(0);
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }

    pub struct SystemEventPump {
        thread_id: u32,
        hwnd_raw: isize,
        rebind_lock: Mutex<()>,
        join_handle: Option<thread::JoinHandle<()>>,
    }

    impl SystemEventPump {
        pub fn start<F>(initial_hotkeys: HotkeyBindings, on_event: F) -> (Self, Vec<String>)
        where
            F: Fn(SystemEvent) + Send + Sync + 'static,
        {
            let slot = EVENT_CB.get_or_init(|| Mutex::new(None));
            *slot.lock().unwrap() = Some(Arc::new(on_event));

            let (ready_tx, ready_rx) = mpsc::sync_channel::<(u32, isize, Vec<String>)>(1);
            let join_handle = thread::Builder::new()
                .name("g6-win-events".into())
                .spawn(move || unsafe {
                    let tid = GetCurrentThreadId();
                    let hinst = GetModuleHandleW(None).unwrap_or_default();
                    let class_name = HSTRING::from(EVENT_WINDOW_CLASS);
                    let wc = WNDCLASSW {
                        lpfnWndProc: Some(wnd_proc),
                        hInstance: hinst.into(),
                        lpszClassName: PCWSTR(class_name.as_ptr()),
                        ..Default::default()
                    };
                    let _ = RegisterClassW(&wc);
                    let hwnd = CreateWindowExW(
                        Default::default(),
                        PCWSTR(class_name.as_ptr()),
                        PCWSTR(class_name.as_ptr()),
                        Default::default(),
                        0,
                        0,
                        0,
                        0,
                        None,
                        None,
                        Some(hinst.into()),
                        Some(ptr::null::<c_void>()),
                    )
                    .unwrap_or_default();

                    let errors = rebind_hotkeys(hwnd, &initial_hotkeys);
                    let hook = SetWinEventHook(
                        EVENT_SYSTEM_FOREGROUND,
                        EVENT_SYSTEM_FOREGROUND,
                        None,
                        Some(win_event_proc),
                        0,
                        0,
                        WINEVENT_OUTOFCONTEXT | WINEVENT_SKIPOWNPROCESS,
                    );
                    let _ = ready_tx.send((tid, hwnd.0 as isize, errors));

                    let mut msg = MSG::default();
                    loop {
                        let ret = GetMessageW(&mut msg, None, 0, 0).0;
                        if ret <= 0 {
                            break;
                        }
                        let _ = TranslateMessage(&msg);
                        DispatchMessageW(&msg);
                    }

                    for id in [1, 2, 3] {
                        let _ = UnregisterHotKey(Some(hwnd), id);
                    }
                    if !hook.is_invalid() {
                        let _ = UnhookWinEvent(hook);
                    }
                    remove_toast_icon(hwnd);
                })
                .ok();

            let (thread_id, hwnd_raw, errors) = ready_rx
                .recv()
                .unwrap_or((0, 0, vec!["Failed to initialize Win32 event loop".into()]));
            (
                Self {
                    thread_id,
                    hwnd_raw,
                    rebind_lock: Mutex::new(()),
                    join_handle,
                },
                errors,
            )
        }

        pub fn rebind_hotkeys(&self, bindings: HotkeyBindings) -> Vec<String> {
            let _guard = self.rebind_lock.lock().unwrap();
            if self.thread_id == 0 {
                return vec!["Event loop not initialized".into()];
            }
            let hwnd = HWND(self.hwnd_raw as *mut c_void);
            if hwnd.is_invalid() {
                return vec!["Event loop window not initialized".into()];
            }
            let (tx, rx) = mpsc::channel();
            *PENDING_HOTKEYS
                .get_or_init(|| Mutex::new(HotkeyBindings::default()))
                .lock()
                .unwrap() = bindings;
            *PENDING_HOTKEY_REPLY
                .get_or_init(|| Mutex::new(None))
                .lock()
                .unwrap() = Some(tx);
            let posted = unsafe {
                PostMessageW(Some(hwnd), WM_APP_REBIND_HOTKEYS, WPARAM(0), LPARAM(0)).is_ok()
            };
            if !posted {
                let _ = PENDING_HOTKEY_REPLY
                    .get_or_init(|| Mutex::new(None))
                    .lock()
                    .unwrap()
                    .take();
                return vec!["Failed to post hotkey rebind message".into()];
            }
            rx.recv_timeout(std::time::Duration::from_secs(2))
                .unwrap_or_else(|_| vec!["Hotkey rebind timed out".into()])
        }

        pub fn show_toast(&self, title: &str, body: &str) {
            let hwnd = HWND(self.hwnd_raw as *mut c_void);
            if hwnd.is_invalid() {
                return;
            }
            *PENDING_TOAST
                .get_or_init(|| Mutex::new(None))
                .lock()
                .unwrap() = Some((title.to_string(), body.to_string()));
            unsafe {
                let _ = PostMessageW(Some(hwnd), WM_APP_SHOW_TOAST, WPARAM(0), LPARAM(0));
            }
        }
    }

    impl Drop for SystemEventPump {
        fn drop(&mut self) {
            let hwnd = HWND(self.hwnd_raw as *mut c_void);
            if !hwnd.is_invalid() {
                unsafe {
                    let _ = PostMessageW(Some(hwnd), WM_CLOSE, WPARAM(0), LPARAM(0));
                }
            } else if self.thread_id != 0 {
                unsafe {
                    let _ = PostThreadMessageW(self.thread_id, WM_QUIT, WPARAM(0), LPARAM(0));
                }
            }
            if let Some(handle) = self.join_handle.take() {
                let _ = handle.join();
            }
        }
    }
}

#[cfg(not(windows))]
mod platform {
    use super::*;
    pub struct SingleInstanceGuard;
    pub fn try_acquire_named_mutex(_: &str) -> Option<SingleInstanceGuard> {
        Some(SingleInstanceGuard)
    }
    pub fn acquire_single_instance_or_activate() -> Option<SingleInstanceGuard> {
        Some(SingleInstanceGuard)
    }
    pub fn is_system_taskbar_light() -> bool {
        false
    }
    pub fn get_autostart_enabled() -> bool {
        false
    }
    pub fn set_autostart_enabled(_: bool) -> Result<(), String> {
        Err("Autostart is supported on Windows".into())
    }
    pub struct SystemEventPump;
    impl SystemEventPump {
        pub fn start<F>(_: HotkeyBindings, _: F) -> (Self, Vec<String>)
        where
            F: Fn(SystemEvent) + Send + Sync + 'static,
        {
            (Self, Vec::new())
        }
        pub fn rebind_hotkeys(&self, _: HotkeyBindings) -> Vec<String> {
            Vec::new()
        }
        pub fn show_toast(&self, _: &str, _: &str) {}
    }
}

pub use platform::{
    acquire_single_instance_or_activate, get_autostart_enabled, is_system_taskbar_light,
    set_autostart_enabled, try_acquire_named_mutex, SingleInstanceGuard, SystemEventPump,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_log_rotation_and_recent_read() {
        let dir = std::env::temp_dir().join(format!("g6-log-test-{}", std::process::id()));
        let path = dir.join("g6-renovation.log");
        let _ = fs::remove_dir_all(&dir);
        let _ = fs::create_dir_all(&dir);

        append_log_line_to(&path, "INFO", "first long line for rotation test 123456", 30);
        append_log_line_to(&path, "WARN", "second line after rotation", 30);

        let rotated = path.with_extension("log.1");
        assert!(rotated.exists(), "log must rotate when size exceeds cap");
        let recent = read_recent_logs(&path, 5);
        assert_eq!(recent.len(), 1);
        assert!(recent[0].contains("second line after rotation"));
        let _ = fs::remove_dir_all(&dir);
    }

    #[test]
    fn test_diagnostic_report_contains_hardware_and_autoprofile_summary() {
        let mut snap = AppStateSnapshot::default();
        snap.hid.firmware = Some("2.1.250903.1324".into());
        snap.hid.lighting.color = crate::protocol::RgbColor {
            r: 0x00,
            g: 0xFF,
            b: 0x88,
        };
        let report = format_diagnostic_report(&snap, true, &["[1] [INFO] boot".into()]);
        assert!(report.contains("2.1.250903.1324"));
        assert!(report.contains("#00FF88"));
        assert!(report.contains("autostart_enabled: true"));
        assert!(report.contains("Ctrl+Alt+O"));
        assert!(report.contains("[1] [INFO] boot"));
    }

    #[test]
    fn test_parse_light_theme_dword() {
        assert!(!parse_light_theme_dword(0));
        assert!(parse_light_theme_dword(1));
        assert!(parse_light_theme_dword(2));
    }

    #[cfg(windows)]
    #[test]
    fn test_single_instance_mutex_blocks_second_holder() {
        let name = format!(r"Local\G6RenovationSingleInstanceTest_{}", std::process::id());
        let first = try_acquire_named_mutex(&name);
        assert!(first.is_some(), "first holder must acquire mutex");
        let second = try_acquire_named_mutex(&name);
        assert!(second.is_none(), "second holder must be rejected while first lives");
        drop(first);
        let third = try_acquire_named_mutex(&name);
        assert!(third.is_some(), "mutex must be acquirable after first holder drops");
    }
}
