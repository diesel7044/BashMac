//! The window of BashMac.app and its entry in Login Items, through the system
//! frameworks directly: no other libraries.
use crate::app::{is_on, start, Item, LABEL};
use objc::*;
use crate::santa::{self, State};
use std::sync::atomic::{AtomicPtr, AtomicUsize, Ordering::Relaxed};

mod objc {
    use std::ffi::{c_char, c_void, CStr, CString};
    pub type Id = *mut c_void;
    pub const NIL: Id = std::ptr::null_mut();
    #[repr(C)]
    #[derive(Clone, Copy)]
    pub struct Rect(pub f64, pub f64, pub f64, pub f64);
    #[link(name = "objc")]
    extern "C" {
        fn objc_getClass(name: *const c_char) -> Id;
        fn sel_registerName(name: *const c_char) -> Id;
        pub fn objc_msgSend();
        fn objc_autoreleasePoolPush() -> Id;
        fn objc_allocateClassPair(parent: Id, name: *const c_char, extra: usize) -> Id;
        fn objc_registerClassPair(class: Id);
        fn class_addMethod(class: Id, sel: Id, f: *const c_void, types: *const c_char) -> bool;
    }
    #[link(name = "AppKit", kind = "framework")]
    extern "C" {}
    #[link(name = "ServiceManagement", kind = "framework")]
    extern "C" {}
    pub fn pool() {
        unsafe { objc_autoreleasePoolPush() };
    }
    fn c(s: &str) -> CString {
        CString::new(s.replace('\0', "")).unwrap()
    }
    pub fn class(n: &str) -> Id {
        unsafe { objc_getClass(c(n).as_ptr()) }
    }
    pub fn sel(n: &str) -> Id {
        unsafe { sel_registerName(c(n).as_ptr()) }
    }
    /// A message with the given argument types; the result is read as one word.
    macro_rules! msg {
        ($to:expr, $name:expr $(, $arg:expr => $t:ty)*) => {{
            #[allow(unused_unsafe)]
            let f: extern "C" fn(Id, Id $(, $t)*) -> Id =
                unsafe { std::mem::transmute(objc_msgSend as *const ()) };
            f($to, sel($name) $(, $arg)*)
        }};
    }
    pub(super) use msg;
    pub fn text(s: &str) -> Id {
        let s = c(s);
        msg!(class("NSString"), "stringWithUTF8String:", s.as_ptr() => *const c_char)
    }
    pub fn string(s: Id) -> String {
        let p = msg!(s, "UTF8String") as *const c_char;
        if p.is_null() {
            return String::new();
        }
        unsafe { CStr::from_ptr(p) }.to_string_lossy().into_owned()
    }
    /// One object of a new class with these methods.
    pub fn object(name: &str, methods: &[(&str, extern "C" fn(Id, Id, Id) -> Id)]) -> Id {
        unsafe {
            let k = objc_allocateClassPair(class("NSObject"), c(name).as_ptr(), 0);
            for (n, f) in methods {
                class_addMethod(k, sel(n), *f as *const c_void, c("@@:@").as_ptr());
            }
            objc_registerClassPair(k);
            msg!(msg!(k, "alloc"), "init")
        }
    }
}

pub mod login_item {
    use super::*;
    fn service() -> Id {
        let plist = text(&format!("{LABEL}.plist"));
        msg!(class("SMAppService"), "agentServiceWithPlistName:", plist => Id)
    }
    pub fn state() -> Item {
        match msg!(service(), "status") as isize {
            1 => Item::On,
            2 => Item::SwitchedOff,
            _ => Item::New,
        }
    }
    pub fn add() -> Result<(), String> {
        change("registerAndReturnError:")
    }
    pub fn remove() -> Result<(), String> {
        change("unregisterAndReturnError:")
    }
    fn change(what: &str) -> Result<(), String> {
        let mut e: Id = NIL;
        // BOOL: only the lowest byte of the result counts.
        if msg!(service(), what, &mut e => *mut Id) as usize & 0xff != 0 {
            Ok(())
        } else {
            Err(string(msg!(e, "localizedDescription")))
        }
    }
    pub fn open_settings() {
        msg!(class("SMAppService"), "openSystemSettingsLoginItems");
    }
}

static STATUS: AtomicPtr<std::ffi::c_void> = AtomicPtr::new(NIL);
static DETAIL: AtomicPtr<std::ffi::c_void> = AtomicPtr::new(NIL);
static ACTION: AtomicPtr<std::ffi::c_void> = AtomicPtr::new(NIL);
static SANTA: AtomicPtr<std::ffi::c_void> = AtomicPtr::new(NIL);
/// The newest answer of the thread that asks Santa, and the one shown last.
static SANTA_NOW: AtomicUsize = AtomicUsize::new(UNKNOWN);
static SANTA_SHOWN: AtomicUsize = AtomicUsize::new(UNKNOWN);
const UNKNOWN: usize = 99;

const EXTENSIONS: &str = "x-apple.systempreferences:com.apple.ExtensionsPreferences?extensionPointIdentifier=com.apple.system_extension.endpoint_security.extension-point";
const DISK_ACCESS: &str =
    "x-apple.systempreferences:com.apple.settings.PrivacySecurity.extension?Privacy_AllFiles";

fn santa_text(s: State) -> &'static str {
    match s {
        State::Missing => "Santa is not installed. To add it, run the BashMac installer again.",
        State::Extension => "Step 1 of 2: allow Santa. It refuses the commands that lock iCloud for all other programs too. In the list that opens, turn on Santa under Endpoint Security Extensions.",
        State::DiskAccess => "Step 2 of 2: Full Disk Access for Santa. Turn on Santa in the list that opens. It can be called com.northpolesec.santa.daemon.",
        State::NoRules => "Santa is starting.",
        State::On => "\u{2713} Santa protects iCloud from all other programs too.",
    }
}
fn santa_page(s: State) -> Option<(&'static str, &'static str)> {
    match s {
        State::Extension => Some(("Allow Santa", EXTENSIONS)),
        State::DiskAccess => Some(("Open Full Disk Access", DISK_ACCESS)),
        _ => None,
    }
}
fn open_page(url: &str) {
    let _ = std::process::Command::new("/usr/bin/open").arg(url).status();
}

const ON_TEXT: &str = "Commands from Terminal, SSH and agents are checked. Wrong ones are translated or refused, also those that lock iCloud.\n\nSwitch it off in Login Items at any time. To remove BashMac, move it from Applications to the Trash.";
const OFF_TEXT: &str =
    "Commands run without checks, as on any Mac.\n\nTurn on BashMac in the list that opens; this window notices it by itself.";

fn set(label: Id, s: &str) {
    msg!(label, "setStringValue:", text(s) => Id);
}
/// Show the state as it is now. Runs every second while the window is open.
fn refresh() {
    let lab = std::env::var_os("BASHMAC_LAB_PICTURE").is_some();
    let on = is_on() && (lab || login_item::state() == Item::On);
    let status = STATUS.load(Relaxed);
    set(status, if on { "\u{25CF} On" } else { "\u{25CB} Off" });
    let color = if on { "systemGreenColor" } else { "secondaryLabelColor" };
    msg!(status, "setTextColor:", msg!(class("NSColor"), color) => Id);
    set(DETAIL.load(Relaxed), if on { ON_TEXT } else { OFF_TEXT });
    let now = SANTA_NOW.load(Relaxed);
    let before = SANTA_SHOWN.swap(now, Relaxed);
    let santa = State::from(now);
    set(SANTA.load(Relaxed), if on && now != UNKNOWN { santa_text(santa) } else { "" });
    // The person did a step: show the next one at once, without another click.
    if on && before != now && !lab {
        if before == State::Extension as usize && santa == State::DiskAccess {
            open_page(DISK_ACCESS);
        }
        if before != UNKNOWN && santa == State::On {
            msg!(msg!(class("NSApplication"), "sharedApplication"),
                "activateIgnoringOtherApps:", true => bool);
        }
    }
    let step = santa_page(santa).filter(|_| on);
    let title = step.map_or(if on { "Open Login Items" } else { "Turn On" }, |s| s.0);
    msg!(ACTION.load(Relaxed), "setTitle:", text(title) => Id);
}
extern "C" fn tick(_: Id, _: Id, _: Id) -> Id {
    refresh();
    NIL
}
extern "C" fn act(_: Id, _: Id, _: Id) -> Id {
    let step = santa_page(State::from(SANTA_NOW.load(Relaxed)));
    match (login_item::state(), step) {
        (Item::New, _) => turn_on(),
        (Item::On, Some((_, page))) if is_on() => open_page(page),
        _ => login_item::open_settings(),
    }
    refresh();
    NIL
}
extern "C" fn yes(_: Id, _: Id, _: Id) -> Id {
    1 as Id
}
fn turn_on() {
    if let Err(e) = start() {
        let alert = msg!(msg!(class("NSAlert"), "alloc"), "init");
        msg!(alert, "setMessageText:", text("BashMac did not start") => Id);
        let body = format!("{e}\n\nThe Mac works as usual, without checks.");
        msg!(alert, "setInformativeText:", text(&body) => Id);
        msg!(alert, "runModal");
    }
}

fn place(content: Id, view: Id, frame: Rect) -> Id {
    msg!(view, "setFrame:", frame => Rect);
    msg!(content, "addSubview:", view => Id);
    view
}
fn label(content: Id, s: &str, size: f64, bold: bool, frame: Rect) -> Id {
    let l = msg!(class("NSTextField"), "wrappingLabelWithString:", text(s) => Id);
    let font = if bold { "boldSystemFontOfSize:" } else { "systemFontOfSize:" };
    msg!(l, "setFont:", msg!(class("NSFont"), font, size => f64) => Id);
    msg!(l, "setAlignment:", 1 => isize); // centered
    msg!(l, "setSelectable:", false => bool);
    place(content, l, frame)
}
fn button(content: Id, s: &str, target: Id, action: &str, frame: Rect) -> Id {
    let b = msg!(class("NSButton"), "buttonWithTitle:target:action:",
        text(s) => Id, target => Id, sel(action) => Id);
    place(content, b, frame)
}
pub fn show() -> i32 {
    pool();
    let app = msg!(class("NSApplication"), "sharedApplication");
    msg!(app, "setActivationPolicy:", 0 => isize);
    // Lab only: a picture of the window, with nothing registered or shown.
    let picture = std::env::var("BASHMAC_LAB_PICTURE").ok();
    // First opening, or an app that was put back from the Trash.
    let state = login_item::state();
    if picture.is_none() && (state == Item::New || (state == Item::On && !is_on())) {
        turn_on();
    }
    let me = object(
        "BashMacWindow",
        &[
            ("tick:", tick),
            ("act:", act),
            ("applicationShouldTerminateAfterLastWindowClosed:", yes),
        ],
    );
    msg!(app, "setDelegate:", me => Id);

    let (w, h) = (440.0, 440.0);
    // titled, closable, content under the title bar; buffered
    let win = msg!(msg!(class("NSWindow"), "alloc"), "initWithContentRect:styleMask:backing:defer:",
        Rect(0.0, 0.0, w, h) => Rect, 1 | 2 | 1 << 15 => usize, 2 => usize, false => bool);
    msg!(win, "setTitle:", text("BashMac") => Id);
    msg!(win, "setTitleVisibility:", 1 => isize);
    msg!(win, "setTitlebarAppearsTransparent:", true => bool);
    msg!(win, "setMovableByWindowBackground:", true => bool);
    msg!(win, "setReleasedWhenClosed:", false => bool);
    let content = msg!(win, "contentView");
    let icon = msg!(class("NSImageView"), "imageViewWithImage:", msg!(app, "applicationIconImage") => Id);
    place(content, icon, Rect(w / 2.0 - 52.0, h - 136.0, 104.0, 104.0));
    label(content, "BashMac", 26.0, true, Rect(20.0, h - 178.0, w - 40.0, 34.0));
    let status = label(content, "", 15.0, true, Rect(20.0, h - 204.0, w - 40.0, 22.0));
    let detail = label(content, "", 13.0, false, Rect(40.0, h - 310.0, w - 80.0, 96.0));
    msg!(detail, "setTextColor:", msg!(class("NSColor"), "secondaryLabelColor") => Id);
    let santa = label(content, "", 13.0, false, Rect(40.0, 62.0, w - 80.0, 64.0));
    SANTA.store(santa, Relaxed);
    if let Ok(n) = std::env::var("BASHMAC_LAB_SANTA") {
        SANTA_NOW.store(n.parse().unwrap_or(UNKNOWN), Relaxed);
    } else {
        std::thread::spawn(|| loop {
            SANTA_NOW.store(santa::state() as usize, Relaxed);
            std::thread::sleep(std::time::Duration::from_secs(2));
        });
    }
    let action = button(content, "Turn On", me, "act:", Rect(w / 2.0 - 160.0, 20.0, 155.0, 32.0));
    let done = button(content, "Done", app, "terminate:", Rect(w / 2.0 + 5.0, 20.0, 155.0, 32.0));
    msg!(done, "setKeyEquivalent:", text("\r") => Id);
    STATUS.store(status, Relaxed);
    DETAIL.store(detail, Relaxed);
    ACTION.store(action, Relaxed);
    refresh();

    if let Some(file) = picture {
        let all = Rect(0.0, 0.0, w, h);
        let rep = msg!(content, "bitmapImageRepForCachingDisplayInRect:", all => Rect);
        msg!(content, "cacheDisplayInRect:toBitmapImageRep:", all => Rect, rep => Id);
        let none = msg!(class("NSDictionary"), "dictionary");
        let png = msg!(rep, "representationUsingType:properties:", 4 => usize, none => Id);
        msg!(png, "writeToFile:atomically:", text(&file) => Id, true => bool);
        return 0;
    }

    // Command-Q
    let menu = msg!(msg!(class("NSMenu"), "alloc"), "init");
    let holder = msg!(msg!(class("NSMenuItem"), "alloc"), "init");
    let sub = msg!(msg!(class("NSMenu"), "alloc"), "init");
    msg!(sub, "addItemWithTitle:action:keyEquivalent:",
        text("Quit BashMac Window") => Id, sel("terminate:") => Id, text("q") => Id);
    msg!(holder, "setSubmenu:", sub => Id);
    msg!(menu, "addItem:", holder => Id);
    msg!(app, "setMainMenu:", menu => Id);

    msg!(class("NSTimer"), "scheduledTimerWithTimeInterval:target:selector:userInfo:repeats:",
        1.0 => f64, me => Id, sel("tick:") => Id, NIL => Id, true => bool);
    msg!(win, "center");
    msg!(win, "makeKeyAndOrderFront:", NIL => Id);
    msg!(app, "activateIgnoringOtherApps:", true => bool);
    msg!(app, "run");
    0
}
