#!/usr/bin/env bash
set -euo pipefail

REPO_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
WALLPAPER_REPO="https://github.com/mylinuxforwork/wallpaper.git"
WALLPAPER_DIR="$HOME/backgrounds/wallpaper"

SKIP_PACKAGES=0
SKIP_SYSTEM=0
SKIP_DCONF=0
SKIP_WALLPAPERS=0

log() {
    printf '\n==> %s\n' "$*"
}

warn() {
    printf 'warning: %s\n' "$*" >&2
}

usage() {
    cat <<'EOF'
Usage: ./install.sh [options]

Options:
  --skip-packages    Skip pacman/AUR package installation
  --skip-system      Skip enabling system services
  --skip-dconf       Skip GNOME dconf import
  --skip-wallpapers  Skip cloning the wallpaper repository
  -h, --help         Show this help

Run as a normal user, not root. Existing destination paths are moved to
~/.dotfiles-backup-<timestamp> before being replaced.
EOF
}

for arg in "$@"; do
    case "$arg" in
        --skip-packages) SKIP_PACKAGES=1 ;;
        --skip-system) SKIP_SYSTEM=1 ;;
        --skip-dconf) SKIP_DCONF=1 ;;
        --skip-wallpapers) SKIP_WALLPAPERS=1 ;;
        -h|--help) usage; exit 0 ;;
        *) echo "Unknown option: $arg" >&2; usage >&2; exit 1 ;;
    esac
done

if [ "$(id -u)" -eq 0 ]; then
    echo "Run this script as a normal user, not as root." >&2
    exit 1
fi

if [ ! -f /etc/arch-release ]; then
    echo "This installer targets Arch Linux." >&2
    exit 1
fi

if [ "$SKIP_PACKAGES" -eq 0 ] || [ "$SKIP_SYSTEM" -eq 0 ]; then
    if ! command -v sudo >/dev/null 2>&1; then
        echo "sudo is required for package installation and service setup." >&2
        exit 1
    fi
fi

BACKUP_DIR=""

ensure_backup_dir() {
    if [ -z "$BACKUP_DIR" ]; then
        BACKUP_DIR="$(mktemp -d "$HOME/.dotfiles-backup-$(date +%Y%m%d-%H%M%S)-XXXXXX")"
    fi
}

backup_path() {
    local rel="$1"
    local src="$HOME/$rel"
    if [ -e "$src" ] || [ -L "$src" ]; then
        ensure_backup_dir
        mkdir -p "$BACKUP_DIR/$(dirname "$rel")"
        mv "$src" "$BACKUP_DIR/$rel"
    fi
}

install_path() {
    local rel="$1"
    local src="$REPO_DIR/home/$rel"
    if [ ! -e "$src" ] && [ ! -L "$src" ]; then
        warn "missing in repository: home/$rel"
        return 0
    fi
    backup_path "$rel"
    mkdir -p "$(dirname "$HOME/$rel")"
    cp -a "$src" "$HOME/$rel"
}

install_packages() {
    log "Upgrading system and installing native packages"
    sudo pacman -Syu --noconfirm
    mapfile -t native < "$REPO_DIR/packages/pacman.txt"
    sudo pacman -S --needed --noconfirm "${native[@]}"

    if ! command -v yay >/dev/null 2>&1; then
        log "Bootstrapping yay from the AUR"
        sudo pacman -S --needed --noconfirm base-devel git
        local tmp
        tmp="$(mktemp -d)"
        git clone https://aur.archlinux.org/yay.git "$tmp/yay"
        (cd "$tmp/yay" && makepkg -si --noconfirm)
        rm -rf "$tmp"
    fi

    log "Installing AUR packages"
    mapfile -t aur < "$REPO_DIR/packages/aur.txt"
    yay -S --needed --noconfirm "${aur[@]}"
}

install_configs() {
    log "Installing home configuration"
    local paths=(
        ".bashrc"
        ".bash_profile"
        ".profile"
        ".zshrc"
        ".gitconfig"
        ".face"
        ".config/alacritty"
        ".config/autostart"
        ".config/btop"
        ".config/caelestia"
        ".config/cava"
        ".config/fastfetch"
        ".config/fish"
        ".config/foot"
        ".config/fuzzel"
        ".config/ghostty"
        ".config/gtk-3.0"
        ".config/gtk-4.0"
        ".config/hypr"
        ".config/i3"
        ".config/kitty"
        ".config/micro"
        ".config/mpv"
        ".config/networkmanager-dmenu"
        ".config/octopi"
        ".config/picom"
        ".config/polybar"
        ".config/qtengine"
        ".config/rofi"
        ".config/Thunar"
        ".config/uwsm"
        ".config/waybar"
        ".config/xfce4"
        ".config/zed"
        ".config/mimeapps.list"
        ".config/starship.toml"
        ".config/user-dirs.dirs"
        ".config/pavucontrol.ini"
        ".local/bin/next-wallpaper"
        ".local/share/applications"
        ".local/share/gnome-shell/extensions"
    )

    local rel
    for rel in "${paths[@]}"; do
        install_path "$rel"
    done

    if [ -f "$HOME/.config/gtk-3.0/bookmarks" ]; then
        sed -i "s|/home/sachi|$HOME|g" "$HOME/.config/gtk-3.0/bookmarks"
    fi
    chmod 755 "$HOME/.local/bin/next-wallpaper"
}

install_wallpapers() {
    log "Cloning wallpapers into $WALLPAPER_DIR (about 1.5 GB)"
    mkdir -p "$HOME/backgrounds"
    if [ ! -d "$WALLPAPER_DIR/.git" ]; then
        if [ -e "$WALLPAPER_DIR" ]; then
            ensure_backup_dir
            mkdir -p "$BACKUP_DIR/backgrounds"
            mv "$WALLPAPER_DIR" "$BACKUP_DIR/backgrounds/wallpaper"
        fi
        git clone --depth 1 "$WALLPAPER_REPO" "$WALLPAPER_DIR"
    else
        log "Existing wallpaper clone found; leaving it as-is"
    fi

    mkdir -p "$HOME/Pictures"
    if [ -L "$HOME/Pictures/Wallpapers" ] && [ "$(readlink -f "$HOME/Pictures/Wallpapers")" = "$(readlink -f "$WALLPAPER_DIR")" ]; then
        return 0
    fi
    backup_path "Pictures/Wallpapers"
    ln -s "$WALLPAPER_DIR" "$HOME/Pictures/Wallpapers"
}

install_background_assets() {
    log "Installing extra background asset"
    mkdir -p "$HOME/.local/share/backgrounds"
    cp -an "$REPO_DIR/assets/backgrounds/." "$HOME/.local/share/backgrounds/"
}

install_state() {
    log "Installing Caelestia scheme state"
    local state_dir="$HOME/.local/state/caelestia"
    local f
    for f in scheme.json sequences.txt state.json; do
        backup_path ".local/state/caelestia/$f"
        mkdir -p "$state_dir"
        cp -a "$REPO_DIR/assets/caelestia-state/$f" "$state_dir/$f"
    done
    chmod 600 "$state_dir/scheme.json"
}

load_dconf() {
    local file="$1"
    local path="$2"
    local data
    if [ ! -s "$file" ]; then
        return 0
    fi
    data="$(sed "s|/home/sachi|$HOME|g" "$file")"
    if [ -n "${DBUS_SESSION_BUS_ADDRESS:-}" ]; then
        printf '%s\n' "$data" | dconf load "$path"
    else
        printf '%s\n' "$data" | dbus-run-session -- dconf load "$path"
    fi
}

install_gnome_dconf() {
    log "Restoring GNOME settings"
    if ! command -v dconf >/dev/null 2>&1; then
        warn "dconf is not installed; skipping GNOME settings"
        return 0
    fi
    load_dconf "$REPO_DIR/gnome/dconf/desktop.ini" "/org/gnome/desktop/"
    load_dconf "$REPO_DIR/gnome/dconf/shell.ini" "/org/gnome/shell/"
    load_dconf "$REPO_DIR/gnome/dconf/mutter.ini" "/org/gnome/mutter/"
    load_dconf "$REPO_DIR/gnome/dconf/nautilus.ini" "/org/gnome/nautilus/"
    load_dconf "$REPO_DIR/gnome/dconf/settings-daemon.ini" "/org/gnome/settings-daemon/"
    load_dconf "$REPO_DIR/gnome/dconf/console.ini" "/org/gnome/Console/"
    load_dconf "$REPO_DIR/gnome/dconf/extensions.ini" "/org/gnome/Extensions/"
    load_dconf "$REPO_DIR/gnome/dconf/tweaks.ini" "/org/gnome/tweaks/"
    load_dconf "$REPO_DIR/gnome/dconf/software.ini" "/org/gnome/software/"
}

enable_services() {
    log "Enabling system services"
    sudo systemctl enable bluetooth.service NetworkManager.service systemd-timesyncd.service gdm.service
    sudo systemctl start bluetooth.service NetworkManager.service systemd-timesyncd.service
}

if [ "$SKIP_PACKAGES" -eq 0 ]; then
    install_packages
fi
install_configs
if [ "$SKIP_WALLPAPERS" -eq 0 ]; then
    install_wallpapers
fi
install_background_assets
install_state
if [ "$SKIP_DCONF" -eq 0 ]; then
    install_gnome_dconf
fi
if [ "$SKIP_SYSTEM" -eq 0 ]; then
    enable_services
fi

log "Done"
if [ -n "$BACKUP_DIR" ]; then
    echo "Replaced files were backed up to: $BACKUP_DIR"
fi

cat <<'EOF'

Next steps:
  1. Reboot, then log into either GNOME or Hyprland (UWSM/Caelestia).
  2. GNOME uses chromatic-waves.png from the wallpaper repo.
  3. To select the saved Caelestia wallpaper after logging into Hyprland:
       caelestia wallpaper -f ~/backgrounds/wallpaper/Fantasy-Autumn.png
EOF
