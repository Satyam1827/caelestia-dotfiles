#!/usr/bin/env bash
set -euo pipefail

REPO_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
WALLPAPER_REPO="https://github.com/mylinuxforwork/wallpaper.git"
WALLPAPER_DIR="$HOME/backgrounds/wallpaper"

SKIP_PACKAGES=0
SKIP_SYSTEM=0
SKIP_DCONF=0
SKIP_WALLPAPERS=0
SKIP_OPENWHISPR=0
ENABLE_LOCATION=0
GPU_MODE="auto"
VA_WALL_MODE="auto"   # auto | on | off
ISLE_MODE="auto"      # auto | on | off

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
  --gpu-mode MODE    GPU profile: auto (default), none, intel, amd, nvidia,
                     or hybrid-intel-nvidia
  --with-va-wall     Force building/installing va-wall (Intel VA-API live wallpaper)
  --skip-va-wall     Skip building/installing va-wall
  --skip-openwhispr  Skip OpenWhispr helper script, keybinds, desktop entries, and udev rule
  --enable-location  Enable GeoClue -> Caelestia weatherLocation timer by default
  --with-isle        Keep Isle GNOME extension enabled in dconf even if not yet installed
  --skip-isle        Disable Isle GNOME extension in dconf
  --skip-packages    Skip pacman/AUR package installation
  --skip-system      Skip enabling system services and installing udev rules
  --skip-dconf       Skip GNOME dconf import
  --skip-wallpapers  Skip cloning the wallpaper repository
  -h, --help         Show this help

Run as a normal user, not root. Existing destination paths are moved to
~/.dotfiles-backup-<timestamp> before being replaced.
EOF
}

while [ "$#" -gt 0 ]; do
    case "$1" in
        --gpu-mode)
            [ "$#" -ge 2 ] || { echo "--gpu-mode requires a value" >&2; exit 1; }
            GPU_MODE="$2"
            shift
            ;;
        --gpu-mode=*)
            GPU_MODE="${1#*=}"
            ;;
        --with-va-wall) VA_WALL_MODE="on" ;;
        --skip-va-wall) VA_WALL_MODE="off" ;;
        --skip-openwhispr) SKIP_OPENWHISPR=1 ;;
        --enable-location) ENABLE_LOCATION=1 ;;
        --with-isle) ISLE_MODE="on" ;;
        --skip-isle) ISLE_MODE="off" ;;
        --skip-packages) SKIP_PACKAGES=1 ;;
        --skip-system) SKIP_SYSTEM=1 ;;
        --skip-dconf) SKIP_DCONF=1 ;;
        --skip-wallpapers) SKIP_WALLPAPERS=1 ;;
        -h|--help) usage; exit 0 ;;
        *) echo "Unknown option: $1" >&2; usage >&2; exit 1 ;;
    esac
    shift
done

case "$GPU_MODE" in
    auto|none|intel|amd|nvidia|hybrid-intel-nvidia) ;;
    *) echo "Invalid --gpu-mode: $GPU_MODE" >&2; usage >&2; exit 1 ;;
esac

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

detect_gpu_mode() {
    local has_intel=0 has_amd=0 has_nvidia=0
    local vfile vendor

    for vfile in /sys/class/drm/card[0-9]*/device/vendor; do
        [ -r "$vfile" ] || continue
        vendor="$(cat "$vfile" 2>/dev/null || true)"
        case "$vendor" in
            0x8086) has_intel=1 ;;
            0x1002) has_amd=1 ;;
            0x10de) has_nvidia=1 ;;
        esac
    done

    if [ "$has_intel" -eq 0 ] && [ "$has_amd" -eq 0 ] && [ "$has_nvidia" -eq 0 ]; then
        if command -v lspci >/dev/null 2>&1; then
            local gpu_lines
            gpu_lines="$(lspci 2>/dev/null | grep -iE 'vga|3d|display' || true)"
            printf '%s\n' "$gpu_lines" | grep -qi 'intel' && has_intel=1 || true
            printf '%s\n' "$gpu_lines" | grep -qiE 'amd|ati|radeon' && has_amd=1 || true
            printf '%s\n' "$gpu_lines" | grep -qi 'nvidia' && has_nvidia=1 || true
        fi
    fi

    if [ "$has_intel" -eq 1 ] && [ "$has_nvidia" -eq 1 ]; then
        echo "hybrid-intel-nvidia"
    elif [ "$has_intel" -eq 1 ]; then
        echo "intel"
    elif [ "$has_amd" -eq 1 ]; then
        echo "amd"
    elif [ "$has_nvidia" -eq 1 ]; then
        echo "nvidia"
    else
        echo "none"
    fi
}

if [ "$GPU_MODE" = "auto" ]; then
    GPU_MODE="$(detect_gpu_mode)"
fi

if [ "$VA_WALL_MODE" = "auto" ]; then
    case "$GPU_MODE" in
        intel|hybrid-intel-nvidia) VA_WALL_MODE="on" ;;
        *) VA_WALL_MODE="off" ;;
    esac
fi

log "Hardware profile: GPU_MODE=$GPU_MODE | va-wall=$VA_WALL_MODE | openwhispr=$([ "$SKIP_OPENWHISPR" -eq 0 ] && echo on || echo off) | location-timer=$([ "$ENABLE_LOCATION" -eq 1 ] && echo enabled || echo disabled)"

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

install_template_file() {
    local src="$1"
    local rel="$2"
    local mode="${3:-644}"
    backup_path "$rel"
    mkdir -p "$(dirname "$HOME/$rel")"
    sed -e "s|__HOME__|$HOME|g" -e "s|__USER__|$USER|g" "$src" > "$HOME/$rel"
    chmod "$mode" "$HOME/$rel"
}

enable_user_unit() {
    local unit="$1"
    local target="$2"
    local wants_dir="$HOME/.config/systemd/user/${target}.wants"
    mkdir -p "$wants_dir"
    ln -sf "../$unit" "$wants_dir/$unit"
}

disable_user_unit() {
    local unit="$1"
    local target="$2"
    rm -f "$HOME/.config/systemd/user/${target}.wants/$unit"
}

detect_primary_output() {
    local out=""
    if command -v hyprctl >/dev/null 2>&1; then
        out="$(hyprctl monitors -j 2>/dev/null | python3 -c "
import json, sys
try:
    mons = json.load(sys.stdin)
    print(mons[0]['name'] if mons else '')
except Exception:
    pass
" || true)"
    fi
    if [ -z "$out" ]; then
        local status_file
        for status_file in /sys/class/drm/card*-*/status; do
            [ -r "$status_file" ] || continue
            if [ "$(cat "$status_file" 2>/dev/null || true)" = "connected" ]; then
                out="$(basename "$(dirname "$status_file")" | sed -E 's/^card[0-9]+-//')"
                break
            fi
        done
    fi
    echo "${out:-eDP-1}"
}

install_packages() {
    log "Upgrading system and installing core native packages"
    sudo pacman -Syu --noconfirm
    local native=()
    mapfile -t native < "$REPO_DIR/packages/pacman.txt"

    case "$GPU_MODE" in
        intel)
            local gpu_pkgs=()
            mapfile -t gpu_pkgs < "$REPO_DIR/packages/gpu-intel.txt"
            native+=("${gpu_pkgs[@]}")
            ;;
        amd)
            local gpu_pkgs=()
            mapfile -t gpu_pkgs < "$REPO_DIR/packages/gpu-amd.txt"
            native+=("${gpu_pkgs[@]}")
            ;;
        nvidia)
            native+=("nvidia-open")
            ;;
        hybrid-intel-nvidia)
            local intel_pkgs=() nvidia_pkgs=()
            mapfile -t intel_pkgs < "$REPO_DIR/packages/gpu-intel.txt"
            mapfile -t nvidia_pkgs < "$REPO_DIR/packages/gpu-nvidia.txt"
            native+=("${intel_pkgs[@]}" "${nvidia_pkgs[@]}")
            ;;
        none)
            log "No dedicated/known GPU selected; skipping GPU-specific driver packages"
            ;;
    esac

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
    local aur=()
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
        ".config/htop"
        ".config/hypr"
        ".config/i3"
        ".config/kitty"
        ".config/micro"
        ".config/mpv"
        ".config/networkmanager-dmenu"
        ".config/nvtop"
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
        ".config/systemd/user/caelestia-location.service"
        ".config/systemd/user/caelestia-location.timer"
        ".local/bin/next-wallpaper"
        ".local/bin/pss"
        ".local/bin/caelestia-location"
        ".local/bin/caelestia-location-update"
        ".local/share/applications"
        ".local/share/gnome-shell/extensions"
    )

    local rel
    for rel in "${paths[@]}"; do
        install_path "$rel"
    done

    # Rewrite bookmarks path for target user
    if [ -f "$HOME/.config/gtk-3.0/bookmarks" ]; then
        sed -i "s|/home/sachi|$HOME|g" "$HOME/.config/gtk-3.0/bookmarks"
    fi

    # Personalize Caelestia shell.json and remove va-wall action when disabled
    if [ -f "$HOME/.config/caelestia/shell.json" ]; then
        python3 - "$HOME/.config/caelestia/shell.json" "$HOME" "$USER" "$VA_WALL_MODE" <<'PY'
import json, sys
from pathlib import Path

path, home, user, vw_mode = Path(sys.argv[1]), sys.argv[2], sys.argv[3], sys.argv[4]
data = json.loads(path.read_text())
actions = data.get("launcher", {}).get("actions", [])
new_actions = []
for act in actions:
    if vw_mode != "on" and act.get("name") == "va-wall":
        continue
    cmd = act.get("command", [])
    act["command"] = [
        c.replace("__HOME__", home).replace("__USER__", user)
        for c in cmd
    ]
    new_actions.append(act)
if "launcher" in data and "actions" in data["launcher"]:
    data["launcher"]["actions"] = new_actions
path.write_text(json.dumps(data, indent=4) + "\n")
PY
        chmod 600 "$HOME/.config/caelestia/shell.json"
    fi

    chmod 755 \
        "$HOME/.local/bin/next-wallpaper" \
        "$HOME/.local/bin/pss" \
        "$HOME/.local/bin/caelestia-location" \
        "$HOME/.local/bin/caelestia-location-update"

    # Optional AI CLI desktop entries (only if installed on target machine)
    if [ -x "$HOME/.local/bin/agy" ]; then
        install_template_file "$REPO_DIR/assets/optional-apps/agy.desktop" ".local/share/applications/agy.desktop" 644
    fi
    if [ -x "$HOME/.opencode/bin/opencode" ]; then
        install_template_file "$REPO_DIR/assets/optional-apps/opencode.desktop" ".local/share/applications/opencode.desktop" 644
    fi

    # GeoClue weatherLocation timer (disabled by default unless requested)
    if [ "$ENABLE_LOCATION" -eq 1 ]; then
        mkdir -p "$HOME/.local/state/caelestia-location"
        touch "$HOME/.local/state/caelestia-location/enabled"
        enable_user_unit "caelestia-location.timer" "timers.target"
    else
        disable_user_unit "caelestia-location.timer" "timers.target"
    fi
}

install_gpu_extras() {
    case "$GPU_MODE" in
        hybrid-intel-nvidia)
            log "Configuring Intel + NVIDIA hybrid graphics helpers"
            mkdir -p "$HOME/.config/hypr/hyprland" "$HOME/.local/bin" "$HOME/.config/btop" "$HOME/.local/share/applications"
            cp -a "$REPO_DIR/assets/gpu/env-hybrid-intel-nvidia.lua" "$HOME/.config/hypr/hyprland/env-gpu.lua"
            local helper
            for helper in btop-gpu mpvpaper prime-run; do
                backup_path ".local/bin/$helper"
                cp -a "$REPO_DIR/assets/gpu/bin/$helper" "$HOME/.local/bin/$helper"
                chmod 755 "$HOME/.local/bin/$helper"
            done
            backup_path ".config/btop/btop-gpu.conf"
            cp -a "$REPO_DIR/assets/gpu/btop-gpu.conf" "$HOME/.config/btop/btop-gpu.conf"
            install_template_file "$REPO_DIR/assets/gpu/btop-gpu.desktop" ".local/share/applications/btop-gpu.desktop" 644
            # Keep plain btop iGPU-only so opening it doesn't wake the dGPU
            if [ -f "$HOME/.config/btop/btop.conf" ]; then
                sed -i \
                    -e 's|^shown_boxes = .*|shown_boxes = "mem net proc"|' \
                    -e 's|^shown_gpus = .*|shown_gpus = "intel"|' \
                    "$HOME/.config/btop/btop.conf"
            fi
            ;;
        intel)
            log "Configuring Intel iGPU VA-API hints (no dedicated GPU)"
            mkdir -p "$HOME/.config/hypr/hyprland"
            cp -a "$REPO_DIR/assets/gpu/env-intel.lua" "$HOME/.config/hypr/hyprland/env-gpu.lua"
            if [ -f "$HOME/.config/btop/btop.conf" ]; then
                sed -i 's|^shown_gpus = .*|shown_gpus = "intel"|' "$HOME/.config/btop/btop.conf"
            fi
            ;;
        amd)
            log "Configuring AMD graphics profile (no Intel Vulkan pin)"
            rm -f "$HOME/.config/hypr/hyprland/env-gpu.lua"
            if [ -f "$HOME/.config/btop/btop.conf" ]; then
                sed -i 's|^shown_gpus = .*|shown_gpus = "amd"|' "$HOME/.config/btop/btop.conf"
            fi
            ;;
        nvidia|none)
            log "Keeping GPU-agnostic Hyprland environment ($GPU_MODE)"
            rm -f "$HOME/.config/hypr/hyprland/env-gpu.lua"
            ;;
    esac
}

install_va_wall() {
    if [ "$VA_WALL_MODE" != "on" ]; then
        log "Skipping va-wall (GPU_MODE=$GPU_MODE, --skip-va-wall or non-Intel GPU)"
        disable_user_unit "va-wall.service" "graphical-session.target"
        return 0
    fi

    log "Installing va-wall configs and building release binary"
    local cmd
    for cmd in cargo pkg-config wayland-scanner cc; do
        if ! command -v "$cmd" >/dev/null 2>&1; then
            warn "missing build tool '$cmd'; skipping va-wall build"
            return 0
        fi
    done

    if ! pkg-config --exists libva libva-drm libdrm libavformat libavcodec libavutil wayland-client 2>/dev/null; then
        warn "missing libva/ffmpeg/wayland development libraries; skipping va-wall build"
        return 0
    fi

    local build_dir
    build_dir="$(mktemp -d)"
    cp -a "$REPO_DIR/assets/va-wall/." "$build_dir/"
    if (cd "$build_dir" && cargo build --release); then
        backup_path ".local/bin/va-wall"
        mkdir -p "$HOME/.local/bin"
        install -m 755 "$build_dir/target/release/va-wall" "$HOME/.local/bin/va-wall"
        rm -rf "$build_dir"
    else
        rm -rf "$build_dir"
        warn "va-wall build failed; skipping va-wall activation"
        return 0
    fi

    local primary_output
    primary_output="$(detect_primary_output)"
    install_template_file "$REPO_DIR/assets/va-wall-extra/config.conf" ".config/va-wall/config.conf" 644
    sed -i "s|^output = .*|output = $primary_output|" "$HOME/.config/va-wall/config.conf"
    install_template_file "$REPO_DIR/assets/va-wall-extra/rules.conf" ".config/va-wall/rules.conf" 644
    install_template_file "$REPO_DIR/assets/va-wall-extra/va-wall.service" ".config/systemd/user/va-wall.service" 644
    install_template_file "$REPO_DIR/assets/va-wall-extra/va-wall.desktop" ".local/share/applications/va-wall.desktop" 644
    backup_path ".local/share/icons/hicolor/scalable/apps/va-wall.svg"
    mkdir -p "$HOME/.local/share/icons/hicolor/scalable/apps"
    cp -a "$REPO_DIR/assets/va-wall-extra/va-wall.svg" "$HOME/.local/share/icons/hicolor/scalable/apps/va-wall.svg"
    enable_user_unit "va-wall.service" "graphical-session.target"
}

install_openwhispr() {
    if [ "$SKIP_OPENWHISPR" -eq 1 ]; then
        log "Skipping OpenWhispr assets (--skip-openwhispr)"
        return 0
    fi

    log "Installing OpenWhispr helper, keybinds, desktop entries, and icon"
    backup_path ".local/bin/openwhispr-toggle"
    mkdir -p "$HOME/.local/bin"
    cp -a "$REPO_DIR/assets/openwhispr/openwhispr-toggle" "$HOME/.local/bin/openwhispr-toggle"
    chmod 755 "$HOME/.local/bin/openwhispr-toggle"

    backup_path ".config/hypr/openwhispr-binds.lua"
    mkdir -p "$HOME/.config/hypr"
    cp -a "$REPO_DIR/assets/openwhispr/openwhispr-binds.lua" "$HOME/.config/hypr/openwhispr-binds.lua"

    local appimage
    appimage="$(find "$HOME/Downloads" -maxdepth 1 -name 'OpenWhispr-*.AppImage' -type f 2>/dev/null | sort -V | tail -n 1 || true)"
    local desk
    for desk in openwhispr.desktop openwhispr-url-handler.desktop; do
        install_template_file "$REPO_DIR/assets/openwhispr/$desk" ".local/share/applications/$desk" 644
        if [ -n "$appimage" ]; then
            sed -i "s|^Exec=.*|Exec=$appimage %U|" "$HOME/.local/share/applications/$desk"
        fi
    done

    backup_path ".local/share/icons/hicolor/256x256/apps/open-whispr.png"
    mkdir -p "$HOME/.local/share/icons/hicolor/256x256/apps"
    cp -a "$REPO_DIR/assets/openwhispr/open-whispr.png" "$HOME/.local/share/icons/hicolor/256x256/apps/open-whispr.png"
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
    if [ "$path" = "/org/gnome/shell/" ]; then
        local enable_isle=0
        case "$ISLE_MODE" in
            on) enable_isle=1 ;;
            off) enable_isle=0 ;;
            auto) [ -d "$HOME/.local/share/gnome-shell/extensions/isle@zickrian.github.io" ] && enable_isle=1 || enable_isle=0 ;;
        esac
        if [ "$enable_isle" -eq 0 ]; then
            data="$(printf '%s\n' "$data" | sed -E "s/, 'isle@zickrian\\.github\\.io'//g; s/'isle@zickrian\\.github\\.io', //g; s/'isle@zickrian\\.github\\.io'//g")"
        fi
    fi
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
    local svcs=(bluetooth.service NetworkManager.service systemd-timesyncd.service gdm.service)
    case "$GPU_MODE" in
        nvidia|hybrid-intel-nvidia)
            svcs+=(nvidia-suspend.service nvidia-resume.service nvidia-hibernate.service)
            ;;
    esac
    sudo systemctl enable "${svcs[@]}"
    sudo systemctl start bluetooth.service NetworkManager.service systemd-timesyncd.service

    if [ "$SKIP_OPENWHISPR" -eq 0 ] && [ -f "$REPO_DIR/assets/udev/99-uinput.rules" ]; then
        log "Installing uinput udev rule for Wayland dictation/paste"
        sudo install -m 644 "$REPO_DIR/assets/udev/99-uinput.rules" /etc/udev/rules.d/99-uinput.rules
        sudo udevadm control --reload-rules || true
        sudo udevadm trigger || true
    fi
}

update_icon_cache() {
    if command -v gtk-update-icon-cache >/dev/null 2>&1 && [ -d "$HOME/.local/share/icons/hicolor" ]; then
        gtk-update-icon-cache -f -t "$HOME/.local/share/icons/hicolor" >/dev/null 2>&1 || true
    fi
}

if [ "$SKIP_PACKAGES" -eq 0 ]; then
    install_packages
fi
install_configs
install_gpu_extras
install_va_wall
install_openwhispr
update_icon_cache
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

cat <<EOF

Hardware profile applied:
  GPU mode:       $GPU_MODE
  va-wall:        $VA_WALL_MODE
  OpenWhispr:     $([ "$SKIP_OPENWHISPR" -eq 0 ] && echo "installed (AppImage not bundled)" || echo "skipped")
  Location timer: $([ "$ENABLE_LOCATION" -eq 1 ] && echo "enabled" || echo "installed disabled (run: caelestia-location on)")

Next steps:
  1. Reboot, then log into either GNOME or Hyprland (UWSM/Caelestia).
  2. GNOME uses city-rain.png from the wallpaper repo.
  3. To select the saved Caelestia wallpaper after logging into Hyprland:
       caelestia wallpaper -f ~/backgrounds/wallpaper/symmetry-in-the-stillness.jpg
  4. Optional extras not bundled as large binaries:
     - OpenWhispr: place OpenWhispr-*.AppImage (chmod +x) in ~/Downloads/
       and add your user to 'input' group for Wayland paste: sudo usermod -aG input $USER
     - Isle GNOME extension (notch/island): install from https://github.com/zickrian/isle
       (your saved Isle dconf settings are already preloaded).
     - GeoClue weather location: run 'caelestia-location on' to enable auto-pinning.
EOF
