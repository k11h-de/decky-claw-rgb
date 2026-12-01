"""Claw RGB – Decky backend.

Runs as root (plugin flag "_root"), so it can open the controller's /dev/hidraw node
without a udev rule. All protocol work is done by the bundled `claw-licht` program
(bin/claw-licht, built from this repository's Rust sources); this file only turns the
panel's settings into its command line and remembers them.
"""

import asyncio
import json
import os
import pwd
import stat

import decky

STYLES = ("off", "steady", "breath", "cycle", "wave", "info")
SLOTS = {"steady": 1, "breath": 2, "cycle": 3, "wave": 4}
SPEEDS = ("slow", "medium", "fast")

DEFAULTS = {
    "style": "steady",
    "custom": False,
    # MSI Center M's default own colours per style
    "colors": {
        "steady": ["00FFFF"],
        "breath": ["00FF80", "FFB90F"],
        "cycle": ["FF0000", "FF3C3C", "FF9696"],
        "wave": ["FF0000", "FF3C3C", "FF9696", "FFFFFF"],
    },
    "speed": "medium",
    "ccw": False,
    "brightness": 100,
}


def _binary() -> str:
    return os.path.join(decky.DECKY_PLUGIN_DIR, "bin", "claw-licht")


def _settings_file() -> str:
    return os.path.join(decky.DECKY_PLUGIN_SETTINGS_DIR, "settings.json")


def _clean(s: dict) -> dict:
    """Keep only known keys and sane values."""
    out = json.loads(json.dumps(DEFAULTS))
    if s.get("style") in STYLES:
        out["style"] = s["style"]
    out["custom"] = bool(s.get("custom", False))
    cols = s.get("colors") or {}
    for style, n in SLOTS.items():
        given = cols.get(style) or []
        for i in range(n):
            if i < len(given):
                h = str(given[i]).strip().lstrip("#").upper()
                if len(h) == 6 and all(c in "0123456789ABCDEF" for c in h):
                    out["colors"][style][i] = h
    if s.get("speed") in SPEEDS:
        out["speed"] = s["speed"]
    out["ccw"] = bool(s.get("ccw", False))
    try:
        out["brightness"] = max(0, min(100, int(s.get("brightness", 100))))
    except (TypeError, ValueError):
        pass
    return out


def _args(s: dict, save: bool) -> list:
    a = [_binary(), "--apply", s["style"]]
    if s["custom"] and s["style"] in SLOTS:
        a += ["--colors", ",".join(s["colors"][s["style"]])]
    a += ["--speed", s["speed"], "--brightness", str(s["brightness"])]
    if s["ccw"]:
        a.append("--ccw")
    if save:
        a.append("--save")
    return a


async def _run(args: list, timeout: float = 30.0) -> dict:
    try:
        p = await asyncio.create_subprocess_exec(
            *args, stdout=asyncio.subprocess.PIPE, stderr=asyncio.subprocess.STDOUT
        )
        out, _ = await asyncio.wait_for(p.communicate(), timeout)
        text = out.decode("utf-8", "replace").strip()
        return {"ok": p.returncode == 0, "message": text}
    except asyncio.TimeoutError:
        return {"ok": False, "message": "Timeout: the controller did not answer."}
    except Exception as e:  # noqa: BLE001 – report anything to the panel
        return {"ok": False, "message": str(e)}


class Plugin:
    async def get_settings(self) -> dict:
        try:
            with open(_settings_file(), encoding="utf-8") as f:
                return _clean(json.load(f))
        except (OSError, ValueError):
            return _clean({})

    async def apply(self, settings: dict, save: bool) -> dict:
        s = _clean(settings or {})
        os.makedirs(decky.DECKY_PLUGIN_SETTINGS_DIR, exist_ok=True)
        with open(_settings_file(), "w", encoding="utf-8") as f:
            json.dump(s, f)
        result = await _run(_args(s, bool(save)))
        decky.logger.info("apply %s save=%s -> %s", s["style"], save, result)
        return result

    async def detect(self) -> dict:
        return await _run([_binary(), "--detect"], 10.0)

    async def diagnose(self) -> dict:
        home = decky.DECKY_USER_HOME
        path = os.path.join(home, "claw-diagnose.txt")
        result = await _run([_binary(), "--diagnose", path], 60.0)
        try:
            pw = pwd.getpwnam(decky.DECKY_USER)
            os.chown(path, pw.pw_uid, pw.pw_gid)
        except (KeyError, OSError):
            pass
        return result

    async def _main(self):
        b = _binary()
        try:
            mode = os.stat(b).st_mode
            if not mode & stat.S_IXUSR:
                os.chmod(b, mode | stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)
        except OSError as e:
            decky.logger.error("claw-licht binary missing: %s", e)
        decky.logger.info("Claw RGB ready")

    async def _unload(self):
        pass

    async def _uninstall(self):
        pass
