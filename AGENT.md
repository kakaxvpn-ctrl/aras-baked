# Notes for a coding agent

- One Rust crate (`aras`) at the repo root. `src/app.rs` is the UI; `src/gpu.rs` and `src/android.rs` are hosts.
- liquid-rust draws only glass over a content texture the host supplies. Labels are drawn after it, on top.
- The content layer is CPU-drawn and re-rendered on scroll: keep it cheap (text, icon and flag tiles are cached;
  static gradient layers are cached). Run `cargo run --release --bin bench` before and after changing `draw_content`.
- Look at screenshots (`--bin render`) after any visual change. Do not claim on-device speed from the sandbox.
- Android cannot be compiled in the sandbox; CI (`android.yaml`) is the check.
- Never force-push. Do not push to `main` unless asked.
