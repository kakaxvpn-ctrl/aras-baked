# Aras — baked liquid-glass UI

An experiment: instead of running a glass shader on the phone, **render the whole UI offline** with
[liquid-rust](https://crates.io/crates/liquid-rust) and play it back.

| Piece | What it does |
|---|---|
| `baker/` | Rust. Renders the app headlessly (wgpu software GPU) into JPEG frame sequences + `manifest.json`. |
| `android/` | Kotlin, no AndroidX. One `View` that plays the frames: touch → frame index. |
| `.github/workflows/build.yaml` | Builds debug + release APKs on GitHub Actions. |
| `AGENT.md` | Step-by-step instructions for a coding agent to publish and build. |

## How the player decides what to show
- **At rest:** one frame (`off`, `on`, `tools`, `settings`).
- **Servers tab:** the list scroll is *scrubbed*: frame = scroll offset / 3 pt (104 frames).
- **Connect / cancel / disconnect, menu open/close:** short sequences played by time.
- **Swipe left/right or tap a tab:** slide between two baked frames.
- **Timer and speeds:** drawn live on top of the frames (they change every second).
- **Hit layer:** rectangles in `manifest.json` (design points, 402 x 874) map taps to actions.

## Known limits (this is a test, so they are the point)
- Only dark theme and English are baked. Each extra theme/language multiplies the frames.
- State that changes the picture needs more frames: selecting a server, toggles, search text are **not** baked.
  (Tapping a server row does nothing; toggles in Tools/Settings are frozen.) This is the main finding of the test.
- The menu works over Connect (when disconnected), Servers (scrolled to top), Tools and Settings.
- The handshake is a 1.6 s timer, standing in for the Xray core.
- Not verified here: the Android build itself and any on-device performance. The HUD at the top-left shows draw time.

## Re-bake
```sh
cd baker && cargo run --release --bin bake -- ../android/app/src/main/assets
```
(or run the workflow manually with "rebake" ticked). Needs a GPU adapter; a software Vulkan (llvmpipe) is enough.
Rust 1.99+ is liquid-rust's MSRV; older toolchains work with `--ignore-rust-version`.

## Credits
Glass: liquid-rust 0.2.6. Fonts: Inter (SIL OFL).
