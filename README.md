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
- **Servers tab:** the list scroll is *scrubbed*: frame = scroll offset / 1 pt (309 frames), nearest decoded frame while flinging.
- **Connect / cancel / disconnect, menu open/close:** sequences played by time, 60 fps.
- **Swipe left/right or tap a tab:** slide between two baked frames.
- **Theme and Reduce transparency:** four fully baked looks (`dark`, `dark_rt`, `light`, `light_rt`); the Settings toggles swap the look with a cross-fade.
- **Selected server, Tools toggles, Reduce motion:** small transparent *difference sprites* (`frames/<look>/sprites/*.png`) drawn over the frames; state is saved in SharedPreferences.
- **Menu items:** tapping one closes the menu and shows a toast (the clipboard / QR / latency actions need the real app behind them).
- **Timer and speeds:** drawn live on top of the frames (they change every second).
- **Hit layer:** rectangles in `manifest.json` (design points, 402 x 874) map taps to actions; list rows come from the baker's own layout.

## Known limits
- Only English is baked. Each extra language multiplies the frames.
- Typing in the search field is not possible (a text field cannot be baked); tapping it does nothing.
- Selection / toggle sprites are drawn over the baked frame, so while a *menu morph* is playing they are clipped off the menu panel.
- The handshake is a 1.6 s timer, standing in for the Xray core.
- Not verified here: the Android build itself and any on-device performance. The HUD at the top-left shows draw time, cache use and the current look.

## Quality knobs
`BAKE_SCALE` (pixels per point, default 2.0 = 804 x 1748), `BAKE_QUALITY` (JPEG, default 90, 4:4:4 chroma), `BAKE_FPS` (60), `BAKE_STEP` (Servers scroll points per frame, 1).
One look at the defaults is about 815 frames / 110 MB. Raise `BAKE_SCALE` for a sharper picture (the phone needs the memory to cache frames).

## Re-bake
```sh
cd baker && cargo run --release --bin bake -- ../android/app/src/main/assets          # all four looks
cargo run --release --bin bake -- ../android/app/src/main/assets dark   # just one
```
(CI does this for you on every push.) Needs a GPU adapter; a software Vulkan (llvmpipe) is enough.
Rust 1.99+ is liquid-rust's MSRV; older toolchains work with `--ignore-rust-version`.

## Credits
Glass: liquid-rust 0.2.6. Fonts: Inter (SIL OFL).
