#!/usr/bin/env bash
# Download the Real-ESRGAN NCNN sidecar, NCNN weights, and ONNX CPU models.
# Used for local setup and CI. Binaries/models are gitignored.
set -euo pipefail

ROOT="$(cd "$(dirname "$0")/.." && pwd)"
BIN_DIR="$ROOT/src-tauri/binaries"
MODEL_DIR="$ROOT/src-tauri/resources/models"
TMP="$(mktemp -d)"
trap 'rm -rf "$TMP"' EXIT

UPSCAYL_TAG="${UPSCAYL_TAG:-20251207-174704}"
MODELS_ZIP_URL="${MODELS_ZIP_URL:-https://github.com/xinntao/Real-ESRGAN/releases/download/v0.2.3.0/realesrgan-ncnn-vulkan-20211212-macos.zip}"

mkdir -p "$BIN_DIR" "$MODEL_DIR"

os="${RUNNER_OS:-$(uname -s)}"

sidecar_target() {
  case "$os" in
    Darwin|macOS)
      echo "aarch64-apple-darwin"
      ;;
    Windows|MINGW*|MSYS*|CYGWIN*|Windows_NT)
      echo "x86_64-pc-windows-msvc.exe"
      ;;
    Linux)
      echo "x86_64-unknown-linux-gnu"
      ;;
    *)
      echo "unsupported OS: $os" >&2
      exit 1
      ;;
  esac
}

download() {
  local url="$1"
  local out="$2"
  echo "Downloading $url"
  curl -fL --retry 3 --retry-delay 2 -o "$out" "$url"
}

unzip_to() {
  local zip="$1"
  local dest="$2"
  mkdir -p "$dest"
  local py="python3"
  command -v python3 >/dev/null 2>&1 || py="python"
  "$py" - "$zip" "$dest" <<'PY'
import sys, zipfile
zf = zipfile.ZipFile(sys.argv[1])
zf.extractall(sys.argv[2])
PY
}

# --- sidecar (upscayl-ncnn: maintained Real-ESRGAN-ncnn-vulkan fork, Apple Silicon) ---
target="$(sidecar_target)"
case "$os" in
  Darwin|macOS)
    zip_name="upscayl-bin-${UPSCAYL_TAG}-macos.zip"
    dest="$BIN_DIR/realesrgan-ncnn-vulkan-${target}"
    ;;
  Linux)
    zip_name="upscayl-bin-${UPSCAYL_TAG}-linux.zip"
    dest="$BIN_DIR/realesrgan-ncnn-vulkan-${target}"
    ;;
  *)
    zip_name="upscayl-bin-${UPSCAYL_TAG}-windows.zip"
    dest="$BIN_DIR/realesrgan-ncnn-vulkan-${target}"
    ;;
esac

if [[ ! -f "$dest" ]]; then
  download "https://github.com/upscayl/upscayl-ncnn/releases/download/${UPSCAYL_TAG}/${zip_name}" "$TMP/sidecar.zip"
  unzip_to "$TMP/sidecar.zip" "$TMP/sidecar"
  src="$(find "$TMP/sidecar" -type f \( -name 'upscayl-bin' -o -name 'upscayl-bin.exe' \) | head -n 1)"
  if [[ -z "${src:-}" ]]; then
    echo "Could not find upscayl-bin in $zip_name" >&2
    find "$TMP/sidecar" -type f >&2
    exit 1
  fi
  cp "$src" "$dest"
  chmod +x "$dest"
  if [[ "$os" == "Darwin" || "$os" == "macOS" ]]; then
    if command -v lipo >/dev/null 2>&1 && lipo -info "$dest" | grep -q 'Non-fat file'; then
      :
    elif command -v lipo >/dev/null 2>&1; then
      thin="$TMP/realesrgan-arm64"
      lipo -thin arm64 "$dest" -output "$thin"
      mv "$thin" "$dest"
      chmod +x "$dest"
    fi
  fi
  echo "Installed sidecar -> $dest"
else
  echo "Sidecar already present: $dest"
fi

# --- models (shared .param/.bin from official portable zip) ---
need_models=0
for name in realesrgan-x4plus realesrgan-x4plus-anime realesrnet-x4plus; do
  if [[ ! -f "$MODEL_DIR/${name}.bin" || ! -f "$MODEL_DIR/${name}.param" ]]; then
    need_models=1
  fi
done

if [[ "$need_models" -eq 1 ]]; then
  download "$MODELS_ZIP_URL" "$TMP/models.zip"
  unzip_to "$TMP/models.zip" "$TMP/models"
  binfile="$(find "$TMP/models" -type f -name 'realesrgan-x4plus.bin' | head -n 1)"
  if [[ -z "${binfile:-}" ]]; then
    echo "No realesrgan-x4plus.bin in official zip" >&2
    find "$TMP/models" -type f | head >&2
    exit 1
  fi
  found="$(dirname "$binfile")"
  for name in realesrgan-x4plus realesrgan-x4plus-anime realesrnet-x4plus; do
    cp "$found/${name}.bin" "$found/${name}.param" "$MODEL_DIR/"
  done
  echo "Installed models in $MODEL_DIR"
else
  echo "Models already present in $MODEL_DIR"
fi

# --- ONNX models (CPU fallback via ONNX Runtime) ---
ONNX_X4PLUS_URL="${ONNX_X4PLUS_URL:-https://huggingface.co/bukuroo/RealESRGAN-ONNX/resolve/main/real-esrgan-x4plus-128.onnx}"
ONNX_ANIME_URL="${ONNX_ANIME_URL:-https://huggingface.co/RekluzLabs/realesrgan_anime6b.onnx/resolve/main/realesrgan_anime6b.onnx}"

if [[ ! -f "$MODEL_DIR/realesrgan-x4plus.onnx" ]]; then
  download "$ONNX_X4PLUS_URL" "$MODEL_DIR/realesrgan-x4plus.onnx"
  echo "Installed ONNX photo model"
else
  echo "ONNX photo model already present"
fi

if [[ ! -f "$MODEL_DIR/realesrgan-x4plus-anime.onnx" ]]; then
  download "$ONNX_ANIME_URL" "$MODEL_DIR/realesrgan-x4plus-anime.onnx"
  echo "Installed ONNX anime model"
else
  echo "ONNX anime model already present"
fi

ls -lh "$BIN_DIR" "$MODEL_DIR"
echo "Runtime fetch complete."
