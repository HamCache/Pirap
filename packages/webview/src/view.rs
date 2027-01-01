use std::ptr::NonNull;

use block2::{DynBlock, RcBlock};
use gpui_kit::{App, NativeView, Window};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send};
use objc2_app_kit::{NSEvent, NSMenu, NSUserInterfaceItemIdentification as _};
use objc2_foundation::{
    NSArray, NSError, NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString, NSURL,
};
use objc2_web_kit::{
    WKContentRuleList, WKContentRuleListStore, WKContentWorld, WKNavigation, WKNavigationAction,
    WKNavigationActionPolicy, WKNavigationDelegate, WKScriptMessage, WKScriptMessageHandler,
    WKUserContentController, WKUserScript, WKUserScriptInjectionTime, WKWebView,
    WKWebViewConfiguration, WKWebsiteDataStore,
};
use pirap_application::ports::PageHost;

use crate::locks::{
    BLOCKED, REMOVE_PEER_CONNECTIONS, TELL_WHAT_WAS_BLOCKED, rules, turn_off_what_connects,
};
use crate::{LockedPage, PageEvent, WhyClosed};

const WORLD: &str = "pirap";
const RULES: &str = "page";
const MOST_BLOCKED_TOLD: usize = 200;
const LONGEST_ADDRESS: usize = 2048;
const MENU_ITEMS_THAT_STAY: [&str; 1] = ["WKMenuItemIdentifierCopy"];
const FIRST_SIZE: NSSize = NSSize::new(640., 480.);

type Tell = Box<dyn Fn(PageEvent)>;

pub(crate) struct GuardState {
    tell: Tell,
    told: std::cell::Cell<usize>,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and Guard does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = GuardState]
    pub(crate) struct Guard;

    // SAFETY: NSObjectProtocol has no safety requirements.
    unsafe impl NSObjectProtocol for Guard {}

    // SAFETY: the method has the signature that WKScriptMessageHandler declares.
    unsafe impl WKScriptMessageHandler for Guard {
        #[unsafe(method(userContentController:didReceiveScriptMessage:))]
        fn did_receive(&self, _: &WKUserContentController, message: &WKScriptMessage) {
            // SAFETY: WebKit calls this on the main thread with a live message.
            let body = unsafe { message.body() };
            if let Ok(address) = body.downcast::<NSString>() {
                self.was_blocked(&address);
            }
        }
    }

    // SAFETY: the methods have the signatures that WKNavigationDelegate declares.
    unsafe impl WKNavigationDelegate for Guard {
        #[unsafe(method(webView:decidePolicyForNavigationAction:decisionHandler:))]
        fn decide_policy(
            &self,
            _: &WKWebView,
            action: &WKNavigationAction,
            decide: &DynBlock<dyn Fn(WKNavigationActionPolicy)>,
        ) {
            // SAFETY: WebKit calls this on the main thread with a live action.
            let url = unsafe { action.request() }.URL();
            let address = url.and_then(|url| url.absoluteString());
            let is_the_page_itself = address.is_some_and(|url| url.to_string() == "about:blank");
            decide.call((if is_the_page_itself {
                WKNavigationActionPolicy::Allow
            } else {
                WKNavigationActionPolicy::Cancel
            },));
        }

        #[unsafe(method(webView:didFinishNavigation:))]
        fn did_finish(&self, _: &WKWebView, _: Option<&WKNavigation>) {
            (self.ivars().tell)(PageEvent::Drawn);
        }

        #[unsafe(method(webViewWebContentProcessDidTerminate:))]
        fn process_did_end(&self, _: &WKWebView) {
            (self.ivars().tell)(PageEvent::Closed(WhyClosed::ProcessEnded));
        }
    }
);

impl Guard {
    fn new(main_thread: MainThreadMarker, tell: Tell) -> Retained<Self> {
        let told = std::cell::Cell::new(0);
        let this = Self::alloc(main_thread).set_ivars(GuardState { tell, told });
        // SAFETY: NSObject's init takes no arguments and returns the initialized object.
        unsafe { msg_send![super(this), init] }
    }

    fn was_blocked(&self, address: &NSString) {
        let told = self.ivars().told.get();
        if told == MOST_BLOCKED_TOLD || address.length() > LONGEST_ADDRESS {
            return;
        }
        if let Ok(host) = PageHost::of(&address.to_string()) {
            self.ivars().told.set(told + 1);
            (self.ivars().tell)(PageEvent::Blocked(host));
        }
    }
}

define_class!(
    // SAFETY: WKWebView may be subclassed, and LockedWebView does not implement Drop.
    #[unsafe(super(WKWebView))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Retained<Guard>]
    pub(crate) struct LockedWebView;

    impl LockedWebView {
        #[unsafe(method(willOpenMenu:withEvent:))]
        fn will_open_menu(&self, menu: &NSMenu, _: Option<&NSEvent>) {
            keep_what_stays_inside(menu);
        }

        #[unsafe(method(registerForDraggedTypes:))]
        fn register_for_dragged_types(&self, _: &NSArray<NSString>) {}
    }
);

fn keep_what_stays_inside(menu: &NSMenu) {
    for item in menu.itemArray() {
        let name = item.identifier().map(|name| name.to_string());
        if !name.is_some_and(|name| MENU_ITEMS_THAT_STAY.contains(&name.as_str())) {
            menu.removeItem(&item);
        }
    }
}

pub struct PageView {
    pub(crate) web: Retained<LockedWebView>,
}

impl PageView {
    pub fn open(page: LockedPage, tell: impl Fn(PageEvent) + 'static) -> Result<Self, WhyClosed> {
        let main_thread = MainThreadMarker::new().ok_or(WhyClosed::NoPlace)?;
        // SAFETY: the call runs on the main thread.
        let configuration = unsafe { WKWebViewConfiguration::new(main_thread) };
        // SAFETY: the configuration is live, and the call runs on the main thread.
        let preferences = unsafe { configuration.preferences() };
        turn_off_what_connects(&preferences)?;
        let guard = Guard::new(main_thread, Box::new(tell));
        // SAFETY: all of these run on the main thread, on objects created here.
        unsafe {
            configuration
                .setWebsiteDataStore(&WKWebsiteDataStore::nonPersistentDataStore(main_thread));
            watch(&configuration.userContentController(), &guard, main_thread);
        }
        let web = Self::locked_view(&configuration, guard, main_thread);
        load_behind_the_rules(&web, page, main_thread)?;
        Ok(Self { web })
    }

    fn locked_view(
        configuration: &WKWebViewConfiguration,
        guard: Retained<Guard>,
        main_thread: MainThreadMarker,
    ) -> Retained<LockedWebView> {
        let frame = NSRect::new(NSPoint::new(0., 0.), FIRST_SIZE);
        let this = LockedWebView::alloc(main_thread).set_ivars(guard);
        // SAFETY: this is the designated initializer of WKWebView, with arguments of its types.
        let web: Retained<LockedWebView> =
            unsafe { msg_send![super(this), initWithFrame: frame, configuration: configuration] };
        // SAFETY: both run on the main thread, and the view keeps its delegate in its ivars.
        unsafe {
            web.setAllowsLinkPreview(false);
            web.setNavigationDelegate(Some(ProtocolObject::from_ref(&**web.ivars())));
        }
        web
    }

    pub fn in_window(&self, window: &mut Window, cx: &mut App) -> Result<NativeView, WhyClosed> {
        // SAFETY: `web` is a live NSView that no other view hierarchy holds.
        let view = unsafe { NativeView::new(NonNull::from(&*self.web).cast(), window, cx) };
        view.map_err(|_| WhyClosed::NoPlace)
    }
}

/// # Safety
///
/// The caller is on the main thread, and the controller belongs to no other view.
unsafe fn watch(
    controller: &WKUserContentController,
    guard: &Retained<Guard>,
    main_thread: MainThreadMarker,
) {
    // SAFETY: the caller is on the main thread, and every object here is live.
    unsafe {
        let ours = WKContentWorld::worldWithName(&NSString::from_str(WORLD), main_thread);
        let pages = WKContentWorld::pageWorld(main_thread);
        controller.addScriptMessageHandler_contentWorld_name(
            ProtocolObject::from_ref(&**guard),
            &ours,
            &NSString::from_str(BLOCKED),
        );
        for (script, world) in [
            (REMOVE_PEER_CONNECTIONS, &pages),
            (TELL_WHAT_WAS_BLOCKED, &ours),
        ] {
            let script = WKUserScript::initWithSource_injectionTime_forMainFrameOnly_inContentWorld(
                WKUserScript::alloc(main_thread),
                &NSString::from_str(script),
                WKUserScriptInjectionTime::AtDocumentStart,
                false,
                world,
            );
            controller.addUserScript(&script);
        }
    }
}

fn load_behind_the_rules(
    web: &Retained<LockedWebView>,
    page: LockedPage,
    main_thread: MainThreadMarker,
) -> Result<(), WhyClosed> {
    std::fs::create_dir_all(&page.rules_folder).map_err(|_| WhyClosed::NoRules)?;
    let folder = NSString::from_str(&page.rules_folder.to_string_lossy());
    let folder = NSURL::fileURLWithPath(&folder);
    // SAFETY: the folder exists, and the call runs on the main thread.
    let store = unsafe { WKContentRuleListStore::storeWithURL(Some(&folder), main_thread) };
    let store = store.ok_or(WhyClosed::NoRules)?;
    let waiting = web.clone();
    let document = page.document;
    let ready = RcBlock::new(move |rules: *mut WKContentRuleList, _: *mut NSError| {
        // SAFETY: WebKit passes either null or a live rule list.
        let Some(rules) = (unsafe { rules.as_ref() }) else {
            (waiting.ivars().ivars().tell)(PageEvent::Closed(WhyClosed::NoRules));
            return;
        };
        // SAFETY: WebKit calls the block on the main thread, where the view lives, and a
        // missing base URL gives the page no origin.
        unsafe {
            let controller = waiting.configuration().userContentController();
            controller.addContentRuleList(rules);
            waiting.loadHTMLString_baseURL(&NSString::from_str(&document), None);
        }
    });
    // SAFETY: every argument is present, and the block only touches objects of the main thread.
    unsafe {
        store.compileContentRuleListForIdentifier_encodedContentRuleList_completionHandler(
            Some(&NSString::from_str(RULES)),
            Some(&NSString::from_str(&rules(&page.allowed))),
            Some(&ready),
        );
    }
    Ok(())
}
