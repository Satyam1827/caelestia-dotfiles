#!/usr/bin/env python3
"""Safely enable/disable va-wall actions in Caelestia's ~/.config/caelestia/shell.json."""
import json
import os
import sys
import tempfile

SHELL_JSON = os.path.expanduser("~/.config/caelestia/shell.json")
VW_BIN = "$HOME/.local/bin/va-wall"
VW_PREFIX = "va-wall"

# Built-in Caelestia defaults preserved when initializing launcher.actions
DEFAULT_ACTIONS = [
    {"name": "Calculator", "icon": "calculate", "description": "Do simple maths equations (powered by Qalc)", "command": ["autocomplete", "calc"], "enabled": True, "dangerous": False},
    {"name": "Scheme", "icon": "palette", "description": "Change the current colour scheme", "command": ["autocomplete", "scheme"], "enabled": True, "dangerous": False},
    {"name": "Wallpaper", "icon": "image", "description": "Change the current wallpaper", "command": ["autocomplete", "wallpaper"], "enabled": True, "dangerous": False},
    {"name": "Variant", "icon": "colors", "description": "Change the current scheme variant", "command": ["autocomplete", "variant"], "enabled": True, "dangerous": False},
    {"name": "Random", "icon": "casino", "description": "Switch to a random wallpaper", "command": ["caelestia", "wallpaper", "-r"], "enabled": True, "dangerous": False},
    {"name": "Light", "icon": "light_mode", "description": "Change the scheme to light mode", "command": ["setMode", "light"], "enabled": True, "dangerous": False},
    {"name": "Dark", "icon": "dark_mode", "description": "Change the scheme to dark mode", "command": ["setMode", "dark"], "enabled": True, "dangerous": False},
    {"name": "Shutdown", "icon": "power_settings_new", "description": "Shutdown the system", "command": ["systemctl", "poweroff"], "enabled": True, "dangerous": True},
    {"name": "Reboot", "icon": "cached", "description": "Reboot the system", "command": ["systemctl", "reboot"], "enabled": True, "dangerous": True},
    {"name": "Logout", "icon": "exit_to_app", "description": "Log out of the current session", "command": ["loginctl", "terminate-user", os.environ.get("USER", "")], "enabled": True, "dangerous": True},
    {"name": "Lock", "icon": "lock", "description": "Lock the current session", "command": ["loginctl", "lock-session"], "enabled": True, "dangerous": False},
    {"name": "Sleep", "icon": "bedtime", "description": "Suspend then hibernate", "command": ["systemctl", "suspend-then-hibernate"], "enabled": True, "dangerous": False},
    {"name": "Settings", "icon": "settings", "description": "Configure the shell", "command": ["caelestia", "shell", "nexus", "open"], "enabled": True, "dangerous": False},
]

VA_WALL_ACTIONS = [
    {"name": "va-wall", "icon": "wallpaper", "description": "Live wallpaper controls (Start / Stop / Pause or Resume playlist)", "command": [VW_BIN, "menu"], "enabled": True, "dangerous": False},
]


def load_json():
    with open(SHELL_JSON, "r", encoding="utf-8") as f:
        return json.load(f)


def save_json_atomic(data):
    d = os.path.dirname(SHELL_JSON)
    try:
        mode = os.stat(SHELL_JSON).st_mode & 0o777
    except OSError:
        mode = 0o644
    fd, tmp = tempfile.mkstemp(prefix=".shell.json.", dir=d)
    try:
        with os.fdopen(fd, "w", encoding="utf-8") as f:
            json.dump(data, f, indent=4)
            f.write("\n")
        os.chmod(tmp, mode)
        os.replace(tmp, SHELL_JSON)
    except Exception:
        try:
            os.unlink(tmp)
        except OSError:
            pass
        raise


def main():
    if len(sys.argv) < 2 or sys.argv[1] not in ("enable", "disable", "status"):
        print("usage: caelestia-actions.py <enable|disable|status>", file=sys.stderr)
        sys.exit(2)

    if not os.path.exists(SHELL_JSON):
        print("shell.json not found", file=sys.stderr)
        sys.exit(1)

    mode = sys.argv[1]
    data = load_json()
    launcher = data.setdefault("launcher", {})
    existing = launcher.get("actions")

    if mode == "status":
        has = isinstance(existing, list) and any(
            isinstance(a, dict) and str(a.get("name", "")).startswith(VW_PREFIX) for a in existing
        )
        print("enabled" if has else "disabled")
        return

    if mode == "enable":
        base = list(existing) if isinstance(existing, list) else list(DEFAULT_ACTIONS)
        cleaned = [a for a in base if not (isinstance(a, dict) and str(a.get("name", "")).startswith(VW_PREFIX))]
        launcher["actions"] = cleaned + VA_WALL_ACTIONS
        save_json_atomic(data)
        prefix = launcher.get("actionPrefix", ">")
        print(f"Caelestia '{prefix}' actions enabled (type {prefix}va-wall in launcher)")
        return

    # disable
    if isinstance(existing, list):
        cleaned = [a for a in existing if not (isinstance(a, dict) and str(a.get("name", "")).startswith(VW_PREFIX))]
        if cleaned == DEFAULT_ACTIONS:
            launcher.pop("actions", None)
        else:
            launcher["actions"] = cleaned
        save_json_atomic(data)
    print("Caelestia actions disabled (removed va-wall entries)")


if __name__ == "__main__":
    main()
