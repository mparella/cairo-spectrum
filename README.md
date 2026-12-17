# cairo-spectrum

![cairo-spectrum in top panel (Synthwave)](docs/screenshot.png)

![cairo-spectrum scaled in bottom dock (Accent Blue)](docs/screenshot-dock.png)

![cairo-spectrum configuration dialog with live preview and custom 3-stop gradient](docs/screenshot-config.png)

A native **Cairo-Dock** real-time dot-matrix audio spectrum visualizer plugin written in **Rust + inline x86-64 AVX2/FMA assembly** with a thin C plugin shim.

> [!WARNING]
> **CPU Requirement — x86-64 with AVX2 and FMA required**
>
> This plugin uses hand-written inline x86-64 `asm!` instructions (`vmulps`, `vfmadd231ps`) for Hann windowing, FFT magnitude computation, and exponential bar smoothing, and compiles with `-C target-feature=+avx2,+fma`.
>
> **Your CPU must support both `avx2` and `fma`** (Intel Haswell / 4th-gen Core or newer, AMD Excavator / Ryzen or newer). Running it on a CPU without **FMA** and **AVX2** will fail with an illegal instruction (`SIGILL`) crash.
>
> Check your CPU before building:
> ```bash
> grep -m1 -oE '\b(avx2|fma)\b' /proc/cpuinfo | sort -u
> ```
> Both `avx2` and `fma` must appear in the output.

## Features

- **Zero-dependency Rust + AVX2/FMA DSP**: Real-time 512-point FFT with logarithmic frequency binning, Hann windowing, and asymmetric attack/decay smoothing.
- **Direct PipeWire / PulseAudio capture**: Captures desktop audio from `@DEFAULT_MONITOR@` via `libpulse-simple` on a dedicated background thread.
- **Native Cairo-Dock rendering**: Draws directly into the applet's Cairo surface at ~30 FPS with zero subprocesses or D-Bus polling overhead.
- **Retro dot-matrix LED styles (8 built-in presets + Custom)**:
  - **Synthwave** (magenta → purple → cyan)
  - **Accent Blue** (`#0073d9` → sky → electric cyan)
  - **Monochrome** (silver → white)
  - **Classic VU** (emerald → amber → crimson peaks)
  - **Sunset Ember** (deep orange → gold → coral pink)
  - **Aurora Mint** (deep teal → neon mint → icy aqua)
  - **Cyber Violet** (indigo → electric violet → hot pink)
  - **Catppuccin Pastel** (lavender → sky → rosewater)
  - **Custom** (3-stop **Bottom → Middle → Top** gradient via native GTK color pickers, with the top color automatically used as the button hover accent)
- **Live Configuration preview**: Built-in GTK3 + Cairo preview inside **Spectrum → Configure** showing an aspect-ratio-matched live spectrum, interactive hover controls, continuous transition gradient strip, and 5-stop hex readout.
- **Hover-only media controls**: Hovering smoothly dims the full-width spectrum and fades in a centered frosted capsule with rounded Previous (`⏮`), Play/Pause (`▶`/`⏸` with live playback state), and Next (`⏭`) buttons accented in the active theme's top color via `playerctl`.
- **Live track tooltip**: Hovering over the applet displays the currently playing track (`Artist — Title`, or `⏸ Artist — Title` when paused) via event-driven `playerctl --follow`.

## Controls

| Action | Behavior |
| --- | --- |
| **Hover** | Fade in the overlaid media controls and show current track metadata in the dock popup label |
| **Left-click `⏮` / `▶`/`⏸` / `⏭` (inside pill)** | Previous track / Play-Pause / Next track (`playerctl`) |
| **Left-click spectrum (outside pill)** | Cycle color style and persist choice to config |
| **Middle-click** | Cycle color style (fallback when hover controls are disabled) |

## Dependencies

- **Runtime**: `cairo-dock` (`libgldi`), `libpulse` (PipeWire with `pipewire-pulse`, or PulseAudio), `playerctl`
- **Build**: Rust toolchain (`cargo`, `rustc`), `gcc`, `pkg-config`, `cairo-dock` development headers (`gldi.pc`)

On Arch Linux:
```bash
sudo pacman -S rust gcc pkgconf cairo-dock libpulse playerctl
```

## Build & Install

```bash
chmod +x install.sh
./install.sh
```

`install.sh` verifies that your CPU supports `avx2` and `fma`, builds `target/release/libcairo_spectrum.a`, links `libcd-Spectrum.so`, and installs:

- `/usr/lib/cairo-dock/libcd-Spectrum.so`
- `/usr/share/cairo-dock/plug-ins/Spectrum/Spectrum.conf`
- `/usr/share/cairo-dock/plug-ins/Spectrum/icon.svg`

Then enable **Spectrum** in Cairo-Dock (**Right-click dock → Cairo-Dock → Configure → Add-ons**).

## Configuration

Right-click the applet → **Spectrum → Configure**:

- **Color style**: Choose from 8 built-in presets or **Custom** (reveals **Bottom**, **Middle**, and **Top / hover** color pickers)
- **Live Preview**: Aspect-matched animated spectrum + 5-stop transition gradient & hex swatches (hover to preview controls, click outside controls to cycle styles; adjust dimensions in the **Icon** tab)
- **Show media controls on hover**: Toggle the hover transport overlay (`⏮` / `▶`/`⏸` / `⏭`)
- **Number of spectrum bars**: Number of LED frequency columns (`8`–`48`, default `28`)
- **Audio sensitivity**: Gain multiplier for bar height (`0.2`–`3.0`, default `1.0`)

## License

MIT — see [LICENSE](LICENSE).
