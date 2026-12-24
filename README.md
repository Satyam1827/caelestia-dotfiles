# Caelestia + GNOME dotfiles

Reproducible Arch Linux dotfiles for a dual Hyprland/Caelestia (quickshell) and GNOME setup.

## What is included

- `packages/pacman.txt`: 198 explicitly installed native packages.
- `packages/aur.txt`: 21 explicitly installed AUR/foreign packages, including `yay`, `caelestia-shell`, `caelestia-cli`, `ytm-rs-bin` (Aeri), `brave-bin`, `zen-browser-bin`, and themes.
- `home/`: active configs for Caelestia, Hyprland, fish, foot, fastfetch, btop, micro, Thunar, GTK 3/4, qtengine, uwsm, cava, Zed, fuzzel, waybar/rofi/kitty/alacritty/i3/picom/polybar, starship, autostart, shell dotfiles, `.face` (EXIF metadata stripped), `next-wallpaper` helper, desktop entries, and 10 GNOME user extensions.
- `gnome/dconf/`: curated GNOME dconf exports for desktop, shell/extensions, mutter, nautilus, settings-daemon (media keys), Console, Extensions, Tweaks, and Software.
- `assets/backgrounds/`: the one retained unique wallpaper from the earlier duplicate cleanup.
- `assets/caelestia-state/`: current Caelestia `scheme.json`, `sequences.txt`, and `state.json` for the exact colors/scheme.
- `install.sh`: clone/restore helper.

Not included: browser profiles (Brave/Zen), opencode/github-copilot configs, SSH/GPG keys, Evolution/online accounts, Flatpak apps, saved Wi-Fi/Bluetooth networks, GNOME `monitors.xml`, and wallpapers (cloned during install, ~1.5 GB).

## Requirements

- Arch Linux with a working network connection and normal user with `sudo`.
- `git` and `base-devel` are needed to bootstrap `yay` if it is missing; the installer handles this.
- This repo assumes your user is named `sachi` in paths inside the source files; `install.sh` rewrites those to `$HOME` when restoring GNOME dconf settings and GTK bookmarks.

## Install

After creating and pushing this repository to a Git remote:

```bash
git clone <YOUR_REPO_URL> ~/caelestia-dotfiles
cd ~/caelestia-dotfiles
./install.sh
```

For a local test checkout, clone from the path directly. Do not run as root.

### What `install.sh` does

1. Runs `pacman -Syu`, installs native packages from `packages/pacman.txt`, bootstraps `yay` if needed, and installs `packages/aur.txt`.
2. Moves any existing destination paths into `~/.dotfiles-backup-<timestamp>` and copies `home/` into `$HOME`.
3. Rewrites `/home/sachi` paths in GTK bookmarks for the target user.
4. Clones `https://github.com/mylinuxforwork/wallpaper.git` (`--depth 1`) to `~/backgrounds/wallpaper`, creates `~/Pictures/Wallpapers` symlink, and restores the unique background asset to `~/.local/share/backgrounds/`.
5. Restores Caelestia scheme state under `~/.local/state/caelestia/`.
6. Loads the GNOME dconf files (using `dbus-run-session` when run outside a graphical session).
7. Enables `bluetooth`, `NetworkManager`, `systemd-timesyncd`, and `gdm`; starts the networking/bluetooth/timesyncd services.

Optional installer flags: `--skip-packages`, `--skip-system`, `--skip-dconf`, `--skip-wallpapers`.

After installation, reboot. Log into GNOME or Hyprland (UWSM/Caelestia). GNOME uses `chromatic-waves.png`; Caelestia's saved scheme matches `Fantasy-Autumn.png`. To select that wallpaper after logging into Hyprland:

```bash
caelestia wallpaper -f ~/backgrounds/wallpaper/Fantasy-Autumn.png
```

## Hardware notes

Review `packages/pacman.txt` before using this on very different hardware. It is the exact explicit package list from the source machine (Lenovo laptop, Intel + NVIDIA hybrid graphics, GRUB/UEFI setup) and includes items such as `linux`, `grub`, `efibootmgr`, and `os-prober`. On a different bootloader or GPU platform, prune those as needed. Dependencies such as `nvidia-utils` and firmware packages are pulled in automatically by the installed packages.
