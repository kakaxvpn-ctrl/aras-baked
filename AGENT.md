# AGENT.md — push this repo to GitHub and get an APK from GitHub Actions

(خلاصه به فارسی: این پوشه را در یک مخزن GitHub بگذار، push کن، اجازه بده Actions بیلد بگیرد، APK را دانلود کن. اگر بیلد خطا داد، لاگ را بخوان، فقط کد اندروید را درست کن، دوباره push کن.)

You are a small, careful agent. Follow the steps in order. Do not be creative. Do not rewrite things that work.

## What this repo is
- `android/` — a tiny Android app (Kotlin, **no AndroidX, no Compose**) that plays pre-rendered frames of the "Aras" VPN UI. The frames (JPEG + small PNG sprites, a few hundred MB, 4 looks: dark / dark_rt / light / light_rt) are **not in git**: the `bake` job of the workflow renders them and the `apk` job packs them next to `manifest.json`.
- `baker/` — the Rust program that rendered those frames with the liquid-rust glass library. **You do not need to touch it.**
- `.github/workflows/build.yaml` — builds the APK on GitHub Actions.

## What you need before starting
- `git` and the GitHub CLI `gh`, logged in (`gh auth status` must say you are logged in). If not logged in, STOP and tell the user: "Please run `gh auth login`."
- Nothing else. You do NOT need Android Studio, the Android SDK, Gradle or Rust on this machine. The build happens on GitHub.

## Step 1 — publish
```bash
cd <this repo's folder>
git init -b main            # skip if .git already exists
git add -A
git commit -m "Aras baked-frames demo"
gh repo create aras-baked --private --source=. --remote=origin --push
```
If the repo name is taken, pick `aras-baked-2`, and so on. Do not make it public unless the user says so.
Note: the repo itself is small; the frames are produced on GitHub by the `bake` job (about 15 min the first time). Do **not** commit frames and do not set up Git LFS.

## Step 2 — watch the build
The push to `main` starts the workflow "Build APK".
```bash
gh run list --workflow=build.yaml --limit 1
gh run watch --exit-status        # waits for the newest run; exits non-zero on failure
```

## Step 3a — success: get the APK
```bash
mkdir -p out && gh run download --name aras-baked-apk --dir out
find out -name "*.apk"
```
Tell the user the two files: `.../debug/app-debug.apk` and `.../release/app-release.apk`. **The release APK is the one to use for performance testing** (it is signed with the debug key, so it installs directly). To install on a phone with USB debugging: `adb install -r <file>.apk`.

## Step 3b — failure: fix and retry (max 5 rounds)
```bash
gh run view --log-failed | tail -n 120
```
Read the first real error, not the last line. Common causes, in order of likelihood:

| Symptom in the log | Fix |
|---|---|
| Kotlin compile error in `BakedView.kt` (unresolved reference, type mismatch) | Fix that line in `android/app/src/main/java/com/aras/baked/BakedView.kt`. Use only `android.*`, `org.json`, `java.*`, `kotlin.*` APIs. Do not add libraries. |
| `Failed to find ... platforms;android-34` or licence not accepted | The workflow already uses `android-actions/setup-android@v3`. Re-run once; if it persists, add a step `yes | sdkmanager --licenses` before the Gradle step. |
| `Unsupported Gradle` / AGP version mismatch | Keep `gradle-version: "8.9"` in the workflow and AGP `8.5.2`. Do not upgrade one without the other. |
| `jvmTarget` / Java version error | Keep Java 17 (`actions/setup-java`) and `jvmTarget = "17"`. |
| `Resource ... not found` / manifest error | Check `android/app/src/main/AndroidManifest.xml`; the theme is the platform `@android:style/Theme.Material.NoActionBar`. |
| `bake` job: no Vulkan adapter / timeout | The job installs `mesa-vulkan-drivers`; if it times out, lower `BAKE_SCALE` (e.g. 1.5) or `BAKE_FPS` (e.g. 30) in the workflow `env:`. |
| Out of memory in Gradle | In `android/gradle.properties` raise `-Xmx2g` to `-Xmx3g`. |

After each fix:
```bash
git add -A && git commit -m "fix: <what you changed>" && git push
gh run watch --exit-status
```

## Rules
1. Never edit `baker/` or anything under `android/app/src/main/assets/` unless the user asks. Frames are generated data.
2. Never force-push. Never delete the repository. Never commit secrets or keystores.
3. Do not "improve" the design, rename packages, or add dependencies. Your job is: publish, build, report.
4. If you are stuck after 5 rounds, STOP and give the user: the last 40 log lines, what you tried, and what you think is wrong.

## What to tell the user at the end
- The repo URL, the run URL, and the path of the downloaded APKs.
- Whether the build passed on the first try or what you had to fix (one line per fix).
- Remind them: the first on-device test should check (1) tapping Connect plays the animation, (2) scrolling the Servers tab scrubs the list, (3) the "⋯" menu opens, (4) the small HUD at top-left shows `draw` time in ms. Ask them to report the `draw` number and the phone model.
