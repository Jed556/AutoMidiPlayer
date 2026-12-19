use super::build_keycodes;
use std::{
    collections::HashMap,
    ffi::{c_int, c_ulong, c_void},
    ptr,
    sync::{LazyLock, Once, RwLock},
};

static KEYCODES: LazyLock<RwLock<HashMap<char, u16>>> = LazyLock::new(RwLock::default);

pub(crate) fn keycode(c: char) -> Option<u16> {
    KEYCODES
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .get(&c)
        .copied()
}

/// Call from the desktop or CLI main thread before starting playback.
pub fn initialize_keyboard_layout() {
    static OBSERVER: Once = Once::new();
    // SAFETY: pthread_main_np takes no arguments and is safe on any thread.
    if unsafe { pthread_main_np() } == 0 {
        log::error!("macOS keyboard layout initialization requires the main thread");
        return;
    }
    OBSERVER.call_once(|| {
        // SAFETY: the observer identity and callback live for the whole process.
        // Distributed notifications are delivered on the main run loop.
        unsafe {
            let center = CFNotificationCenterGetDistributedCenter();
            if !center.is_null() {
                CFNotificationCenterAddObserver(
                    center,
                    ptr::addr_of!(KEYCODES).cast(),
                    layout_changed,
                    kTISNotifySelectedKeyboardInputSourceChanged,
                    ptr::null(),
                    4, // CFNotificationSuspensionBehaviorDeliverImmediately
                );
            }
        }
    });
    refresh();
}

extern "C" fn layout_changed(_: Ref, _: Ref, _: Ref, _: Ref, _: Ref) {
    refresh();
}

fn refresh() {
    // SAFETY: pthread_main_np has no preconditions. Never call TIS from a
    // worker, even if notification delivery changes.
    if unsafe { pthread_main_np() } == 0 {
        return;
    }
    let codes = read_layout();
    if codes.is_empty() {
        log::warn!("The current macOS input source has no usable keyboard layout");
    }
    *KEYCODES.write().unwrap_or_else(|e| e.into_inner()) = codes;
}

fn read_layout() -> HashMap<char, u16> {
    // SAFETY: the copied source owns the borrowed CFData and its bytes until
    // CFRelease. Translation finishes here before publishing any keycodes.
    unsafe {
        let source = TISCopyCurrentKeyboardLayoutInputSource();
        if source.is_null() {
            return HashMap::new();
        }
        let data = TISGetInputSourceProperty(source, kTISPropertyUnicodeKeyLayoutData);
        let layout = if data.is_null() {
            ptr::null()
        } else {
            CFDataGetBytePtr(data)
        };
        let codes = if layout.is_null() {
            HashMap::new()
        } else {
            let keyboard_type = u32::from(LMGetKbdType());
            build_keycodes(|code, shifted| {
                let mut chars = [0u16; 2];
                let mut length = 0;
                let mut dead_keys = 0;
                let status = UCKeyTranslate(
                    layout,
                    code,
                    3,                           // kUCKeyActionDisplay
                    if shifted { 2 } else { 0 }, // shiftKey >> 8
                    keyboard_type,
                    1, // kUCKeyTranslateNoDeadKeysMask
                    &mut dead_keys,
                    chars.len() as c_ulong,
                    &mut length,
                    chars.as_mut_ptr(),
                );
                if status != 0 || length == 0 || length > 2 {
                    return None;
                }
                let mut decoded = char::decode_utf16(chars[..length as usize].iter().copied());
                let c = decoded.next()?.ok()?;
                decoded.next().is_none().then_some(c)
            })
        };
        CFRelease(source);
        codes
    }
}

type Ref = *const c_void;

extern "C" {
    fn pthread_main_np() -> c_int;
}

#[link(name = "Carbon", kind = "framework")]
extern "C" {
    static kTISNotifySelectedKeyboardInputSourceChanged: Ref;
    static kTISPropertyUnicodeKeyLayoutData: Ref;
    fn TISCopyCurrentKeyboardLayoutInputSource() -> Ref;
    fn TISGetInputSourceProperty(source: Ref, property: Ref) -> Ref;
    fn LMGetKbdType() -> u8;
    fn UCKeyTranslate(
        layout: Ref,
        code: u16,
        action: u16,
        modifiers: u32,
        keyboard_type: u32,
        options: u32,
        dead_keys: *mut u32,
        capacity: c_ulong,
        length: *mut c_ulong,
        chars: *mut u16,
    ) -> i32;
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFDataGetBytePtr(data: Ref) -> Ref;
    fn CFRelease(value: Ref);
    fn CFNotificationCenterGetDistributedCenter() -> Ref;
    fn CFNotificationCenterAddObserver(
        center: Ref,
        observer: Ref,
        callback: extern "C" fn(Ref, Ref, Ref, Ref, Ref),
        name: Ref,
        object: Ref,
        behavior: isize,
    );
}
