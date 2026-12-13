# Third-party notices

This file documents reused material. It does not change the licensing of the existing Glint project or assign a new license to the project as a whole.

## BrimDeck

Source: https://github.com/MoFeng2223/BrimDeck

License: Apache License 2.0. The complete license is included in `LICENSES/BrimDeck-Apache-2.0.txt`.

Glint adapts BrimDeck's settings ranges and defaults, grouped settings structure, collapsed and expanded layout conventions, clock layouts, theme documents, color contrast rules, and display/profile behavior. The system monitor additionally adapts its redesign layout, compact readings, CPU topology, GPU selection/source rules, hardware sampling, power-source classification, traffic periods, and process-list behavior. The compact device strip also ports the original ControlGlyphs/DeviceGlyphs vector paths, battery ring and charging badge geometry, figure spacing and color conventions; NetEase synced lyric lookup adapts the original LyricsService matching and full-version requests. The platform implementation is ported to Rust/Win32 and Direct2D/Direct3D rather than running the original C#/WPF code. Modified or ported components are identified in their source comments and the basic-settings and monitor parity documents.

The compact reference polish additionally ports BrimDeck's measured ClockFace digit advances and letter spacing, MonitorDraw's network arrows, DotMotion startup choreography, and AudioWavePaint's bottom bloom/ribbon/crest/rim layers. These implementations are translated and modified for Glint's Rust renderer and per-device caches. The Agent four-state organic fluid fields and LocalSend progress-driven liquid conduction additionally adapt docs/design/brimdeck-liquid-glass-v6.html; only their motion/field formulas are reused, without its glass material, backdrop or simulated state logic.

The Bluetooth connection monitor additionally adapts BluetoothBatteries' paired Classic/LE association-endpoint watchers, category/appearance mapping and cached charge follow-ups. The connection notice adapts DeviceNotice and MainWindow.DeviceNotice arrival eligibility, spring/slide/fill timing, stable trailing width and transient geometry; its fluid wash and enlarged compact dials are Glint modifications. These are translated to Rust rather than executing the original C#/WPF implementation.

## ftop

Source: https://github.com/Nongfsq/ftop

The system monitor structure and palette conventions are based on BrimDeck's adaptation of ftop. The original MIT notice is retained in `LICENSES/ftop-MIT.txt`.

## PresentMon

Source: https://github.com/GameTechDev/PresentMon

License: MIT; Copyright (C) 2017-2024 Intel Corporation. The complete notice is included in `LICENSES/PresentMon-MIT.txt`.

The optional Windows ETW frame-rate reader adapts Present event interpretation through BrimDeck's frame-rate implementation. Glint does not bundle or run a PresentMon executable. Authorization remains a separate, explicitly confirmed Windows operation; it is not performed by the preview build or tests.

## Bundled clock fonts

Bebas Neue, Fredoka, Instrument Serif, Orbitron and Unbounded are bundled unchanged from BrimDeck. They are licensed under the SIL Open Font License 1.1. All copyright notices and license text are included in `LICENSES/Clock-fonts-OFL.txt` and in `crates/glint-platform/assets/fonts/NOTICE.txt`.

## Rust dependencies

The preview package also includes the license files of its Rust dependencies in `LICENSES/Rust/`. Their package versions and declared licenses are listed in `LICENSES/Rust/dependencies.json`. Windows system APIs and fonts not bundled with Glint remain components of the user's Windows installation.

## Codex Pacer

Source: https://github.com/RyanZhangNTU/codex-pacer
Revision: 0d9ecfafb9e4f2fe6fcbf3ace9babf8d334f0d26

The Agent workbench adapts BrimDeck's Pacer-derived lifecycle reducers, bounded read-only log reader, Claude interactive registry evidence, parent/child task projection, per-ending inbox, adaptive task layout and ending dock hold. The implementation is translated and modified for Rust/Win32 and Direct2D. The complete upstream notice and MIT license are included in `LICENSES/Codex-Pacer-MIT.txt`.
