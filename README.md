# Image Upscaler

Desktop app for **2× / 4×** image upscaling. AI uses Real-ESRGAN via a bundled NCNN/Vulkan sidecar (no Python or CUDA). Standard mode uses Lanczos or Bicubic in Rust.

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
- Fully offline

## Prerequisites

- Node.js 22+
- Rust (stable)
- On macOS: Xcode command-line tools
- GPU with Vulkan (Windows) or Metal (macOS)

## Setup

```bash
npm install
npm run setup:runtime   # downloads sidecar + model weights (~70–100 MB)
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

## GPU errors

If upscaling fails with a Vulkan/Metal message, update GPU drivers. This MVP has no CPU fallback.

## License notes

App source in this repository is for the Tauri/React wrapper.

- Real-ESRGAN models: [xinntao/Real-ESRGAN](https://github.com/xinntao/Real-ESRGAN) (BSD-3-Clause)
- Sidecar is the maintained NCNN build [upscayl/upscayl-ncnn](https://github.com/upscayl/upscayl-ncnn) (`upscayl-bin`, AGPL-3.0), a Real-ESRGAN-ncnn-vulkan fork with native Apple Silicon + MoltenVK


## Publish flow:

- Bump version in package.json, src-tauri/tauri.conf.json, and src-tauri/Cargo.toml
- Commit, tag: git tag v0.1.1 && git push origin v0.1.1
- CI builds → draft release with the Windows .exe (and macOS .dmg)
- Publish the release; users download and run the installer
