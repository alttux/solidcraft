//! The on-screen and hardware keyboard on iPadOS/iOS:
//! - On-screen keyboard: a number layout for number fields, how much of the screen it covers, and
//!   turning Return (`\n`) into an Enter key press.
//! - Hardware keyboard (Magic Keyboard, Bluetooth, USB): hooks `pressesBegan:withEvent:`,
//!   `pressesEnded:withEvent:`, and `pressesCancelled:withEvent:` on `WinitUIViewController` (since
//!   winit 0.30's iOS backend only implements `UIKeyInput` and ignores hardware key presses), maps
//!   USB HID usages + `UIKeyModifierFlags` (`Cmd` = `command`/`mac_cmd`) into `egui::Event::Key`
//!   (and `Copy`/`Cut`/`Paste` synced with `UIPasteboard`).
#![allow(unsafe_code)]
use std::cell::RefCell;
use std::ptr::NonNull;
use std::sync::atomic::{AtomicBool, AtomicIsize, AtomicU32, AtomicUsize, Ordering};
use std::sync::{Mutex, OnceLock};

use objc2::ffi::{
    class_addMethod, class_getInstanceMethod, class_getSuperclass, method_getImplementation,
    method_setImplementation,
};
use objc2::rc::Retained;
use objc2::runtime::{AnyClass, AnyObject, Bool, Imp, Sel};
use objc2::{MainThreadMarker, msg_send, sel};
use objc2_foundation::{NSNotification, NSNotificationCenter, NSObjectProtocol, NSRect, NSString, NSValue};
use objc2_ui_kit::{UIApplication, UIKeyboardFrameEndUserInfoKey, UIScreen};

use crate::keyboard_hid::{self, UI_MOD_ALTERNATE, UI_MOD_COMMAND, UI_MOD_CONTROL, UI_MOD_SHIFT};

/// `UIKeyboardTypeNumbersAndPunctuation`: digits and symbols (expressions such as `20 mm` or
/// `2*3` still type), with a key back to the letters.
const NUMBERS_AND_PUNCTUATION: isize = 2;
const DEFAULT: isize = 0;

/// Return-key presses from the software keyboard not yet handed to the UI.
static RETURNS: AtomicUsize = AtomicUsize::new(0);
/// Hardware keyboard events queued by `pressesBegan`/`pressesEnded`/`pressesCancelled`.
static KEY_EVENTS: Mutex<Vec<egui::Event>> = Mutex::new(Vec::new());
/// Currently held hardware modifier flags (`UIKeyModifierFlags` bits).
static HELD_MOD_FLAGS: AtomicUsize = AtomicUsize::new(0);
/// Whether egui currently wants keyboard text input (updated each frame).
static WANTS_KEYBOARD_INPUT: AtomicBool = AtomicBool::new(false);

/// The view's own `insertText:`, which the Return catcher passes every other character to.
static INSERT_TEXT: OnceLock<Imp> = OnceLock::new();
/// Superclass (`UIViewController`/`UIResponder`) implementations for hardware key forwarding.
static SUPER_PRESSES_BEGAN: OnceLock<Imp> = OnceLock::new();
static SUPER_PRESSES_ENDED: OnceLock<Imp> = OnceLock::new();
static SUPER_PRESSES_CANCELLED: OnceLock<Imp> = OnceLock::new();
static CTX: OnceLock<egui::Context> = OnceLock::new();

static KEYBOARD_TYPE: AtomicIsize = AtomicIsize::new(DEFAULT);
/// The height (points, `f32` bits) of a docked keyboard over the screen's bottom; 0 when it is
/// hidden, floating or split.
static COVERED: AtomicU32 = AtomicU32::new(0);

thread_local! {
    static OBSERVERS: RefCell<Vec<Retained<objc2::runtime::ProtocolObject<dyn NSObjectProtocol>>>> = const { RefCell::new(Vec::new()) };
    static INSTALLED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// `-insertText:` for winit's view. The software keyboard's Return arrives as the text "\n", which
/// winit passes on as a character and egui ignores: it becomes an Enter key press here instead.
extern "C-unwind" fn insert_text(this: *mut AnyObject, cmd: Sel, text: *mut AnyObject) {
    // SAFETY: UIKit passes an NSString (or nil, which `as_ref` turns into None).
    let is_return = unsafe { (text as *const NSString).as_ref() }.is_some_and(|t| t.to_string() == "\n");
    if is_return {
        RETURNS.fetch_add(1, Ordering::Relaxed);
        if let Some(ctx) = CTX.get() {
            ctx.request_repaint();
        }
    } else if let Some(original) = INSERT_TEXT.get() {
        // SAFETY: the original is `-insertText:`, which has exactly this signature.
        let f: extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject) = unsafe { std::mem::transmute(*original) };
        f(this, cmd, text);
    }
}

/// Return presses since the last call.
pub fn take_returns() -> usize {
    RETURNS.swap(0, Ordering::Relaxed)
}

/// Hardware keyboard events queued since the last frame.
pub fn take_events() -> Vec<egui::Event> {
    match KEY_EVENTS.lock() {
        Ok(mut q) => std::mem::take(&mut *q),
        Err(poisoned) => std::mem::take(&mut *poisoned.into_inner()),
    }
}

/// Currently held hardware keyboard modifiers (`Cmd` sets both `command` and `mac_cmd`).
pub fn held_modifiers() -> egui::Modifiers {
    let flags = HELD_MOD_FLAGS.load(Ordering::Relaxed);
    let shift = (flags & UI_MOD_SHIFT) != 0;
    let ctrl = (flags & UI_MOD_CONTROL) != 0;
    let alt = (flags & UI_MOD_ALTERNATE) != 0;
    let cmd = (flags & UI_MOD_COMMAND) != 0;
    egui::Modifiers { alt, ctrl, shift, mac_cmd: cmd, command: cmd }
}

/// Tell the hardware keyboard handler whether an egui text field currently has focus.
pub fn set_wants_keyboard_input(wants: bool) {
    WANTS_KEYBOARD_INPUT.store(wants, Ordering::Relaxed);
}

/// Read text from iPadOS `UIPasteboard.generalPasteboard`.
pub fn pasteboard_text() -> String {
    let Some(cls) = AnyClass::get(c"UIPasteboard") else { return String::new() };
    unsafe {
        let pb: *mut AnyObject = msg_send![cls, generalPasteboard];
        if pb.is_null() {
            return String::new();
        }
        let s: *mut AnyObject = msg_send![pb, string];
        (s as *const NSString).as_ref().map(|ns| ns.to_string()).unwrap_or_default()
    }
}

/// Write text to iPadOS `UIPasteboard.generalPasteboard`.
pub fn copy_to_pasteboard(text: &str) {
    let Some(cls) = AnyClass::get(c"UIPasteboard") else { return };
    let ns = NSString::from_str(text);
    unsafe {
        let pb: *mut AnyObject = msg_send![cls, generalPasteboard];
        if !pb.is_null() {
            let _: () = msg_send![pb, setString: &*ns];
        }
    }
}

fn flags_from_mods(mods: egui::Modifiers) -> usize {
    let mut flags = 0usize;
    if mods.shift {
        flags |= UI_MOD_SHIFT;
    }
    if mods.ctrl {
        flags |= UI_MOD_CONTROL;
    }
    if mods.alt {
        flags |= UI_MOD_ALTERNATE;
    }
    if mods.mac_cmd || mods.command {
        flags |= UI_MOD_COMMAND;
    }
    flags
}

fn handle_presses(
    this: *mut AnyObject,
    cmd: Sel,
    presses: *mut AnyObject,
    event: *mut AnyObject,
    pressed: bool,
    super_imp: Option<&Imp>,
) {
    let mut forward_to_super = false;
    let mut queued_any = false;
    let editing = WANTS_KEYBOARD_INPUT.load(Ordering::Relaxed);

    if presses.is_null() {
        forward_to_super = true;
    } else {
        let arr: *mut AnyObject = unsafe { msg_send![presses, allObjects] };
        let count: usize = if arr.is_null() { 0 } else { unsafe { msg_send![arr, count] } };
        for i in 0..count {
            let press: *mut AnyObject = unsafe { msg_send![arr, objectAtIndex: i] };
            if press.is_null() {
                forward_to_super = true;
                continue;
            }
            let key: *mut AnyObject = unsafe { msg_send![press, key] };
            if key.is_null() {
                forward_to_super = true;
                continue;
            }
            let usage: isize = unsafe { msg_send![key, keyCode] };
            let flags: usize = unsafe { msg_send![key, modifierFlags] };
            let chars_obj: *mut AnyObject = unsafe { msg_send![key, charactersIgnoringModifiers] };
            let chars = unsafe { (chars_obj as *const NSString).as_ref() }.map(|s| s.to_string());

            let mods = keyboard_hid::modifiers_from_uikit(flags, usage, pressed);
            let new_flags = flags_from_mods(mods);
            let prev_flags = HELD_MOD_FLAGS.swap(new_flags, Ordering::Relaxed);
            if new_flags != prev_flags {
                if let Ok(mut q) = KEY_EVENTS.lock() {
                    q.push(egui::Event::ModifiersChanged(mods));
                    queued_any = true;
                }
            }

            let Some((logical_key, physical_key)) = keyboard_hid::resolve_key(usage, chars.as_deref()) else {
                forward_to_super = true;
                continue;
            };

            if keyboard_hid::should_forward_to_text_input(editing, logical_key, mods, usage) {
                forward_to_super = true;
                continue;
            }

            // Standard Cmd+C / Cmd+X / Cmd+V clipboard chords (matching egui-winit on macOS).
            if mods.command && !mods.ctrl && !mods.alt && !mods.shift && matches!(logical_key, egui::Key::C | egui::Key::X | egui::Key::V) {
                if pressed {
                    let ev = match logical_key {
                        egui::Key::C => egui::Event::Copy,
                        egui::Key::X => egui::Event::Cut,
                        egui::Key::V => egui::Event::Paste(pasteboard_text()),
                        _ => continue,
                    };
                    if let Ok(mut q) = KEY_EVENTS.lock() {
                        q.push(ev);
                        queued_any = true;
                    }
                }
                continue;
            }

            if let Ok(mut q) = KEY_EVENTS.lock() {
                q.push(egui::Event::Key {
                    key: logical_key,
                    physical_key,
                    pressed,
                    repeat: false,
                    modifiers: mods,
                });
                queued_any = true;
            }
        }
    }

    if queued_any {
        if let Some(ctx) = CTX.get() {
            ctx.request_repaint();
        }
    }

    if forward_to_super {
        if let Some(orig) = super_imp {
            let f: extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject, *mut AnyObject) =
                unsafe { std::mem::transmute(*orig) };
            f(this, cmd, presses, event);
        }
    }
}

extern "C-unwind" fn presses_began(this: *mut AnyObject, cmd: Sel, presses: *mut AnyObject, event: *mut AnyObject) {
    handle_presses(this, cmd, presses, event, true, SUPER_PRESSES_BEGAN.get());
}

extern "C-unwind" fn presses_ended(this: *mut AnyObject, cmd: Sel, presses: *mut AnyObject, event: *mut AnyObject) {
    handle_presses(this, cmd, presses, event, false, SUPER_PRESSES_ENDED.get());
}

extern "C-unwind" fn presses_cancelled(this: *mut AnyObject, cmd: Sel, presses: *mut AnyObject, event: *mut AnyObject) {
    if HELD_MOD_FLAGS.swap(0, Ordering::Relaxed) != 0 {
        if let Ok(mut q) = KEY_EVENTS.lock() {
            q.push(egui::Event::ModifiersChanged(egui::Modifiers::NONE));
        }
    }
    handle_presses(this, cmd, presses, event, false, SUPER_PRESSES_CANCELLED.get());
}

extern "C-unwind" fn can_become_first_responder(_this: *mut AnyObject, _cmd: Sel) -> Bool {
    Bool::YES
}

extern "C-unwind" fn keyboard_type(_this: *mut AnyObject, _cmd: Sel) -> isize {
    KEYBOARD_TYPE.load(Ordering::Relaxed)
}

/// The root view controller (`WinitUIViewController`), when there is a window.
fn root_vc(mtm: MainThreadMarker) -> Option<Retained<objc2_ui_kit::UIViewController>> {
    #[allow(deprecated)]
    UIApplication::sharedApplication(mtm).keyWindow()?.rootViewController()
}

/// The root view (winit's view), when there is a window.
fn view(mtm: MainThreadMarker) -> Option<Retained<objc2_ui_kit::UIView>> {
    root_vc(mtm)?.view()
}

fn hook_press_method(
    cls: *const AnyClass,
    superclass: *const AnyClass,
    selector: Sel,
    handler: extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject, *mut AnyObject),
    super_slot: &OnceLock<Imp>,
) {
    unsafe {
        if !superclass.is_null() {
            let super_method = class_getInstanceMethod(superclass, selector);
            if !super_method.is_null() {
                let imp = method_getImplementation(super_method);
                if let Some(imp) = imp {
                    let _ = super_slot.set(imp);
                }
            }
        }
        let new_imp: Imp = std::mem::transmute(handler);
        let added = class_addMethod(cls.cast_mut(), selector, new_imp, c"v@:@@".as_ptr());
        if !added.as_bool() {
            let existing = class_getInstanceMethod(cls, selector);
            if !existing.is_null() {
                if let Some(prev) = method_setImplementation(existing, new_imp) {
                    let _ = super_slot.set(prev);
                }
            }
        }
    }
}

/// Keep `WinitUIViewController` as first responder when no text field (`WinitView`) or modal is
/// active, so hardware keyboard hotkeys keep reaching the app without popping up the software
/// keyboard.
pub fn ensure_responder() {
    if WANTS_KEYBOARD_INPUT.load(Ordering::Relaxed) {
        return;
    }
    let Some(mtm) = MainThreadMarker::new() else { return };
    let Some(vc) = root_vc(mtm) else { return };
    let Some(view) = vc.view() else { return };
    unsafe {
        let presented: *mut AnyObject = msg_send![&*vc, presentedViewController];
        if !presented.is_null() {
            return;
        }
        let view_first: bool = msg_send![&*view, isFirstResponder];
        let vc_first: bool = msg_send![&*vc, isFirstResponder];
        if !view_first && !vc_first {
            let _: bool = msg_send![&*vc, becomeFirstResponder];
        }
    }
}

/// Add the trait method to winit's view class, install hardware keyboard responder hooks on
/// `WinitUIViewController`, and start listening to the keyboard's frame.
/// Safe to call every frame; does the work once.
pub fn install(ctx: &egui::Context) {
    if INSTALLED.with(std::cell::Cell::get) {
        return;
    }
    let Some(mtm) = MainThreadMarker::new() else { return };
    let Some(vc) = root_vc(mtm) else { return };
    let Some(view) = vc.view() else { return };
    INSTALLED.with(|i| i.set(true));
    let _ = CTX.set(ctx.clone());

    let view_class: *const AnyClass = view.class();
    // SAFETY: adds `-keyboardType` (returns an NSInteger: "q@:") to a class that lacks it.
    unsafe {
        let imp: Imp = std::mem::transmute::<extern "C-unwind" fn(*mut AnyObject, Sel) -> isize, Imp>(keyboard_type);
        class_addMethod(view_class.cast_mut(), sel!(keyboardType), imp, c"q@:".as_ptr());
    }
    // SAFETY: replaces `-insertText:` on winit's view class with `insert_text`, keeping the original.
    unsafe {
        let method = class_getInstanceMethod(view_class, sel!(insertText:));
        if !method.is_null() {
            let new: Imp = std::mem::transmute::<extern "C-unwind" fn(*mut AnyObject, Sel, *mut AnyObject), Imp>(insert_text);
            if let Some(original) = method_setImplementation(method, new) {
                let _ = INSERT_TEXT.set(original);
            }
        }
    }

    // Hook hardware keyboard presses on `WinitUIViewController` (sits above `WinitView` and below
    // `WinitUIWindow` in the responder chain, and does NOT conform to `UIKeyInput`, so becoming
    // first responder receives hardware keys without showing the software keyboard).
    let vc_class: *const AnyClass = vc.class();
    let vc_super = unsafe { class_getSuperclass(vc_class) };
    unsafe {
        let can_imp: Imp = std::mem::transmute::<extern "C-unwind" fn(*mut AnyObject, Sel) -> Bool, Imp>(can_become_first_responder);
        let added = class_addMethod(vc_class.cast_mut(), sel!(canBecomeFirstResponder), can_imp, c"B@:".as_ptr());
        if !added.as_bool() {
            let existing = class_getInstanceMethod(vc_class, sel!(canBecomeFirstResponder));
            if !existing.is_null() {
                method_setImplementation(existing, can_imp);
            }
        }
    }
    hook_press_method(vc_class, vc_super, sel!(pressesBegan:withEvent:), presses_began, &SUPER_PRESSES_BEGAN);
    hook_press_method(vc_class, vc_super, sel!(pressesEnded:withEvent:), presses_ended, &SUPER_PRESSES_ENDED);
    hook_press_method(vc_class, vc_super, sel!(pressesCancelled:withEvent:), presses_cancelled, &SUPER_PRESSES_CANCELLED);
    ensure_responder();
    crate::note("keyboard: hardware key hooks installed");

    let center = NSNotificationCenter::defaultCenter();
    for name in ["UIKeyboardWillChangeFrameNotification", "UIKeyboardWillHideNotification"] {
        let block = block2::RcBlock::new(move |note: NonNull<NSNotification>| {
            // SAFETY: the notification outlives the block call.
            let note = unsafe { note.as_ref() };
            let covered = note.userInfo().and_then(|info| {
                // SAFETY: the key is UIKit's constant for the end frame (an NSValue holding a CGRect).
                let value = info.objectForKey(unsafe { UIKeyboardFrameEndUserInfoKey })?;
                let value: &NSValue = value.downcast_ref()?;
                let frame: NSRect = unsafe { msg_send![value, CGRectValue] };
                #[allow(deprecated)]
                let screen = MainThreadMarker::new().map(|m| UIScreen::mainScreen(m).bounds())?;
                // Docked: as wide as the screen and at its bottom. A floating or split keyboard
                // leaves the layout alone.
                let docked = frame.size.width >= screen.size.width * 0.9 && frame.origin.y + frame.size.height >= screen.size.height - 1.0;
                docked.then_some((screen.size.height - frame.origin.y).max(0.0) as f32)
            });
            let hidden = note.name().to_string() == "UIKeyboardWillHideNotification";
            let height = if hidden { 0.0 } else { covered.unwrap_or(0.0) };
            COVERED.store(height.to_bits(), Ordering::Relaxed);
        });
        // SAFETY: the block is valid for the observer's life, which is the app's.
        let observer = unsafe { center.addObserverForName_object_queue_usingBlock(Some(&NSString::from_str(name)), None, None, &block) };
        OBSERVERS.with(|o| o.borrow_mut().push(observer));
    }
}

/// Offer the number layout (or the default) the next time the keyboard shows, and now if it is up.
pub fn set_numeric(numeric: bool) {
    let want = if numeric { NUMBERS_AND_PUNCTUATION } else { DEFAULT };
    if KEYBOARD_TYPE.swap(want, Ordering::Relaxed) == want {
        return;
    }
    if let Some(view) = MainThreadMarker::new().and_then(view) {
        view.reloadInputViews();
    }
}

/// Points of the screen's bottom the keyboard covers.
pub fn covered() -> f32 {
    f32::from_bits(COVERED.load(Ordering::Relaxed))
}
