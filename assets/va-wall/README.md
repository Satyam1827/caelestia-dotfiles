# va-wall

A tiny, zero-copy live wallpaper engine for **Hyprland / wlroots** built in **Rust** with a minimal C bridge to `libva`, `libav*`, and `wayland-client`.

**Why it exists:** Unlike `mpvpaper` (which runs video scaling and color conversion on heavy 3D shaders via `libmpv`/OpenGL), `va-wall` decodes on Intel **Video Decode (`vcs0`)**, scales + color-converts on the dedicated **VeBox/SFC (`vecs0`)** engine, and hands opaque `XRGB8888` **DMA-BUF** frames straight to Hyprland — keeping **`va-wall` at `0.0%` 3D (`rcs0`)** and **`0%` NVIDIA dGPU usage**.

---

## Features

- **Hardware-native zero-copy pipeline** — Intel VA-API (`iHD`) decode (`vcs0`) → VeBox/SFC scaling & BT.709/BT.601→sRGB conversion (`vecs0`) → `zwp_linux_dmabuf_v1` (`XRGB8888`) → `wlr-layer-shell` `bottom` layer (level `1`, so it always renders above `caelestia-background` on level `0` and below all windows/panels; pass `--layer bg` to override).
- **Zero OpenGL / EGL / Vulkan / CUDA / NVIDIA links** — your RTX dGPU stays `suspended`.
- **Smart 3-tier dynamic FPS** (Hyprland):
  - **Blank workspace** (`0` windows) → **native video FPS** (`blank_fps = 0`, customizable)
  - **Translucent apps only** (`foot`, `kitty`, `Alacritty`, etc.) → **`24 fps` default** (customizable globally or per video, true 1× real-time frame-dropping)
  - **Opaque / unlisted apps, fullscreen/maximized windows, or `hyprlock`** (`zen`, `ytm-rs`, `btop`, etc.) → **`0 fps` (fully paused)**
  - Configurable **mixed-workspace** (`any_opaque` / `majority`), **unlisted-app** (`opaque` / `translucent`), **frame-pacing** (`drop` / `slow`), and **on-battery** (`rules` / `cap_24` / `pause`) policies.
- **Smooth 60 fps hardware transitions** — `random` (non-repeating per switch), `crossfade`, `fade` (through black), `fade-in`, `wipe-left`, `wipe-right`, and `none`. Uses pre-decoded outgoing/incoming surfaces and a dedicated `vpp_trans_ctx` so steady-state playback stays locked at **`0.0%` 3D (`rcs0`)**.
- **Caelestia integration**:
  - **Dynamic theme sync** — extracts colors from the active live video using Caelestia's own utilities without touching `~/.local/state/caelestia/wallpaper/path.txt`; snaps back automatically if the static wallpaper changes behind a running live video, and restores the static wallpaper's theme when `va-wall` stops or sync is disabled.
  - **Single `.va-wall` launcher action** — opens a `fuzzel --dmenu` popup (`wofi` fallback) with `Start`/`Stop`, **only** `Pause Playlist` or `Resume Playlist` depending on live state, and `Open Manager`.
- **Playlist engine** — auto-rotating slideshow, **pause/resume playlist** (freezes rotation while keeping video playing), non-repeating Fisher–Yates **shuffle**, **loop all / loop one**, **next / prev / jump / search**, **favorites** (`fav` / `fav-only`), non-destructive **exclude / restore**, **per-video translucent FPS overrides**, and state persistence across restarts.
- **Live VeBox color balance** — adjust brightness, contrast, saturation, and hue on the fly with **0% extra 3D cost**.
- **Full-screen interactive TUI (`va-wall cli`)** — opens in `kitty` from your app launcher or `SUPER + ALT + W` with 4 live tabs (`Playlist`, `Windows & Rules`, `Settings & FPS`, `Color (VeBox)`), header-only video inspector + heavy 4K60/high-bitrate badges, and an interactive folder browser. Use `va-wall cli --simple` for a plain line prompt.
- **Desktop notifications** — optional `notify-send` toasts for global shortcut actions.
- **Auto-start** via `systemd --user` (`va-wall.service`).
- **Tiny footprint** — zero external Rust crates, **`658 KB`** stripped release binary (`v0.9.0`).

---

## Quick Start

### Open the interactive manager
Search for **`va-wall`** in your app launcher (opens in **`kitty`**), press **`SUPER + ALT + W`**, or run:
```bash
va-wall cli            # full-screen 4-tab TUI
va-wall cli --simple   # plain line-prompt fallback
```

### TUI Tabs & Keys
- **`1 Playlist`** — `↑↓`/`jk` move (live **Video Info** strip shows native fps, resolution, codec, duration, size, bitrate, translucent FPS, and **`⚠ HEAVY 4K60` / `⚠ HIGH BITRATE`** badge), `Enter` play, **`x`** exclude video, **`X`** view/restore excluded, **`c`** per-video translucent FPS override (`[30fps]` badge), **`D`** folder picker, `/` filter, `*`/`f` favorite, `s` shuffle, `l` loop `all`/`one`, `o` fav-only
- **`2 Windows & Rules`** — live active windows (`a` allow translucent, `b` block `0 fps`, `t` block title substring)
- **`3 Settings & FPS`** — `←→`/`hl` cycle, **`e`/`Enter`/digits** type exact value (empty/invalid resets to default). Covers folder, blank/translucent/per-video/opaque FPS, mixed/unknown/pacing/battery/lock-pause policies, notifications, Caelestia actions, **`Transition effect`** (`random`/`crossfade`/`fade`/`fade-in`/`wipe-left`/`wipe-right`/`none`), **`Transition duration`**, **`Dynamic theme sync`**, **`Theme light/dark mode`** (`keep`/`auto`), manual FPS override, fit, scale, speed, slideshow, **`Pause playlist`**, shuffle, loop, and favorites-only.
- **`4 Color (VeBox)`** — live brightness/contrast/saturation/hue sliders (`←→`/`hl` or `e`/`Enter`/digits, `R` reset; **0% extra 3D!**)
- **Folder browser (`D` in Playlist or `Enter` on `Wallpaper folder`):** `↑↓`/`jk` move, `Enter` open subdir, `u`/`s`/`Space` **use this folder**, `/` type path (`~` allowed), `Esc` cancel
- **Global:** `Space` pause/resume video, `n`/`p` next/prev, `r` reload, **`K`** stop background daemon (stay in TUI), **`s`/`S`/`Enter`/`Space`** start in background (when stopped), **`q`** close TUI (keeps wallpaper running), **`Q`** stop daemon & close TUI

### Manage the background daemon (no terminal needed)
```bash
va-wall start     # start detached in background (systemd)
va-wall stop      # stop background daemon completely
va-wall restart   # restart background daemon
va-wall status    # check running state & active wallpaper
va-wall menu      # open fuzzel/wofi popup menu (used by Caelestia .va-wall)
```
In Caelestia's launcher, type **`.va-wall`** to open the popup menu (**Start va-wall** / **Open Manager** when stopped; **Stop va-wall** / **Pause Playlist** *or* **Resume Playlist** / **Open Manager** when running). Toggle it on/off in **`[3] Settings & FPS` → `Caelestia actions`**.

### Hyprland shortcuts (work globally even when running only in background)
| Shortcut | Action |
|---|---|
| `SUPER + ALT + ]` *(or `SUPER + SHIFT + ALT + Right`)* | Next wallpaper |
| `SUPER + ALT + [` *(or `SUPER + SHIFT + ALT + Left`)* | Previous wallpaper |
| `SUPER + ALT + P` *(or `SUPER + SHIFT + ALT + Space`)* | Pause / resume video |
| `SUPER + ALT + W` | Open `va-wall` TUI in `kitty` |

---

## Interactive CLI & `ctl` Commands

Inside `va-wall cli --simple` (or prefix with `va-wall ctl <cmd>` from any terminal/script):

### Playback & Playlist
| Command | Description |
|---|---|
| `n` / `next` | Next wallpaper |
| `p` / `prev` | Previous wallpaper |
| `g <num\|name>` / `jump` | Jump by 1-based index or filename match |
| `ls` / `list` | List active playlist (`>` = current, `★` = favorite) |
| `find <text>` | Search playlist by filename |
| `t` / `toggle` | Toggle manual video pause / resume |
| `pause` / `resume` | Explicit video pause / resume |
| `playlist-pause` / `playlist-resume` / `playlist-toggle` | Freeze/resume slideshow rotation (keeps video playing) |
| `s` / `shuffle [on\|off]` | Toggle/set non-repeating shuffle |
| `l` / `loop [all\|one]` | Loop full playlist or repeat current video |
| `*` / `fav` | Add/remove current wallpaper from favorites |
| `fo` / `fav-only [on\|off]` | Play only favorited wallpapers |
| `ss <secs\|off>` / `slideshow` | Auto-rotate interval (`0`/`off` disables) |
| `dir [<path>]` | Show or change wallpaper folder (`~` allowed, saves to `config.conf`) |
| `exclude <idx\|cur>` | Exclude video from playlist (non-destructive) |
| `excluded` | List excluded videos |
| `include <idx\|name>` / `restore` | Restore an excluded video to the playlist |
| `info [<idx\|cur\|excl:idx>]` | Probe native video specs (resolution, fps, codec, bitrate, size) |

### Video, Transitions & Color (Live, Zero Restart)
| Command | Description |
|---|---|
| `fit <cover\|fit\|stretch>` | Aspect scaling mode (`fit` = letterbox) |
| `scale <default\|hq\|fast>` | VPP scaler (`default` = VeBox/SFC, **0% 3D**; `fast`/`hq` use 3D shaders on Intel `iHD`) |
| `speed <0.25..4.0>` | Playback speed multiplier |
| `fps <auto\|0\|24\|30\|60>` | Manual FPS override or back to dynamic `auto` |
| `cfps <fps>` | Global FPS used behind translucent apps (default `24`) |
| `video-cfps <idx\|cur> <fps\|default>` | Per-video translucent FPS override |
| `color <b\|c\|s\|h> <val>` | VeBox color balance (`b`/`h`: `-1..1`, `c`/`s`: `0..2`) |
| `color reset` | Reset all color adjustments to neutral |
| `set <key> <value>` | Set any config key live (e.g. `transition random`, `transition_ms 600`, `dynamic_theme on`, `theme_mode keep`, `notifications off`, `caelestia_actions on`, `battery_mode rules`, `mixed_policy any_opaque`, `pace_mode drop`, `unknown_policy opaque`, `lock_pause on`) |

### Smart Visibility Rules (Live)
| Command | Description |
|---|---|
| `w` / `windows` | Show open windows on your active workspace and their classification |
| `allow <class>` | Mark an app class as translucent & save |
| `block <class>` | Mark an app class as opaque (`0 fps`) & save |
| `block-title <text>` | Pause whenever a window title contains `<text>` (e.g. `btop`) & save |
| `rm-rule <name>` | Remove a rule from `rules.conf` |
| `r` / `reload` | Reload `rules.conf`, rescan playlist folder, and clear metadata cache |

### Other
| Command | Description |
|---|---|
| `st` / `status` | Show active video, tier, `3D`/`Decode`/`VeBox` %, RAM, and settings |
| `state-kv` | Machine-readable key=value state dump (used by the TUI & menu) |
| `h` / `help` | Show command list |
| `q` | Close CLI (keeps wallpaper running) |
| `Q` | Stop the `va-wall` daemon completely |

---

## Configuration Files & Project Layout

Auto-created on first run:
- **`~/.config/va-wall/config.conf`** — wallpaper folder, output monitor, fit, scale, slideshow, `playlist_paused`, FPS tiers (`blank_fps`, `covered_fps`, `opaque_fps`), policies (`mixed_policy`, `pace_mode`, `battery_mode`, `lock_pause`), `notifications`, `caelestia_actions`, transitions (`transition`, `transition_ms`), theme sync (`dynamic_theme`, `theme_mode`), shuffle, loop, `fav_only`, speed, and VeBox color balance.
- **`~/.config/va-wall/rules.conf`** — case-insensitive `translucent_classes`, `opaque_classes`, `opaque_titles`, `translucent_titles`, and `unknown_policy`.
- **`~/.local/state/va-wall/state`** — remembers current wallpaper, favorites, excluded videos, and per-video `covered_fps` overrides.
- **`~/.local/share/va-wall/`** — helper scripts (`caelestia-actions.py`, `caelestia-theme.py`).
- **`~/.config/systemd/user/va-wall.service`** — user autostart unit.

Tip: If an app runs *inside* a terminal (like `alacritty -e btop`), use `block-title btop` so it pauses even though its window class is `Alacritty`.

```text
va-wall/
├── build.rs                 # wayland-scanner + cc static shim build
├── protocols/               # wlr-layer-shell-unstable-v1.xml
├── src/
│   ├── main.rs              # daemon loop, IPC handlers, menu/systemd subcommands
│   ├── shim.c               # VA-API decode, VeBox VPP, transitions, DMA-BUF, Wayland, term raw I/O
│   ├── config.rs            # config/rules/state persistence & enums
│   ├── hypr.rs              # Hyprland IPC window classifier & battery/lock checks
│   ├── ipc.rs               # Unix socket server/client & line CLI
│   ├── playlist.rs          # shuffle, loop, favorites, exclude/restore
│   └── tui.rs               # full-screen 4-tab terminal UI & folder browser
└── assets/                  # .desktop, .service, .svg, Caelestia Python helpers
```

---

## Building from Source

**Build dependencies:** `rustc`/`cargo`, `gcc`, `pkg-config`, `wayland-scanner`, `libva`, `libva-drm`, `libdrm`, `libavformat`, `libavcodec`, `libavutil`, `wayland-client`, `wayland-protocols` (zero crates.io downloads needed).

**Optional runtime tools:** `kitty` (desktop launcher terminal), `fuzzel` or `wofi` (`va-wall menu`), `notify-send` (desktop toasts), `python3` + `caelestia` package (Caelestia launcher entry & dynamic theme sync).

```bash
cd ~/Projects/va-wall
cargo build --release
install -m 755 target/release/va-wall ~/.local/bin/va-wall
install -m 755 assets/caelestia-actions.py assets/caelestia-theme.py ~/.local/share/va-wall/
```

---

## Troubleshooting

- **External drive isn't mounted at boot:**
  `va-wall` waits gracefully every 2s until the folder appears and remembers your last wallpaper when it mounts (in `va-wall cli`, press `s`/`S` while waiting to retry immediately). To make Linux auto-mount an external NTFS drive transparently on first access (never slowing down boot), run this once (replacing the UUID and mount point with your drive's values):
  ```bash
  sudo cp /etc/fstab /etc/fstab.bak && \
  echo 'UUID=<YOUR-UUID>  /run/media/<user>/<LABEL>  ntfs3  defaults,nofail,x-systemd.automount,x-systemd.mount-timeout=10,uid=1000,gid=1000,dmask=022,fmask=133,iocharset=utf8,windows_names  0 0' | sudo tee -a /etc/fstab && \
  sudo systemctl daemon-reload && \
  sudo systemctl restart remote-fs.target
  ```
  *(Keep Windows Fast Startup disabled so NTFS isn't left dirty.)*
- **Why does `va-wall` refuse `--no-vebox` / `-F nv12`?**
  Hyprland's `linux-dmabuf` table on Intel currently advertises `XRGB8888` but not `NV12`. Forcing `NV12` causes plane 0 (`R8`) to render solid red, so `va-wall` blocks it by default (use default `XRGB8888`, which runs on VeBox/SFC with **`0.0%` 3D**).
- **Why did `btop` show ~40–50% while Windows Task Manager showed ~19%?**
  Windows Task Manager shows only the *single busiest engine* of one process (`LiteWallpaper` VeBox = ~19%), excluding `dwm.exe` (~24% 3D) and decode (~16%). `btop` combines **all** processes and engines on the iGPU (`Hyprland` + `vcs0` + `vecs0`).
- **Make sure you use `scale = default`**, not `fast` or `hq`: on Intel `iHD`, only `VA_FILTER_SCALING_DEFAULT` routes to the dedicated VeBox/SFC hardware engine (`0.0%` 3D).
- **Check GPU engines passively (without waking RTX dGPU):** use plain `btop` (not `btop-gpu`, which wakes the RTX while open).
