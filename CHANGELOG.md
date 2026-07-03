# Changelog

All notable changes to this project will be documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.0.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Breaking Changes

- Command params now travel through the pipeline in their serialized form:
  `chromiumoxide_types::MethodCall::params`, `Request::params` (and the
  `Request::new`/`Request::with_session` constructors), `cmd::CommandMessage::params`,
  `cmd::CommandChain`/`NextCommand`, `handler::network::NetworkEvent::SendCdpRequest`
  and `Connection::submit_command` use `Box<serde_json::value::RawValue>`
  instead of `serde_json::Value`
- `chromiumoxide_types::Response::result` is now `Option<Box<RawValue>>`
  instead of `Option<serde_json::Value>`; use the new
  `Command::response_from_raw` (or `serde_json::from_str(raw.get())`) to
  deserialize it
- `MethodCall`, `Request` and `Response` no longer implement `PartialEq`/`Eq`
  (`RawValue` has no equality)
- Removed the `element::AttributeValueFuture` type alias;
  `element::AttributeStream` no longer borrows the `Element` between polls

### Added

- Add `BrowserConfigBuilder::navigation_lifecycle` to configure which lifecycle
  event (`load`, `DOMContentLoaded`, `networkIdle`, `networkAlmostIdle`)
  navigations wait for; defaults to `load` (the previous behavior)
- Add `Command::response_from_raw` (default implementation) to deserialize a
  response directly from its raw json payload
- Add `Element::insert_text` (and `PageInner::insert_text`) which inserts a
  whole string with a single `Input.insertText` command, like a paste. Much
  faster than `type_str` (which dispatches two key events per character), but
  per-key JavaScript handlers will not fire
- Add `EventListeners::has_listeners` to check whether a method has active
  subscriptions
- Add `examples/bench-throughput.rs` to measure command-pipeline throughput

### Changed

- Derive `Clone` for `Element`, `ScreenshotParams` and `ScreenshotParamsBuilder`
- `CommandFuture` and `Page::wait_for_navigation` now respect the configured
  `request_timeout` instead of a hardcoded 30s
- Timed out commands are now evicted within a second of the deadline instead
  of up to one whole `request_timeout` interval later
- `Element::new` and `Element::attributes` no longer describe the node's
  subtree to depth 100 when only the node itself is needed
- The `NetworkManager` no longer queues `NetworkEvent::Request` events that
  were never consumed
- `Evaluation::from(String)` reuses the owned string instead of reallocating
- Incoming websocket messages are parsed in a single pass: `Message<T>` uses a
  hand-written streaming deserializer instead of `#[serde(untagged)]`, which
  buffered every message into an intermediate tree and parsed it twice. Large
  payloads (screenshots, response bodies) also save two full copies of the
  base64 data
- Outgoing commands are serialized once, straight to the wire format, instead
  of first into a `serde_json::Value` tree that was thrown away on flush
- The handler polls targets in place instead of moving each `Target` out of
  and back into its map on every poll; an idle handler no longer runs the full
  eviction and listener-housekeeping scans on its periodic wakeups
- `Element::new` issues `DOM.describeNode` and `DOM.resolveNode` concurrently,
  halving the latency of every element resolution (including `find_elements`
  batches)
- `Page::find_element`/`find_elements` cache the document root node id
  (invalidated on navigation, with a refresh-and-retry fallback) instead of
  calling `DOM.getDocument` on every lookup; `Page::find_xpath`/`find_xpaths`
  no longer fetch a document they discard and no longer wait for
  `DOM.discardSearchResults` before returning results
- `Element::screenshot` fetches the bounding box and layout metrics
  concurrently; `Page::enable_stealth_mode` registers its five init scripts
  concurrently instead of sequentially
- `keys::get_key_definition` uses a cached hash map instead of scanning the
  244-entry keyboard layout per keystroke
- The `NetworkManager` no longer clones the entire `EventRequestWillBeSent`
  (headers, post data) when request interception is enabled; it stores only
  the fields needed to register the request later
- `Network.responseReceived` events are moved into the `NetworkManager` by
  value when no event listener is subscribed, instead of cloning the full
  `Response` payload for every request
- The `Connection` feeds every queued command the websocket sink will accept
  and flushes them as one batch, instead of serializing and flushing one
  message per poll cycle

### Fixed

- `Page::wait_for_navigation` no longer hangs forever when the page never
  fires its expected lifecycle event; it returns `CdpError::Timeout`
- `Page::find_xpath` returns `CdpError::NotFound` instead of panicking when
  nothing matches the selector
- `EventStream` no longer stalls permanently when it receives an event it
  cannot downcast
- `Page.frameStoppedLoading` is now forwarded to the `FrameManager`, so frames
  that stop loading without a `load` lifecycle event are marked as loaded
- The handler no longer panics when a `Target.createTarget` response arrives
  for an unknown target; the error is returned to the caller instead
- `TargetConfig::default` used a request timeout of 30,000 seconds instead of
  30,000 milliseconds
- `Element::screenshot` added the scroll offset to the clip region twice,
  capturing the wrong area on scrolled pages
- `Element::iter_attributes` treated attribute values as attribute names,
  yielding garbage pairs and issuing a CDP round-trip for every entry; it now
  yields correct `(name, value)` pairs from the data already fetched, with no
  extra round-trips
- `chromiumoxide_fetcher` failed to compile when both the `zip0` and `zip8`
  features were enabled (e.g. with `--all-features`); `zip8` now takes
  precedence

## [0.9.1] 2026-02-25

### Fixed

- Invalid import when using zip0

## [0.9.0] 2026-02-20

### Breaking Changes

- Removed async-std support

### Changed

- Updated edition to 2024
- Bump fetcher chromium to `r1585606`
- Bump CDP to `r1566079`
- Use a struct `Arg` for arguments to combine flags automatically
- Browser process no longer inherits stdout
- Update `reqwest` to v0.13
- Update `thiserror` to v2
- Update `heck` to v0.5
- Add support for `zip` v8 and make it default

### Added

- Add `add_init_script` to `Page` for scripts before navigation
- Add `click_with` to `Page` and `Element` for custom click behavior

## [0.8.0] 2025-11-28

### Breaking Changes

Due to the support of new browsers in the fetcher, we changed the API.
The changes are mainly related to how you can request a specific version of the browser.
Previously you could only request a chromium revision, now we support chrome versions, channel and milestone.

```rust
BrowserFetcherOptions::builder()
  .with_kind(BrowserKind::Chrome)
  .with_version(BrowserVersion::Channel(Channel::Beta))
  .build()
```

We also change the output format of the `fetch`. It is now called a `BrowserFetcherInstallation`
and contains a `BuildInfo`. We garantee that at least the version or revision will be present
in that struct, but not always both.

```rust
let installation = chromiumoxide_fetcher::BrowserFetcher::new(options).fetch().await?;
println!("Executable path: {}", installation.executable_path.display());
```

Finally, we switched the async runtime tokio by default. We will remove for support for async-std in the next release.
If you want to part of the discussion on other runtime support, see [#273](https://github.com/mattsse/chromiumoxide/issues/273).

### Changed

- Bumped MSRV to 1.85 to support edition 2024
- Update `async-tungstenite` to 0.32.0
- Update `which` to 8.0.0
- Replace `winreg` by `windows-registry`
- Updated PDL to r1519099 (Chromium 142.0.7431.0)
- Updated fetcher to r1520176 (Chromium 142.0.7435.0)
- Fetch now supports `Chrome for testing` and `Chrome Headless Shell`
- Now uses tokio by default

### Added

- Add option to disable automation detection
- Expose the `cmd` module for access to `CommandChain`

### Fixed

- Fixed typo in feature `_fetcher-rustls-tokio`
- More resilient message parsing, it should now not crash on unknown events coming from the browser
- Extensions should only be disabled when no extensions are provided

[Unreleased]: https://github.com/mattsse/chromiumoxide/compare/v0.7.0...HEAD
