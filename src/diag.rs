//! Diagnosis report: what the system shows about the Claw's controller, plus a
//! read-only probe (asks for the gamepad mode and reads the light block back).
//! Nothing here writes to the controller's settings.

use crate::device::{self, Transport};
use crate::protocol::*;
use std::fmt::Write as _;
use std::time::{Duration, Instant};

fn read(p: &str) -> String {
    std::fs::read_to_string(p).unwrap_or_default().trim().to_string()
}

pub fn default_path() -> String {
    let home = std::env::var("HOME").unwrap_or_else(|_| "/tmp".into());
    format!("{home}/claw-diagnose.txt")
}

/// One request, one short wait, at most two tries (quicker than `apply`).
fn ask(t: &mut dyn Transport, req: &[u8], out: &mut String) -> Option<Vec<u8>> {
    for _ in 0..2 {
        if let Err(e) = t.write(req) {
            let _ = writeln!(out, "   write error: {e}");
            return None;
        }
        let end = Instant::now() + Duration::from_millis(800);
        loop {
            let left = end.saturating_duration_since(Instant::now());
            if left.is_zero() {
                break;
            }
            match t.read(left.as_millis() as u64) {
                Ok(Some(r)) => {
                    let n = r.len().min(16);
                    let _ = writeln!(out, "   <- {}{}", hex_bytes(&r[..n]), if r.len() > 16 { " ..." } else { "" });
                    if is_ack_for(req, &r) {
                        return Some(r);
                    }
                }
                Ok(None) => break,
                Err(e) => {
                    let _ = writeln!(out, "   read error: {e}");
                    return None;
                }
            }
        }
    }
    None
}

pub fn probe(t: &mut dyn Transport, out: &mut String, offset: u16) {
    let _ = writeln!(out, "-- probe on {} (read-only)", t.name());
    let _ = writeln!(out, "  read mode (26):");
    match ask(t, &read_mode_packet(), out) {
        Some(r) => {
            let _ = writeln!(out, "  mode = {} ({})", r[5], GamepadMode::from_byte(r[5]).label());
        }
        None => {
            let _ = writeln!(out, "  no mode reply");
        }
    }
    let _ = writeln!(out, "  read light block (04, offset {offset}, {LIGHT_BLOCK_LEN} bytes):");
    let mut block = vec![];
    for req in read_packets(offset, LIGHT_BLOCK_LEN) {
        let n = req[8] as usize;
        match ask(t, &req, out) {
            Some(r) if r.len() >= 9 + n => block.extend_from_slice(&r[9..9 + n]),
            _ => {
                let _ = writeln!(out, "  no reply for offset {}", req[6] as usize * 256 + req[7] as usize);
                break;
            }
        }
    }
    if !block.is_empty() {
        let c = check_light_block(&block);
        let _ = writeln!(out, "  bytes read: {}; check ok = {}; {}", block.len(), c.ok, c.message);
        for a in 0..4 {
            let b = 1 + a * ANIMATION_LEN;
            if block.len() > b + 31 {
                let _ = writeln!(
                    out,
                    "  animation {a}: keyframes={} effect={} speedbyte={} brightness={} frame0={}",
                    block[b],
                    block[b + 1],
                    block[b + 2],
                    block[b + 3],
                    hex_bytes(&block[b + 4..b + 31])
                );
            }
        }
        let _ = writeln!(out, "  raw: {}", hex_bytes(&block));
    }
}

pub fn report() -> String {
    let mut o = String::new();
    let _ = writeln!(o, "=== Claw Licht {} diagnosis ===", env!("CARGO_PKG_VERSION"));
    let _ = writeln!(o, "-- system");
    let _ = writeln!(o, "{}", read("/proc/version"));
    for l in read("/etc/os-release").lines() {
        if ["NAME=", "VERSION_ID=", "BUILD_ID=", "VARIANT_ID="].iter().any(|p| l.starts_with(p)) {
            let _ = writeln!(o, "{l}");
        }
    }
    for f in ["sys_vendor", "product_name", "product_version", "board_name", "bios_version"] {
        let _ = writeln!(o, "{f}: {}", read(&format!("/sys/class/dmi/id/{f}")));
    }
    let _ = writeln!(o, "-- usb devices of vendor 0db0");
    if let Ok(d) = std::fs::read_dir("/sys/bus/usb/devices") {
        let mut v: Vec<_> = d.flatten().map(|e| e.path()).collect();
        v.sort();
        for p in v {
            let ps = p.to_string_lossy().to_string();
            if read(&format!("{ps}/idVendor")) == "0db0" {
                let _ = writeln!(
                    o,
                    "{ps} 0db0:{} {} / {} fw={}",
                    read(&format!("{ps}/idProduct")),
                    read(&format!("{ps}/manufacturer")),
                    read(&format!("{ps}/product")),
                    read(&format!("{ps}/bcdDevice"))
                );
            }
        }
    }
    let _ = writeln!(o, "-- hidraw nodes");
    if let Ok(d) = std::fs::read_dir("/sys/class/hidraw") {
        let mut v: Vec<_> = d.flatten().map(|e| e.file_name().to_string_lossy().to_string()).collect();
        v.sort();
        for n in v {
            let ue = read(&format!("/sys/class/hidraw/{n}/device/uevent"));
            let id = ue.lines().find(|l| l.starts_with("HID_ID=")).unwrap_or("").to_string();
            let name = ue.lines().find(|l| l.starts_with("HID_NAME=")).unwrap_or("").to_string();
            let drv = ue.lines().find(|l| l.starts_with("DRIVER=")).unwrap_or("").to_string();
            let mut perm = String::new();
            #[cfg(unix)]
            {
                use std::os::unix::fs::MetadataExt;
                if let Ok(m) = std::fs::metadata(format!("/dev/{n}")) {
                    perm = format!("mode={:o} uid={} gid={}", m.mode() & 0o777, m.uid(), m.gid());
                }
            }
            let _ = writeln!(o, "/dev/{n} {perm} {id} {name} {drv}");
            if id.to_uppercase().contains(":00000DB0:") {
                let desc = std::fs::read(format!("/sys/class/hidraw/{n}/device/report_descriptor")).unwrap_or_default();
                let _ = writeln!(
                    o,
                    "   output report 15: {}; descriptor: {}",
                    device::descriptor_has_output_report(&desc, REPORT_ID),
                    hex_bytes(&desc)
                );
            }
        }
    }
    let _ = writeln!(o, "-- programs that may also use the controller");
    if let Ok(d) = std::fs::read_dir("/proc") {
        for e in d.flatten() {
            let comm = read(&format!("{}/comm", e.path().to_string_lossy()));
            let l = comm.to_lowercase();
            if ["hhd", "handheld", "inputplumber", "openrgb"].iter().any(|k| l.contains(k)) {
                let _ = writeln!(o, "{} {}", e.file_name().to_string_lossy(), comm);
            }
        }
    }
    let _ = writeln!(o, "-- detection");
    let c = device::find_candidates();
    for x in &c {
        let _ = writeln!(o, "{}", x.describe());
    }
    match device::pick(&c) {
        Some(p) => {
            let target = p.target();
            let _ = writeln!(
                o,
                "chosen: {} (light address {}, read-back {}) {}",
                p.path, target.offset, target.read_back, target.note
            );
            #[cfg(target_os = "linux")]
            match device::Hidraw::open(&p.path) {
                Ok(mut h) => probe(&mut h, &mut o, target.offset),
                Err(e) => {
                    let _ = writeln!(o, "probe skipped: {e}");
                }
            }
        }
        None => {
            let _ = writeln!(o, "no command interface found");
        }
    }
    let _ = writeln!(o, "=== end ===");
    o
}

/// Write the report; returns the path or an error text.
pub fn write(path: Option<String>) -> Result<String, String> {
    let p = path.unwrap_or_else(default_path);
    std::fs::write(&p, report()).map_err(|e| format!("{p}: {e}"))?;
    Ok(p)
}

#[cfg(test)]
mod tests {
    #[test]
    fn probe_against_sim() {
        let mut sim = crate::device::SimController::new();
        let mut out = String::new();
        super::probe(&mut sim, &mut out, crate::protocol::LIGHT_OFFSET);
        assert!(out.contains("mode = 1"), "{out}");
        assert!(out.contains("bytes read: 883; check ok = true"), "{out}");
        // the probe must never write to the profile
        assert!(sim.sent.iter().all(|p| p[4] != crate::protocol::CMD_WRITE_PROFILE && p[4] != crate::protocol::CMD_SYNC_TO_ROM));
    }
}
