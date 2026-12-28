# Caelestia + GNOME dotfiles

Reproducible, **hardware-flexible**, **interactive** Arch Linux dotfiles for a dual Hyprland/Caelestia (quickshell) and GNOME setup. Works on **low-end / integrated-GPU-only PCs**, AMD/Intel laptops, VMs, and hybrid Intel + NVIDIA machines without forcing dedicated GPU drivers or missing local paths.

## Quick Start — Rust TUI Installer (`caelestia-setup`, Recommended)

A modular, keyboard-driven Rust TUI installer and configuration manager lives in [`installer/`](installer/README.md) with declarative profiles (`profiles/*.toml`) and component manifests (`manifests/components.toml`). It detects already-installed packages (skipping reinstalls and offering upgrades for outdated ones), tracks SHA-256 config drift, preserves local edits, and supports full backup/rollback.

```bash
# Install prerequisites if missing (Rust 1.85+ required for edition 2024)
sudo pacman -S --needed git base-devel rustup
rustup default stable
# Or if rustup is already installed and outdated:
# rustc --version          # must be 1.85+
# rustup update stable     # (or `sudo pacman -Syu rust` if using Arch's rust package)

git clone https://github.com/Satyam1827/caelestia-dotfiles.git ~/caelestia-dotfiles
cd ~/caelestia-dotfiles/installer
cargo build --release
./target/release/caelestia-setup
```

See [`installer/README.md`](installer/README.md) for CLI subcommands (`detect`, `plan`, `install`, `status`, `update`, `rollback`, `verify`), profiles, and troubleshooting.

## Quick Start — Shell Fallback Wizard (`install.sh`)

```bash
git clone https://github.com/Satyam1827/caelestia-dotfiles.git ~/caelestia-dotfiles
# or over SSH:
# git clone git@github.com:Satyam1827/caelestia-dotfiles.git ~/caelestia-dotfiles
cd ~/caelestia-dotfiles
./install.sh
```

Do not run as root. When launched in a terminal without `-y`/`--yes`, `install.sh` runs a friendly pure-Bash setup wizard (zero extra dependencies, built-in **Tab path completion**, Enter accepts every recommended default):

- **Express mode** — uses auto-detected defaults and asks where your static wallpapers live (download ~1.5 GB pack, point to an existing local folder, or skip).
- **Custom mode** — lets you customize GPU profile, live video wallpaper folder & monitor (`va-wall`), kernel/bootloader package skipping (`linux`, `grub`, `efibootmgr`, `os-prober`), OpenWhispr AppImage path, default browser, GNOME dconf, weather location timer, Git identity (`~/.gitconfig`), and avatar (`~/.face`).
- Always shows a full **Installation Summary** and asks `Proceed with installation? [Y/n]` before running `sudo` or modifying any file.
- Safely skips `FDM.desktop` autostart when Free Download Manager isn't installed, and leaves your existing `~/.gitconfig` and `~/.face` untouched by default.

## Unattended / Scripted Install Flags

```bash
./install.sh --yes [options]
```

| Flag | Description |
| --- | --- |
| `-y`, `--yes` | Non-interactive mode using detected defaults + explicit flags |
| `--gpu-mode MODE` | `auto` (default), `none`, `intel`, `amd`, `nvidia`, or `hybrid-intel-nvidia` |
| `--wallpaper-dir PATH` | Use an existing static wallpaper folder (skips 1.5 GB clone) |
| `--skip-wallpapers` | Skip cloning static wallpaper pack (uses bundled fallback image) |
| `--live-wallpaper-dir PATH` | Video wallpaper folder for `va-wall` (default: `~/Videos/Wallpapers`) |
| `--va-wall-output NAME` | Target monitor output for `va-wall` (auto-detected if omitted) |
| `--with-va-wall` / `--skip-va-wall` | Force enable/disable building `va-wall` |
| `--download-starter-videos` | Opt in to downloading starter live videos (~179 MB) when folder is empty |
| `--openwhispr-appimage PATH` | Path to `OpenWhispr-*.AppImage` |
| `--skip-openwhispr` | Skip OpenWhispr helper, keybinds, desktop entries, and udev rule |
| `--install-openwhispr` | Opt in to downloading the latest `OpenWhispr` AppImage from GitHub Releases |
| `--add-input-group` | Add current user to the `input` group (for OpenWhispr Wayland paste) |
| `--install-isle` | Opt in to installing Isle GNOME extension via official `get.sh` |
| `--install-opencode` | Opt in to installing `opencode` from Arch `extra` via `pacman` |
| `--browser NAME` | Default browser: `zen`, `brave`, `firefox`, or `keep` |
| `--enable-location` | Enable GeoClue → Caelestia `weatherLocation` timer (disabled by default) |
| `--with-isle` / `--skip-isle` | Override Isle GNOME extension state in `dconf` (default: auto) |
| `--skip-git-config` / `--skip-face` | Leave existing `~/.gitconfig` / `~/.face` untouched (default) |
| `--skip-packages` | Skip `pacman`/`yay` package installation |
| `--skip-bootloader-pkgs` | Exclude `linux`, `grub`, `efibootmgr`, `os-prober` from package install |
| `--skip-system` | Skip enabling system services and installing udev rules |
| `--skip-dconf` | Skip GNOME `dconf` import |

## What is included

- `packages/`:
  - `pacman.txt`: 196 GPU-agnostic native packages (`glow`, `inxi`, `wtype`; legacy `i3-*` and `polybar` removed).
  - `gpu-intel.txt`: Intel VA-API / Vulkan packages (`intel-gmmlib`, `intel-media-driver`, `libva-utils`, `mesa-utils`, `vulkan-intel`).
  - `gpu-amd.txt`: AMD Vulkan / VA-API packages (`libva-utils`, `mesa-utils`, `vulkan-radeon`).
  - `gpu-nvidia.txt`: NVIDIA open driver + PRIME offload (`nvidia-open`, `nvidia-prime`).
  - `aur.txt`: 22 AUR packages (includes `mpvpaper`, `freedownloadmanager`).
- `home/`: active configs for Caelestia, Hyprland, fish, foot, fastfetch, btop, htop, nvtop, micro, Thunar, GTK 3/4, qtengine, uwsm, cava, Zed, fuzzel, kitty, starship, autostart, shell dotfiles, helper scripts (`next-wallpaper`, `pss`, `caelestia-location`, `caelestia-location-update`), systemd user units, desktop entries, and 10 GNOME user extensions.
- `assets/gpu/`: hardware-conditional files installed **only** when matching hardware is detected (`env-hybrid-intel-nvidia.lua`, `env-intel.lua`, `btop-gpu`, `mpvpaper`, `prime-run`).
- `assets/va-wall/` & `assets/va-wall-extra/`: vendored source for `va-wall` v0.9.0 (zero external Rust crates, Intel VA-API + VeBox live wallpaper daemon).
- `assets/openwhispr/` & `assets/udev/99-uinput.rules`: `openwhispr-toggle` helper (supports custom path via `~/.config/openwhispr-appimage-path` or `~/Downloads/OpenWhispr-*.AppImage`), Hyprland binds (`F8`, `CTRL+SHIFT+SPACE`, `CTRL+SUPER+O`), desktop entries, and icon.
- `assets/optional-apps/`: `.desktop` templates for `agy` and `opencode` (installed only when their binaries exist).
- `gnome/dconf/`: curated GNOME dconf exports (wallpaper URIs automatically adjusted to an existing image on the target machine).
- `assets/backgrounds/`: bundled fallback background asset.
- `assets/caelestia-state/`: current Caelestia `scheme.json`, `sequences.txt`, and `state.json`.

Not included (intentionally excluded): large/external binaries (`OpenWhispr-*.AppImage`, `agy`, `opencode`, `blood-browser`, Isle binaries), browser profiles (Brave/Zen), opencode/github-copilot configs, SSH/GPG keys, Evolution/online accounts, Flatpak apps, saved Wi-Fi/Bluetooth networks, GNOME `monitors.xml`, and wallpapers.

## Hardware Flexibility (Low-End & No-dGPU PCs)

| Detected / Selected `--gpu-mode` | GPU Packages | Hyprland `env-gpu.lua` | `va-wall` (default) | NVIDIA services & wrappers |
| --- | --- | --- | --- | --- |
| `hybrid-intel-nvidia` | `gpu-intel.txt` + `gpu-nvidia.txt` | Intel Vulkan pin + VA-API | Built & enabled | Installed & enabled (`btop` iGPU-only) |
| `intel` (iGPU-only) | `gpu-intel.txt` | VA-API hints only | Built & enabled | Skipped |
| `amd` (iGPU/dGPU) | `gpu-amd.txt` | None | Skipped | Skipped |
| `nvidia` (dGPU-only) | `nvidia-open` | None | Skipped | `nvidia-{suspend,resume,hibernate}.service` only |
| `none` (VM / low-end / unknown) | None | None | Skipped | Skipped |

## Updating an Already-Installed PC

To pull and apply **only** new changes (rebuilding `va-wall` if its source changed, skipping already-installed files/packages, and preserving your local edits and active theme):

```bash
cd ~/caelestia-dotfiles
git pull

# Using caelestia-setup (recommended — strictly idempotent)
cd installer
cargo build --release
./target/release/caelestia-setup install \
  --profile full \
  --skip-packages --skip-system --skip-dconf --skip-wallpapers \
  --download-starter-videos \
  --yes
systemctl --user restart va-wall.service
```

*(Replace `--profile full` with `workstation` / `low-end` / `minimal` as needed, or omit `--download-starter-videos` if you already have live wallpapers — if the folder already has videos, it skips silently anyway.)*

Using `install.sh` instead:

```bash
cd ~/caelestia-dotfiles
git pull
./install.sh --skip-packages --skip-system --skip-dconf --skip-wallpapers --download-starter-videos --yes
systemctl --user restart va-wall.service
```

## Post-Install Notes

- **OpenWhispr**: place `OpenWhispr-*.AppImage` (`chmod +x`) in `~/Downloads/` (or pass `--openwhispr-appimage PATH`), and add your user to `input` (`sudo usermod -aG input "$USER"`) for Wayland paste.
- **Isle GNOME extension**: install from <https://github.com/zickrian/isle>; your saved Isle dconf settings are preloaded automatically.
- **GeoClue weather location**: run `caelestia-location on` (or `off` / `status`).
- **Legacy X11 configs**: `home/.config/i3` and `home/.config/polybar` remain archived in the repo, though `i3-*` and `polybar` packages are no longer installed by default.
