#!/usr/bin/env python3
"""Safely and idempotently sync curated live configs from $HOME into home/.

Usage:
    ./sync-live.sh            # Sync changed files and print summary
    ./sync-live.sh --dry-run  # Preview what would change without writing
    ./sync-live.sh --check    # Exit 1 if repo is out of sync with live
    ./sync-live.sh --diff     # Sync and display git diff

Design notes:
- Single-process Python 3 stdlib (zero per-file subprocess overhead).
- Compares bytes before writing; atomic replace preserves file permissions.
- Re-templatizes shell.json (__HOME__, __USER__) without clobbering unrelated keys.
- Re-templatizes hardcoded $HOME paths in hypr-user.lua while keeping the va-wall guard.
- Skips wallpaper-regenerated theme files, temp/backup files, and repo-managed templates.
"""

from __future__ import annotations

import argparse
import json
import os
import pathlib
import re
import subprocess
import sys

REPO_DIR = pathlib.Path(__file__).resolve().parent
REPO_HOME = REPO_DIR / "home"
LIVE_HOME = pathlib.Path(os.environ.get("HOME", str(pathlib.Path.home()))).resolve()
USERNAME = os.environ.get("USER") or LIVE_HOME.name

# Exact relative files copied verbatim (when changed) from $HOME -> home/
VERBATIM_FILES: tuple[str, ...] = (
    ".config/mpv/mpv.conf",
    ".config/mpv/input.conf",
    ".config/mpv/scripts/auto-power-profile.lua",
    ".config/mpv/script-opts/auto_power_profile.conf",
    ".config/btop/btop.conf",
    ".config/autostart/FDM.desktop",
)

# Machine-local desktop handlers omitted from mimeapps.list so fresh PCs get no dangling defaults.
SKIP_MIME_DESKTOPS: tuple[str, ...] = (
    "open-slides.desktop",
)


def write_atomic(dst: pathlib.Path, data: bytes, mode: int | None = None) -> None:
    dst.parent.mkdir(parents=True, exist_ok=True)
    tmp = dst.with_name(f".{dst.name}.tmp-{os.getpid()}")
    try:
        tmp.write_bytes(data)
        if mode is not None:
            os.chmod(tmp, mode)
        os.replace(tmp, dst)
    except Exception:
        tmp.unlink(missing_ok=True)
        raise


def templatize_shell_json(raw: bytes) -> bytes:
    """Re-templatize live shell.json back to portable __HOME__ / __USER__ placeholders."""
    data = json.loads(raw.decode("utf-8"))
    home_str = str(LIVE_HOME)

    def walk(obj):
        if isinstance(obj, str):
            if obj == home_str or obj.startswith(home_str + "/"):
                return "__HOME__" + obj[len(home_str) :]
            return obj
        if isinstance(obj, list):
            # Only templatize exact username in `loginctl terminate-user <user>`
            if (
                len(obj) == 3
                and obj[0] == "loginctl"
                and obj[1] == "terminate-user"
                and obj[2] == USERNAME
            ):
                return ["loginctl", "terminate-user", "__USER__"]
            return [walk(x) for x in obj]
        if isinstance(obj, dict):
            return {k: walk(v) for k, v in obj.items()}
        return obj

    rendered = json.dumps(walk(data), indent=4, sort_keys=True) + "\n"
    return rendered.encode("utf-8")


def templatize_hypr_user(raw: bytes) -> bytes:
    """Keep va-wall binds portable ($HOME + existence guard) when syncing hypr-user.lua."""
    text = raw.decode("utf-8")
    home_str = str(LIVE_HOME)
    # Replace hardcoded home path for va-wall with os.getenv("HOME")
    text = text.replace(
        f'local vw = "{home_str}/.local/bin/va-wall"',
        'local vw = (os.getenv("HOME") or "") .. "/.local/bin/va-wall"',
    )
    # Wrap unguarded va-wall binds in `if vw_file then ... end` if missing
    if "if vw_file then" not in text and 'local vw = (os.getenv("HOME") or "") .. "/.local/bin/va-wall"' in text:
        pattern = re.compile(
            r'(-- va-wall[^\n]*\n)'
            r'(local vw = \(os\.getenv\("HOME"\) or ""\) \.\. "/\.local/bin/va-wall"\n)'
            r'((?:hl\.bind\([^\n]*\bvw\b[^\n]*\n)+)',
        )

        def repl(m: re.Match[str]) -> str:
            header, decl, binds = m.group(1), m.group(2), m.group(3)
            indented = "".join("    " + line for line in binds.splitlines(keepends=True))
            return (
                "-- va-wall live wallpaper shortcuts (only bound when va-wall is installed)\n"
                + decl
                + 'local vw_file = io.open(vw, "r")\n'
                + "if vw_file then\n"
                + "    vw_file:close()\n"
                + indented
                + "end\n"
            )

        text = pattern.sub(repl, text, count=1)

    if not text.endswith("\n"):
        text += "\n"
    return text.encode("utf-8")


def filter_mimeapps(raw: bytes) -> bytes:
    lines = [
        line
        for line in raw.decode("utf-8").splitlines()
        if not any(skip in line for skip in SKIP_MIME_DESKTOPS)
    ]
    return ("\n".join(lines) + "\n").encode("utf-8")


def build_plan() -> list[tuple[str, bytes, int | None]]:
    """Return list of `(rel_path, desired_bytes, file_mode)` for all tracked targets."""
    plan: list[tuple[str, bytes, int | None]] = []

    for rel in VERBATIM_FILES:
        src = LIVE_HOME / rel
        if src.is_file():
            mode = src.stat().st_mode & 0o777
            plan.append((rel, src.read_bytes(), mode))

    shell_src = LIVE_HOME / ".config/caelestia/shell.json"
    if shell_src.is_file():
        plan.append(
            (
                ".config/caelestia/shell.json",
                templatize_shell_json(shell_src.read_bytes()),
                0o600,
            )
        )

    hypr_src = LIVE_HOME / ".config/caelestia/hypr-user.lua"
    if hypr_src.is_file():
        mode = hypr_src.stat().st_mode & 0o777
        plan.append(
            (
                ".config/caelestia/hypr-user.lua",
                templatize_hypr_user(hypr_src.read_bytes()),
                mode,
            )
        )

    mime_src = LIVE_HOME / ".config/mimeapps.list"
    if mime_src.is_file():
        mode = mime_src.stat().st_mode & 0o777
        plan.append((".config/mimeapps.list", filter_mimeapps(mime_src.read_bytes()), mode))

    return plan


def main() -> int:
    parser = argparse.ArgumentParser(description="Sync curated live configs into caelestia-dotfiles.")
    parser.add_argument("--dry-run", action="store_true", help="Show changes without writing files.")
    parser.add_argument("--check", action="store_true", help="Exit 1 if any file differs.")
    parser.add_argument("--diff", action="store_true", help="Print git diff after syncing.")
    args = parser.parse_args()

    changed = 0
    for rel, desired, mode in build_plan():
        dst = REPO_HOME / rel
        current = dst.read_bytes() if dst.is_file() else None
        if current == desired:
            continue
        changed += 1
        verb = "NEW " if current is None else "SYNC"
        if args.dry_run or args.check:
            print(f"{verb}  {rel} (would update)")
        else:
            write_atomic(dst, desired, mode)
            print(f"{verb}  {rel}")

    if changed == 0:
        print("Already in sync.")
        return 0

    if args.check:
        print(f"{changed} file(s) out of sync.")
        return 1

    if args.dry_run:
        print(f"{changed} file(s) would be updated.")
        return 0

    print(f"Synced {changed} file(s).")
    subprocess.run(["git", "-C", str(REPO_DIR), "status", "--short"], check=False)
    if args.diff:
        subprocess.run(["git", "-C", str(REPO_DIR), "diff"], check=False)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
