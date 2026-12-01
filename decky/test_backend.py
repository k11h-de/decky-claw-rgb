"""Checks the Decky backend without Decky: settings are cleaned, and every command line it
builds is accepted by claw-licht (run with --dry-run, which prints packets and sends nothing).

    python3 test_backend.py ../target/debug/claw-licht
"""

import subprocess
import sys
import types

fake = types.ModuleType("decky")
fake.DECKY_PLUGIN_DIR = "/nonexistent"
fake.DECKY_PLUGIN_SETTINGS_DIR = "/tmp/claw-rgb-test"
fake.DECKY_USER_HOME = "/tmp"
fake.DECKY_USER = "nobody"
fake.logger = None
sys.modules["decky"] = fake

import main  # noqa: E402

binary = sys.argv[1]
failures = 0
for style in main.STYLES:
    for custom in (False, True):
        for save in (False, True):
            s = main._clean({"style": style, "custom": custom, "ccw": True, "speed": "fast",
                             "brightness": 250, "colors": {"wave": ["#ff0000", "zzzzzz"]}})
            assert s["brightness"] == 100
            assert s["colors"]["wave"][0] == "FF0000" and s["colors"]["wave"][1] == "FF3C3C"
            args = main._args(s, save)
            args[0] = binary
            r = subprocess.run(args + ["--dry-run"], capture_output=True, text=True)
            lines = [l for l in r.stdout.splitlines() if l.startswith("0F 00 00 3C")]
            want = 5 + (1 if save else 0)
            if r.returncode != 0 or len(lines) != want:
                failures += 1
                print("FAIL", args, r.returncode, r.stdout, r.stderr)
assert main._clean({"style": "nope"})["style"] == "steady"
print("ok" if failures == 0 else f"{failures} failures")
sys.exit(1 if failures else 0)
