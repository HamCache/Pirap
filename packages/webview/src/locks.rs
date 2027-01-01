use std::collections::BTreeSet;

use objc2::rc::Retained;
use objc2::runtime::Sel;
use objc2::{ClassType, msg_send, sel};
use objc2_foundation::{NSArray, NSObject, NSString};
use objc2_web_kit::WKPreferences;
use pirap_application::ports::PageHost;
use serde_json::json;

use crate::WhyClosed;

const FEATURES_THAT_CONNECT: [&str; 2] = ["LinkPreconnect", "PeerConnectionEnabled"];

pub(crate) const REMOVE_PEER_CONNECTIONS: &str = "\
for (const name of ['RTCPeerConnection', 'webkitRTCPeerConnection']) {
  Object.defineProperty(window, name, { value: undefined, writable: false, configurable: false });
}";

pub(crate) const BLOCKED: &str = "blocked";

pub(crate) const TELL_WHAT_WAS_BLOCKED: &str = "\
document.addEventListener('securitypolicyviolation', (event) => {
  if (event.isTrusted) webkit.messageHandlers.blocked.postMessage(event.blockedURI.slice(0, 2048));
});";

pub(crate) fn rules(allowed: &BTreeSet<PageHost>) -> String {
    let block = json!({"trigger": {"url-filter": ".*"}, "action": {"type": "block"}});
    let open = allowed.iter().map(|host| {
        let filter = format!("^{}/", in_a_pattern(host.origin()));
        json!({"trigger": {"url-filter": filter}, "action": {"type": "ignore-previous-rules"}})
    });
    let rules: Vec<_> = std::iter::once(block).chain(open).collect();
    serde_json::Value::from(rules).to_string()
}

fn in_a_pattern(origin: &str) -> String {
    let mut pattern = String::new();
    for letter in origin.chars() {
        if matches!(letter, '.' | '[' | ']') {
            pattern.push('\\');
        }
        pattern.push(letter);
    }
    pattern
}

pub(crate) fn turn_off_what_connects(preferences: &WKPreferences) -> Result<(), WhyClosed> {
    FEATURES_THAT_CONNECT
        .into_iter()
        .try_for_each(|name| turn_off(preferences, name))
}

fn turn_off(preferences: &WKPreferences, name: &'static str) -> Result<(), WhyClosed> {
    let missing = WhyClosed::NoSwitch(name);
    let class = WKPreferences::class();
    let has = |selector: Sel| class.responds_to(selector);
    let is_known = class.metaclass().responds_to(sel!(_features))
        && has(sel!(_setEnabled:forFeature:))
        && has(sel!(_isEnabledForFeature:));
    if !is_known {
        return Err(missing);
    }
    // SAFETY: the class answers this selector, and WebKit returns an array of feature objects.
    let features: Retained<NSArray<NSObject>> = unsafe { msg_send![class, _features] };
    let feature = features.iter().find(|feature| key_of(feature) == name);
    let Some(feature) = feature else {
        return Err(missing);
    };
    // SAFETY: the preferences answer both selectors, and the feature came from this WebKit.
    let is_still_on: bool = unsafe {
        let () = msg_send![preferences, _setEnabled: false, forFeature: &*feature];
        msg_send![preferences, _isEnabledForFeature: &*feature]
    };
    if is_still_on { Err(missing) } else { Ok(()) }
}

fn key_of(feature: &NSObject) -> String {
    let answers = feature.class().responds_to(sel!(key));
    if !answers {
        return String::new();
    }
    // SAFETY: the feature answers this selector, and its key is a string.
    let key: Retained<NSString> = unsafe { msg_send![feature, key] };
    key.to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_rule_opens_one_origin_and_nothing_that_looks_like_it() {
        let hosts = ["https://cdn.test", "http://127.0.0.1:8080", "http://[::1]"];
        let allowed = hosts.iter().map(|url| PageHost::of(url).expect("a host"));
        assert_eq!(
            rules(&allowed.collect()),
            json!([
                {"trigger": {"url-filter": ".*"}, "action": {"type": "block"}},
                {"trigger": {"url-filter": "^http://127\\.0\\.0\\.1:8080/"},
                 "action": {"type": "ignore-previous-rules"}},
                {"trigger": {"url-filter": "^http://\\[::1\\]/"},
                 "action": {"type": "ignore-previous-rules"}},
                {"trigger": {"url-filter": "^https://cdn\\.test/"},
                 "action": {"type": "ignore-previous-rules"}},
            ])
            .to_string()
        );
    }
}
