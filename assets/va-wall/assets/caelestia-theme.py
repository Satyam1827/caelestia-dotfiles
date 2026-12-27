#!/usr/bin/env python3
"""Sync Caelestia's dynamic Material You theme to va-wall's active live wallpaper
without touching ~/.local/state/caelestia/wallpaper/path.txt or the static image.
Restores the static wallpaper's theme when va-wall stops or dynamic_theme is disabled.
"""
import json
import os
import sys
import tempfile
from pathlib import Path

from caelestia.utils.paths import (
    compute_hash,
    scheme_path,
    wallpaper_path_path,
    wallpapers_cache_dir,
)
from caelestia.utils.scheme import Scheme, get_scheme
from caelestia.utils import theme as _ctheme
from caelestia.utils.theme import apply_colours
from caelestia.utils.wallpaper import (
    extract_first_frame,
    get_smart_opts,
    get_thumb,
    is_animated,
)
from caelestia.utils.material import get_colours_for_image

# Skip sudo-only theme steps (papirus-folders Popen & Chromium/Brave policy writes
# + headless browser refresh that spiked cgroup memory peak to ~800 MB).
_ctheme.sync_papirus_colors = lambda *_a, **_kw: None
_ctheme.apply_chromium = lambda *_a, **_kw: None


def save_scheme_atomic(data: dict) -> None:
    d = scheme_path.parent
    d.mkdir(parents=True, exist_ok=True)
    try:
        mode = os.stat(scheme_path).st_mode & 0o777
    except OSError:
        mode = 0o644
    fd, tmp = tempfile.mkstemp(prefix=".scheme.json.", dir=d)
    try:
        with os.fdopen(fd, "w", encoding="utf-8") as f:
            json.dump(data, f)
        os.chmod(tmp, mode)
        os.replace(tmp, scheme_path)
    except Exception:
        try:
            os.unlink(tmp)
        except OSError:
            pass
        raise


def apply_from_path(wall_path: Path, mode_pref: str) -> None:
    if not wall_path.is_file():
        raise FileNotFoundError(f"not found: {wall_path}")

    cur = get_scheme()
    if cur.name != "dynamic":
        # Respect non-dynamic static schemes (e.g., if user manually picked catppuccin)
        return

    src = extract_first_frame(wall_path) if is_animated(wall_path) else wall_path
    cache = wallpapers_cache_dir / compute_hash(src)
    thumb = get_thumb(src, cache)

    if mode_pref == "auto":
        smart = get_smart_opts(src, cache)
        mode = smart["mode"]
        variant = smart["variant"]
    else:
        # keep user's current dark/light mode, only adapt variant/palette
        mode = cur.mode
        try:
            smart = get_smart_opts(src, cache)
            variant = smart["variant"]
        except Exception:
            variant = cur.variant

    scheme = Scheme(
        {
            "name": "dynamic",
            "flavour": cur.flavour,
            "mode": mode,
            "variant": variant,
            "colours": cur.colours,
        }
    )
    colours = get_colours_for_image(thumb, scheme)
    data = {
        "name": "dynamic",
        "flavour": scheme.flavour,
        "mode": mode,
        "variant": variant,
        "colours": colours,
    }
    save_scheme_atomic(data)
    apply_colours(colours, mode)


def main() -> None:
    args = sys.argv[1:]
    if not args:
        print("usage: caelestia-theme.py <apply <video>|restore> [--mode keep|auto]", file=sys.stderr)
        sys.exit(2)

    mode_pref = "keep"
    if "--mode" in args:
        idx = args.index("--mode")
        if idx + 1 < len(args):
            mode_pref = args[idx + 1]
        args = args[:idx] + args[idx + 2 :]

    cmd = args[0]
    if cmd == "apply" and len(args) >= 2:
        apply_from_path(Path(args[1]), mode_pref)
    elif cmd == "restore":
        if wallpaper_path_path.exists():
            static_p = Path(wallpaper_path_path.read_text(encoding="utf-8").strip())
            if static_p.is_file():
                apply_from_path(static_p, mode_pref)
    else:
        print("invalid args", file=sys.stderr)
        sys.exit(2)


if __name__ == "__main__":
    main()
