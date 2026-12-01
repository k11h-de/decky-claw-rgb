#!/bin/bash
# Claw Licht – Diagnose (nur lesen, ändert nichts am System oder am Controller).
# Aufruf:   bash claw-diagnose.sh          (ohne Passwort)
#      oder sudo bash claw-diagnose.sh     (liest zusätzlich die Licht-Daten aus dem Controller)
# Ergebnis: claw-diagnose.txt im Home-Ordner – diese Datei bitte zurückschicken.

OUT="${HOME:-/tmp}/claw-diagnose.txt"
if [ -n "$SUDO_USER" ]; then OUT="$(getent passwd "$SUDO_USER" | cut -d: -f6)/claw-diagnose.txt"; fi
HERE="$(cd "$(dirname "$0")" && pwd)"

{
echo "=== Claw Licht Diagnose $(date -Iseconds) ==="
echo "--- system"
uname -a
cat /etc/os-release 2>/dev/null | grep -E '^(NAME|VERSION_ID|BUILD_ID|VARIANT_ID)='
echo "user: $(id)"
echo "--- dmi"
for f in sys_vendor product_name product_version board_name bios_version; do
  echo "$f: $(cat /sys/class/dmi/id/$f 2>/dev/null)"
done
echo "--- usb devices with vendor 0db0 (MSI)"
for d in /sys/bus/usb/devices/*; do
  if [ -f "$d/idVendor" ] && [ "$(cat "$d/idVendor")" = "0db0" ]; then
    echo "$d  $(cat "$d/idVendor"):$(cat "$d/idProduct")  $(cat "$d/manufacturer" 2>/dev/null) / $(cat "$d/product" 2>/dev/null)  fw=$(cat "$d/bcdDevice" 2>/dev/null)"
    for i in "$d":*; do
      [ -d "$i" ] || continue
      echo "   $(basename "$i") class=$(cat "$i/bInterfaceClass" 2>/dev/null) driver=$(basename "$(readlink "$i/driver" 2>/dev/null)" 2>/dev/null)"
    done
  fi
done
command -v lsusb >/dev/null && { echo "--- lsusb"; lsusb 2>/dev/null; }
echo "--- hidraw nodes"
for h in /sys/class/hidraw/hidraw*; do
  [ -e "$h" ] || continue
  n=$(basename "$h")
  echo "## /dev/$n  $(ls -l /dev/$n 2>/dev/null | awk '{print $1, $3, $4}')"
  grep -E '^(HID_ID|HID_NAME|HID_PHYS|DRIVER)=' "$h/device/uevent" 2>/dev/null
  if grep -qi '00000DB0' "$h/device/uevent" 2>/dev/null; then
    echo "report_descriptor:"
    od -An -tx1 -v "$h/device/report_descriptor" 2>/dev/null
    command -v getfacl >/dev/null && getfacl -p /dev/$n 2>/dev/null | grep -v '^#'
  fi
done
echo "--- hid modules"
lsmod 2>/dev/null | grep -iE 'hid|msi'
echo "--- udev rules mentioning 0db0"
grep -ril '0db0' /etc/udev/rules.d /usr/lib/udev/rules.d /lib/udev/rules.d 2>/dev/null
echo "--- handheld tools running (can grab the controller)"
ps -eo pid,comm,args 2>/dev/null | grep -iE 'hhd|handheld|inputplumber|openrgb|steam ' | grep -v grep | cut -c1-160
echo "--- kernel messages about the controller"
(dmesg 2>/dev/null || journalctl -k -b 2>/dev/null) | grep -iE '0db0|claw|hidraw' | tail -n 40

if [ -x "$HERE/claw-licht" ]; then
  echo "--- claw-licht --detect"
  "$HERE/claw-licht" --detect 2>&1
fi

echo "--- read-only probe (asks the controller for its mode and light data)"
if command -v python3 >/dev/null; then
python3 -I - <<'PY'
import os, glob, select, time

def hid_id(n):
    try:
        for l in open(f"/sys/class/hidraw/{n}/device/uevent"):
            if l.startswith("HID_ID="):
                return l.strip().split("=", 1)[1]
    except OSError:
        pass
    return ""

def has_report15(n):
    d = open(f"/sys/class/hidraw/{n}/device/report_descriptor", "rb").read()
    i, rid = 0, 0
    while i < len(d):
        p = d[i]
        if p == 0xFE:
            i += 3 + (d[i + 1] if i + 1 < len(d) else 0); continue
        sz = 4 if (p & 3) == 3 else (p & 3)
        v = int.from_bytes(d[i + 1:i + 1 + sz], "little")
        if (p & 0xFC) == 0x84: rid = v
        elif (p & 0xFC) == 0x90 and rid == 15: return True
        i += 1 + sz
    return False

def hx(b): return " ".join(f"{x:02X}" for x in b)

nodes = [os.path.basename(p) for p in sorted(glob.glob("/sys/class/hidraw/hidraw*"))]
cands = [n for n in nodes if ":00000DB0:" in hid_id(n).upper()]
print("claw nodes:", cands)
for n in cands:
    ok = has_report15(n)
    print(f"/dev/{n} {hid_id(n)} report15={ok}")
    if not ok:
        continue
    try:
        fd = os.open(f"/dev/{n}", os.O_RDWR | os.O_NONBLOCK)
    except OSError as e:
        print(f"  no access: {e}  (run again with: sudo bash claw-diagnose.sh)")
        continue

    def ask(pkt, want, tries=3):
        for t in range(tries):
            os.write(fd, bytes(pkt + [0] * (64 - len(pkt))))
            end = time.time() + 1.0
            while time.time() < end:
                r, _, _ = select.select([fd], [], [], max(0, end - time.time()))
                if not r: break
                try: data = os.read(fd, 256)
                except BlockingIOError: continue
                print("   <-", hx(data[:16]), "..." if len(data) > 16 else "")
                if want(data): return data
        return None

    print("  read mode (cmd 26):")
    r = ask([0x0F, 0, 0, 0x3C, 0x26], lambda d: len(d) > 5 and d[4] == 0x27)
    print("  mode reply:", hx(r) if r else "none")
    print("  read light block (cmd 04, offset 586, 883 bytes):")
    block = b""
    off, left = 586, 883
    while left > 0:
        k = min(55, left)
        r = ask([0x0F, 0, 0, 0x3C, 0x04, 0, off >> 8, off & 255, k],
                lambda d, o=off, k=k: len(d) > 8 and d[4] == 0x05 and d[6] == o >> 8 and d[7] == o & 255 and d[8] == k)
        if not r:
            print(f"  no reply for offset {off}"); break
        block += r[9:9 + k]; off += k; left -= k
    if block:
        print("  light block bytes:", len(block))
        print("  active animation:", block[0])
        for a in range(4):
            b = 1 + a * 220
            if len(block) > b + 3:
                print(f"  animation {a}: keyframes={block[b]} effect={block[b+1]} speedbyte={block[b+2]} brightness={block[b+3]} frame0={hx(block[b+4:b+31])}")
        print("  raw:", hx(block))
    os.close(fd)
PY
else
  echo "python3 not found"
fi
echo "=== Ende ==="
} > "$OUT" 2>&1

[ -n "$SUDO_USER" ] && chown "$SUDO_USER" "$OUT" 2>/dev/null
echo "Fertig. Bitte diese Datei zurückschicken: $OUT"
