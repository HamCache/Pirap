# Showing a page that Pirap did not write

What held is our own `WKWebView`, laid over the content of a Wails window in the same process (`visualizer.Open`). A second Wails window did not hold: Wails always adds its message handler and the `wails://` scheme, and no option removes them. Run `./probe.sh isolation` to repeat this. Measured on macOS 27.3.1, arm64, with Wails v3.2.0.

The view keeps nothing on disk, has no message handler, cancels every navigation after its own page, opens no windows, blocks every load with a content rule list, and puts a content policy in front of the HTML. It also turns off two WebKit features. With `LinkPreconnect` on, a scripted click still connected and looked up names. With `PeerConnectionEnabled` on, WebRTC sent a packet. Without the rule list, `dns-prefetch` looked up a name. The probe still passed without the content policy, and without the navigation guard, so those two are second layers.

| Channel | No guard | Second Wails window | Guarded |
| --- | --- | --- | --- |
| fetch | request | - | - |
| fetch-no-cors | request | - | - |
| xhr | request | - | - |
| image | request | - | - |
| script | request | - | - |
| stylesheet | request | - | - |
| font | request | - | - |
| iframe | request | - | - |
| media | request | - | - |
| form | request | - | - |
| window-open | request | - | - |
| location | request | - | - |
| location-top | request | not reached | - |
| meta-refresh | request | - | - |
| link-click | request | - | - |
| link-click-top | request | not reached | - |
| link-click-blank | request | connection | - |
| link-click-https | connection | connection | - |
| link-click-host | DNS query | DNS query | - |
| link-ping | request | - | - |
| link-prefetch | request | - | - |
| link-preconnect | connection | connection | - |
| link-dns-prefetch | DNS query | DNS query | - |
| websocket | request | - | - |
| webrtc | UDP packet | UDP packet | - |
| webtransport | UDP packet | - | - |
| beacon | request | - | - |
| eventsource | request | - | - |
| worker-fetch | request | - | - |
| service-worker | request | - | - |
| file-fetch | file read | - | - |
| file-xhr | file read | - | - |
| file-script | file read | - | - |
| file-iframe | file read | - | - |
| go-runtime | Go call | - | - |
| go-event | event | - | - |
| go-fetch | Go call | - | - |
| go-image | Go call | - | - |
| go-location-top | Go call | Go call | - |
| bridge-webkit | message | message | - |
| bridge-invoke | message | - | - |
| go-fetch-srcdoc | Go call | - | - |
| bridge-srcdoc | message | message | - |
| go-fetch-nested | Go call | - | - |
| bridge-nested | message | message | - |

The table shows what reached the probe's servers, the file or Go. "Not reached" means that the page had already left through `go-location-top`. Speculation rules are not in the table: WebKit's source allows them only to an HTTPS address of the page's own origin, and this page has no origin.

## Private API and macOS versions

The two switches need `+[WKPreferences _features]`, `-_setEnabled:forFeature:` and `-_isEnabledForFeature:`. WebKit's header lists the first from macOS 13.3, so 13.0 to 13.2 get an error and no page. The view also refuses to open when a feature is missing or stays on. Only 27.3.1 was run. The public `WKWebsiteDataStore.proxyConfigurations` (macOS 14) may replace `LinkPreconnect` by sending everything to a dead proxy. Nobody has tried it.

## Windows and Linux, from the documentation only

- WebView2 has `IsWebMessageEnabled`, `AreHostObjectsAllowed`, `NavigationStarting`, `FrameNavigationStarting` and `AddWebResourceRequestedFilter`. I found no supported switch for early connections or WebRTC. Microsoft says not to ship browser flags, and its proxy flag covers only HTTP and HTTPS.
- WebKitGTK has `default-content-security-policy` and `enable-webrtc` (2.38), an ephemeral `NetworkSession` with proxy settings (2.40), content filters (2.24), `decide-policy`, and a public `webkit_settings_set_feature_enabled` (2.42). Check that its list has `LinkPreconnect`.

## What phase 2 has to build

- Move, resize and hide the view with the React layout. It is a native view, so it covers every menu and dialog of the page below it.
- Give `pm.getData` its data inside the HTML, and recover when the web process dies. Templates that load a library from a CDN will not work, so decide whether Pirap ships common ones.
- Build the Windows and Linux views, and run this probe on all three systems and on an old macOS.
