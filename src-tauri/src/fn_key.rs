//! macOS-only: listen for the fn (Globe) key via a Core Graphics event tap,
//! enabling Typeless-style hold-to-talk — press fn to start recording, release
//! to process. The standard global-shortcut framework cannot observe fn, which
//! is why we drop down to CGEventTap on the kCGEventFlagsChanged stream.
//!
//! The tap is listen-only (does not consume events) and requires Accessibility
//! permission. If permission is missing, tap creation fails and we retry on the
//! next `start_listener` call (e.g. after the user grants it in onboarding).

#![cfg(target_os = "macos")]

use std::ffi::c_void;
use std::sync::atomic::{AtomicBool, AtomicPtr, Ordering};
use std::sync::Arc;

use crate::pipeline::{PipelineHandle, PipelineState};

type CFMachPortRef = *mut c_void;
type CFRunLoopSourceRef = *mut c_void;
type CFRunLoopRef = *mut c_void;
type CGEventRef = *mut c_void;
type CGEventTapProxy = *mut c_void;
type TapCallback =
    extern "C" fn(CGEventTapProxy, u32, CGEventRef, *mut c_void) -> CGEventRef;

const KCG_SESSION_EVENT_TAP: u32 = 1;
const KCG_HEAD_INSERT_EVENT_TAP: u32 = 0;
const KCG_TAP_OPTION_LISTEN_ONLY: u32 = 1;
const KCG_EVENT_FLAGS_CHANGED: u32 = 12;
/// kCGEventFlagMaskSecondaryFn — set while the fn/Globe key is held.
const FN_MASK: u64 = 0x0080_0000;
/// kCGEventTapDisabledByTimeout — OS disables the tap after a slow callback.
const KCG_EVENT_TAP_DISABLED_BY_TIMEOUT: u32 = 0xFFFF_FFFE;
/// kCGEventTapDisabledByUserInput — OS disables the tap due to security policy
/// (e.g. Accessibility permission revoked, macOS beta update reset TCC).
const KCG_EVENT_TAP_DISABLED_BY_USER_INPUT: u32 = 0xFFFF_FFFF;

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGEventTapCreate(
        tap: u32,
        place: u32,
        options: u32,
        events_of_interest: u64,
        callback: TapCallback,
        user_info: *mut c_void,
    ) -> CFMachPortRef;
    fn CGEventTapEnable(tap: CFMachPortRef, enable: bool);
    fn CGEventGetFlags(event: CGEventRef) -> u64;
}

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    static kCFRunLoopCommonModes: *const c_void;
    fn CFMachPortCreateRunLoopSource(
        allocator: *const c_void,
        port: CFMachPortRef,
        order: isize,
    ) -> CFRunLoopSourceRef;
    fn CFRunLoopGetCurrent() -> CFRunLoopRef;
    fn CFRunLoopAddSource(rl: CFRunLoopRef, source: CFRunLoopSourceRef, mode: *const c_void);
    fn CFRunLoopRun();
    fn CFRunLoopStop(rl: CFRunLoopRef);
}

/// Latched fn state so we only react to transitions.
static FN_DOWN: AtomicBool = AtomicBool::new(false);
/// Guards against starting multiple listener threads.
static STARTED: AtomicBool = AtomicBool::new(false);
/// The live tap port — stored so the callback can re-enable it on disabled events,
/// and so force_stop() can tear down the run loop for a clean restart.
static TAP_PORT: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());
/// The run loop of the listener thread — stored so force_stop() can stop it.
static TAP_RUNLOOP: AtomicPtr<c_void> = AtomicPtr::new(std::ptr::null_mut());

struct Ctx {
    pipeline: Arc<PipelineHandle>,
}

extern "C" fn tap_callback(
    _proxy: CGEventTapProxy,
    etype: u32,
    event: CGEventRef,
    user_info: *mut c_void,
) -> CGEventRef {
    // The OS disables the tap on timeout or permission revocation.
    // Re-enable it so transient glitches (e.g. slow callback) recover.
    // If Accessibility was genuinely revoked, this re-enable will fail silently
    // and the tap stays dead — start_listener can be retried after re-grant.
    if etype == KCG_EVENT_TAP_DISABLED_BY_TIMEOUT
        || etype == KCG_EVENT_TAP_DISABLED_BY_USER_INPUT
    {
        tracing::warn!("fn tap disabled (type=0x{:X}); 嘗試重新啟用", etype);
        let tap = TAP_PORT.load(Ordering::Relaxed);
        if !tap.is_null() {
            unsafe { CGEventTapEnable(tap, true) };
        }
        // If OS disabled due to revoked permission, re-enable won't stick.
        // Reset STARTED so the next enable_fn_hold() call can rebuild from scratch.
        if etype == KCG_EVENT_TAP_DISABLED_BY_USER_INPUT {
            let rl = TAP_RUNLOOP.load(Ordering::Relaxed);
            if !rl.is_null() {
                unsafe { CFRunLoopStop(rl) };
            }
        }
        return event;
    }

    let flags = unsafe { CGEventGetFlags(event) };
    let fn_now = (flags & FN_MASK) != 0;
    let was = FN_DOWN.swap(fn_now, Ordering::SeqCst);
    if fn_now != was {
        tracing::info!("fn 狀態變化 fn_now={}", fn_now);
        let ctx = unsafe { &*(user_info as *const Ctx) };
        let p = ctx.pipeline.clone();
        if fn_now {
            // fn pressed → start recording (only from idle).
            if p.state() == PipelineState::Idle {
                if let Err(e) = p.start() {
                    tracing::error!("fn-hold start failed: {}", e);
                }
            }
        } else if p.state() == PipelineState::Recording {
            // fn released → stop and process.
            tauri::async_runtime::spawn(async move {
                let _ = p.stop().await;
            });
        }
    }
    event
}

/// Start the fn-key event tap on a dedicated thread. Idempotent; safe to call
/// again after the user grants Accessibility permission.
pub fn start_listener(pipeline: Arc<PipelineHandle>) {
    if STARTED.swap(true, Ordering::SeqCst) {
        return;
    }
    std::thread::spawn(move || {
        #[link(name = "ApplicationServices", kind = "framework")]
        extern "C" {
            fn AXIsProcessTrusted() -> u8;
        }
        let trusted = unsafe { AXIsProcessTrusted() != 0 };
        tracing::info!("fn start_listener: AXIsProcessTrusted={}", trusted);

        let ctx = Box::into_raw(Box::new(Ctx { pipeline }));
        let mask: u64 = 1 << KCG_EVENT_FLAGS_CHANGED;
        unsafe {
            let tap = CGEventTapCreate(
                KCG_SESSION_EVENT_TAP,
                KCG_HEAD_INSERT_EVENT_TAP,
                KCG_TAP_OPTION_LISTEN_ONLY,
                mask,
                tap_callback,
                ctx as *mut c_void,
            );
            if tap.is_null() {
                tracing::warn!("CGEventTapCreate 失敗(需輔助使用權限);fn 熱鍵停用");
                drop(Box::from_raw(ctx));
                STARTED.store(false, Ordering::SeqCst);
                return;
            }
            TAP_PORT.store(tap, Ordering::Relaxed);
            let source = CFMachPortCreateRunLoopSource(std::ptr::null(), tap, 0);
            let rl = CFRunLoopGetCurrent();
            TAP_RUNLOOP.store(rl, Ordering::Relaxed);
            CFRunLoopAddSource(rl, source, kCFRunLoopCommonModes);
            CGEventTapEnable(tap, true);
            tracing::info!("fn-hold 熱鍵已啟用(按住 fn 錄音,放開處理)");
            CFRunLoopRun(); // blocks until CFRunLoopStop() is called
            // Run loop exited (tap was killed by OS permission revocation).
            TAP_PORT.store(std::ptr::null_mut(), Ordering::Relaxed);
            TAP_RUNLOOP.store(std::ptr::null_mut(), Ordering::Relaxed);
            drop(Box::from_raw(ctx));
            STARTED.store(false, Ordering::SeqCst);
            tracing::info!("fn tap 執行緒已結束;可透過 enable_fn_hold 重新啟動");
        }
    });
}
