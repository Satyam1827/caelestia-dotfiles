# `caelestia-setup` — Rust Setup Installer & Configuration Manager

An interactive, keyboard-driven **Rust** TUI installer and long-term configuration manager for the **Hyprland/Caelestia + GNOME** Arch Linux environment in this repository.

## Architecture

```
caelestia-dotfiles/
├── manifests/components.toml   # Declarative component registry (deps, conflicts, hw gates, privileges)
├── profiles/*.toml             # Extensible declarative profiles (minimal, low-end, workstation, full)
└── installer/src/
    ├── main.rs / cli.rs        # CLI subcommands (default launches interactive TUI)
    ├── config.rs / error.rs    # Manifest/profile loading, user preferences, structured errors
    ├── state.rs                # Persistent JSON state & SHA-256 drift tracking
    ├── detect/                 # Hardware (GPU, laptop/VM, monitors, audio, input) + OS/pacman detection
    ├── packages.rs             # Missing vs already-installed vs outdated classification + alias support
    ├── planner.rs              # Dependency topological sort, conflict checks, hw gating, privilege tagging
    ├── backup.rs               # Timestamped atomic backups, manifest, full rollback
    ├── deploy.rs               # SHA-256 checked atomic config deploy, local-edit preservation, theming
    ├── services.rs             # System vs user systemd units, NVIDIA sleep units, uinput rule, GNOME dconf
    ├── optional_apps.rs        # va-wall builder, OpenWhispr AppImage fetcher, Isle installer, OpenCode
    ├── executor.rs             # Journaled step runner with dry-run & graceful partial failure handling
    ├── updater.rs              # Git sync check, 3-state drift detection, safe updates preserving local edits
    ├── verify.rs               # Post-install integrity checks (configs, 600/755 perms, JSON, symlinks, units)
    └── tui/                    # ratatui + crossterm keyboard-driven interface (Caelestia rose-plum theme)
```

## Prerequisites

`caelestia-setup` uses Rust `edition = "2024"`, which requires **Rust 1.85+**, along with `git` and `base-devel` (for linking native crates).

- **Install (if missing):**
  ```bash
  sudo pacman -S --needed git base-devel rustup
  rustup default stable
  ```
- **Check version & upgrade (if outdated):**
  ```bash
  rustc --version          # must be 1.85+
  rustup update stable
  ```
  *(If you use Arch's `rust` package instead of `rustup`, upgrade with `sudo pacman -Syu rust`.)*

## Build & Run

```bash
cd ~/caelestia-dotfiles/installer
cargo build --release
./target/release/caelestia-setup          # launches interactive TUI
```

## CLI Subcommands

```bash
caelestia-setup detect [--json]                    # Inspect hardware, OS, packages, existing apps
caelestia-setup plan --profile workstation         # Preview resolved plan & skip/update decisions
caelestia-setup install --profile full [--dry-run] # Run profile (use --yes for unattended)
caelestia-setup install --profile full --download-starter-videos # Fetch 3 starter videos if folder empty
caelestia-setup status [--json]                    # Installed state, drift, backups
caelestia-setup update --check [--fetch]           # Check upstream updates & local edits
caelestia-setup update --yes                       # Apply updates while preserving local edits
caelestia-setup rollback --list                    # List backup snapshots
caelestia-setup rollback --id <backup-id> --yes    # Restore a backup snapshot
caelestia-setup verify [--json]                    # Verify configs, permissions, symlinks, units
```

Use `--target-home <dir>` and `--dry-run` to test safely without modifying your live environment.

## Declarative Profiles

Add a `.toml` file under `profiles/` to create a new profile without recompiling:

- **`minimal`** — Core packages + Hyprland/Caelestia + terminals/shells + theme.
- **`low-end`** — Lightweight profile for integrated-GPU PCs and VMs (no `va-wall`, no NVIDIA extras).
- **`workstation`** — Daily driver with adaptive GPU helpers, `va-wall` (on Intel), OpenWhispr helper, wallpapers, and services.
- **`full`** — Complete dual Hyprland/Caelestia + GNOME mirror (personal `~/.gitconfig` and `~/.face` remain protected by default).

## Already-Installed & Update Semantics

- **Packages:** classified into `Missing` (install), `InstalledUpToDate` (skip — never reinstall), `SatisfiedByAlias` (e.g. `ytm-rs` satisfies `ytm-rs-bin`), or `InstalledOutdated` (upgrade when enabled, or skip with `--no-upgrade-existing`).
- **Configs:** tracked via SHA-256 in `~/.local/state/caelestia-setup/state.json`. Unchanged files are skipped; locally edited files are preserved during `install`/`update` unless `--overwrite-local` is explicitly passed.

## Updating an Already-Installed PC

```bash
cd ~/caelestia-dotfiles
git pull
cd installer
cargo build --release
./target/release/caelestia-setup install \
  --profile full \
  --skip-packages --skip-system --skip-dconf --skip-wallpapers \
  --download-starter-videos \
  --yes
systemctl --user restart va-wall.service
```

Because `caelestia-setup` checks SHA-256 hashes for configs, source hashes for `va-wall`, and video counts for `~/Videos/Wallpapers`, unchanged components are skipped automatically and local edits/active palettes are preserved.

To inspect or sync config drift only:

```bash
./target/release/caelestia-setup status
./target/release/caelestia-setup update --check --fetch
./target/release/caelestia-setup update --yes
```

## Backup, Recovery & Logs

- Backups are stored under `~/.local/state/caelestia-setup/backups/<backup-id>/` with a `manifest.json` recording files, directories, symlinks, and whether each path existed prior to install.
- `caelestia-setup rollback --id <id>` restores prior files and removes newly created ones.
- Interrupted installs leave `in_progress: true` in `state.json`, which `verify` and `status` flag immediately.

## Hardware Adaptability

- Automatically detects Intel, AMD, NVIDIA, hybrid Intel+NVIDIA, or VM/none via `/sys/class/drm` and `lspci`.
- Adapts GPU packages, `env-gpu.lua`, `btop.conf`, `nvidia-{suspend,resume,hibernate}.service`, and `va-wall` gating accordingly.
- Detects GRUB (`/boot/grub`) vs systemd-boot and offers to skip `linux`, `grub`, `efibootmgr`, and `os-prober` automatically when GRUB is absent.

## Known Limitations

- Requires Arch Linux (`pacman`) for package installation.
- `OpenWhispr`, `Isle`, and `OpenCode` are opt-in components; large binaries and user credentials/profiles/keys are never bundled.
- Elevated steps (`pacman`, `systemctl enable`, `udev`, `usermod`) invoke `sudo` per step inside the terminal.
- Legacy shell installer (`../install.sh`) remains available as a zero-compile fallback.

## Troubleshooting

- **Build fails with missing crates offline:** run `cargo fetch` once with internet access.
- **`va-wall` skipped:** requires Intel VA-API plus `cargo`, `pkg-config`, `wayland-scanner`, `cc`, `libva`, `ffmpeg`, and `wayland` dev headers.
- **Permission warnings:** run `caelestia-setup verify` to inspect `600`/`755` permissions and broken symlinks.
