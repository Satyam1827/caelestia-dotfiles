#!/usr/bin/env bash
set -euo pipefail

REPO_DIR="$(cd -- "$(dirname -- "${BASH_SOURCE[0]}")" && pwd)"
WALLPAPER_REPO="https://github.com/mylinuxforwork/wallpaper.git"
STARTER_VIDEOS_URL="https://github.com/Satyam1827/caelestia-dotfiles/releases/download/wallpapers-v1/starter-videos.tar.gz"
DEFAULT_STATIC_WALLPAPER_DIR="$HOME/backgrounds/wallpaper"
DEFAULT_LIVE_WALLPAPER_DIR="$HOME/Videos/Wallpapers"
FALLBACK_BG_NAME="2026-07-08-21-53-11-wallhaven-q2klwq.jpg"

# Option defaults (populated by CLI flags and/or interactive wizard)
NON_INTERACTIVE=0
SKIP_PACKAGES=0
SKIP_BOOTLOADER_PKGS="auto"  # auto | 0 | 1
SKIP_SYSTEM=0
SKIP_DCONF=0
SKIP_WALLPAPERS=0
STATIC_WALLPAPER_ACTION="auto" # auto | clone | existing | skip
WALLPAPER_DIR="$DEFAULT_STATIC_WALLPAPER_DIR"
LIVE_WALLPAPER_DIR="$DEFAULT_LIVE_WALLPAPER_DIR"
VA_WALL_OUTPUT=""
SKIP_OPENWHISPR=0
OPENWHISPR_APPIMAGE=""
INSTALL_ISLE=0
INSTALL_OPENWHISPR=0
INSTALL_OPENCODE=0
DOWNLOAD_STARTER_VIDEOS=0
ADD_INPUT_GROUP=0
ENABLE_LOCATION=0
GPU_MODE="auto"       # auto | none | intel | amd | nvidia | hybrid-intel-nvidia
VA_WALL_MODE="auto"   # auto | on | off
ISLE_MODE="auto"      # auto | on | off
BROWSER_MODE="auto"   # auto | zen | brave | firefox | keep
GIT_MODE="skip"       # skip | custom | repo
GIT_USER_NAME=""
GIT_USER_EMAIL=""
FACE_MODE="skip"      # skip | custom | repo
FACE_PATH=""

# CLI explicitness tracking (so wizard respects explicit flags)
EXPLICIT_WALLPAPER_DIR=0
EXPLICIT_LIVE_WALLPAPER_DIR=0
EXPLICIT_SKIP_WALLPAPERS=0
EXPLICIT_GPU_MODE=0
EXPLICIT_VA_WALL_MODE=0
EXPLICIT_SKIP_OPENWHISPR=0
EXPLICIT_SKIP_PACKAGES=0
EXPLICIT_SKIP_DCONF=0
EXPLICIT_BROWSER=0
EXPLICIT_GIT_SKIP=0
EXPLICIT_FACE_SKIP=0

# Colors (enabled only on TTY without NO_COLOR)
C_RESET="" C_BOLD="" C_DIM="" C_ACCENT="" C_OK="" C_WARN="" C_ERR=""
setup_colors() {
    if [ -t 1 ] && [ -z "${NO_COLOR:-}" ]; then
        C_RESET=$'\033[0m'
        C_BOLD=$'\033[1m'
        C_DIM=$'\033[2m'
        C_ACCENT=$'\033[38;5;211m'
        C_OK=$'\033[32m'
        C_WARN=$'\033[33m'
        C_ERR=$'\033[31m'
    fi
}

log() {
    printf '\n%s==>%s %s%s%s\n' "$C_ACCENT" "$C_RESET" "$C_BOLD" "$*" "$C_RESET"
}

info() {
    printf '    %s%s%s\n' "$C_DIM" "$*" "$C_RESET"
}

warn() {
    printf '%swarning:%s %s\n' "$C_WARN" "$C_RESET" "$*" >&2
}

is_interactive() {
    [ "$NON_INTERACTIVE" -eq 0 ] && [ -t 0 ] && [ -t 1 ]
}

usage() {
    cat <<'EOF'
Usage: ./install.sh [options]

When run in an interactive terminal without -y/--yes, a friendly setup wizard
walks you through paths and options (press Enter to accept each default).

Options:
  -y, --yes                  Non-interactive mode using detected defaults + flags
  --gpu-mode MODE            GPU profile: auto (default), none, intel, amd,
                             nvidia, or hybrid-intel-nvidia
  --wallpaper-dir PATH       Use an existing static wallpaper folder (skips 1.5 GB clone)
  --skip-wallpapers          Skip cloning the static wallpaper repository
  --live-wallpaper-dir PATH  Folder for va-wall live video wallpapers
                             (default: ~/Videos/Wallpapers)
  --va-wall-output NAME      Target monitor output for va-wall (e.g. eDP-1, HDMI-A-1)
  --with-va-wall             Force building/installing va-wall (Intel VA-API)
  --skip-va-wall             Skip building/installing va-wall
  --download-starter-videos  Download starter live videos (~179 MB) if folder is empty
  --openwhispr-appimage PATH Path to OpenWhispr-*.AppImage
  --skip-openwhispr          Skip OpenWhispr helper, keybinds, desktop entries, udev rule
  --install-openwhispr       Download latest OpenWhispr AppImage from GitHub Releases
  --add-input-group          Add current user to 'input' group (for OpenWhispr Wayland paste)
  --install-isle             Download & install Isle GNOME extension via official get.sh
  --install-opencode         Install opencode from Arch extra repository via pacman
  --browser NAME             Default browser: zen, brave, firefox, or keep
  --enable-location          Enable GeoClue -> Caelestia weatherLocation timer
  --with-isle                Keep Isle GNOME extension enabled in dconf
  --skip-isle                Disable Isle GNOME extension in dconf
  --skip-git-config          Leave existing ~/.gitconfig untouched (default)
  --skip-face                Leave existing ~/.face untouched (default)
  --skip-packages            Skip pacman/AUR package installation
  --skip-bootloader-pkgs     Exclude linux, grub, efibootmgr, os-prober when installing
  --skip-system              Skip enabling system services and udev rules
  --skip-dconf               Skip GNOME dconf import
  -h, --help                 Show this help

Run as a normal user, not root. Existing destination paths are moved to
~/.dotfiles-backup-<timestamp> before being replaced.
EOF
}

while [ "$#" -gt 0 ]; do
    case "$1" in
        -y|--yes) NON_INTERACTIVE=1 ;;
        --gpu-mode)
            [ "$#" -ge 2 ] || { echo "--gpu-mode requires a value" >&2; exit 1; }
            GPU_MODE="$2"; EXPLICIT_GPU_MODE=1; shift ;;
        --gpu-mode=*)
            GPU_MODE="${1#*=}"; EXPLICIT_GPU_MODE=1 ;;
        --wallpaper-dir)
            [ "$#" -ge 2 ] || { echo "--wallpaper-dir requires a value" >&2; exit 1; }
            WALLPAPER_DIR="$2"; STATIC_WALLPAPER_ACTION="existing"; EXPLICIT_WALLPAPER_DIR=1; shift ;;
        --wallpaper-dir=*)
            WALLPAPER_DIR="${1#*=}"; STATIC_WALLPAPER_ACTION="existing"; EXPLICIT_WALLPAPER_DIR=1 ;;
        --live-wallpaper-dir)
            [ "$#" -ge 2 ] || { echo "--live-wallpaper-dir requires a value" >&2; exit 1; }
            LIVE_WALLPAPER_DIR="$2"; EXPLICIT_LIVE_WALLPAPER_DIR=1; shift ;;
        --live-wallpaper-dir=*)
            LIVE_WALLPAPER_DIR="${1#*=}"; EXPLICIT_LIVE_WALLPAPER_DIR=1 ;;
        --va-wall-output)
            [ "$#" -ge 2 ] || { echo "--va-wall-output requires a value" >&2; exit 1; }
            VA_WALL_OUTPUT="$2"; shift ;;
        --va-wall-output=*)
            VA_WALL_OUTPUT="${1#*=}" ;;
        --openwhispr-appimage)
            [ "$#" -ge 2 ] || { echo "--openwhispr-appimage requires a value" >&2; exit 1; }
            OPENWHISPR_APPIMAGE="$2"; shift ;;
        --openwhispr-appimage=*)
            OPENWHISPR_APPIMAGE="${1#*=}" ;;
        --browser)
            [ "$#" -ge 2 ] || { echo "--browser requires a value" >&2; exit 1; }
            BROWSER_MODE="$2"; EXPLICIT_BROWSER=1; shift ;;
        --browser=*)
            BROWSER_MODE="${1#*=}"; EXPLICIT_BROWSER=1 ;;
        --with-va-wall) VA_WALL_MODE="on"; EXPLICIT_VA_WALL_MODE=1 ;;
        --skip-va-wall) VA_WALL_MODE="off"; EXPLICIT_VA_WALL_MODE=1 ;;
        --download-starter-videos) DOWNLOAD_STARTER_VIDEOS=1 ;;
        --skip-openwhispr) SKIP_OPENWHISPR=1; EXPLICIT_SKIP_OPENWHISPR=1 ;;
        --install-openwhispr) INSTALL_OPENWHISPR=1 ;;
        --add-input-group) ADD_INPUT_GROUP=1 ;;
        --install-isle) INSTALL_ISLE=1 ;;
        --install-opencode) INSTALL_OPENCODE=1 ;;
        --enable-location) ENABLE_LOCATION=1 ;;
        --with-isle) ISLE_MODE="on" ;;
        --skip-isle) ISLE_MODE="off" ;;
        --skip-git-config) GIT_MODE="skip"; EXPLICIT_GIT_SKIP=1 ;;
        --skip-face) FACE_MODE="skip"; EXPLICIT_FACE_SKIP=1 ;;
        --skip-packages) SKIP_PACKAGES=1; EXPLICIT_SKIP_PACKAGES=1 ;;
        --skip-bootloader-pkgs) SKIP_BOOTLOADER_PKGS=1 ;;
        --skip-system) SKIP_SYSTEM=1 ;;
        --skip-dconf) SKIP_DCONF=1; EXPLICIT_SKIP_DCONF=1 ;;
        --skip-wallpapers)
            SKIP_WALLPAPERS=1; STATIC_WALLPAPER_ACTION="skip"; EXPLICIT_SKIP_WALLPAPERS=1 ;;
        -h|--help) usage; exit 0 ;;
        *) echo "Unknown option: $1" >&2; usage >&2; exit 1 ;;
    esac
    shift
done

case "$GPU_MODE" in
    auto|none|intel|amd|nvidia|hybrid-intel-nvidia) ;;
    *) echo "Invalid --gpu-mode: $GPU_MODE" >&2; usage >&2; exit 1 ;;
esac

case "$BROWSER_MODE" in
    auto|zen|brave|firefox|keep) ;;
    *) echo "Invalid --browser: $BROWSER_MODE (expected zen, brave, firefox, or keep)" >&2; exit 1 ;;
esac

if [ "$(id -u)" -eq 0 ]; then
    echo "Run this script as a normal user, not as root." >&2
    exit 1
fi

if [ ! -f /etc/arch-release ]; then
    echo "This installer targets Arch Linux." >&2
    exit 1
fi

setup_colors

expand_path() {
    local p="$1"
    # Strip trailing slash unless path is "/"
    while [ "${#p}" -gt 1 ] && [ "${p%/}" != "$p" ]; do
        p="${p%/}"
    done
    case "$p" in
        "~") printf '%s\n' "$HOME" ;;
        "~/"*) printf '%s/%s\n' "$HOME" "${p#~/}" ;;
        *) printf '%s\n' "$p" ;;
    esac
}

WALLPAPER_DIR="$(expand_path "$WALLPAPER_DIR")"
LIVE_WALLPAPER_DIR="$(expand_path "$LIVE_WALLPAPER_DIR")"
[ -n "$OPENWHISPR_APPIMAGE" ] && OPENWHISPR_APPIMAGE="$(expand_path "$OPENWHISPR_APPIMAGE")"

count_images() {
    local d="$1"
    [ -d "$d" ] || { echo 0; return 0; }
    find "$d" -type f \( -iname '*.jpg' -o -iname '*.jpeg' -o -iname '*.png' -o -iname '*.webp' \) 2>/dev/null | wc -l
}

count_videos() {
    local d="$1"
    [ -d "$d" ] || { echo 0; return 0; }
    find "$d" -type f \( -iname '*.mp4' -o -iname '*.mkv' -o -iname '*.webm' -o -iname '*.mov' -o -iname '*.avi' \) 2>/dev/null | wc -l
}

first_image_in() {
    local d="$1"
    [ -d "$d" ] || return 0
    find "$d" -type f \( -iname '*.jpg' -o -iname '*.jpeg' -o -iname '*.png' -o -iname '*.webp' \) 2>/dev/null | sort | head -n 1 || true
}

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

detect_all_outputs() {
    local list=""
    if command -v hyprctl >/dev/null 2>&1; then
        list="$(hyprctl monitors -j 2>/dev/null | python3 -c "
import json, sys
try:
    for m in json.load(sys.stdin):
        print(m['name'])
except Exception:
    pass
" || true)"
    fi
    if [ -z "$list" ]; then
        local status_file
        for status_file in /sys/class/drm/card*-*/status; do
            [ -r "$status_file" ] || continue
            if [ "$(cat "$status_file" 2>/dev/null || true)" = "connected" ]; then
                basename "$(dirname "$status_file")" | sed -E 's/^card[0-9]+-//'
            fi
        done | sort -u
    else
        printf '%s\n' "$list"
    fi
}

detect_primary_output() {
    local first
    first="$(detect_all_outputs | head -n 1 || true)"
    echo "${first:-eDP-1}"
}

detect_openwhispr_appimage() {
    find "$HOME/Downloads" -maxdepth 1 -name 'OpenWhispr-*.AppImage' -type f 2>/dev/null | sort -V | tail -n 1 || true
}

# --- Pure-Bash Interactive Prompt Helpers (Readline Tab-completion) ---

prompt_yes_no() {
    local question="$1"
    local default="${2:-y}"
    local hint="[Y/n]"
    [ "$default" = "n" ] && hint="[y/N]"
    local reply=""
    while true; do
        printf '%s?%s %s %s%s%s ' "$C_ACCENT" "$C_RESET" "$question" "$C_DIM" "$hint" "$C_RESET"
        IFS= read -r reply || { reply=""; }
        reply="${reply:-$default}"
        case "${reply,,}" in
            y|yes) return 0 ;;
            n|no) return 1 ;;
            *) printf '  %sPlease answer y or n.%s\n' "$C_WARN" "$C_RESET" ;;
        esac
    done
}

# Sets global CHOICE_INDEX (1-based)
prompt_choice() {
    local question="$1"
    local default_idx="$2"
    shift 2
    local options=("$@")
    local count="${#options[@]}"
    printf '\n%s?%s %s%s%s\n' "$C_ACCENT" "$C_RESET" "$C_BOLD" "$question" "$C_RESET"
    local i
    for ((i = 0; i < count; i++)); do
        local num=$((i + 1))
        if [ "$num" -eq "$default_idx" ]; then
            printf '  %s[%d]%s %s %s(default)%s\n' "$C_OK" "$num" "$C_RESET" "${options[$i]}" "$C_DIM" "$C_RESET"
        else
            printf '  %s[%d]%s %s\n' "$C_DIM" "$num" "$C_RESET" "${options[$i]}"
        fi
    done
    local reply=""
    while true; do
        printf '  %sSelect [1-%d, Enter=%d]:%s ' "$C_DIM" "$count" "$default_idx" "$C_RESET"
        IFS= read -r reply || { reply=""; }
        reply="${reply:-$default_idx}"
        if [[ "$reply" =~ ^[0-9]+$ ]] && [ "$reply" -ge 1 ] && [ "$reply" -le "$count" ]; then
            CHOICE_INDEX="$reply"
            return 0
        fi
        printf '  %sEnter a number between 1 and %d.%s\n' "$C_WARN" "$count" "$C_RESET"
    done
}

# Sets global PROMPTED_PATH
prompt_path() {
    local label="$1"
    local default_val="$2"
    local kind="$3"         # dir | file
    local media_hint="${4:-}" # images | videos | ""
    local allow_create="${5:-no}"
    local input=""
    while true; do
        printf '  %s%s%s %s(Tab completes paths)%s\n' "$C_BOLD" "$label" "$C_RESET" "$C_DIM" "$C_RESET"
        IFS= read -e -i "$default_val" -p "  > " input || { input="$default_val"; }
        input="$(expand_path "${input:-$default_val}")"
        if [ "$kind" = "dir" ]; then
            if [ -d "$input" ]; then
                if [ "$media_hint" = "images" ]; then
                    local n
                    n="$(count_images "$input")"
                    printf '  %sFound %s image(s) in %s%s\n' "$([ "$n" -gt 0 ] && echo "$C_OK" || echo "$C_WARN")" "$n" "$input" "$C_RESET"
                    if [ "$n" -eq 0 ] && ! prompt_yes_no "No images found there. Use this folder anyway?" "n"; then
                        continue
                    fi
                elif [ "$media_hint" = "videos" ]; then
                    local n
                    n="$(count_videos "$input")"
                    printf '  %sFound %s video(s) in %s%s\n' "$([ "$n" -gt 0 ] && echo "$C_OK" || echo "$C_WARN")" "$n" "$input" "$C_RESET"
                fi
                PROMPTED_PATH="$input"
                return 0
            elif [ "$allow_create" = "yes" ]; then
                if prompt_yes_no "Folder '$input' does not exist. Create it?" "y"; then
                    PROMPTED_PATH="$input"
                    return 0
                fi
            else
                printf '  %sFolder not found: %s%s\n' "$C_WARN" "$input" "$C_RESET"
            fi
        else
            if [ -f "$input" ]; then
                PROMPTED_PATH="$input"
                return 0
            else
                printf '  %sFile not found: %s%s\n' "$C_WARN" "$input" "$C_RESET"
            fi
        fi
    done
}

# Resolve auto-detected defaults before wizard / install
DETECTED_GPU="$(detect_gpu_mode)"
[ "$GPU_MODE" = "auto" ] && GPU_MODE="$DETECTED_GPU"

DETECTED_OUTPUTS=()
mapfile -t DETECTED_OUTPUTS < <(detect_all_outputs)
[ -z "$VA_WALL_OUTPUT" ] && VA_WALL_OUTPUT="${DETECTED_OUTPUTS[0]:-eDP-1}"

DETECTED_APPIMAGE="$(detect_openwhispr_appimage)"
[ -z "$OPENWHISPR_APPIMAGE" ] && OPENWHISPR_APPIMAGE="$DETECTED_APPIMAGE"

if [ "$SKIP_BOOTLOADER_PKGS" = "auto" ]; then
    if [ -d /boot/grub ]; then
        SKIP_BOOTLOADER_PKGS=0
    else
        SKIP_BOOTLOADER_PKGS=1
    fi
fi

if [ "$STATIC_WALLPAPER_ACTION" = "auto" ]; then
    if [ -d "$WALLPAPER_DIR" ] && [ "$(count_images "$WALLPAPER_DIR")" -gt 0 ]; then
        STATIC_WALLPAPER_ACTION="existing"
    else
        STATIC_WALLPAPER_ACTION="clone"
    fi
fi

if [ "$VA_WALL_MODE" = "auto" ]; then
    case "$GPU_MODE" in
        intel|hybrid-intel-nvidia) VA_WALL_MODE="on" ;;
        *) VA_WALL_MODE="off" ;;
    esac
fi

if [ "$BROWSER_MODE" = "auto" ]; then
    if [ -f "$HOME/.config/mimeapps.list" ]; then
        BROWSER_MODE="keep"
    else
        BROWSER_MODE="zen"
    fi
fi

run_wizard() {
    local img_count
    img_count="$(count_images "$DEFAULT_STATIC_WALLPAPER_DIR")"
    printf '\n%s╔══════════════════════════════════════════════════════════════╗%s\n' "$C_ACCENT" "$C_RESET"
    printf '%s║%s  %sCaelestia + GNOME Arch Dotfiles — Setup Wizard%s              %s║%s\n' "$C_ACCENT" "$C_RESET" "$C_BOLD" "$C_RESET" "$C_ACCENT" "$C_RESET"
    printf '%s╚══════════════════════════════════════════════════════════════╝%s\n' "$C_ACCENT" "$C_RESET"
    printf '  User / Home:       %s (%s)\n' "$USER" "$HOME"
    printf '  Detected GPU:      %s\n' "$DETECTED_GPU"
    printf '  Detected displays: %s\n' "${DETECTED_OUTPUTS[*]:-none detected (will use eDP-1)}"
    printf '  Existing walls:    %s (%s image(s))\n' "$DEFAULT_STATIC_WALLPAPER_DIR" "$img_count"
    printf '  GRUB detected:     %s\n' "$([ -d /boot/grub ] && echo yes || echo 'no (will offer to skip grub/linux packages)')"
    printf '  OpenWhispr found:  %s\n' "${DETECTED_APPIMAGE:-not found in ~/Downloads}"
    printf '  FDM installed:     %s\n' "$([ -x /opt/freedownloadmanager/fdm ] && echo yes || echo 'no (autostart will be skipped)')"

    prompt_choice "Choose setup mode" 1 \
        "Express (smart defaults + choose wallpaper folder)" \
        "Custom (configure GPU, live wallpapers, browser, git, avatar, extras)"
    local custom=0
    [ "$CHOICE_INDEX" -eq 2 ] && custom=1

    # Step 1: Static wallpapers (always asked unless explicitly set via CLI)
    if [ "$EXPLICIT_WALLPAPER_DIR" -eq 0 ] && [ "$EXPLICIT_SKIP_WALLPAPERS" -eq 0 ]; then
        if [ "$img_count" -gt 0 ]; then
            prompt_choice "Static wallpapers" 1 \
                "Keep existing folder: $DEFAULT_STATIC_WALLPAPER_DIR ($img_count images)" \
                "Use a different local wallpaper folder" \
                "Skip static wallpapers for now (keeps single fallback image)"
            case "$CHOICE_INDEX" in
                1) STATIC_WALLPAPER_ACTION="existing"; WALLPAPER_DIR="$DEFAULT_STATIC_WALLPAPER_DIR"; SKIP_WALLPAPERS=0 ;;
                2) STATIC_WALLPAPER_ACTION="existing"; prompt_path "Path to your static wallpaper folder:" "$HOME/Pictures" "dir" "images" "no"; WALLPAPER_DIR="$PROMPTED_PATH"; SKIP_WALLPAPERS=0 ;;
                3) STATIC_WALLPAPER_ACTION="skip"; SKIP_WALLPAPERS=1 ;;
            esac
        else
            prompt_choice "Static wallpapers (no wallpaper pack found yet)" 1 \
                "Download recommended pack (~1.5 GB, mylinuxforwork/wallpaper)" \
                "Use my own existing local wallpaper folder" \
                "Skip for now (keeps single bundled fallback image)"
            case "$CHOICE_INDEX" in
                1) STATIC_WALLPAPER_ACTION="clone"; WALLPAPER_DIR="$DEFAULT_STATIC_WALLPAPER_DIR"; SKIP_WALLPAPERS=0 ;;
                2) STATIC_WALLPAPER_ACTION="existing"; prompt_path "Path to your static wallpaper folder:" "$HOME/Pictures" "dir" "images" "no"; WALLPAPER_DIR="$PROMPTED_PATH"; SKIP_WALLPAPERS=0 ;;
                3) STATIC_WALLPAPER_ACTION="skip"; SKIP_WALLPAPERS=1 ;;
            esac
        fi
    fi

    if [ "$custom" -eq 1 ]; then
        # Step 2: GPU profile
        if [ "$EXPLICIT_GPU_MODE" -eq 0 ]; then
            local gpu_opts=("hybrid-intel-nvidia" "intel" "amd" "nvidia" "none")
            local gpu_default=1 i
            for ((i = 0; i < ${#gpu_opts[@]}; i++)); do
                [ "${gpu_opts[$i]}" = "$GPU_MODE" ] && gpu_default=$((i + 1))
            done
            prompt_choice "GPU profile (low-end / no dGPU = intel, amd, or none)" "$gpu_default" \
                "hybrid-intel-nvidia (Intel iGPU + NVIDIA dGPU laptop)" \
                "intel (Intel iGPU only — low power, no dGPU)" \
                "amd (AMD iGPU/dGPU)" \
                "nvidia (NVIDIA desktop dGPU only)" \
                "none (VM / software rendering / skip GPU drivers)"
            GPU_MODE="${gpu_opts[$((CHOICE_INDEX - 1))]}"
            if [ "$EXPLICIT_VA_WALL_MODE" -eq 0 ]; then
                case "$GPU_MODE" in
                    intel|hybrid-intel-nvidia) VA_WALL_MODE="on" ;;
                    *) VA_WALL_MODE="off" ;;
                esac
            fi
        fi

        # Step 3: Live video wallpapers (va-wall)
        if [ "$EXPLICIT_VA_WALL_MODE" -eq 0 ]; then
            local vw_def="n"
            [ "$VA_WALL_MODE" = "on" ] && vw_def="y"
            if prompt_yes_no "Build & enable va-wall live video wallpapers (best on Intel VA-API)?" "$vw_def"; then
                VA_WALL_MODE="on"
            else
                VA_WALL_MODE="off"
            fi
        fi

        if [ "$VA_WALL_MODE" = "on" ] && [ "$EXPLICIT_LIVE_WALLPAPER_DIR" -eq 0 ]; then
            prompt_path "Folder for live video wallpapers (.mp4/.mkv/.webm):" "$LIVE_WALLPAPER_DIR" "dir" "videos" "yes"
            LIVE_WALLPAPER_DIR="$PROMPTED_PATH"
        fi

        if [ "$VA_WALL_MODE" = "on" ] && [ "$(count_videos "$LIVE_WALLPAPER_DIR")" -eq 0 ] && [ "$DOWNLOAD_STARTER_VIDEOS" -eq 0 ]; then
            printf '  %sSource: %s (~179 MB: cozy cat, cozy store, anime girl)%s\n' "$C_DIM" "$STARTER_VIDEOS_URL" "$C_RESET"
            if prompt_yes_no "No videos in $LIVE_WALLPAPER_DIR. Download starter live videos now?" "n"; then
                DOWNLOAD_STARTER_VIDEOS=1
            fi
        fi

        if [ "$VA_WALL_MODE" = "on" ] && [ "${#DETECTED_OUTPUTS[@]}" -gt 1 ]; then
            prompt_choice "Target monitor for va-wall live wallpapers" 1 "${DETECTED_OUTPUTS[@]}"
            VA_WALL_OUTPUT="${DETECTED_OUTPUTS[$((CHOICE_INDEX - 1))]}"
        fi

        # Step 4: Packages & bootloader safety
        if [ "$EXPLICIT_SKIP_PACKAGES" -eq 0 ]; then
            if prompt_yes_no "Run pacman -Syu and install packages (~200 native + 22 AUR)?" "y"; then
                SKIP_PACKAGES=0
                local bl_def="n"
                [ "$SKIP_BOOTLOADER_PKGS" -eq 1 ] && bl_def="y"
                if prompt_yes_no "Skip kernel/bootloader packages (linux, grub, efibootmgr, os-prober)?" "$bl_def"; then
                    SKIP_BOOTLOADER_PKGS=1
                else
                    SKIP_BOOTLOADER_PKGS=0
                fi
            else
                SKIP_PACKAGES=1
            fi
        fi

        # Step 5: OpenWhispr voice dictation
        if [ "$EXPLICIT_SKIP_OPENWHISPR" -eq 0 ]; then
            if prompt_yes_no "Install OpenWhispr voice-dictation helper & keybinds (AppImage not bundled)?" "y"; then
                SKIP_OPENWHISPR=0
                if [ -n "$DETECTED_APPIMAGE" ]; then
                    if prompt_yes_no "Use detected AppImage ($DETECTED_APPIMAGE)?" "y"; then
                        OPENWHISPR_APPIMAGE="$DETECTED_APPIMAGE"
                    else
                        prompt_path "Path to OpenWhispr AppImage:" "$DETECTED_APPIMAGE" "file" "" "no"
                        OPENWHISPR_APPIMAGE="$PROMPTED_PATH"
                    fi
                elif prompt_yes_no "Do you already have an OpenWhispr AppImage somewhere on this PC?" "n"; then
                    prompt_path "Path to OpenWhispr AppImage:" "$HOME/Downloads" "file" "" "no"
                    OPENWHISPR_APPIMAGE="$PROMPTED_PATH"
                elif [ "$INSTALL_OPENWHISPR" -eq 0 ]; then
                    printf '  %sSource: latest x86_64 AppImage from https://github.com/OpenWhispr/openwhispr/releases (~550 MB)%s\n' "$C_DIM" "$C_RESET"
                    if prompt_yes_no "Download OpenWhispr AppImage into ~/Downloads now?" "n"; then
                        INSTALL_OPENWHISPR=1
                    fi
                fi
                if ! id -nG "$USER" 2>/dev/null | tr ' ' '\n' | grep -qx 'input'; then
                    printf '  %sCommand: sudo usermod -aG input %s (takes effect after logout/reboot)%s\n' "$C_DIM" "$USER" "$C_RESET"
                    if prompt_yes_no "Add $USER to the 'input' group for OpenWhispr Wayland paste?" "n"; then
                        ADD_INPUT_GROUP=1
                    fi
                fi
            else
                SKIP_OPENWHISPR=1
            fi
        fi

        # Step 5b: Optional extra app downloads (all opt-in, exact command shown)
        if [ ! -d "$HOME/.local/share/gnome-shell/extensions/isle@zickrian.github.io" ] && [ "$INSTALL_ISLE" -eq 0 ]; then
            printf '\n  %sOptional: Isle GNOME extension (notch/island, ~38 MB)%s\n' "$C_BOLD" "$C_RESET"
            printf '  %sCommand: curl -fsSL https://raw.githubusercontent.com/zickrian/isle/main/get.sh | bash%s\n' "$C_DIM" "$C_RESET"
            if prompt_yes_no "Download & install Isle GNOME extension now?" "n"; then
                INSTALL_ISLE=1
            fi
        fi

        if ! command -v opencode >/dev/null 2>&1 && [ ! -x "$HOME/.opencode/bin/opencode" ] && [ "$INSTALL_OPENCODE" -eq 0 ]; then
            printf '\n  %sOptional: OpenCode AI coding agent (Arch extra repo)%s\n' "$C_BOLD" "$C_RESET"
            printf '  %sCommand: sudo pacman -S --needed --noconfirm opencode%s\n' "$C_DIM" "$C_RESET"
            if prompt_yes_no "Install OpenCode now?" "n"; then
                INSTALL_OPENCODE=1
            fi
        fi

        # Step 6: Default browser
        if [ "$EXPLICIT_BROWSER" -eq 0 ]; then
            local b_def=1
            [ "$BROWSER_MODE" = "keep" ] && b_def=4
            [ "$BROWSER_MODE" = "brave" ] && b_def=2
            [ "$BROWSER_MODE" = "firefox" ] && b_def=3
            prompt_choice "Default web browser (mimeapps.list)" "$b_def" \
                "Zen Browser (zen.desktop)" \
                "Brave (brave-browser.desktop)" \
                "Firefox (firefox.desktop)" \
                "Keep existing browser defaults"
            case "$CHOICE_INDEX" in
                1) BROWSER_MODE="zen" ;;
                2) BROWSER_MODE="brave" ;;
                3) BROWSER_MODE="firefox" ;;
                4) BROWSER_MODE="keep" ;;
            esac
        fi

        # Step 7: GNOME dconf & Isle
        if [ "$EXPLICIT_SKIP_DCONF" -eq 0 ]; then
            if prompt_yes_no "Apply GNOME desktop settings (dconf)?" "y"; then
                SKIP_DCONF=0
            else
                SKIP_DCONF=1
            fi
        fi

        # Step 8: Weather location timer
        if prompt_yes_no "Enable GeoClue auto weather location timer for Caelestia?" "n"; then
            ENABLE_LOCATION=1
        else
            ENABLE_LOCATION=0
        fi

        # Step 9: Personal .gitconfig
        if [ "$EXPLICIT_GIT_SKIP" -eq 0 ]; then
            prompt_choice "Git identity (~/.gitconfig)" 1 \
                "Keep existing ~/.gitconfig / skip (recommended)" \
                "Enter my Git name and email" \
                "Copy repo's ~/.gitconfig"
            case "$CHOICE_INDEX" in
                1) GIT_MODE="skip" ;;
                2)
                    GIT_MODE="custom"
                    IFS= read -r -p "  Git user.name:  " GIT_USER_NAME || true
                    IFS= read -r -p "  Git user.email: " GIT_USER_EMAIL || true
                    if [ -z "$GIT_USER_NAME" ] || [ -z "$GIT_USER_EMAIL" ]; then
                        warn "blank name or email; keeping existing ~/.gitconfig"
                        GIT_MODE="skip"
                    fi
                    ;;
                3) GIT_MODE="repo" ;;
            esac
        fi

        # Step 10: Personal avatar (.face)
        if [ "$EXPLICIT_FACE_SKIP" -eq 0 ]; then
            prompt_choice "Profile avatar (~/.face)" 1 \
                "Keep existing ~/.face / skip (recommended)" \
                "Pick my own image file" \
                "Copy repo's avatar image"
            case "$CHOICE_INDEX" in
                1) FACE_MODE="skip" ;;
                2)
                    FACE_MODE="custom"
                    prompt_path "Path to your avatar image (.png/.jpg):" "$HOME/Pictures" "file" "" "no"
                    FACE_PATH="$PROMPTED_PATH"
                    ;;
                3) FACE_MODE="repo" ;;
            esac
        fi
    else
        # Express mode: if va-wall is on, still let user notice its video folder cleanly
        if [ "$VA_WALL_MODE" = "on" ] && [ "$EXPLICIT_LIVE_WALLPAPER_DIR" -eq 0 ] && [ ! -d "$LIVE_WALLPAPER_DIR" ]; then
            LIVE_WALLPAPER_DIR="$DEFAULT_LIVE_WALLPAPER_DIR"
        fi
    fi

    # Final pre-flight summary before making ANY changes
    printf '\n%s┌──────────────────────────────────────────────────────────────┐%s\n' "$C_ACCENT" "$C_RESET"
    printf '%s│%s  %sInstallation Summary%s                                        %s│%s\n' "$C_ACCENT" "$C_RESET" "$C_BOLD" "$C_RESET" "$C_ACCENT" "$C_RESET"
    printf '%s└──────────────────────────────────────────────────────────────┘%s\n' "$C_ACCENT" "$C_RESET"
    printf '  GPU profile:        %s\n' "$GPU_MODE"
    printf '  Packages:           %s\n' "$([ "$SKIP_PACKAGES" -eq 0 ] && echo "install (skip grub/linux pkgs: $([ "$SKIP_BOOTLOADER_PKGS" -eq 1 ] && echo yes || echo no))" || echo skipped)"
    printf '  Static wallpapers:  %s' "$STATIC_WALLPAPER_ACTION"
    [ "$STATIC_WALLPAPER_ACTION" != "skip" ] && printf ' -> %s' "$WALLPAPER_DIR"
    printf '\n'
    printf '  va-wall (video):    %s' "$VA_WALL_MODE"
    [ "$VA_WALL_MODE" = "on" ] && printf ' -> %s (output: %s)' "$LIVE_WALLPAPER_DIR" "$VA_WALL_OUTPUT"
    printf '\n'
    printf '  OpenWhispr helper:  %s' "$([ "$SKIP_OPENWHISPR" -eq 0 ] && echo on || echo skipped)"
    [ "$SKIP_OPENWHISPR" -eq 0 ] && [ -n "$OPENWHISPR_APPIMAGE" ] && printf ' (%s)' "$OPENWHISPR_APPIMAGE"
    [ "$INSTALL_OPENWHISPR" -eq 1 ] && printf ' [will download latest AppImage]'
    [ "$ADD_INPUT_GROUP" -eq 1 ] && printf ' [+input group]'
    printf '\n'
    printf '  Optional downloads: isle=%s | opencode=%s | openwhispr-appimage=%s\n' \
        "$([ "$INSTALL_ISLE" -eq 1 ] && echo yes || echo no)" \
        "$([ "$INSTALL_OPENCODE" -eq 1 ] && echo yes || echo no)" \
        "$([ "$INSTALL_OPENWHISPR" -eq 1 ] && echo yes || echo no)"
    printf '  Default browser:    %s\n' "$BROWSER_MODE"
    printf '  GNOME dconf:        %s\n' "$([ "$SKIP_DCONF" -eq 0 ] && echo apply || echo skipped)"
    printf '  Weather location:   %s\n' "$([ "$ENABLE_LOCATION" -eq 1 ] && echo enabled || echo 'disabled (run: caelestia-location on)')"
    printf '  Git identity:       %s\n' "$GIT_MODE"
    printf '  Avatar (~/.face):   %s\n' "$FACE_MODE"
    printf '  System services:    %s\n' "$([ "$SKIP_SYSTEM" -eq 0 ] && echo enable || echo skipped)"
    printf '  %sReplaced files are backed up to ~/.dotfiles-backup-<timestamp>%s\n\n' "$C_DIM" "$C_RESET"

    if ! prompt_yes_no "Proceed with installation?" "y"; then
        echo "Cancelled. No changes were made."
        exit 0
    fi
}

if is_interactive; then
    run_wizard
fi

if [ "$SKIP_PACKAGES" -eq 0 ] || [ "$SKIP_SYSTEM" -eq 0 ]; then
    if ! command -v sudo >/dev/null 2>&1; then
        echo "sudo is required for package installation and service setup." >&2
        exit 1
    fi
fi

log "Applying profile: GPU_MODE=$GPU_MODE | va-wall=$VA_WALL_MODE | static-walls=$STATIC_WALLPAPER_ACTION | openwhispr=$([ "$SKIP_OPENWHISPR" -eq 0 ] && echo on || echo off)"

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
    python3 - "$src" "$HOME/$rel" "$HOME" "$USER" <<'PY'
import sys
from pathlib import Path
src, dst, home, user = Path(sys.argv[1]), Path(sys.argv[2]), sys.argv[3], sys.argv[4]
dst.write_text(src.read_text().replace("__HOME__", home).replace("__USER__", user))
PY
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

resolve_gnome_wallpaper() {
    local candidate="$WALLPAPER_DIR/city-rain.png"
    if [ "$STATIC_WALLPAPER_ACTION" != "skip" ] && [ -f "$candidate" ]; then
        echo "$candidate"
        return 0
    fi
    if [ "$STATIC_WALLPAPER_ACTION" != "skip" ] && [ -d "$WALLPAPER_DIR" ]; then
        local first
        first="$(first_image_in "$WALLPAPER_DIR")"
        if [ -n "$first" ]; then
            echo "$first"
            return 0
        fi
    fi
    echo "$HOME/.local/share/backgrounds/$FALLBACK_BG_NAME"
}

resolve_caelestia_wallpaper() {
    local candidate="$WALLPAPER_DIR/symmetry-in-the-stillness.jpg"
    if [ "$STATIC_WALLPAPER_ACTION" != "skip" ] && [ -f "$candidate" ]; then
        echo "$candidate"
        return 0
    fi
    if [ "$STATIC_WALLPAPER_ACTION" != "skip" ] && [ -d "$WALLPAPER_DIR" ]; then
        local first
        first="$(first_image_in "$WALLPAPER_DIR")"
        if [ -n "$first" ]; then
            echo "$first"
            return 0
        fi
    fi
    echo "$HOME/.local/share/backgrounds/$FALLBACK_BG_NAME"
}

apply_browser_mime() {
    local mime_file="$HOME/.config/mimeapps.list"
    if [ "$BROWSER_MODE" = "keep" ]; then
        if [ ! -e "$mime_file" ]; then
            cp -a "$REPO_DIR/home/.config/mimeapps.list" "$mime_file"
        fi
        return 0
    fi
    install_path ".config/mimeapps.list"
    local desktop_id="zen.desktop"
    case "$BROWSER_MODE" in
        zen) desktop_id="zen.desktop" ;;
        brave) desktop_id="brave-browser.desktop" ;;
        firefox) desktop_id="firefox.desktop" ;;
    esac
    python3 - "$mime_file" "$desktop_id" <<'PY'
import re, sys
from pathlib import Path
p = Path(sys.argv[1])
bid = sys.argv[2]
lines = []
for line in p.read_text().splitlines():
    if re.match(r"^(x-scheme-handler/(http|https|chrome|about|unknown)|application/xhtml\+xml|text/html|application/x-extension-[a-z]+)=", line):
        key = line.split("=", 1)[0]
        if p.read_text().find("[Added Associations]") != -1 and lines and "[Added Associations]" in lines:
            lines.append(f"{key}={bid};")
        else:
            lines.append(f"{key}={bid}")
    else:
        lines.append(line)
p.write_text("\n".join(lines) + "\n")
PY
}

install_packages() {
    log "Upgrading system and installing core native packages"
    sudo pacman -Syu --noconfirm
    local raw_native=() native=() pkg
    mapfile -t raw_native < "$REPO_DIR/packages/pacman.txt"
    for pkg in "${raw_native[@]}"; do
        [ -z "$pkg" ] && continue
        if [ "$SKIP_BOOTLOADER_PKGS" -eq 1 ]; then
            case "$pkg" in
                linux|grub|efibootmgr|os-prober) continue ;;
            esac
        fi
        native+=("$pkg")
    done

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
        ".config/alacritty"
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

    # Autostart entries (skip FDM.desktop if Free Download Manager isn't installed)
    mkdir -p "$HOME/.config/autostart"
    if [ -f "$REPO_DIR/home/.config/autostart/org.gnome.clocks.desktop" ]; then
        cp -a "$REPO_DIR/home/.config/autostart/org.gnome.clocks.desktop" "$HOME/.config/autostart/org.gnome.clocks.desktop"
    fi
    if [ -x /opt/freedownloadmanager/fdm ] && [ -f "$REPO_DIR/home/.config/autostart/FDM.desktop" ]; then
        cp -a "$REPO_DIR/home/.config/autostart/FDM.desktop" "$HOME/.config/autostart/FDM.desktop"
    else
        info "Skipping FDM.desktop autostart (/opt/freedownloadmanager/fdm not found)"
    fi

    # Personal gitconfig handling
    case "$GIT_MODE" in
        repo)
            install_path ".gitconfig"
            ;;
        custom)
            git config --file "$HOME/.gitconfig" user.name "$GIT_USER_NAME"
            git config --file "$HOME/.gitconfig" user.email "$GIT_USER_EMAIL"
            ;;
        skip)
            info "Keeping existing ~/.gitconfig untouched"
            ;;
    esac

    # Personal avatar handling
    case "$FACE_MODE" in
        repo)
            install_path ".face"
            ;;
        custom)
            if [ -f "$FACE_PATH" ]; then
                backup_path ".face"
                cp -a "$FACE_PATH" "$HOME/.face"
            else
                warn "avatar file not found: $FACE_PATH"
            fi
            ;;
        skip)
            info "Keeping existing ~/.face untouched"
            ;;
    esac

    # Default browser MIME associations
    apply_browser_mime

    # Rewrite bookmarks path for target user
    if [ -f "$HOME/.config/gtk-3.0/bookmarks" ]; then
        python3 - "$HOME/.config/gtk-3.0/bookmarks" "$HOME" <<'PY'
import sys
from pathlib import Path
p, home = Path(sys.argv[1]), sys.argv[2]
p.write_text(p.read_text().replace("/home/sachi", home))
PY
    fi

    # Configure next-wallpaper with user's chosen static wallpaper folder
    if [ -f "$HOME/.local/bin/next-wallpaper" ]; then
        python3 - "$HOME/.local/bin/next-wallpaper" "$WALLPAPER_DIR" <<'PY'
import re, sys
from pathlib import Path
p, wdir = Path(sys.argv[1]), sys.argv[2]
text = re.sub(r'^WALLPAPER_DIR=.*$', f'WALLPAPER_DIR="{wdir}"', p.read_text(), count=1, flags=re.M)
p.write_text(text)
PY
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
    local opencode_bin=""
    if [ -x "$HOME/.opencode/bin/opencode" ]; then
        opencode_bin="$HOME/.opencode/bin/opencode"
    elif command -v opencode >/dev/null 2>&1; then
        opencode_bin="$(command -v opencode)"
    fi
    if [ -n "$opencode_bin" ]; then
        backup_path ".local/share/applications/opencode.desktop"
        mkdir -p "$HOME/.local/share/applications"
        python3 - "$REPO_DIR/assets/optional-apps/opencode.desktop" "$HOME/.local/share/applications/opencode.desktop" "$opencode_bin" <<'PY'
import sys
from pathlib import Path
src, dst, ocb = Path(sys.argv[1]), Path(sys.argv[2]), sys.argv[3]
dst.write_text(src.read_text().replace("__OPENCODE_BIN__", ocb))
PY
        chmod 644 "$HOME/.local/share/applications/opencode.desktop"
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

    mkdir -p "$LIVE_WALLPAPER_DIR"
    if [ "$DOWNLOAD_STARTER_VIDEOS" -eq 1 ]; then
        if [ "$(count_videos "$LIVE_WALLPAPER_DIR")" -gt 0 ]; then
            info "Starter videos skipped (folder already has video files)"
        elif command -v curl >/dev/null 2>&1 && command -v tar >/dev/null 2>&1; then
            log "Downloading starter live videos (~179 MB) into $LIVE_WALLPAPER_DIR"
            local tmp_tar
            tmp_tar="$(mktemp --suffix=.tar.gz)"
            if curl -fL --progress-bar "$STARTER_VIDEOS_URL" -o "$tmp_tar"; then
                tar -xzf "$tmp_tar" -C "$LIVE_WALLPAPER_DIR" || warn "failed to extract starter videos"
            else
                warn "starter video download failed; continuing without sample videos"
            fi
            rm -f "$tmp_tar"
        else
            warn "curl or tar missing; skipping starter videos"
        fi
    fi
    install_template_file "$REPO_DIR/assets/va-wall-extra/config.conf" ".config/va-wall/config.conf" 644
    python3 - "$HOME/.config/va-wall/config.conf" "$LIVE_WALLPAPER_DIR" "$VA_WALL_OUTPUT" <<'PY'
import re, sys
from pathlib import Path
p, wdir, out = Path(sys.argv[1]), sys.argv[2], sys.argv[3]
text = p.read_text()
text = re.sub(r'^wallpaper_dir = .*$', f'wallpaper_dir = {wdir}', text, count=1, flags=re.M)
text = re.sub(r'^output = .*$', f'output = {out}', text, count=1, flags=re.M)
p.write_text(text)
PY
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

    if [ -n "$OPENWHISPR_APPIMAGE" ]; then
        mkdir -p "$HOME/.config"
        printf '%s\n' "$OPENWHISPR_APPIMAGE" > "$HOME/.config/openwhispr-appimage-path"
    fi

    local desk
    for desk in openwhispr.desktop openwhispr-url-handler.desktop; do
        install_template_file "$REPO_DIR/assets/openwhispr/$desk" ".local/share/applications/$desk" 644
        if [ -n "$OPENWHISPR_APPIMAGE" ]; then
            python3 - "$HOME/.local/share/applications/$desk" "$OPENWHISPR_APPIMAGE" <<'PY'
import re, sys
from pathlib import Path
p, app = Path(sys.argv[1]), sys.argv[2]
p.write_text(re.sub(r'^Exec=.*$', f'Exec={app} %U', p.read_text(), count=1, flags=re.M))
PY
        fi
    done

    backup_path ".local/share/icons/hicolor/256x256/apps/open-whispr.png"
    mkdir -p "$HOME/.local/share/icons/hicolor/256x256/apps"
    cp -a "$REPO_DIR/assets/openwhispr/open-whispr.png" "$HOME/.local/share/icons/hicolor/256x256/apps/open-whispr.png"
}

install_wallpapers() {
    case "$STATIC_WALLPAPER_ACTION" in
        clone)
            log "Cloning wallpapers into $WALLPAPER_DIR (about 1.5 GB)"
            mkdir -p "$(dirname "$WALLPAPER_DIR")"
            if [ ! -d "$WALLPAPER_DIR/.git" ]; then
                if [ -e "$WALLPAPER_DIR" ]; then
                    ensure_backup_dir
                    mkdir -p "$BACKUP_DIR/backgrounds"
                    mv "$WALLPAPER_DIR" "$BACKUP_DIR/backgrounds/$(basename "$WALLPAPER_DIR")"
                fi
                git clone --depth 1 "$WALLPAPER_REPO" "$WALLPAPER_DIR"
            else
                info "Existing wallpaper clone found; leaving it as-is"
            fi
            ;;
        existing)
            log "Using existing static wallpaper folder: $WALLPAPER_DIR"
            ;;
        skip)
            log "Skipping static wallpaper pack (bundled fallback wallpaper will be installed)"
            return 0
            ;;
    esac

    if [ -d "$WALLPAPER_DIR" ]; then
        mkdir -p "$HOME/Pictures"
        if [ -L "$HOME/Pictures/Wallpapers" ] && [ "$(readlink -f "$HOME/Pictures/Wallpapers")" = "$(readlink -f "$WALLPAPER_DIR")" ]; then
            return 0
        fi
        backup_path "Pictures/Wallpapers"
        ln -s "$WALLPAPER_DIR" "$HOME/Pictures/Wallpapers"
    fi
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
    local gnome_wall gnome_lock
    gnome_wall="$(resolve_gnome_wallpaper)"
    gnome_lock="$WALLPAPER_DIR/cyberpunk.png"
    [ -f "$gnome_lock" ] || gnome_lock="$gnome_wall"

    data="$(python3 - "$file" "$HOME" "$gnome_wall" "$gnome_lock" <<'PY'
import re, sys
from pathlib import Path
src, home, gwall, glock = Path(sys.argv[1]), sys.argv[2], sys.argv[3], sys.argv[4]
text = src.read_text().replace("/home/sachi", home)
if src.name == "desktop.ini":
    # Update [background] and [screensaver] picture-uri dynamically to real existing files
    section = ""
    out = []
    for line in text.splitlines():
        m = re.match(r"^\[(.*)\]$", line)
        if m:
            section = m.group(1)
            out.append(line)
            continue
        if section == "background" and line.startswith("picture-uri="):
            out.append(f"picture-uri='file://{gwall}'")
        elif section == "background" and line.startswith("picture-uri-dark="):
            out.append(f"picture-uri-dark='file://{gwall}'")
        elif section == "screensaver" and line.startswith("picture-uri="):
            out.append(f"picture-uri='file://{glock}'")
        else:
            out.append(line)
    text = "\n".join(out) + "\n"
print(text, end="")
PY
)"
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

resolve_openwhispr_release() {
    python3 - <<'PY'
import json, sys, urllib.request
url = "https://api.github.com/repos/OpenWhispr/openwhispr/releases/latest"
req = urllib.request.Request(url, headers={"Accept": "application/vnd.github+json", "User-Agent": "caelestia-dotfiles-installer"})
try:
    with urllib.request.urlopen(req, timeout=15) as resp:
        data = json.load(resp)
except Exception as e:
    print(f"ERROR:{e}")
    sys.exit(0)
for asset in data.get("assets", []):
    name = asset.get("name", "")
    if name.endswith(".AppImage") and "x86_64" in name:
        size_mb = asset.get("size", 0) / (1024 * 1024)
        print(f"{name}\t{asset.get('browser_download_url', '')}\t{size_mb:.1f}")
        sys.exit(0)
print("ERROR:no matching x86_64 AppImage asset found in latest release")
PY
}

install_openwhispr_app() {
    [ "$INSTALL_OPENWHISPR" -eq 1 ] || return 0
    if ! command -v curl >/dev/null 2>&1; then
        warn "curl not found; skipping OpenWhispr AppImage download"
        return 0
    fi
    log "Resolving latest OpenWhispr AppImage release"
    local info
    info="$(resolve_openwhispr_release)"
    if [[ "$info" == ERROR:* ]] || [ -z "$info" ]; then
        warn "could not resolve OpenWhispr release (${info#ERROR:}); skipping download"
        return 0
    fi
    local asset_name asset_url asset_mb dest
    IFS=$'\t' read -r asset_name asset_url asset_mb <<< "$info"
    mkdir -p "$HOME/Downloads"
    dest="$HOME/Downloads/$asset_name"
    info "Downloading $asset_name (${asset_mb} MiB) from $asset_url"
    if curl -fL --progress-bar "$asset_url" -o "$dest.part"; then
        mv "$dest.part" "$dest"
        chmod 755 "$dest"
        OPENWHISPR_APPIMAGE="$dest"
        info "Downloaded OpenWhispr to $dest"
    else
        rm -f "$dest.part"
        warn "OpenWhispr download failed; continuing without AppImage"
    fi
}

install_isle_app() {
    [ "$INSTALL_ISLE" -eq 1 ] || return 0
    if [ -d "$HOME/.local/share/gnome-shell/extensions/isle@zickrian.github.io" ]; then
        info "Isle extension already installed; skipping download"
        return 0
    fi
    if ! command -v curl >/dev/null 2>&1; then
        warn "curl not found; skipping Isle installation"
        return 0
    fi
    log "Installing Isle GNOME extension via official script"
    if curl -fsSL https://raw.githubusercontent.com/zickrian/isle/main/get.sh | bash; then
        info "Isle installation finished (log out and back in for GNOME Wayland to load it)"
    else
        warn "Isle installer failed; continuing without Isle"
    fi
}

install_opencode_app() {
    [ "$INSTALL_OPENCODE" -eq 1 ] || return 0
    if command -v opencode >/dev/null 2>&1 || [ -x "$HOME/.opencode/bin/opencode" ]; then
        info "OpenCode already installed; skipping"
        return 0
    fi
    if ! command -v sudo >/dev/null 2>&1; then
        warn "sudo not found; skipping OpenCode installation"
        return 0
    fi
    log "Installing OpenCode from Arch extra repository"
    if sudo pacman -S --needed --noconfirm opencode; then
        info "OpenCode installed"
    else
        warn "OpenCode install failed; continuing"
    fi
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

    if [ "$ADD_INPUT_GROUP" -eq 1 ]; then
        if ! id -nG "$USER" 2>/dev/null | tr ' ' '\n' | grep -qx 'input'; then
            log "Adding $USER to 'input' group (re-login required)"
            sudo usermod -aG input "$USER" || warn "failed to add $USER to 'input' group"
        fi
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
install_opencode_app
install_openwhispr_app
install_isle_app
install_configs
install_gpu_extras
install_va_wall
install_openwhispr
update_icon_cache
install_wallpapers
install_background_assets
install_state
if [ "$SKIP_DCONF" -eq 0 ]; then
    install_gnome_dconf
fi
if [ "$SKIP_SYSTEM" -eq 0 ]; then
    enable_services
fi

CHOSEN_GNOME_WALL="$(resolve_gnome_wallpaper)"
CHOSEN_CAELESTIA_WALL="$(resolve_caelestia_wallpaper)"

log "Done"
if [ -n "$BACKUP_DIR" ]; then
    echo "Replaced files were backed up to: $BACKUP_DIR"
fi

cat <<EOF

Profile applied:
  GPU mode:          $GPU_MODE
  Static wallpapers: $STATIC_WALLPAPER_ACTION$([ "$STATIC_WALLPAPER_ACTION" != "skip" ] && printf ' (%s)' "$WALLPAPER_DIR")
  va-wall:           $VA_WALL_MODE$([ "$VA_WALL_MODE" = "on" ] && printf ' (%s, output: %s)' "$LIVE_WALLPAPER_DIR" "$VA_WALL_OUTPUT")
  Default browser:   $BROWSER_MODE
  OpenWhispr:        $([ "$SKIP_OPENWHISPR" -eq 0 ] && echo "installed${OPENWHISPR_APPIMAGE:+ ($OPENWHISPR_APPIMAGE)}" || echo "skipped")
  Location timer:    $([ "$ENABLE_LOCATION" -eq 1 ] && echo "enabled" || echo "installed disabled (run: caelestia-location on)")

Next steps:
  1. Reboot, then log into either GNOME or Hyprland (UWSM/Caelestia).
  2. GNOME wallpaper target: $CHOSEN_GNOME_WALL
  3. To apply the Caelestia wallpaper after logging into Hyprland:
       caelestia wallpaper -f "$CHOSEN_CAELESTIA_WALL"
  4. Optional extras not bundled as large binaries:
     - OpenWhispr: place OpenWhispr-*.AppImage (chmod +x) in ~/Downloads/
       (or re-run with --openwhispr-appimage /path/to/AppImage) and add your
       user to 'input' group for Wayland paste: sudo usermod -aG input $USER
     - Isle GNOME extension (notch/island): install from https://github.com/zickrian/isle
       (your saved Isle dconf settings are already preloaded).
     - GeoClue weather location: run 'caelestia-location on' to enable auto-pinning.
EOF
