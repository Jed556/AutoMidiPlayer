use super::{Frame, Monitor};
use objc2_app_kit::{NSColor, NSColorSampler, NSColorSpace};
use std::{fs, os::unix::fs::PermissionsExt, process::Command};

pub(super) async fn pick(app: &tauri::AppHandle) -> Result<Option<[f64; 3]>, String> {
    if objc2::runtime::AnyClass::get(c"NSColorSampler").is_none() {
        return Err("Native color sampler unavailable".into());
    }
    let (tx, rx) = tokio::sync::oneshot::channel();
    app.run_on_main_thread(move || {
        let sender = std::cell::RefCell::new(Some(tx));
        let done = block2::RcBlock::new(move |raw: *mut NSColor| {
            // AppKit supplies nil on cancellation and keeps the selected color
            // alive for this callback. Only plain sRGB values leave this thread.
            let color = unsafe { raw.as_ref() }
                .map(|color| {
                    color
                        .colorUsingColorSpace(&NSColorSpace::sRGBColorSpace())
                        .map(|c| [c.redComponent(), c.greenComponent(), c.blueComponent()])
                        .ok_or_else(|| "Unable to convert sampled color to sRGB".to_string())
                })
                .transpose();
            if let Some(sender) = sender.borrow_mut().take() {
                let _ = sender.send(color);
            }
        });
        // SAFETY: main thread, matching callback ABI. AppKit retains the sampler
        // and copies the completion block for the duration of the selection.
        unsafe { NSColorSampler::new().showSamplerWithSelectionHandler(&done) };
    })
    .map_err(|e| e.to_string())?;
    rx.await.map_err(|_| "Color sampler closed")?
}

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGPreflightScreenCaptureAccess() -> bool;
    fn CGRequestScreenCaptureAccess() -> bool;
}

pub(super) fn capture(monitors: &[Monitor]) -> Result<Vec<Frame>, String> {
    // Without authorization macOS can return a misleading desktop that
    // omits other apps. Only request access on the explicit eyedropper action.
    if !unsafe { CGPreflightScreenCaptureAccess() || CGRequestScreenCaptureAccess() } {
        return Err("Screen Recording permission required".into());
    }
    let dir = tempfile::Builder::new()
        .permissions(fs::Permissions::from_mode(0o700))
        .tempdir()
        .map_err(|e| e.to_string())?;
    let files: Vec<_> = (0..monitors.len())
        .map(|i| dir.path().join(format!("{i}.png")))
        .collect();
    // One invocation captures all displays, main first. No shell, clipboard
    // or user folder. TempDir removes the files before showing the overlays.
    let status = Command::new("/usr/sbin/screencapture")
        .args(["-x", "-t", "png"])
        .args(&files)
        .status()
        .map_err(|e| e.to_string())?;
    if !status.success() {
        return Err("Screen capture failed".into());
    }
    files
        .iter()
        .map(|path| {
            let bytes = fs::read(path).map_err(|e| e.to_string())?;
            Ok(Frame {
                bytes,
                raw_width: 0,
                crop: None,
            })
        })
        .collect()
}
