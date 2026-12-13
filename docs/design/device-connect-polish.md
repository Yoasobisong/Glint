# Compact glyphs and Bluetooth connection notice

Glint remains a Rust rewrite of `D:\PRJ\BrimDeck`. This pass uses the original
`Native/BluetoothBatteries.cs`, `DeviceNotice.cs`, `MainWindow.DeviceNotice.cs`
and `BrimDeck.Core/Devices.cs` as behavioral references. Prior unrelated changes
and the running preview instance are retained.

## Changes

- CPU/GPU/memory compact dials grow from 16 to 20 DIP; their inner letters grow
  from 7 to 8.5 DIP. Device dials grow from 16 to 20 DIP and device glyphs from
  9 to 12 DIP. Shared measurement/drawing widths and 8/6 DIP device gaps remain
  consistent, including numeric and no-number rows.
- Paired Classic and LE Bluetooth association-endpoint watchers publish names,
  MAC identities and connection state directly. Vendor HID++ battery polling no
  longer gates that publication. The main loop consumes Bluetooth revisions
  without the one-second refresh or panel-animation gate.
- A connected device appears before a charge exists. `DeviceBattery.percent`
  uses its existing out-of-range unknown convention (255); compact, expanded
  and settings surfaces display an em dash or connected status, never `255%`.
- Windows' cached Bluetooth node charge is read separately after connection,
  again approximately two seconds later and every five seconds. No pairing,
  discovery inquiry, radio switching or GATT writing is added.
- Classic and LE endpoints merge by MAC. Disconnects clear their cached charge;
  a late cache result cannot resurrect a disconnected/reconnected device.
  Periodic paired-endpoint cache reads cover watcher-missed sleep/resume events.
- Initial enumeration is a baseline, not a connection announcement.
- The 3.4-second notice follows the original spring icon, delayed name slide,
  trailing ring and 0.9-second fill/count-up choreography. A late charge starts
  its own sweep without restarting the notice or shifting its trailing width.
  A subtle LocalSend-like fluid wash is clipped to the actual notch body. No
  download arrow, separate transfer bubble or permanent glow is used.
- Notice width is temporary, including fixed-width rows; saved width stays
  unchanged and the ordinary compact row returns afterwards. Music's visual
  wave and compact marquee are suppressed while the notice owns the row.
- Hidden/expanded/line/side-edge rows, disabled devices and disabled notices
  suppress announcements. LocalSend has priority. Observing arrivals while
  suppressed prevents delayed replay. Reduced-motion mode remains static and
  expires on the same timer.

## Verification

- Workspace: 544 tests passed, zero failed; 13 native/manual tests ignored.
- Additional read-only live watcher probe passed. The already connected
  WH-CH720N was listed after approximately 40 ms, before charge retrieval.
  This measures initial native enumeration, not a user disconnect/reconnect.
- 200 synthetic Direct2D/Direct3D visual frames cover both themes, capsule and
  notch notices, unknown/late charge, long names, low charge, no figures,
  expanded unknown charge, reduced motion, indicator and side-edge layouts.
- Release build passed; `git diff --check` passed.
- The user's running preview was not stopped. No live radio toggle or actual
  disconnect/reconnect was performed. User testing is still needed for the
  physical reconnect latency and animation feel.

## Main implementation files

- `crates/glint-platform/src/controls/bluetooth.rs`
- `crates/glint-platform/src/controls.rs`
- `crates/glint-core/src/models.rs`
- `crates/glint-ui/src/device_notice.rs`
- `crates/glint-ui/src/compact_devices.rs`
- `crates/glint-ui/src/compact_monitor.rs`
- `crates/glint-app/src/runtime.rs`
- `crates/glint-ui/examples/device_connect_audit.rs`

Apache-2.0 attribution remains in `THIRD_PARTY_NOTICES.md` and
`LICENSES/BrimDeck-Apache-2.0.txt`.
