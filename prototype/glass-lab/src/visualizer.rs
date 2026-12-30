use std::cell::RefCell;
use std::ptr::NonNull;
use std::rc::Rc;

use anyhow::{Context as _, Result, ensure};
use block2::RcBlock;
use gpui_kit::{App, NativeView, Window};
use objc2::rc::Retained;
use objc2::runtime::ProtocolObject;
use objc2::{
    ClassType, DefinedClass, MainThreadMarker, MainThreadOnly, define_class, msg_send, sel,
};
use objc2_foundation::{
    NSArray, NSError, NSObject, NSObjectProtocol, NSPoint, NSRect, NSSize, NSString, NSURL,
};
use objc2_web_kit::{
    WKContentRuleList, WKContentRuleListStore, WKNavigationAction, WKNavigationActionPolicy,
    WKNavigationDelegate, WKPreferences, WKScriptMessage, WKScriptMessageHandler,
    WKUserContentController, WKUserScript, WKUserScriptInjectionTime, WKWebView,
    WKWebViewConfiguration, WKWebsiteDataStore,
};

const BLOCK_EVERY_LOAD: &str = r#"[{"trigger":{"url-filter":".*"},"action":{"type":"block"}}]"#;

const CONTENT_POLICY: &str = "<meta http-equiv=\"Content-Security-Policy\" content=\"default-src 'none'; \
     script-src 'unsafe-inline'; style-src 'unsafe-inline'; img-src data:; font-src data:; \
     form-action 'none'; base-uri 'none'\">";

const REMOVE_PEER_CONNECTIONS: &str =
    "for (const name of ['RTCPeerConnection', 'webkitRTCPeerConnection']) {
  Object.defineProperty(window, name, { value: undefined, writable: false, configurable: false });
}";

const FEATURES_THAT_CONNECT: [&str; 2] = ["LinkPreconnect", "PeerConnectionEnabled"];
const MESSAGE_LIMIT: usize = 200;
const MESSAGE_LENGTH_LIMIT: usize = 4_096;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Isolation {
    Sealed,
    Open,
}

pub type Messages = Rc<RefCell<Vec<String>>>;

struct GuardState {
    isolation: Isolation,
    messages: Messages,
}

define_class!(
    // SAFETY: NSObject has no subclassing requirements, and Guard does not implement Drop.
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = GuardState]
    struct Guard;

    // SAFETY: NSObjectProtocol has no safety requirements.
    unsafe impl NSObjectProtocol for Guard {}

    // SAFETY: the method has the signature that WKScriptMessageHandler declares.
    unsafe impl WKScriptMessageHandler for Guard {
        #[unsafe(method(userContentController:didReceiveScriptMessage:))]
        fn did_receive(&self, _: &WKUserContentController, message: &WKScriptMessage) {
            // SAFETY: WebKit calls this on the main thread with a live message.
            let body = unsafe { message.body() };
            let mut messages = self.ivars().messages.borrow_mut();
            if let Ok(text) = body.downcast::<NSString>()
                && text.length() <= MESSAGE_LENGTH_LIMIT
                && messages.len() < MESSAGE_LIMIT
            {
                messages.push(text.to_string());
            }
        }
    }

    // SAFETY: the method has the signature that WKNavigationDelegate declares.
    unsafe impl WKNavigationDelegate for Guard {
        #[unsafe(method(webView:decidePolicyForNavigationAction:decisionHandler:))]
        fn decide_policy(
            &self,
            _: &WKWebView,
            action: &WKNavigationAction,
            decide: &block2::DynBlock<dyn Fn(WKNavigationActionPolicy)>,
        ) {
            // SAFETY: WebKit calls this on the main thread with a live action.
            let url = unsafe { action.request() }
                .URL()
                .and_then(|url| url.absoluteString())
                .map(|url| url.to_string())
                .unwrap_or_default();
            let allowed = match self.ivars().isolation {
                Isolation::Sealed => url == "about:blank",
                Isolation::Open => true,
            };
            decide.call((if allowed {
                WKNavigationActionPolicy::Allow
            } else {
                WKNavigationActionPolicy::Cancel
            },));
        }
    }
);

impl Guard {
    fn new(main_thread: MainThreadMarker, state: GuardState) -> Retained<Self> {
        let this = Self::alloc(main_thread).set_ivars(state);
        // SAFETY: NSObject's init takes no arguments and returns the initialized object.
        unsafe { msg_send![super(this), init] }
    }
}

pub struct Visualizer {
    pub view: NativeView,
    pub messages: Messages,
    web: Retained<WKWebView>,
    _guard: Retained<Guard>,
}

impl Visualizer {
    pub fn new(
        html: &str,
        isolation: Isolation,
        window: &mut Window,
        cx: &mut App,
    ) -> Result<Self> {
        let main_thread = MainThreadMarker::new().context("WebKit needs the main thread")?;
        let messages = Messages::default();
        let guard = Guard::new(
            main_thread,
            GuardState {
                isolation,
                messages: messages.clone(),
            },
        );
        // SAFETY: the call runs on the main thread.
        let configuration = unsafe { WKWebViewConfiguration::new(main_thread) };
        if isolation == Isolation::Sealed {
            // SAFETY: the configuration is live, and the call runs on the main thread.
            let preferences = unsafe { configuration.preferences() };
            turn_off_connecting_features(&preferences)?;
        }
        // SAFETY: all of these run on the main thread, on objects created here.
        let (web, controller) = unsafe {
            configuration
                .setWebsiteDataStore(&WKWebsiteDataStore::nonPersistentDataStore(main_thread));
            let controller = configuration.userContentController();
            controller.addScriptMessageHandler_name(
                ProtocolObject::from_ref(&*guard),
                &NSString::from_str("report"),
            );
            let web = WKWebView::initWithFrame_configuration(
                WKWebView::alloc(main_thread),
                NSRect::new(NSPoint::new(0., 0.), NSSize::new(400., 300.)),
                &configuration,
            );
            web.setAllowsLinkPreview(isolation == Isolation::Open);
            web.setNavigationDelegate(Some(ProtocolObject::from_ref(&*guard)));
            (web, controller)
        };
        // SAFETY: `web` is a live NSView that no other view hierarchy holds.
        let view = unsafe { NativeView::new(NonNull::from(&*web).cast(), window, cx) }?;
        match isolation {
            Isolation::Open => load_as_file(&web, html)?,
            Isolation::Sealed => {
                let html = format!("<!doctype html>{CONTENT_POLICY}{html}");
                load_sealed(&web, &controller, html, messages.clone(), main_thread)?;
            }
        }
        Ok(Self {
            view,
            messages,
            web,
            _guard: guard,
        })
    }

    pub fn frame_in_window(&self) -> Option<NSRect> {
        self.web.window()?;
        Some(self.web.convertRect_toView(self.web.bounds(), None))
    }
}

fn turn_off_connecting_features(preferences: &WKPreferences) -> Result<()> {
    let class = WKPreferences::class();
    // SAFETY: every NSObject class and instance answers respondsToSelector:.
    let (lists, switches, reads): (bool, bool, bool) = unsafe {
        (
            msg_send![class, respondsToSelector: sel!(_features)],
            msg_send![preferences, respondsToSelector: sel!(_setEnabled:forFeature:)],
            msg_send![preferences, respondsToSelector: sel!(_isEnabledForFeature:)],
        )
    };
    ensure!(
        lists && switches && reads,
        "this WebKit cannot turn features off, so the page stays closed"
    );
    // SAFETY: the class answers this selector, and WebKit returns an array of feature objects.
    let features: Retained<NSArray<NSObject>> = unsafe { msg_send![class, _features] };
    for wanted in FEATURES_THAT_CONNECT {
        let feature = features
            .iter()
            .find(|feature| {
                // SAFETY: every WebKit feature object has a string key.
                let key: Retained<NSString> = unsafe { msg_send![&**feature, key] };
                key.to_string() == wanted
            })
            .with_context(|| format!("this WebKit has no {wanted}, so the page stays closed"))?;
        // SAFETY: the preferences answer both selectors, and the feature came from this WebKit.
        let still_on: bool = unsafe {
            let () = msg_send![preferences, _setEnabled: false, forFeature: &*feature];
            msg_send![preferences, _isEnabledForFeature: &*feature]
        };
        ensure!(
            !still_on,
            "WebKit kept {wanted} on, so the page stays closed"
        );
    }
    Ok(())
}

fn load(web: &WKWebView, html: &str) {
    // SAFETY: the call runs on the main thread, and a missing base URL gives the page no origin.
    unsafe { web.loadHTMLString_baseURL(&NSString::from_str(html), None) };
}

fn load_as_file(web: &WKWebView, html: &str) -> Result<()> {
    let folder = std::env::temp_dir();
    let page = folder.join("pirap-glass-lab-open.html");
    std::fs::write(&page, html)?;
    let url = |path: &std::path::Path| {
        NSURL::fileURLWithPath(&NSString::from_str(&path.to_string_lossy()))
    };
    // SAFETY: both URLs are file URLs, and the call runs on the main thread.
    unsafe { web.loadFileURL_allowingReadAccessToURL(&url(&page), &url(&folder)) };
    Ok(())
}

fn load_sealed(
    web: &Retained<WKWebView>,
    controller: &WKUserContentController,
    html: String,
    messages: Messages,
    main_thread: MainThreadMarker,
) -> Result<()> {
    // SAFETY: all of these run on the main thread, on live objects.
    unsafe {
        let script = WKUserScript::initWithSource_injectionTime_forMainFrameOnly(
            WKUserScript::alloc(main_thread),
            &NSString::from_str(REMOVE_PEER_CONNECTIONS),
            WKUserScriptInjectionTime::AtDocumentStart,
            false,
        );
        controller.addUserScript(&script);
    }
    let folder = std::env::temp_dir().join("pirap-glass-lab-rules");
    std::fs::create_dir_all(&folder)?;
    let folder = NSURL::fileURLWithPath(&NSString::from_str(&folder.to_string_lossy()));
    // SAFETY: the folder exists, and the call runs on the main thread.
    let store = unsafe { WKContentRuleListStore::storeWithURL(Some(&folder), main_thread) }
        .context("WebKit has no content rule store")?;
    let web = web.clone();
    let ready = RcBlock::new(move |rules: *mut WKContentRuleList, _: *mut NSError| {
        // SAFETY: WebKit passes either null or a live rule list.
        let Some(rules) = (unsafe { rules.as_ref() }) else {
            messages
                .borrow_mut()
                .push("blocked: no rule list".to_owned());
            return;
        };
        // SAFETY: WebKit calls the block on the main thread, where `web` lives.
        unsafe {
            web.configuration()
                .userContentController()
                .addContentRuleList(rules);
        }
        load(&web, &html);
    });
    // SAFETY: every argument is present, and the block only touches main-thread objects.
    unsafe {
        store.compileContentRuleListForIdentifier_encodedContentRuleList_completionHandler(
            Some(&NSString::from_str("block-every-load")),
            Some(&NSString::from_str(BLOCK_EVERY_LOAD)),
            Some(&ready),
        );
    }
    Ok(())
}

pub const SAMPLE: &str = "<style>
  :root { color-scheme: light dark; font: 13px -apple-system; }
  body { margin: 16px; color: light-dark(#1b2430, #eaf1fb); background: light-dark(#f3f6f8, #05080e); }
  table { border-collapse: collapse; width: 100%; }
  td, th { text-align: left; padding: 7px 10px; border-bottom: 1px solid light-dark(#d3dae2, #1a2535); }
  th { color: light-dark(#526072, #93a4bb); font-weight: 600; }
</style>
<h3>คำสั่งซื้อ 1042</h3>
<table>
  <tr><th>SKU</th><th>จำนวน</th><th>ราคา</th></tr>
  <tr><td>SEED-1KG</td><td>2</td><td>590.00</td></tr>
</table>
<p id=\"made\"></p>
<script>document.getElementById('made').textContent = 'สร้างจาก pm.visualizer เวลา ' + new Date().toLocaleTimeString();</script>";
