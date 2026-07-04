//! macOS: locate the text caret (insertion point) of the focused UI element via
//! the Accessibility API, so the capsule can float right above where the user
//! is typing. Falls back to the mouse cursor position when the caret can't be
//! resolved (some web inputs / custom views don't expose it).

use std::ffi::{c_void, CString};

#[repr(C)]
#[derive(Default, Clone, Copy)]
struct CGPoint {
    x: f64,
    y: f64,
}
#[repr(C)]
#[derive(Default, Clone, Copy)]
struct CGSize {
    width: f64,
    height: f64,
}
#[repr(C)]
#[derive(Default, Clone, Copy)]
struct CGRect {
    origin: CGPoint,
    size: CGSize,
}

type Ref = *const c_void;

#[link(name = "CoreFoundation", kind = "framework")]
extern "C" {
    fn CFStringCreateWithCString(alloc: Ref, cstr: *const i8, encoding: u32) -> Ref;
    fn CFRelease(cf: Ref);
}

#[link(name = "ApplicationServices", kind = "framework")]
extern "C" {
    fn AXUIElementCreateSystemWide() -> Ref;
    fn AXUIElementCopyAttributeValue(el: Ref, attr: Ref, val: *mut Ref) -> i32;
    fn AXUIElementCopyParameterizedAttributeValue(
        el: Ref,
        attr: Ref,
        param: Ref,
        val: *mut Ref,
    ) -> i32;
    fn AXValueGetValue(value: Ref, the_type: u32, value_ptr: *mut c_void) -> bool;
}

#[link(name = "CoreGraphics", kind = "framework")]
extern "C" {
    fn CGEventCreate(source: Ref) -> Ref;
    fn CGEventGetLocation(event: Ref) -> CGPoint;
}

const UTF8: u32 = 0x0800_0100;
const KAXVALUE_CGRECT: u32 = 3;

unsafe fn cfstr(s: &str) -> Ref {
    let c = CString::new(s).unwrap();
    CFStringCreateWithCString(std::ptr::null(), c.as_ptr(), UTF8)
}

unsafe fn copy_attr(el: Ref, attr: &str) -> Option<Ref> {
    let a = cfstr(attr);
    let mut out: Ref = std::ptr::null();
    let err = AXUIElementCopyAttributeValue(el, a, &mut out);
    CFRelease(a);
    if err == 0 && !out.is_null() {
        Some(out)
    } else {
        None
    }
}

unsafe fn copy_param(el: Ref, attr: &str, param: Ref) -> Option<Ref> {
    let a = cfstr(attr);
    let mut out: Ref = std::ptr::null();
    let err = AXUIElementCopyParameterizedAttributeValue(el, a, param, &mut out);
    CFRelease(a);
    if err == 0 && !out.is_null() {
        Some(out)
    } else {
        None
    }
}

/// Screen position (top-left origin, points) of the caret in the focused element.
pub fn caret_screen_position() -> Option<(f64, f64)> {
    unsafe {
        let system = AXUIElementCreateSystemWide();
        if system.is_null() {
            return None;
        }
        let focused = copy_attr(system, "AXFocusedUIElement");
        CFRelease(system);
        let focused = focused?;

        let range = copy_attr(focused, "AXSelectedTextRange");
        let Some(range) = range else {
            CFRelease(focused);
            return None;
        };
        let bounds = copy_param(focused, "AXBoundsForRange", range);
        CFRelease(range);
        CFRelease(focused);
        let bounds = bounds?;

        let mut rect = CGRect::default();
        let ok = AXValueGetValue(bounds, KAXVALUE_CGRECT, &mut rect as *mut _ as *mut c_void);
        CFRelease(bounds);

        if ok && (rect.origin.x != 0.0 || rect.origin.y != 0.0) {
            // Return the caret's top-left; caller places the capsule above it.
            Some((rect.origin.x, rect.origin.y))
        } else {
            None
        }
    }
}

/// Mouse cursor screen position (fallback when caret is unavailable).
pub fn mouse_position() -> Option<(f64, f64)> {
    unsafe {
        let e = CGEventCreate(std::ptr::null());
        if e.is_null() {
            return None;
        }
        let p = CGEventGetLocation(e);
        CFRelease(e);
        Some((p.x, p.y))
    }
}
