use std::cell::RefCell;
use std::path::Path;
use std::process::Command;
use std::rc::Rc;
use std::time::{Duration, Instant};

use block2::RcBlock;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::{MainThreadMarker, MainThreadOnly};
use objc2_app_kit::{
    NSApplication, NSApplicationActivationPolicy, NSBackingStoreType, NSMenu, NSMenuItem,
    NSUserInterfaceItemIdentification as _, NSView, NSWindow, NSWindowStyleMask,
};
use objc2_foundation::{
    NSDate, NSDefaultRunLoopMode, NSError, NSPoint, NSRect, NSRunLoop, NSSize, NSString, NSURL,
};
use objc2_web_kit::{WKWebView, WKWebViewConfiguration};

use crate::PageView;

const TURN: f64 = 0.01;
const ANSWER_LIMIT: Duration = Duration::from_secs(10);

pub fn stay_unseen() {
    let app = NSApplication::sharedApplication(main_thread());
    app.setActivationPolicy(NSApplicationActivationPolicy::Prohibited);
}

fn main_thread() -> MainThreadMarker {
    MainThreadMarker::new().expect("WebKit needs the main thread")
}

pub fn run_until(limit: Duration, is_done: impl Fn() -> bool) -> bool {
    let started = Instant::now();
    while !is_done() {
        if started.elapsed() > limit {
            return false;
        }
        let soon = NSDate::dateWithTimeIntervalSinceNow(TURN);
        // SAFETY: the mode is a constant of Foundation.
        NSRunLoop::currentRunLoop().runMode_beforeDate(unsafe { NSDefaultRunLoopMode }, &soon);
    }
    true
}

fn ask(web: &WKWebView, script: &str) -> Option<String> {
    let answer: Rc<RefCell<Option<Option<String>>>> = Rc::default();
    let given = answer.clone();
    let block = RcBlock::new(move |value: *mut AnyObject, _: *mut NSError| {
        // SAFETY: WebKit passes either null or a live object.
        let text = unsafe { Retained::retain(value) };
        let text = text.and_then(|value| value.downcast::<NSString>().ok());
        *given.borrow_mut() = Some(text.map(|text| text.to_string()));
    });
    // SAFETY: the call runs on the main thread, and the block only touches its own values.
    unsafe {
        web.evaluateJavaScript_completionHandler(&NSString::from_str(script), Some(&block));
    }
    run_until(ANSWER_LIMIT, || answer.borrow().is_some());
    answer.take().flatten()
}

pub struct UnshownWindow(
    #[expect(dead_code, reason = "keeps the window alive")] Retained<NSWindow>,
);

impl UnshownWindow {
    fn around(view: &NSView) -> Self {
        // SAFETY: the call runs on the main thread, and the window is never closed.
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(main_thread()),
                view.frame(),
                NSWindowStyleMask::Borderless,
                NSBackingStoreType::Buffered,
                true,
            )
        };
        window.setContentView(Some(view));
        Self(window)
    }
}

impl PageView {
    pub fn in_an_unshown_window(&self) -> UnshownWindow {
        UnshownWindow::around(&self.web)
    }

    pub fn ask(&self, script: &str) -> Option<String> {
        ask(&self.web, script)
    }

    pub fn end_its_process(&self) -> bool {
        // SAFETY: WKWebView has this private getter, which takes nothing and returns a pid_t.
        let process: i32 = unsafe { objc2::msg_send![&*self.web, _webProcessIdentifier] };
        let is_running = process > 1;
        is_running
            && Command::new("/bin/kill")
                .args(["-KILL", &process.to_string()])
                .status()
                .is_ok_and(|status| status.success())
    }

    pub fn items_left_in_its_menu(&self, identifiers: &[&str]) -> Vec<String> {
        let menu = NSMenu::new(main_thread());
        for identifier in identifiers {
            let item = NSMenuItem::new(main_thread());
            item.setIdentifier(Some(&NSString::from_str(identifier)));
            menu.addItem(&item);
        }
        // SAFETY: the view takes a missing event, and it does not read one.
        let () = unsafe {
            objc2::msg_send![&*self.web, willOpenMenu: &*menu, withEvent: std::ptr::null::<AnyObject>()]
        };
        let left = menu.itemArray().into_iter();
        left.filter_map(|item| item.identifier().map(|name| name.to_string()))
            .collect()
    }
}

pub struct OpenPage {
    web: Retained<WKWebView>,
    _window: UnshownWindow,
}

impl OpenPage {
    pub fn without_locks(page: &Path, folder: &Path) -> Self {
        let frame = NSRect::new(NSPoint::new(0., 0.), NSSize::new(640., 480.));
        let url =
            |path: &Path| NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()));
        // SAFETY: both calls run on the main thread, with arguments of their types.
        let web = unsafe {
            WKWebView::initWithFrame_configuration(
                WKWebView::alloc(main_thread()),
                frame,
                &WKWebViewConfiguration::new(main_thread()),
            )
        };
        let window = UnshownWindow::around(&web);
        // SAFETY: the call runs on the main thread, and both URLs are file URLs.
        unsafe { web.loadFileURL_allowingReadAccessToURL(&url(page), &url(folder)) };
        Self {
            web,
            _window: window,
        }
    }

    pub fn ask(&self, script: &str) -> Option<String> {
        ask(&self.web, script)
    }
}
