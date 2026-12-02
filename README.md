# Aras

VPN client UI with iPhone-style **Liquid Glass** ([liquid-rust](https://crates.io/crates/liquid-rust)) over a
hand-drawn **Material 3** interface. Everything is Rust: the glass runs on the GPU (wgpu), the rest (lists, text,
icons, flags) is drawn on the CPU with tiny-skia and cosmic-text. Data is fake for now; there is no VPN core yet.

## Layout
| Path | What it is |
|---|---|
| `src/app.rs` | The whole UI: tabs, Servers list, Settings, state, the glass scene and its test switches |
| `src/gpu.rs` | wgpu host: uploads the CPU layers, draws glass (liquid-rust), optional FSR-style upscale, label overlay |
| `src/android.rs` | NativeActivity host (touch, fling, settings persistence, FPS meter) |
| `src/canvas.rs`, `text.rs`, `icons.rs` | Drawing helpers; cached text, Ionicons and flag tiles |
| `src/bin/render.rs` | Desktop screenshots of every screen (`cargo run --release --bin render -- out_dir`) |
| `src/bin/bench.rs` | CPU benchmark of a scroll frame |
| `assets/` | Fonts (Inter, OFL), icons (Ionicons, MIT), flags (flag-icons, MIT), each with its licence |
| `android/` | Gradle project that only packages `libaras.so` into an APK (no Kotlin/Java code) |
| `.github/workflows/android.yaml` | cargo-ndk + Gradle; publishes the APK as the `latest` prerelease |

## Build
```
cargo run --release --bin render -- out        # screenshots (software GPU is fine)
cargo ndk -t arm64-v8a -o android/app/src/main/jniLibs build --release --lib   # then: cd android && gradle assembleRelease
```
Rust 1.99 / edition 2024 is what wgpu 30 asks for; on older toolchains add `--ignore-rust-version`.

## Settings > Liquid glass (test)
Switches for each glass element, effect amount, a glass bubble for the active tab, edge fade, backdrop glows,
FSR-style upscale, render quality (pixels per point) and an FPS meter. They are saved on the device.

## APK signing
`android/aras-test.jks` is a fixed **test** key so each build installs over the previous one. It is not a secret;
use a private key for any real release.
