//! Read live pixels for the active picker only. Fall back to one desktop
//! snapshot per display if the native reader or transparent overlay fails.
use std::{
    collections::HashMap,
    sync::{
        atomic::{AtomicU64, Ordering},
        Mutex,
    },
    time::Duration,
};
use tauri::{AppHandle, Manager, Monitor, State, WebviewUrl, WebviewWindow, WebviewWindowBuilder};
use tokio::sync::{mpsc, oneshot};

#[cfg(target_os = "linux")]
mod linux;
#[cfg(target_os = "macos")]
mod macos;
#[cfg(windows)]
mod windows;
#[cfg(target_os = "linux")]
use linux::Reader;
#[cfg(windows)]
use windows::Reader;

#[derive(Clone, Copy, serde::Deserialize, serde::Serialize)]
#[serde(rename_all = "lowercase")]
pub enum Format {
    Hex,
    Rgb,
    Hsl,
}

#[derive(serde::Deserialize, serde::Serialize)]
pub struct EyedropperToast {
    title: String,
    message: String,
    dark: bool,
}

struct Frame {
    bytes: Vec<u8>,
    // Zero for an encoded PNG, otherwise the width of a top-down BGRX image.
    raw_width: u32,
    // Normalized source rectangle for a combined desktop image.
    crop: Option<[f64; 4]>,
}

type Selection = Result<Option<String>, String>;

#[derive(Debug, PartialEq, serde::Serialize)]
#[serde(untagged)]
pub enum PickResult {
    Color(Option<String>),
    AppToast {
        #[serde(rename = "inAppToast")]
        in_app_toast: bool,
    },
}

struct DisplayReady {
    label: String,
    fits: bool,
    start: oneshot::Sender<serde_json::Value>,
}

#[derive(Default)]
pub struct Picker {
    busy: tokio::sync::Mutex<()>,
    session: Mutex<Option<Session>>,
}

struct Session {
    frames: HashMap<String, Option<Vec<u8>>>,
    active_display: Option<(String, u32)>,
    result: oneshot::Sender<Selection>,
    ready: mpsc::Sender<DisplayReady>,
    #[cfg(any(windows, target_os = "linux"))]
    live: Option<std::sync::Arc<Live>>,
}

#[cfg(any(windows, target_os = "linux"))]
struct Live {
    reader: Reader,
    displays: HashMap<String, Monitor>,
}

#[cfg(any(windows, target_os = "linux"))]
fn desktop_coordinate(origin: i32, extent: u32, offset: u32) -> Result<i32, String> {
    if offset >= extent {
        return Err("Pixel outside display".into());
    }
    i32::try_from(i64::from(origin) + i64::from(offset)).map_err(|e| e.to_string())
}

#[cfg(any(windows, target_os = "linux"))]
#[tauri::command]
pub async fn eyedropper_pixel(
    window: WebviewWindow,
    picker: State<'_, Picker>,
    x: u32,
    y: u32,
) -> Result<[u8; 3], String> {
    let live = picker
        .session
        .lock()
        .unwrap()
        .as_ref()
        .and_then(|s| s.live.clone())
        .ok_or("Inactive live picker")?;
    let monitor = live
        .displays
        .get(window.label())
        .ok_or("Not a picker display")?;
    let x = desktop_coordinate(monitor.position().x, monitor.size().width, x)?;
    let y = desktop_coordinate(monitor.position().y, monitor.size().height, y)?;
    // Do not hold the session lock or block the UI on a graphics read.
    tauri::async_runtime::spawn_blocking(move || live.reader.pixel(x, y))
        .await
        .map_err(|e| e.to_string())?
}

#[cfg(any(target_os = "macos", target_os = "linux", test))]
fn system_result(rgb: Option<[f64; 3]>) -> Result<PickResult, String> {
    let Some(channels) = rgb else {
        return Ok(PickResult::Color(None));
    };
    if !channels.iter().all(|value| value.is_finite()) {
        return Err("Invalid system color".into());
    }
    let [r, g, b] = channels.map(|c| (c.clamp(0.0, 1.0) * 255.0).round() as u8);
    Ok(PickResult::Color(Some(format!("#{r:02X}{g:02X}{b:02X}"))))
}

impl Picker {
    fn take_frame(&self, label: &str) -> Option<Vec<u8>> {
        self.session
            .lock()
            .unwrap()
            .as_mut()?
            .frames
            .get_mut(label)?
            .take()
    }

    fn finish(&self, label: &str, result: Selection) {
        let mut session = self.session.lock().unwrap();
        if session
            .as_ref()
            .is_some_and(|s| s.frames.contains_key(label) || label == "main")
        {
            if let Some(s) = session.take() {
                let _ = s.result.send(result);
            }
        }
    }
}

pub fn window_destroyed(window: &tauri::Window) {
    if let Some(picker) = window.try_state::<Picker>() {
        picker.finish(window.label(), Ok(None));
    }
}

// Check the real webview layout while the windows are hidden. A failed
// placement can then use the app notification without a second capture.
#[tauri::command]
pub async fn eyedropper_prepare(
    window: WebviewWindow,
    picker: State<'_, Picker>,
    fits: bool,
) -> Result<serde_json::Value, String> {
    let (start, rx) = oneshot::channel();
    {
        let guard = picker.session.lock().unwrap();
        let session = guard
            .as_ref()
            .filter(|s| s.frames.contains_key(window.label()))
            .ok_or("Inactive eyedropper")?;
        session
            .ready
            .try_send(DisplayReady {
                label: window.label().into(),
                fits,
                start,
            })
            .map_err(|_| "Eyedropper closed")?;
    }
    rx.await.map_err(|_| "Eyedropper closed".into())
}

#[tauri::command]
pub fn eyedropper_frame(
    window: WebviewWindow,
    picker: State<'_, Picker>,
) -> Result<tauri::ipc::Response, String> {
    // Take, never copy or cache, and identify the caller from Tauri itself.
    picker
        .take_frame(window.label())
        .map(tauri::ipc::Response::new)
        .ok_or_else(|| "No pending frame for this window".into())
}

// Physical desktop coordinates can be negative. Use half-open bounds so a
// pointer on a shared edge always belongs to exactly one display.
fn relative_pointer(x: f64, y: f64, width: u32, height: u32) -> Option<[f64; 2]> {
    let (w, h) = (f64::from(width), f64::from(height));
    if (0.0..w).contains(&x) && (0.0..h).contains(&y) {
        Some([x / w, y / h])
    } else {
        None
    }
}

fn pointer_in_view(window: &WebviewWindow) -> Option<[f64; 2]> {
    let pointer = window.cursor_position().ok()?;
    let origin = window.inner_position().ok()?;
    let size = window.inner_size().ok()?;
    relative_pointer(
        pointer.x - f64::from(origin.x),
        pointer.y - f64::from(origin.y),
        size.width,
        size.height,
    )
}

#[tauri::command]
pub fn eyedropper_ready(
    window: WebviewWindow,
    picker: State<'_, Picker>,
) -> Result<Option<[f64; 2]>, String> {
    let multiple = picker
        .session
        .lock()
        .unwrap()
        .as_ref()
        .filter(|s| s.frames.contains_key(window.label()))
        .ok_or("Inactive eyedropper")?
        .frames
        .len()
        > 1;
    window.show().map_err(|e| e.to_string())?;
    #[cfg(windows)]
    windows::remove_frame(&window).map_err(|e| e.to_string())?;
    // In a multi-display session the entering view takes focus instead.
    if !multiple {
        window.set_focus().map_err(|e| e.to_string())?;
    }
    Ok(pointer_in_view(&window))
}

// One handoff per crossing. The previous view may already have received a
// pointerleave; the visit number makes a delayed leave harmless on re-entry.
#[tauri::command]
pub fn eyedropper_enter(window: WebviewWindow, picker: State<'_, Picker>, visit: u32) {
    let previous = {
        let mut guard = picker.session.lock().unwrap();
        let Some(session) = guard
            .as_mut()
            .filter(|s| s.frames.contains_key(window.label()))
        else {
            return;
        };
        session
            .active_display
            .replace((window.label().into(), visit))
    };
    if let Some((label, prior_visit)) = previous {
        if label != window.label() {
            if let Some(prior) = window.app_handle().get_webview_window(&label) {
                let _ = prior.eval(format!(
                    "window.dispatchEvent(new CustomEvent('eyedropper-leave',{{detail:{prior_visit}}}))"
                ));
            }
        }
    }
    // Enter and Escape should go to the same display as the pointer.
    let _ = window.set_focus();
}

#[tauri::command]
pub fn eyedropper_dismissing(window: WebviewWindow, picker: State<'_, Picker>) {
    // The initiating display awaits its own animation before closing the
    // session. Start the others in parallel without a per-display delay.
    let labels = {
        let guard = picker.session.lock().unwrap();
        let Some(s) = guard
            .as_ref()
            .filter(|s| s.frames.contains_key(window.label()))
        else {
            return;
        };
        s.frames
            .keys()
            .filter(|l| *l != window.label())
            .cloned()
            .collect::<Vec<_>>()
    };
    for label in labels {
        if let Some(view) = window.app_handle().get_webview_window(&label) {
            let _ = view.eval("window.dispatchEvent(new Event('eyedropper-dismiss'))");
        }
    }
}

#[tauri::command]
pub fn eyedropper_finish(
    window: WebviewWindow,
    picker: State<'_, Picker>,
    rgb: Option<[u8; 3]>,
    failed: bool,
) {
    // Escape can arrive at the main window before a display has taken focus.
    if window.label() == "main" {
        picker.finish("main", Ok(None));
    } else if window.label().starts_with("eyedropper-") {
        let result = if failed {
            Err("Could not display the screen image".into())
        } else {
            Ok(rgb.map(|[r, g, b]| format!("#{r:02X}{g:02X}{b:02X}")))
        };
        picker.finish(window.label(), result);
    }
}

fn overlay(
    app: &AppHandle,
    label: &str,
    monitor: &Monitor,
    config: serde_json::Value,
    allow_windowed: bool,
    live: bool,
) -> tauri::Result<WebviewWindow> {
    let builder = WebviewWindowBuilder::new(app, label, WebviewUrl::App("eyedropper.html".into()))
        .title("Auto MIDI Player")
        .visible(false)
        .transparent(live)
        .focused(false)
        .decorations(false)
        .shadow(false)
        .skip_taskbar(true)
        .always_on_top(true);
    // Do not let Windows composite an old caption bitmap behind a transparent
    // WebView2 surface. The outermost pixels also belong to the picker.
    #[cfg(windows)]
    let builder = builder
        .no_redirection_bitmap(live)
        .resizable(false)
        .minimizable(false)
        .maximizable(false);
    let view = builder
        .disable_drag_drop_handler()
        .on_navigation(|url| url.path() == "/eyedropper.html")
        .initialization_script(format!("window.eyedropper = {config};"))
        .build()?;
    // Avoid switching Spaces on macOS. Use the monitor's own scale for
    // borderless windows, including those to the left of the main display.
    #[cfg(target_os = "macos")]
    let position = || {
        view.set_position(monitor.position().to_logical::<f64>(monitor.scale_factor()))
            .and_then(|_| view.set_size(monitor.size().to_logical::<f64>(monitor.scale_factor())))
    };
    #[cfg(target_os = "macos")]
    let placed = position().and_then(|_| view.set_simple_fullscreen(true).map(|_| ()));
    #[cfg(not(target_os = "macos"))]
    let position = || {
        view.set_position(*monitor.position())
            .and_then(|_| view.set_size(*monitor.size()))
    };
    #[cfg(not(target_os = "macos"))]
    let placed = view.set_fullscreen_on_monitor(monitor.position().cast());
    let placed = if allow_windowed && placed.is_err() {
        position()
    } else {
        placed
    };
    if let Err(error) = placed {
        let _ = view.destroy();
        return Err(error);
    }
    Ok(view)
}

async fn capture(monitors: &[Monitor]) -> Result<Option<Vec<Frame>>, String> {
    #[cfg(windows)]
    let frames = windows::capture(monitors).map(Some);
    #[cfg(target_os = "macos")]
    let frames = macos::capture(monitors).map(Some);
    #[cfg(target_os = "linux")]
    let frames = linux::capture(monitors).await;
    frames
}

#[tauri::command]
pub async fn pick_screen_color(
    window: WebviewWindow,
    picker: State<'_, Picker>,
    format: Format,
    duration_ms: u32,
    toast: Option<EyedropperToast>,
    snapshot: bool,
) -> Result<PickResult, String> {
    if window.label() != "main" {
        return Err("Only the main window can open the eyedropper".into());
    }
    let _busy = picker
        .busy
        .try_lock()
        .map_err(|_| "Eyedropper already open")?;
    let app = window.app_handle();
    // AppKit and the Wayland portal own their sampling UI and only expose
    // the final choice. Keep the status toast in the main window.
    #[cfg(target_os = "macos")]
    if !snapshot {
        if toast.is_some() {
            return Ok(PickResult::AppToast { in_app_toast: true });
        }
        return system_result(macos::pick(app).await?);
    }
    #[cfg(target_os = "linux")]
    if !snapshot && crate::midi_input::is_wayland() {
        if toast.is_some() {
            return Ok(PickResult::AppToast { in_app_toast: true });
        }
        return system_result(linux::portal_pick().await?);
    }
    let monitors = app.available_monitors().map_err(|e| e.to_string())?;
    if monitors.is_empty() {
        return Err("No displays found".into());
    }

    static NEXT_ID: AtomicU64 = AtomicU64::new(1);
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let (tx, rx) = oneshot::channel();
    let (ready, mut displays) = mpsc::channel(monitors.len());
    let labels: Vec<_> = (0..monitors.len())
        .map(|i| format!("eyedropper-{id}-{i}"))
        .collect();
    #[cfg(any(windows, target_os = "linux"))]
    let live = if snapshot {
        None
    } else {
        Some(std::sync::Arc::new(Live {
            reader: Reader::open()?,
            displays: labels
                .iter()
                .cloned()
                .zip(monitors.iter().cloned())
                .collect(),
        }))
    };
    *picker.session.lock().unwrap() = Some(Session {
        frames: labels.iter().map(|l| (l.clone(), None)).collect(),
        active_display: None,
        result: tx,
        ready,
        #[cfg(any(windows, target_os = "linux"))]
        live,
    });
    let config = serde_json::json!({
        "format": format, "durationMs": duration_ms, "toast": toast,
        "multiple": monitors.len() > 1,
    });

    let mut views = Vec::new();
    let result = async {
        if app.get_webview_window("main").is_none() {
            return Ok(PickResult::Color(None));
        }
        for (label, monitor) in labels.iter().zip(&monitors) {
            match overlay(app, label, monitor, config.clone(), toast.is_none(), !snapshot) {
                Ok(view) => views.push(view),
                Err(_) if toast.is_some() => {
                    return Ok(PickResult::AppToast { in_app_toast: true })
                }
                Err(error) => return Err(error.to_string()),
            }
        }
        let mut starts = HashMap::new();
        let deadline = tokio::time::Instant::now() + Duration::from_secs(10);
        while starts.len() < labels.len() {
            let ready = tokio::time::timeout_at(deadline, displays.recv()).await;
            match ready {
                Ok(None) => return Ok(PickResult::Color(None)),
                Ok(Some(display)) if display.fits || toast.is_none() => {
                    starts.insert(display.label, display.start);
                }
                _ if toast.is_some() => return Ok(PickResult::AppToast { in_app_toast: true }),
                _ => return Err("Could not prepare the eyedropper".into()),
            }
        }
        drop(displays);
        if picker.session.lock().unwrap().is_none() {
            return Ok(PickResult::Color(None));
        }
        if snapshot {
            let Some(frames) = capture(&monitors).await? else {
                return Ok(PickResult::Color(None));
            };
            for (label, frame) in labels.iter().zip(frames) {
                let info = serde_json::json!({"rawWidth": frame.raw_width, "crop": frame.crop});
                let mut guard = picker.session.lock().unwrap();
                let Some(session) = guard.as_mut() else {
                    return Ok(PickResult::Color(None));
                };
                session.frames.insert(label.clone(), Some(frame.bytes));
                starts.remove(label).ok_or("Missing display")?.send(info).map_err(|_| "Display closed")?;
            }
        } else {
            for (label, monitor) in labels.iter().zip(&monitors) {
                let info = serde_json::json!({"live": true, "width": monitor.size().width, "height": monitor.size().height});
                starts.remove(label).ok_or("Missing display")?.send(info).map_err(|_| "Display closed")?;
            }
        }
        tokio::time::timeout(Duration::from_secs(120), rx)
            .await
            .map_err(|_| "Eyedropper timed out")?
            .map_err(|_| "Eyedropper closed")?
            .map(PickResult::Color)
    }
    .await;

    // The same cleanup runs on selection, Escape, native close, a failed
    // display, or a stalled renderer. Late events cannot close another pick.
    picker.session.lock().unwrap().take();
    for view in views {
        let _ = view.destroy();
    }
    let _ = window.set_focus();
    result
}

#[cfg(test)]
#[path = "eyedropper/tests.rs"]
mod tests;
