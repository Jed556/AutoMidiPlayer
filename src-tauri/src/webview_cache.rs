use tauri::async_runtime::{channel, Sender};

/// Clear the active browser's resource cache and wait for its completion callback.
#[tauri::command]
pub async fn clear_webview_cache(webview: tauri::Webview) -> Result<(), String> {
    let (tx, mut rx) = channel(1);
    webview
        .with_webview(move |view| {
            if let Err(error) = clear(view, tx.clone()) {
                let _ = tx.try_send(Err(error));
            }
        })
        .map_err(|e| e.to_string())?;
    rx.recv()
        .await
        .ok_or("WebView closed during cache cleanup")?
}

#[cfg(windows)]
fn clear(
    view: tauri::webview::PlatformWebview,
    tx: Sender<Result<(), String>>,
) -> Result<(), String> {
    use webview2_com::{
        ClearBrowsingDataCompletedHandler,
        Microsoft::Web::WebView2::Win32::{
            ICoreWebView2Profile2, ICoreWebView2_13, COREWEBVIEW2_BROWSING_DATA_KINDS_DISK_CACHE,
        },
    };
    use webview2_windows_core::Interface;
    let start = || {
        unsafe {
            let profile: ICoreWebView2Profile2 = view
                .controller()
                .CoreWebView2()?
                .cast::<ICoreWebView2_13>()?
                .Profile()?
                .cast()?;
            profile.ClearBrowsingData(
                COREWEBVIEW2_BROWSING_DATA_KINDS_DISK_CACHE,
                &ClearBrowsingDataCompletedHandler::create(Box::new(move |status| {
                    let _ = tx.try_send(status.map_err(|e| e.to_string()));
                    Ok(())
                })),
            )
        }
    };
    start().map_err(|e| e.to_string())
}

#[cfg(target_os = "linux")]
fn clear(
    view: tauri::webview::PlatformWebview,
    tx: Sender<Result<(), String>>,
) -> Result<(), String> {
    use webkit2gtk::{WebContextExt, WebViewExt, WebsiteDataManagerExtManual, WebsiteDataTypes};
    let manager = view
        .inner()
        .context()
        .and_then(|c| c.website_data_manager())
        .ok_or("WebView data manager unavailable")?;
    manager.clear(
        WebsiteDataTypes::DISK_CACHE | WebsiteDataTypes::MEMORY_CACHE,
        webkit2gtk::glib::TimeSpan::from_seconds(0),
        None::<&webkit2gtk::gio::Cancellable>,
        move |result| {
            let _ = tx.try_send(result.map_err(|e| e.to_string()));
        },
    );
    Ok(())
}

#[cfg(target_os = "macos")]
fn clear(
    view: tauri::webview::PlatformWebview,
    tx: Sender<Result<(), String>>,
) -> Result<(), String> {
    use objc2_foundation::{NSDate, NSSet};
    use objc2_web_kit::{WKWebView, WKWebsiteDataTypeDiskCache, WKWebsiteDataTypeMemoryCache};
    unsafe {
        let view = view
            .inner()
            .cast::<WKWebView>()
            .as_ref()
            .ok_or("WebView unavailable")?;
        let types = NSSet::from_slice(&[WKWebsiteDataTypeDiskCache, WKWebsiteDataTypeMemoryCache]);
        let done = block2::RcBlock::new(move || {
            let _ = tx.try_send(Ok(()));
        });
        view.configuration()
            .websiteDataStore()
            .removeDataOfTypes_modifiedSince_completionHandler(
                &types,
                &NSDate::dateWithTimeIntervalSince1970(0.0),
                &done,
            );
    }
    Ok(())
}
