# Caelestia + GNOME dotfiles

Reproducible, **hardware-flexible** Arch Linux dotfiles for a dual Hyprland/Caelestia (quickshell) and GNOME setup. Works on **low-end / integrated-GPU-only PCs**, AMD/Intel laptops, VMs, and hybrid Intel + NVIDIA machines without forcing dedicated GPU drivers or configs where they don't belong.

## What is included

- `packages/`:
  - `pacman.txt`: 196 GPU-agnostic explicitly installed native packages (adds `glow`, `inxi`, `wtype`; removed legacy `i3-*` and `polybar`).
  - `gpu-intel.txt`: Intel VA-API / Vulkan packages (`intel-gmmlib`, `intel-media-driver`, `libva-utils`, `mesa-utils`, `vulkan-intel`).
  - `gpu-amd.txt`: AMD Vulkan / VA-API packages (`libva-utils`, `mesa-utils`, `vulkan-radeon`).
  - `gpu-nvidia.txt`: NVIDIA open driver + PRIME offload (`nvidia-open`, `nvidia-prime`).
  - `aur.txt`: 22 AUR packages (adds `mpvpaper`).
- `home/`: active configs for Caelestia (`shell.json`, `hypr-user.lua`, `hypr-vars.lua`), Hyprland (`variables.lua`, `hyprland.lua`, `hyprland-gui.lua`, `hyprmod/`, `env.lua`, `keybinds.lua`), fish, foot, fastfetch, btop, htop, nvtop, micro, Thunar, GTK 3/4, qtengine, uwsm, cava, Zed, fuzzel, kitty (`remember_window_size no`), Zen browser default MIME associations, starship, autostart, shell dotfiles, EXIF-stripped `.face`, helper scripts (`next-wallpaper`, `pss`, `caelestia-location`, `caelestia-location-update`), systemd user units (`caelestia-location.{service,timer}`), desktop entries, and 10 GNOME user extensions.
- `assets/gpu/`: hardware-conditional files installed **only** when matching hardware is detected:
  - `env-hybrid-intel-nvidia.lua` / `env-intel.lua` (written to `~/.config/hypr/hyprland/env-gpu.lua`)
  - `bin/{btop-gpu,mpvpaper,prime-run}`, `btop-gpu.conf`, `btop-gpu.desktop` (hybrid Intel + NVIDIA only)
- `assets/va-wall/` & `assets/va-wall-extra/`: vendored source for `va-wall` v0.9.0 (zero external Rust crates, Intel VA-API + VeBox live wallpaper daemon), built into `~/.local/bin/va-wall` on Intel GPUs (or `--with-va-wall`).
- `assets/openwhispr/` & `assets/udev/99-uinput.rules`: `openwhispr-toggle` helper (auto-detects `~/Downloads/OpenWhispr-*.AppImage`), Hyprland binds (`F8`, `CTRL+SHIFT+SPACE`, `CTRL+SUPER+O`), desktop entries, and icon.
- `assets/optional-apps/`: `.desktop` templates for `agy` and `opencode` (installed only when their binaries exist).
- `gnome/dconf/`: curated GNOME dconf exports (`city-rain.png` wallpaper, `blur-my-shell/panel` blur off, Isle preferences preloaded, Console font scale `1.1`, Nautilus maximized).
- `assets/backgrounds/`: retained unique background asset.
- `assets/caelestia-state/`: current Caelestia `scheme.json`, `sequences.txt`, and `state.json` matching `symmetry-in-the-stillness.jpg`.
- `install.sh`: hardware-aware clone/restore helper.

Not included (intentionally excluded): large/external binaries (`OpenWhispr-*.AppImage`, `agy`, `opencode`, `blood-browser`, Isle binaries), browser profiles (Brave/Zen), opencode/github-copilot configs, SSH/GPG keys, Evolution/online accounts, Flatpak apps, saved Wi-Fi/Bluetooth networks, GNOME `monitors.xml`, and wallpapers (cloned during install, ~1.5 GB).

## Hardware Flexibility (Low-End & No-dGPU PCs)

`install.sh` auto-detects your GPU via `/sys/class/drm/*/device/vendor` (falling back to `lspci`):

| Detected / Selected `--gpu-mode` | GPU Packages | Hyprland `env-gpu.lua` | `va-wall` (default) | NVIDIA services & `prime-run`/`btop-gpu`/`mpvpaper` wrapper |
| --- | --- | --- | --- | --- |
| `hybrid-intel-nvidia` | `gpu-intel.txt` + `gpu-nvidia.txt` | Intel Vulkan pin + VA-API | Built & enabled | Installed & enabled (`btop` tuned iGPU-only) |
| `intel` (iGPU-only) | `gpu-intel.txt` | VA-API hints only | Built & enabled | Skipped |
| `amd` (iGPU/dGPU) | `gpu-amd.txt` | None | Skipped | Skipped |
| `nvidia` (dGPU-only) | `nvidia-open` | None | Skipped | `nvidia-{suspend,resume,hibernate}.service` only |
| `none` (VM / low-end / unknown) | None | None | Skipped | Skipped |

You can override detection with `--gpu-mode <mode>`, `--with-va-wall`, or `--skip-va-wall`.

## Requirements

- Arch Linux with a working network connection and a normal user with `sudo`.
- `git` and `base-devel` are needed to bootstrap `yay` if missing; `install.sh` handles this.
- All hardcoded paths/usernames in repo files use `$HOME`, `os.getenv("HOME")`, `%h`, or `__HOME__`/`__USER__` placeholders rewritten automatically during install.

## Install

```bash
git clone https://github.com/Satyam1827/caelestia-dotfiles.git ~/caelestia-dotfiles
# or over SSH:
# git clone git@github.com:Satyam1827/caelestia-dotfiles.git ~/caelestia-dotfiles
cd ~/caelestia-dotfiles
./install.sh
```

Do not run as root. Useful flags:

- `--gpu-mode <auto|none|intel|amd|nvidia|hybrid-intel-nvidia>`
- `--with-va-wall` / `--skip-va-wall`
- `--skip-openwhispr`
- `--enable-location` (enables the GeoClue → Caelestia `weatherLocation` 15-min timer; installed disabled by default)
- `--with-isle` / `--skip-isle` (default `auto`: enables `isle@zickrian.github.io` only if installed)
- `--skip-packages`, `--skip-system`, `--skip-dconf`, `--skip-wallpapers`

After installation, reboot and log into GNOME or Hyprland (UWSM/Caelestia).

- GNOME wallpaper: `city-rain.png`.
- Caelestia wallpaper matching the saved theme:

```bash
caelestia wallpaper -f ~/backgrounds/wallpaper/symmetry-in-the-stillness.jpg
```

- Optional extras:
  - **OpenWhispr**: place `OpenWhispr-*.AppImage` (`chmod +x`) in `~/Downloads/`, and add your user to `input` (`sudo usermod -aG input "$USER"`) for Wayland paste.
  - **Isle GNOME extension**: install from <https://github.com/zickrian/isle>; your saved Isle dconf settings are preloaded automatically.
  - **GeoClue weather location**: run `caelestia-location on` (or `off` / `status`).
  - **Legacy X11 configs**: `home/.config/i3` and `home/.config/polybar` remain archived in the repo, though `i3-*` and `polybar` packages are no longer installed by default.
