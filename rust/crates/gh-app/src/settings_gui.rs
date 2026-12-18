//! Native Win32 + static Edge WebView2 Settings & Updates window for `GenshinHelper.exe`.
//!
//! Uses `webview2-com` (`WebView2LoaderStatic.lib` on MSVC) so zero extra `.dll` files are
//! added to `dist\GenshinHelper`. All UI HTML/CSS/JS assets are embedded in-binary and served
//! over an isolated `https://app.genshinhelper.local/` virtual resource filter.

use crate::settings_gui_bridge::{build_snapshot, handle_bridge_request};
use crate::state::AppState;
use serde_json::json;
use std::cell::RefCell;
use std::rc::Rc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc;
use std::sync::{Arc, Mutex, OnceLock};
use std::thread::JoinHandle;
use webview2_com::Microsoft::Web::WebView2::Win32::{
    COREWEBVIEW2_COLOR, COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
    CreateCoreWebView2EnvironmentWithOptions, ICoreWebView2, ICoreWebView2Controller,
    ICoreWebView2Controller2, ICoreWebView2Environment,
};
use webview2_com::{
    CreateCoreWebView2ControllerCompletedHandler,
    CreateCoreWebView2EnvironmentCompletedHandler, NavigationStartingEventHandler,
    WebMessageReceivedEventHandler, WebResourceRequestedEventHandler, pwstr_from_str, take_pwstr,
    wait_with_pump,
};
use windows::Win32::Foundation::{HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Dwm::{DWMWA_USE_IMMERSIVE_DARK_MODE, DwmSetWindowAttribute};
use windows::Win32::Graphics::Gdi::{CreateSolidBrush, DeleteObject, HBRUSH};
use windows::Win32::System::Com::{COINIT_APARTMENTTHREADED, CoInitializeEx, CoUninitialize};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{SHCreateMemStream, ShellExecuteW};
use windows::Win32::UI::WindowsAndMessaging::{
    CREATESTRUCTW, CW_USEDEFAULT, CreateWindowExW, DefWindowProcW, DestroyIcon, DestroyWindow,
    DispatchMessageW, GWLP_USERDATA, GetClientRect, GetMessageW, GetWindowLongPtrW, HWND_BROADCAST,
    IDI_APPLICATION, KillTimer, LoadIconW, MB_ICONINFORMATION, MB_OK, MINMAXINFO, MSG,
    MessageBoxW, PostMessageW, PostQuitMessage, RegisterClassW, RegisterWindowMessageW,
    SW_SHOW, SW_SHOWNORMAL, SetForegroundWindow, SetTimer, SetWindowLongPtrW,
    ShowWindow, TranslateMessage, UnregisterClassW, WINDOW_EX_STYLE, WM_APP, WM_CLOSE,
    WM_DESTROY, WM_GETMINMAXINFO, WM_NCCREATE, WM_SIZE, WM_TIMER, WNDCLASSW, WS_OVERLAPPEDWINDOW,
};
use windows::core::{Interface, PCWSTR, w};

const INDEX_HTML: &str = include_str!("../assets/settings_ui/index.html");
const STYLES_CSS: &str = include_str!("../assets/settings_ui/styles.css");
const I18N_JS: &str = include_str!("../assets/settings_ui/i18n.js");
const COMPONENTS_JS: &str = include_str!("../assets/settings_ui/components.js");
const VIEWS_JS: &str = include_str!("../assets/settings_ui/views.js");
const APP_JS: &str = include_str!("../assets/settings_ui/app.js");
const TRAY_ICO_BYTES: &[u8] = include_bytes!("../../../../assets/icons/tray_default.ico");

const APP_ORIGIN: &str = "https://app.genshinhelper.local/";
const WINDOW_CLASS: PCWSTR = w!("GenshinHelperSettingsWindow");
const WM_APP_BRIDGE_REPLY: u32 = WM_APP + 41;
const WM_APP_CLOSE_SETTINGS: u32 = WM_APP + 42;
const TIMER_REFRESH_ID: usize = 1;
const TIMER_REFRESH_MS: u32 = 750;
const MIN_WIDTH: i32 = 820;
const MIN_HEIGHT: i32 = 580;
const DEFAULT_WIDTH: i32 = 980;
const DEFAULT_HEIGHT: i32 = 700;

#[derive(Default)]
struct SettingsSlot {
    hwnd: isize,
    thread: Option<JoinHandle<()>>,
}

static SETTINGS_SLOT: OnceLock<Mutex<SettingsSlot>> = OnceLock::new();
static HOTKEY_RECORDING: AtomicBool = AtomicBool::new(false);

/// Marks whether the Control Center UI is currently capturing a new hotkey binding.
pub fn set_hotkey_recording(active: bool) {
    HOTKEY_RECORDING.store(active, Ordering::Release);
}

/// Returns `true` while the Control Center UI is capturing a new hotkey binding.
pub fn is_hotkey_recording() -> bool {
    HOTKEY_RECORDING.load(Ordering::Acquire)
}

fn slot() -> &'static Mutex<SettingsSlot> {
    SETTINGS_SLOT.get_or_init(|| Mutex::new(SettingsSlot::default()))
}

/// Broadcasts the single-instance activation message so an existing tray instance opens Settings.
pub fn signal_existing_settings_window() {
    // SAFETY: Standard Win32 registered broadcast message.
    let msg = unsafe { RegisterWindowMessageW(w!("GenshinHelper_OpenSettings")) };
    if msg != 0 {
        let _ = unsafe { PostMessageW(Some(HWND_BROADCAST), msg, WPARAM(0), LPARAM(0)) };
    }
}

/// Opens the Settings & Updates window or brings the existing window to the foreground.
pub fn open_or_focus(state: Arc<AppState>) {
    let mut guard = slot().lock().unwrap_or_else(|e| e.into_inner());
    if guard.hwnd != 0 {
        let hwnd = HWND(guard.hwnd as *mut std::ffi::c_void);
        if unsafe { windows::Win32::UI::WindowsAndMessaging::IsWindow(Some(hwnd)) }.as_bool() {
            let _ = gh_win32::capture::WindowFinder::focus_window(hwnd.0 as isize);
            return;
        }
        guard.hwnd = 0;
    }

    if let Some(prev) = guard.thread.take()
        && prev.is_finished()
    {
        let _ = prev.join();
    }

    if let Ok(handle) = std::thread::Builder::new()
        .name("GH_SettingsWindow".to_owned())
        .spawn(move || run_settings_window(state))
    {
        guard.thread = Some(handle);
    }
}

/// Toggles the Settings & Updates window: closes it if already open, otherwise opens it.
/// Returns `true` when opened and `false` when closed.
pub fn toggle(state: Arc<AppState>) -> bool {
    let is_open = {
        let mut guard = slot().lock().unwrap_or_else(|e| e.into_inner());
        if guard.hwnd != 0 {
            let hwnd = HWND(guard.hwnd as *mut std::ffi::c_void);
            if unsafe { windows::Win32::UI::WindowsAndMessaging::IsWindow(Some(hwnd)) }.as_bool() {
                true
            } else {
                guard.hwnd = 0;
                false
            }
        } else {
            false
        }
    };
    if is_open {
        close_window();
        false
    } else {
        open_or_focus(state);
        true
    }
}

/// Closes the Settings & Updates window if open and waits briefly for thread shutdown.
pub fn close_window() {
    set_hotkey_recording(false);
    let (hwnd_raw, join_handle) = {
        let mut guard = slot().lock().unwrap_or_else(|e| e.into_inner());
        (guard.hwnd, guard.thread.take())
    };
    if hwnd_raw != 0 {
        let hwnd = HWND(hwnd_raw as *mut std::ffi::c_void);
        // SAFETY: Posting custom close message to our own window thread.
        unsafe {
            let _ = PostMessageW(Some(hwnd), WM_APP_CLOSE_SETTINGS, WPARAM(0), LPARAM(0));
        }
    }
    if let Some(handle) = join_handle {
        let _ = handle.join();
    }
}

struct WindowCtx {
    state: Arc<AppState>,
    reply_tx: mpsc::Sender<String>,
    reply_rx: mpsc::Receiver<String>,
    controller: RefCell<Option<ICoreWebView2Controller>>,
    webview: RefCell<Option<ICoreWebView2>>,
    last_push_sig: RefCell<String>,
}

fn run_settings_window(state: Arc<AppState>) {
    // SAFETY: STA initialization for WebView2 COM objects on this dedicated UI thread.
    let com_hr = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) };
    let com_ok = com_hr.is_ok();

    let bg_brush: HBRUSH = unsafe { CreateSolidBrush(windows::Win32::Foundation::COLORREF(0x0028_1E1A)) };
    let Ok(hmod) = (unsafe { GetModuleHandleW(None) }) else {
        cleanup_resources(com_ok, bg_brush, None);
        return;
    };
    let hinst: HINSTANCE = hmod.into();

    let custom_icon = gh_win32::tray::parse_ico_best_frame(TRAY_ICO_BYTES, 32, 32).and_then(|(_, bytes)| {
        unsafe {
            windows::Win32::UI::WindowsAndMessaging::CreateIconFromResourceEx(
                bytes,
                true,
                0x0003_0000,
                32,
                32,
                windows::Win32::UI::WindowsAndMessaging::LR_DEFAULTCOLOR,
            )
            .ok()
        }
    });
    let class_icon = custom_icon.unwrap_or_else(|| {
        unsafe { LoadIconW(None, IDI_APPLICATION) }.unwrap_or_default()
    });

    let wc = WNDCLASSW {
        lpfnWndProc: Some(settings_wnd_proc),
        hInstance: hinst,
        hIcon: class_icon,
        hbrBackground: bg_brush,
        lpszClassName: WINDOW_CLASS,
        ..Default::default()
    };

    let registered = unsafe { RegisterClassW(&wc) } != 0;
    let (reply_tx, reply_rx) = mpsc::channel::<String>();
    let ctx = Rc::new(WindowCtx {
        state: Arc::clone(&state),
        reply_tx,
        reply_rx,
        controller: RefCell::new(None),
        webview: RefCell::new(None),
        last_push_sig: RefCell::new(String::new()),
    });

    let hwnd = match unsafe {
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            WINDOW_CLASS,
            w!("Genshin Helper — Settings & Updates"),
            WS_OVERLAPPEDWINDOW,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            DEFAULT_WIDTH,
            DEFAULT_HEIGHT,
            None,
            None,
            Some(hinst),
            Some(Rc::as_ptr(&ctx) as *const std::ffi::c_void),
        )
    } {
        Ok(h) => h,
        Err(err) => {
            tracing::warn!("[SettingsGUI] CreateWindowExW failed: {err}");
            if registered {
                let _ = unsafe { UnregisterClassW(WINDOW_CLASS, Some(hinst)) };
            }
            cleanup_resources(com_ok, bg_brush, custom_icon);
            return;
        }
    };

    {
        let mut guard = slot().lock().unwrap_or_else(|e| e.into_inner());
        guard.hwnd = hwnd.0 as isize;
    }

    let dark_mode: i32 = 1;
    // SAFETY: Enabling dark window frame when supported by Windows 10/11 DWM.
    let _ = unsafe {
        DwmSetWindowAttribute(
            hwnd,
            DWMWA_USE_IMMERSIVE_DARK_MODE,
            (&raw const dark_mode).cast(),
            std::mem::size_of::<i32>() as u32,
        )
    };

    let _ = unsafe { ShowWindow(hwnd, SW_SHOW) };
    if !gh_win32::capture::WindowFinder::focus_window(hwnd.0 as isize) {
        let _ = unsafe { SetForegroundWindow(hwnd) };
    }

    if let Err(err) = init_webview2(hwnd, &ctx) {
        tracing::warn!("[SettingsGUI] WebView2 unavailable ({err}); falling back to config folder.");
        let _ = unsafe { DestroyWindow(hwnd) };
        open_fallback_config_folder(&state);
    } else {
        // SAFETY: Periodic timer for live update download progress & engine status pushes.
        unsafe { SetTimer(Some(hwnd), TIMER_REFRESH_ID, TIMER_REFRESH_MS, None) };
        let mut msg = MSG::default();
        while unsafe { GetMessageW(&mut msg, None, 0, 0) }.as_bool() {
            let _ = unsafe { TranslateMessage(&msg) };
            unsafe { DispatchMessageW(&msg) };
        }
    }

    {
        let mut guard = slot().lock().unwrap_or_else(|e| e.into_inner());
        if guard.hwnd == hwnd.0 as isize {
            guard.hwnd = 0;
        }
    }

    if registered {
        let _ = unsafe { UnregisterClassW(WINDOW_CLASS, Some(hinst)) };
    }
    cleanup_resources(com_ok, bg_brush, custom_icon);
}

fn cleanup_resources(
    com_ok: bool,
    bg_brush: HBRUSH,
    custom_icon: Option<windows::Win32::UI::WindowsAndMessaging::HICON>,
) {
    if !bg_brush.is_invalid() {
        let _ = unsafe { DeleteObject(bg_brush.into()) };
    }
    if let Some(icon) = custom_icon {
        let _ = unsafe { DestroyIcon(icon) };
    }
    if com_ok {
        unsafe { CoUninitialize() };
    }
}

fn open_fallback_config_folder(state: &AppState) {
    let dir = state
        .config_path
        .parent()
        .unwrap_or_else(|| state.paths.config_dir());
    let _ = std::fs::create_dir_all(dir);
    let wide: Vec<u16> = dir
        .to_string_lossy()
        .encode_utf16()
        .chain(std::iter::once(0))
        .collect();
    unsafe {
        let _ = ShellExecuteW(
            None,
            w!("open"),
            PCWSTR(wide.as_ptr()),
            PCWSTR::null(),
            PCWSTR::null(),
            SW_SHOWNORMAL,
        );
        let _ = MessageBoxW(
            None,
            w!("Microsoft Edge WebView2 Runtime is not available on this system. Opened your config.json folder instead."),
            w!("Genshin Helper"),
            MB_OK | MB_ICONINFORMATION,
        );
    }
}

fn init_webview2(hwnd: HWND, ctx: &Rc<WindowCtx>) -> Result<(), String> {
    let user_data_dir = ctx.state.paths.cache_dir.join("webview2_settings");
    let _ = std::fs::create_dir_all(&user_data_dir);
    let udf_w = pwstr_from_str(&user_data_dir.to_string_lossy());

    let (env_tx, env_rx) = mpsc::channel::<Result<ICoreWebView2Environment, String>>();
    let env_handler = CreateCoreWebView2EnvironmentCompletedHandler::create(Box::new(
        move |res, env| {
            let mapped = match (res, env) {
                (Ok(()), Some(e)) => Ok(e),
                (Err(e), _) => Err(format!("WebView2 environment error: {e}")),
                (Ok(()), None) => Err("WebView2 environment returned None".to_owned()),
            };
            let _ = env_tx.send(mapped);
            Ok(())
        },
    ));

    unsafe {
        CreateCoreWebView2EnvironmentWithOptions(
            PCWSTR::null(),
            PCWSTR(udf_w.as_ptr()),
            None,
            &env_handler,
        )
    }
    .map_err(|e| format!("CreateCoreWebView2EnvironmentWithOptions failed: {e}"))?;
    drop(take_pwstr(udf_w));

    let environment = wait_with_pump(env_rx)
        .map_err(|e| format!("WebView2 env wait failed: {e}"))??;

    let (ctrl_tx, ctrl_rx) = mpsc::channel::<Result<ICoreWebView2Controller, String>>();
    let ctrl_handler = CreateCoreWebView2ControllerCompletedHandler::create(Box::new(
        move |res, ctrl| {
            let mapped = match (res, ctrl) {
                (Ok(()), Some(c)) => Ok(c),
                (Err(e), _) => Err(format!("WebView2 controller error: {e}")),
                (Ok(()), None) => Err("WebView2 controller returned None".to_owned()),
            };
            let _ = ctrl_tx.send(mapped);
            Ok(())
        },
    ));

    unsafe { environment.CreateCoreWebView2Controller(hwnd, &ctrl_handler) }
        .map_err(|e| format!("CreateCoreWebView2Controller failed: {e}"))?;

    let controller = wait_with_pump(ctrl_rx)
        .map_err(|e| format!("WebView2 controller wait failed: {e}"))??;

    if let Ok(ctrl2) = controller.cast::<ICoreWebView2Controller2>() {
        let _ = unsafe {
            ctrl2.SetDefaultBackgroundColor(COREWEBVIEW2_COLOR {
                A: 255,
                R: 26,
                G: 30,
                B: 40,
            })
        };
    }

    let mut rect = RECT::default();
    let _ = unsafe { GetClientRect(hwnd, &mut rect) };
    let _ = unsafe { controller.SetBounds(rect) };
    let _ = unsafe { controller.SetIsVisible(true) };

    let webview = unsafe { controller.CoreWebView2() }
        .map_err(|e| format!("CoreWebView2 missing: {e}"))?;

    if let Ok(settings) = unsafe { webview.Settings() } {
        let _ = unsafe { settings.SetIsStatusBarEnabled(false) };
        let _ = unsafe { settings.SetAreDefaultContextMenusEnabled(false) };
        let _ = unsafe { settings.SetIsZoomControlEnabled(false) };
        let _ = unsafe { settings.SetAreDevToolsEnabled(cfg!(debug_assertions)) };
    }

    let env_for_res = environment.clone();
    let mut token_res = 0i64;
    let res_handler = WebResourceRequestedEventHandler::create(Box::new(move |_wv, args| {
        let Some(args) = args else { return Ok(()) };
        let Ok(req) = (unsafe { args.Request() }) else {
            return Ok(());
        };
        let mut uri_raw = windows::core::PWSTR::null();
        if unsafe { req.Uri(&mut uri_raw) }.is_err() {
            return Ok(());
        }
        let uri = take_pwstr(uri_raw);
        if let Some((bytes, content_type)) = resolve_embedded_asset(&uri)
            && let Some(stream) = unsafe { SHCreateMemStream(Some(bytes)) }
        {
            let hdr_w = pwstr_from_str(&format!(
                "Content-Type: {content_type}\r\nCache-Control: no-store"
            ));
            if let Ok(resp) = unsafe {
                env_for_res.CreateWebResourceResponse(
                    Some(&stream),
                    200,
                    w!("OK"),
                    PCWSTR(hdr_w.as_ptr()),
                )
            } {
                let _ = unsafe { args.SetResponse(Some(&resp)) };
            }
            drop(take_pwstr(hdr_w));
        }
        Ok(())
    }));
    let _ = unsafe {
        webview.AddWebResourceRequestedFilter(
            w!("https://app.genshinhelper.local/*"),
            COREWEBVIEW2_WEB_RESOURCE_CONTEXT_ALL,
        )
    };
    let _ = unsafe { webview.add_WebResourceRequested(&res_handler, &mut token_res) };

    let mut token_nav = 0i64;
    let nav_handler = NavigationStartingEventHandler::create(Box::new(move |_wv, args| {
        let Some(args) = args else { return Ok(()) };
        let mut uri_raw = windows::core::PWSTR::null();
        if unsafe { args.Uri(&mut uri_raw) }.is_ok() {
            let uri = take_pwstr(uri_raw);
            if !uri.starts_with(APP_ORIGIN) {
                let _ = unsafe { args.SetCancel(true) };
            }
        }
        Ok(())
    }));
    let _ = unsafe { webview.add_NavigationStarting(&nav_handler, &mut token_nav) };

    let state_for_msg = Arc::clone(&ctx.state);
    let tx_for_msg = ctx.reply_tx.clone();
    let hwnd_val = hwnd.0 as isize;
    let mut token_msg = 0i64;
    let msg_handler = WebMessageReceivedEventHandler::create(Box::new(move |_wv, args| {
        let Some(args) = args else { return Ok(()) };
        let mut raw_pwstr = windows::core::PWSTR::null();
        if unsafe { args.WebMessageAsJson(&mut raw_pwstr) }.is_ok() {
            let raw_json = take_pwstr(raw_pwstr);
            let st = Arc::clone(&state_for_msg);
            let tx = tx_for_msg.clone();
            let _ = std::thread::Builder::new()
                .name("GH_SettingsBridgeWorker".to_owned())
                .spawn(move || {
                    let resp = handle_bridge_request(&st, &raw_json);
                    if tx.send(resp.to_string()).is_ok() {
                        let target = HWND(hwnd_val as *mut std::ffi::c_void);
                        unsafe {
                            let _ = PostMessageW(
                                Some(target),
                                WM_APP_BRIDGE_REPLY,
                                WPARAM(0),
                                LPARAM(0),
                            );
                        }
                    }
                });
        }
        Ok(())
    }));
    let _ = unsafe { webview.add_WebMessageReceived(&msg_handler, &mut token_msg) };

    *ctx.controller.borrow_mut() = Some(controller);
    *ctx.webview.borrow_mut() = Some(webview.clone());

    let entry_url = pwstr_from_str(&format!("{APP_ORIGIN}index.html"));
    let nav_res = unsafe { webview.Navigate(PCWSTR(entry_url.as_ptr())) };
    drop(take_pwstr(entry_url));
    nav_res.map_err(|e| format!("WebView2 Navigate failed: {e}"))?;

    Ok(())
}

fn resolve_embedded_asset(uri: &str) -> Option<(&'static [u8], &'static str)> {
    let path = uri.strip_prefix(APP_ORIGIN)?.split('?').next()?;
    match path {
        "" | "index.html" => Some((INDEX_HTML.as_bytes(), "text/html; charset=utf-8")),
        "styles.css" => Some((STYLES_CSS.as_bytes(), "text/css; charset=utf-8")),
        "i18n.js" => Some((I18N_JS.as_bytes(), "application/javascript; charset=utf-8")),
        "components.js" => Some((COMPONENTS_JS.as_bytes(), "application/javascript; charset=utf-8")),
        "views.js" => Some((VIEWS_JS.as_bytes(), "application/javascript; charset=utf-8")),
        "app.js" => Some((APP_JS.as_bytes(), "application/javascript; charset=utf-8")),
        _ => None,
    }
}

fn post_json_to_webview(wv: &ICoreWebView2, json_str: &str) {
    let w = pwstr_from_str(json_str);
    let _ = unsafe { wv.PostWebMessageAsJson(PCWSTR(w.as_ptr())) };
    drop(take_pwstr(w));
}

fn maybe_push_live_refresh(ctx: &WindowCtx) {
    let Some(ref wv) = *ctx.webview.borrow() else {
        return;
    };
    let mode = ctx
        .state
        .config
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .app_update_mode
        .clone();
    let upd_sum = ctx.state.updater.status_summary_json(&mode);
    let active = ctx.state.engine_active.load(Ordering::Acquire);
    let sig = format!("{active}:{upd_sum}");
    let mut last = ctx.last_push_sig.borrow_mut();
    if *last == sig {
        return;
    }
    *last = sig;
    let push_msg = json!({
        "push": "SNAPSHOT_REFRESH",
        "data": build_snapshot(&ctx.state),
    });
    post_json_to_webview(wv, &push_msg.to_string());
}

unsafe extern "system" fn settings_wnd_proc(
    hwnd: HWND,
    msg: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    if msg == WM_NCCREATE {
        let cs = unsafe { &*(lparam.0 as *const CREATESTRUCTW) };
        if !cs.lpCreateParams.is_null() {
            unsafe { SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize) };
        }
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }

    let ptr = unsafe { GetWindowLongPtrW(hwnd, GWLP_USERDATA) } as *const WindowCtx;
    if ptr.is_null() {
        return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
    }
    let ctx = unsafe { &*ptr };

    match msg {
        WM_GETMINMAXINFO => {
            if lparam.0 != 0 {
                let mmi = unsafe { &mut *(lparam.0 as *mut MINMAXINFO) };
                mmi.ptMinTrackSize.x = MIN_WIDTH;
                mmi.ptMinTrackSize.y = MIN_HEIGHT;
            }
            LRESULT(0)
        }
        WM_SIZE => {
            if let Some(ref ctrl) = *ctx.controller.borrow() {
                let mut rect = RECT::default();
                if unsafe { GetClientRect(hwnd, &mut rect) }.is_ok() {
                    let _ = unsafe { ctrl.SetBounds(rect) };
                }
            }
            LRESULT(0)
        }
        WM_APP_BRIDGE_REPLY => {
            if let Some(ref wv) = *ctx.webview.borrow() {
                while let Ok(json_str) = ctx.reply_rx.try_recv() {
                    post_json_to_webview(wv, &json_str);
                }
            }
            LRESULT(0)
        }
        WM_TIMER => {
            if wparam.0 == TIMER_REFRESH_ID {
                maybe_push_live_refresh(ctx);
            }
            LRESULT(0)
        }
        WM_APP_CLOSE_SETTINGS | WM_CLOSE => {
            let _ = unsafe { KillTimer(Some(hwnd), TIMER_REFRESH_ID) };
            if let Some(ctrl) = ctx.controller.borrow_mut().take() {
                let _ = unsafe { ctrl.Close() };
            }
            *ctx.webview.borrow_mut() = None;
            let _ = unsafe { DestroyWindow(hwnd) };
            LRESULT(0)
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            LRESULT(0)
        }
        _ => unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn embedded_assets_resolve_expected_content_types() {
        let (html, ct_html) = resolve_embedded_asset("https://app.genshinhelper.local/index.html").unwrap();
        assert!(ct_html.starts_with("text/html"));
        assert!(!html.is_empty());

        for name in ["styles.css", "i18n.js", "components.js", "views.js", "app.js"] {
            let uri = format!("https://app.genshinhelper.local/{name}");
            let (bytes, ct) = resolve_embedded_asset(&uri).unwrap();
            assert!(!bytes.is_empty(), "{name} should not be empty");
            assert!(!ct.is_empty());
        }

        assert!(resolve_embedded_asset("https://evil.example/app.js").is_none());
        assert!(resolve_embedded_asset("https://app.genshinhelper.local/../secret").is_none());
    }
}
