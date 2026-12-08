# Study: graphical (non-TUI) view mode in Rust

**English** | [Español](modo-grafico.md)

This document is a study of a possible evolution of Sentinux: a graphical mode that draws the interface pixel by pixel, while keeping the current TUI. **It is not implemented**; there is no code or branch that does it. It gathers the analysis of options, the hardware constraints and a phased plan to decide whether it is worth moving forward, and what should be verified before starting.

> **Confidence.** The CPU and RAM figures for the options, and the state of the libraries mentioned, are **estimates** made without building or measuring each alternative. They must be confirmed with the Phase 0 prototype.

## Question

Can there be a graphical mode that renders fully and performs well on weak hardware, keeping the TUI as the default mode? Use cases: large numbers readable from a distance (a "wall" view with several nodes), smoothed charts and a screensaver with a giant clock, on a server's physical screen.

## Reference hardware

The study starts from two classes of old machines, typical of a home kiosk:

| | Machine type A | Machine type B |
|---|---|---|
| CPU | low-power x86, 2 cores | Old Atom, 2 cores with HT |
| RAM | about 3 GB | about 3 GB |
| GPU / driver | old integrated GPU, `radeon` driver | old integrated GPU, `i915` driver |
| Modes | 1366x768, 1280x720 | 1366x768, 1024x768 |
| Mesa / GL | **No Mesa DRI installed**: no GL | Recent Mesa; the GPU generation limits it to GL 2.1 at most (estimated); no GLES3 or Vulkan |
| DRM atomic | Probably partial (to confirm with `modetest`) | **No** (players with DRM or GPU output fail) |
| Sentinux today | TUI ~10-12 MB RSS + agent ~6-7 MB | same |

**Conclusion:** the realistic common minimum is **to render on the CPU into a pixel buffer**. The GPU does not count.

## Options evaluated

| Option | Viable on A / B | CPU at 1 Hz (estimated, machine B) | RSS (estimated) | musl cross-compilation | Dependencies | Verdict |
|---|---|---|---|---|---|---|
| **A. tiny-skia + legacy DRM dumb buffers** (`drm`, `tiny-skia`, `fontdue`) | Yes / Yes | 2-6 % | 25-45 MB | Excellent (pure Rust) | only `/dev/dri` and an embedded font | **Recommended** |
| B. SDL2 with KMSDRM (rust-sdl2) | SDL2 missing on A / works on B | 3-8 % | 40-70 MB | Poor (dynamic libSDL2) | libsdl2, libdrm, libgbm | Plan B for a quick prototype |
| C. Slint with linuxkms and software rendering | To verify (does it require atomic?) | 3-8 % | 40-60 MB | Hard | libinput, xkbcommon, libseat | Alternative if a declarative UI is wanted |
| D. iced (tiny-skia) | No mature KMS backend | — | — | — | — | Discarded |
| E. egui | Needs GL or wgpu | — | — | — | — | Discarded |
| F. wgpu, femtovg, Bevy, Makepad, libcosmic | Require GL 3+, Vulkan or Wayland | — | — | — | — | Discarded |
| G. Web (HTML served by the agent) with a browser in kiosk mode | Heavy on the Atom (150-600 MB) | 15-35 % | 150-600 MB | trivial | browser and compositor | Useful only as a **remote view** (phone or PC), not for the panel |
| H. embedded-graphics, linuxfb, raqote | Yes, but inferior to A | — | — | — | — | Discarded |

## Recommendation

**Option A**: a dedicated frontend on `tiny-skia`, drawing into DRM dumb buffers with legacy modesetting, behind a feature (`--features gui`) and with the font embedded.

- It works on both machine types **without GL, without atomic and without dynamic libraries**; it is the same path the kernel's text consoles already use.
- It cross-compiles with musl just like today and gives full control of the design (large numbers, smoothed charts, antialiasing).
- At 1 Hz, double buffering with `SetCrtc` or with legacy page-flip costs very little.

## Proposed architecture

- A `Frontend` trait with `TuiFrontend` (the current one) and `GuiFrontend`. It would be chosen with `ui.frontend: tui|gui` or with `--mode gui`. The TUI would remain the default mode.
- **Reused as is**: collectors, `models/*`, the `App` state, alerts, the assistant feed, weather, i18n, themes (mapped to RGB) and the keyboard (evdev, or TTY in raw mode).
- **The only serious refactor**: a *view-model* layer of pure functions (`dashboard_vm(&App) -> DashboardVm`) consumed by both frontends. It is best to start with a single view.
- Rendering: a `Scene` of primitives (rectangle, text, polyline, area) on a tiny-skia `Pixmap`, copied to the dumb buffer, repainting only the regions that changed.
- Coexistence with the text console and with view addons (for example the gallery, which plays with mpv): the graphical mode would take the TTY's DRM master in place of the terminal emulator. To launch a player it would release it (`drmDropMaster`), use `openvt` and, on return, take it back and repaint everything.
- First views: the **wall view** (several nodes with large numbers and smooth sparklines), and the screensaver with a giant clock and the assistant feed in large type.

## Phased plan (estimated)

| Phase | Content | Effort | Success criterion |
|---|---|---|---|
| 0 · Prototype | Separate binary: a legacy dumb buffer that paints a clock and a chart and returns cleanly to the TTY. Parallel test with SDL2 or Slint if in doubt | 2-4 days | Stable image at 1366x768 on both machine types; less than 3 % CPU at 1 Hz; startup in under 2 s |
| 1 · MVP | `Frontend` trait and view-model, wall view, themes, alerts, screensaver, keyboard, return from the player | 2-3 weeks | Less than 5 % CPU on machine B; less than 60 MB RSS; binary less than 3 MB larger; no tearing; 7 days without failures |
| 2 · Parity | Processes, Docker, nodes, configuration, feed, gallery | 4-6 weeks | All views; PNG snapshots in tests; CI with x86_64 and aarch64 musl cross-compilation |

## Risks and open questions

- **Main risk**: DRM master and VT switching (virtual terminal switch, DPMS, return from the player on old GPUs). Mitigated by Phase 0.
- CPU rendering on an Atom: glyphs must be precached and only regions repainted.
- Text: `fontdue` does no *shaping*. If non-Latin scripts are needed, it would be necessary to move to `cosmic-text`, which uses more RAM.
- Maintaining two frontends: shared view-model and snapshot tests.
- Questions to decide:
  - What is the long-term target resolution? Always 1366x768?
  - Is a mouse or touchscreen needed?
  - Is a declarative UI (Slint) worth the extra dependencies? (Today the project rule is not to add dependencies without an explicit decision; see [docs/decisiones.en.md](../decisiones.en.md).)
  - Is a web view for the phone also of interest (option G)?
- To verify before starting: the current versions of tiny-skia, drm-rs and Slint with linuxkms (does it require atomic?), `modetest` on machine type A and `eglinfo` on type B.
- If an option with GL were chosen (not the case for the recommended one), Mesa DRI would have to be installed on the machines that do not have it today.
