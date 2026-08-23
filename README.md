# Image Upscaler

Desktop app for **2× / 4×** image upscaling. AI uses Real-ESRGAN via a bundled NCNN/Vulkan sidecar (no Python or CUDA). If the GPU path fails, it falls back to **ONNX Runtime on CPU**. Standard mode uses Lanczos or Bicubic in Rust.

The app was build with AI and uses Tauri (React/Rust). The goal was to create a simple, lightweight, and fast image upscaler that could be used on windows and MacOS with a GPU but with CPU fallback. This to prevent using a subscription service for image upscaling.

| Platform | Package |
| --- | --- |
| Windows | NSIS installer (`.exe`) |
| macOS | `.app` / `.dmg`, **Apple Silicon only** |

## Features (MVP)

- Drag-and-drop PNG / JPEG / WebP
- **AI Photo** (`realesrgan-x4plus` / `realesrnet-x4plus`)
- **AI Illustration / Anime** (`realesrgan-x4plus-anime`)
- **Standard resize** (Lanczos / Bicubic)
- Optional JPEG artifact reduction (Photo mode)
- GPU tiling (`-t 0` auto)
- CPU AI fallback via ONNX Runtime
- Fully offline

## Prerequisites

- Node.js 22+
- Rust (stable)
- On macOS: Xcode command-line tools
- GPU with Vulkan (Windows) or Metal (macOS) recommended; AI mode falls back to ONNX CPU if GPU init fails

## Setup

```bash
npm install
npm run setup:runtime   # downloads sidecar + NCNN + ONNX models (~150–200 MB)
npm run tauri:dev
```

### Running multiple Tauri apps

Each app needs its own dev port. This project uses **1430** (Vite) and **1431** (HMR) via [`.env`](.env). To avoid clashes with another Tauri app on 1420, change `VITE_DEV_PORT` in `.env` and set the same port in `src-tauri/tauri.conf.json` → `build.devUrl`.

Release build:

```bash
npm run tauri build
```

- macOS: `src-tauri/target/release/bundle/dmg` and `macos`
- Windows: `src-tauri/target/release/bundle/nsis`

CI builds the same artifacts on tag `v*` (see `.github/workflows/release.yml`).

## GPU / CPU fallback

1. **GPU** — NCNN/Vulkan (or Metal via MoltenVK) sidecar  
2. **CPU AI** — ONNX Runtime Real-ESRGAN if GPU init fails, or when **Force CPU** is enabled  
3. **Lanczos** — last resort if the ONNX models are missing or inference fails  

The UI shows a GPU status line (probed at startup via a tiny sidecar run) and a **Force CPU (ONNX)** checkbox in AI modes.

## License notes

App source in this repository is for the Tauri/React wrapper.

- Real-ESRGAN models: [xinntao/Real-ESRGAN](https://github.com/xinntao/Real-ESRGAN) (BSD-3-Clause)
- Sidecar is the maintained NCNN build [upscayl/upscayl-ncnn](https://github.com/upscayl/upscayl-ncnn) (`upscayl-bin`, AGPL-3.0), a Real-ESRGAN-ncnn-vulkan fork with native Apple Silicon + MoltenVK
- ONNX CPU models: photo [`bukuroo/RealESRGAN-ONNX`](https://huggingface.co/bukuroo/RealESRGAN-ONNX), anime [`RekluzLabs/realesrgan_anime6b.onnx`](https://huggingface.co/RekluzLabs/realesrgan_anime6b.onnx)

## Publish flow:

- Bump version in package.json, src-tauri/tauri.conf.json, and src-tauri/Cargo.toml
- update package-lock.json and cargo.lock : 
  - npm install
  - npm run tauri:dev  
- Commit, tag: git tag v0.1.1 && git push origin v0.1.1
- CI builds → draft release with the Windows .exe (and macOS .dmg)
- Publish the release; users download and run the installer

- On mac OS after installing : xattr -cr "/Applications/Image Upscaler.app"
