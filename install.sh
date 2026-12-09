#!/usr/bin/env bash
set -euo pipefail

# Verify x86-64 AVX2 and FMA support before building/installing.
if [[ "$(uname -m)" != "x86_64" ]]; then
    echo "ERROR: cairo-spectrum requires an x86_64 CPU with AVX2 and FMA support." >&2
    exit 1
fi

if [[ -r /proc/cpuinfo ]]; then
    if ! grep -qm1 -w 'avx2' /proc/cpuinfo || ! grep -qm1 -w 'fma' /proc/cpuinfo; then
        echo "WARNING: This CPU does not report both 'avx2' and 'fma' in /proc/cpuinfo." >&2
        echo "cairo-spectrum uses inline x86-64 AVX2/FMA assembly (vmulps / vfmadd231ps)" >&2
        echo "and will crash with SIGILL on CPUs without AVX2 + FMA support." >&2
        exit 1
    fi
fi

echo "Building Rust DSP/render static library (AVX2 + FMA)..."
RUSTFLAGS="-C target-feature=+avx2,+fma" cargo build --release

DOCK_VERSION="$(pkg-config --modversion gldi 2>/dev/null || echo '3.7.0')"

echo "Linking native Cairo-Dock plugin (libcd-Spectrum.so)..."
gcc -shared -fPIC -O2 shim/applet.c -o libcd-Spectrum.so \
    $(pkg-config --cflags gldi) \
    -DMY_APPLET_SHARE_DATA_DIR='"/usr/share/cairo-dock/plug-ins/Spectrum"' \
    -DMY_APPLET_README_FILE='"readme"' \
    -DMY_APPLET_PREVIEW_FILE='"icon.svg"' \
    -DMY_APPLET_CONF_FILE='"Spectrum.conf"' \
    -DMY_APPLET_USER_DATA_DIR='"Spectrum"' \
    -DMY_APPLET_VERSION='"0.1.0"' \
    -DMY_APPLET_GETTEXT_DOMAIN='"cairo-dock-plugins"' \
    -DMY_APPLET_DOCK_VERSION="\"${DOCK_VERSION}\"" \
    -DMY_APPLET_ICON_FILE='"icon.svg"' \
    target/release/libcairo_spectrum.a \
    -lpulse-simple -lpulse -lm -lpthread -ldl \
    $(pkg-config --libs gldi)

echo "Installing plugin and assets (requires sudo)..."
sudo install -Dm755 libcd-Spectrum.so /usr/lib/cairo-dock/libcd-Spectrum.so
sudo install -Dm644 data/Spectrum.conf /usr/share/cairo-dock/plug-ins/Spectrum/Spectrum.conf
sudo install -Dm644 data/icon.svg /usr/share/cairo-dock/plug-ins/Spectrum/icon.svg

echo "Done! Enable 'Spectrum' in Cairo-Dock → Configure → Add-ons (or restart Cairo-Dock)."
