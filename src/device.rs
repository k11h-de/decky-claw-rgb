//! Talking to the controller: the Linux hidraw backend, a simulated controller
//! (used for the preview mode and the self-test), and the steps MSI Center M takes.

use crate::protocol::*;
use std::time::{Duration, Instant};

pub trait Transport {
    fn write(&mut self, packet: &[u8]) -> Result<(), String>;
    /// One input report, or None after `timeout_ms`.
    fn read(&mut self, timeout_ms: u64) -> Result<Option<Vec<u8>>, String>;
    fn name(&self) -> String;
}

/// A HID node found on the system.
#[derive(Clone, Debug)]
pub struct Candidate {
    pub path: String,
    pub hid_id: String,
    pub hid_name: String,
    pub pid: u16,
    pub has_command_report: bool,
    /// Kernel driver bound to the node ("hid-msi", "hid-generic" ...).
    pub driver: String,
    /// Controller firmware version (USB bcdDevice), e.g. 0x0314.
    pub firmware: Option<u16>,
}

/// The Linux hid-msi driver takes the controller's replies to "read profile" for itself and
/// drops them (claw_raw_event -> claw_profile_event returns -EINVAL when it didn't ask), so
/// nothing else can read the light block back while it is bound.
pub const READ_SWALLOWING_DRIVER: &str = "hid-msi";

impl Candidate {
    pub fn describe(&self) -> String {
        format!(
            "{}  {}  PID {:04X}  Treiber {}  Firmware {}  {}",
            self.path,
            if self.has_command_report {
                "Befehls-Schnittstelle (Report 15)"
            } else {
                "andere Schnittstelle"
            },
            self.pid,
            if self.driver.is_empty() { "?" } else { &self.driver },
            self.firmware.map(|b| format!("{b:04X}")).unwrap_or_else(|| "?".into()),
            self.hid_name
        )
    }
    pub fn target(&self) -> Target {
        Target {
            offset: light_offset_for_firmware(self.firmware),
            read_back: self.driver != READ_SWALLOWING_DRIVER,
            note: if self.driver == READ_SWALLOWING_DRIVER {
                format!(
                    "Kernel-Treiber hid-msi aktiv: Zurücklesen nicht möglich, Lichtadresse {} aus Firmware {}.",
                    light_offset_for_firmware(self.firmware),
                    self.firmware.map(|b| format!("{b:04X}")).unwrap_or_else(|| "?".into())
                )
            } else {
                String::new()
            },
        }
    }
}

/// Where and how to write on one controller.
#[derive(Clone, Debug)]
pub struct Target {
    pub offset: u16,
    /// Can the light block be read back first (safety check)?
    pub read_back: bool,
    pub note: String,
}

impl Default for Target {
    fn default() -> Self {
        Target { offset: LIGHT_OFFSET, read_back: true, note: String::new() }
    }
}

/// USB firmware version of the device a hidraw node belongs to.
pub fn firmware_of(sys_hidraw_device: &std::path::Path) -> Option<u16> {
    let mut p = std::fs::canonicalize(sys_hidraw_device).ok()?;
    for _ in 0..5 {
        let f = p.join("bcdDevice");
        if let Ok(s) = std::fs::read_to_string(&f) {
            return u16::from_str_radix(s.trim(), 16).ok();
        }
        if !p.pop() {
            break;
        }
    }
    None
}

/// Does a HID report descriptor declare output report 15? (Same test MSI uses.)
pub fn descriptor_has_output_report(desc: &[u8], report_id: u8) -> bool {
    let mut i = 0;
    let mut current_id: u32 = 0;
    while i < desc.len() {
        let prefix = desc[i];
        if prefix == 0xFE {
            // long item: size byte, tag byte, data
            if i + 1 >= desc.len() {
                break;
            }
            i += 3 + desc[i + 1] as usize;
            continue;
        }
        let size = match prefix & 0x03 {
            3 => 4,
            n => n as usize,
        };
        let mut value: u32 = 0;
        for k in 0..size {
            if let Some(b) = desc.get(i + 1 + k) {
                value |= (*b as u32) << (8 * k);
            }
        }
        let tag_type = prefix & 0xFC;
        if tag_type == 0x84 {
            current_id = value; // Report ID (global)
        } else if tag_type == 0x90 && current_id == report_id as u32 {
            return true; // Output main item under report 15
        }
        i += 1 + size;
    }
    false
}

/// Parse "0003:00000DB0:00001901" into (vid, pid).
pub fn parse_hid_id(s: &str) -> Option<(u16, u16)> {
    let parts: Vec<&str> = s.trim().split(':').collect();
    if parts.len() != 3 {
        return None;
    }
    let vid = u32::from_str_radix(parts[1], 16).ok()? as u16;
    let pid = u32::from_str_radix(parts[2], 16).ok()? as u16;
    Some((vid, pid))
}

/// Every hidraw node of the Claw's controller (vendor 0DB0), best one first.
#[cfg(target_os = "linux")]
pub fn find_candidates() -> Vec<Candidate> {
    let mut out = vec![];
    let Ok(dir) = std::fs::read_dir("/sys/class/hidraw") else {
        return out;
    };
    for e in dir.flatten() {
        let name = e.file_name().to_string_lossy().to_string();
        let base = e.path().join("device");
        let uevent = std::fs::read_to_string(base.join("uevent")).unwrap_or_default();
        let mut hid_id = String::new();
        let mut hid_name = String::new();
        let mut driver = String::new();
        for line in uevent.lines() {
            if let Some(v) = line.strip_prefix("HID_ID=") {
                hid_id = v.to_string();
            }
            if let Some(v) = line.strip_prefix("HID_NAME=") {
                hid_name = v.trim().to_string();
            }
            if let Some(v) = line.strip_prefix("DRIVER=") {
                driver = v.to_string();
            }
        }
        let Some((vid, pid)) = parse_hid_id(&hid_id) else {
            continue;
        };
        if vid != VID {
            continue;
        }
        let desc = std::fs::read(base.join("report_descriptor")).unwrap_or_default();
        out.push(Candidate {
            path: format!("/dev/{name}"),
            hid_id,
            hid_name,
            pid,
            has_command_report: descriptor_has_output_report(&desc, REPORT_ID),
            driver,
            firmware: firmware_of(&base),
        });
    }
    out.sort_by_key(|c| (!(c.has_command_report && PIDS.contains(&c.pid)), c.path.clone()));
    out
}

#[cfg(not(target_os = "linux"))]
pub fn find_candidates() -> Vec<Candidate> {
    vec![]
}

/// The best node to send light commands to.
pub fn pick(cands: &[Candidate]) -> Option<Candidate> {
    cands
        .iter()
        .find(|c| c.has_command_report && PIDS.contains(&c.pid))
        .cloned()
}

#[cfg(target_os = "linux")]
pub struct Hidraw {
    file: std::fs::File,
    path: String,
}

#[cfg(target_os = "linux")]
impl Hidraw {
    pub fn open(path: &str) -> Result<Hidraw, String> {
        let file = std::fs::OpenOptions::new()
            .read(true)
            .write(true)
            .open(path)
            .map_err(|e| {
                if e.kind() == std::io::ErrorKind::PermissionDenied {
                    format!("Kein Zugriff auf {path}. Einmal die Zugriffsregel installieren (siehe Anleitung) oder mit sudo starten.")
                } else {
                    format!("{path} lässt sich nicht öffnen: {e}")
                }
            })?;
        Ok(Hidraw {
            file,
            path: path.to_string(),
        })
    }
}

#[cfg(target_os = "linux")]
impl Transport for Hidraw {
    fn write(&mut self, packet: &[u8]) -> Result<(), String> {
        use std::io::Write;
        self.file
            .write_all(packet)
            .map_err(|e| format!("Senden fehlgeschlagen: {e}"))
    }
    fn read(&mut self, timeout_ms: u64) -> Result<Option<Vec<u8>>, String> {
        use std::io::Read;
        use std::os::unix::io::AsRawFd;
        let mut pfd = libc::pollfd {
            fd: self.file.as_raw_fd(),
            events: libc::POLLIN,
            revents: 0,
        };
        let r = unsafe { libc::poll(&mut pfd, 1, timeout_ms as i32) };
        if r < 0 {
            return Err("Warten auf Antwort fehlgeschlagen".into());
        }
        if r == 0 {
            return Ok(None);
        }
        let mut buf = [0u8; 256];
        let n = self
            .file
            .read(&mut buf)
            .map_err(|e| format!("Lesen fehlgeschlagen: {e}"))?;
        Ok(Some(buf[..n].to_vec()))
    }
    fn name(&self) -> String {
        self.path.clone()
    }
}

/// A pretend controller that answers like the real one; holds a 1478-byte profile.
pub struct SimController {
    pub profile: Vec<u8>,
    pub mode: GamepadMode,
    pub sent: Vec<Vec<u8>>,
    pub rom_saves: u32,
    /// Behave like the Linux hid-msi driver: replies to "read profile" never arrive.
    pub swallow_reads: bool,
    pending: Vec<Vec<u8>>,
}

pub const PROFILE_LEN: usize = 1478;

impl SimController {
    pub fn new() -> SimController {
        let mut profile = vec![0u8; PROFILE_LEN];
        let base = LIGHT_OFFSET as usize;
        profile[base] = 0;
        for i in 0..4 {
            let a = base + 1 + i * ANIMATION_LEN;
            profile[a] = 1;
            profile[a + 1] = EFFECT_NUM;
            profile[a + 2] = 3;
            profile[a + 3] = 100;
        }
        SimController {
            profile,
            mode: GamepadMode::XInput,
            sent: vec![],
            rom_saves: 0,
            swallow_reads: false,
            pending: vec![],
        }
    }
    pub fn light_bytes(&self) -> &[u8] {
        let b = LIGHT_OFFSET as usize;
        &self.profile[b..b + WRITE_LEN]
    }
}

impl Default for SimController {
    fn default() -> Self {
        Self::new()
    }
}

impl Transport for SimController {
    fn write(&mut self, p: &[u8]) -> Result<(), String> {
        if p.len() != PACKET_LEN || p[..4] != HEADER {
            return Err("Paket hat falsches Format".into());
        }
        self.sent.push(p.to_vec());
        let mut reply = vec![0u8; PACKET_LEN];
        reply[0] = 0x10;
        reply[3] = 0x3C;
        match p[4] {
            CMD_WRITE_PROFILE => {
                let off = p[6] as usize * 256 + p[7] as usize;
                let n = p[8] as usize;
                self.profile[off..off + n].copy_from_slice(&p[9..9 + n]);
                reply[4] = 0x06;
            }
            CMD_READ_PROFILE => {
                if self.swallow_reads {
                    return Ok(());
                }
                let off = p[6] as usize * 256 + p[7] as usize;
                let n = p[8] as usize;
                reply[4] = ACK_READ_PROFILE;
                reply[5..9].copy_from_slice(&p[5..9]);
                reply[9..9 + n].copy_from_slice(&self.profile[off..off + n]);
            }
            CMD_SYNC_TO_ROM => {
                self.rom_saves += 1;
                reply[4] = 0x06;
            }
            CMD_READ_MODE => {
                reply[4] = ACK_MODE;
                reply[5] = match self.mode {
                    GamepadMode::Desktop => 4,
                    GamepadMode::Msi => 3,
                    _ => 1,
                };
            }
            _ => reply[4] = 0x06,
        }
        // a status report the real controller may also send; must be ignored
        let mut noise = vec![0u8; PACKET_LEN];
        noise[0] = 0x10;
        noise[4] = 0xF4;
        self.pending.push(noise);
        self.pending.push(reply);
        Ok(())
    }
    fn read(&mut self, _timeout_ms: u64) -> Result<Option<Vec<u8>>, String> {
        if self.pending.is_empty() {
            return Ok(None);
        }
        Ok(Some(self.pending.remove(0)))
    }
    fn name(&self) -> String {
        "Vorschau (kein Gerät)".into()
    }
}

/// Wait up to `ms` for the reply to `packet`.
fn wait_reply(t: &mut dyn Transport, packet: &[u8], ms: u64) -> Result<Option<Vec<u8>>, String> {
    let deadline = Instant::now() + Duration::from_millis(ms);
    loop {
        let left = deadline.saturating_duration_since(Instant::now());
        if left.is_zero() {
            return Ok(None);
        }
        match t.read(left.as_millis() as u64)? {
            Some(r) if is_ack_for(packet, &r) => return Ok(Some(r)),
            Some(_) => continue,
            None => return Ok(None),
        }
    }
}

/// Send one packet and wait for its reply; resend like MSI does.
pub fn transact(t: &mut dyn Transport, packet: &[u8]) -> Result<Vec<u8>, String> {
    for _attempt in 0..=MAX_RESENDS {
        t.write(packet)?;
        if let Some(r) = wait_reply(t, packet, ACK_TIMEOUT_MS)? {
            return Ok(r);
        }
    }
    Err(format!(
        "Der Controller antwortet nicht auf Befehl {:02X}.",
        packet[4]
    ))
}

pub fn read_light_block(t: &mut dyn Transport, offset: u16) -> Result<Vec<u8>, String> {
    let mut out = Vec::with_capacity(LIGHT_BLOCK_LEN);
    for req in read_packets(offset, LIGHT_BLOCK_LEN) {
        let r = transact(t, &req)?;
        let n = req[8] as usize;
        if r.len() < 9 + n {
            return Err("Antwort zu kurz".into());
        }
        out.extend_from_slice(&r[9..9 + n]);
    }
    Ok(out)
}

pub fn read_mode(t: &mut dyn Transport) -> Result<GamepadMode, String> {
    let r = transact(t, &read_mode_packet())?;
    Ok(GamepadMode::from_byte(r[5]))
}

#[derive(Clone, Debug, Default)]
pub struct ApplyReport {
    pub packets_sent: usize,
    pub saved: bool,
    /// Saving was sent, but the controller didn't confirm it in time.
    pub save_unconfirmed: bool,
    pub mode: Option<GamepadMode>,
    pub check: String,
}

/// Do what MSI Center M does when you pick a light style: check, write to RAM,
/// and (if asked) make it permanent.
pub fn apply(
    t: &mut dyn Transport,
    s: &Settings,
    save: bool,
    force: bool,
    target: &Target,
) -> Result<ApplyReport, String> {
    let mut rep = ApplyReport::default();
    if target.read_back {
        let block = read_light_block(t, target.offset)?;
        let check = check_light_block(&block);
        rep.check = check.message.clone();
        if !check.ok && !force {
            return Err(check.message);
        }
    } else {
        rep.check = target.note.clone();
    }
    if s.style == Style::InfoMode {
        rep.mode = Some(read_mode(t)?);
    }
    let anim = build_animation(s, rep.mode);
    let data = serialize_light_write(&anim);
    for p in write_packets(&data, target.offset) {
        transact(t, &p)?;
        rep.packets_sent += 1;
    }
    if save {
        // Saving writes the controller's flash: send it once, never repeat it. The controller
        // may confirm only after the USB transfer (hid-msi doesn't wait for a reply at all).
        let p = sync_to_rom_packet();
        t.write(&p)?;
        rep.packets_sent += 1;
        rep.saved = true;
        rep.save_unconfirmed = wait_reply(t, &p, ACK_TIMEOUT_MS)?.is_none();
    }
    Ok(rep)
}

/// Open the real controller (Linux), or say why not.
pub fn open_device() -> Result<(Box<dyn Transport + Send>, Target), String> {
    #[cfg(target_os = "linux")]
    {
        let c = find_candidates();
        match pick(&c) {
            Some(c) => Ok((Box::new(Hidraw::open(&c.path)?), c.target())),
            None => Err(if c.is_empty() {
                "Kein Claw-Controller (USB 0DB0) gefunden.".to_string()
            } else {
                "Claw-Controller gefunden, aber keine Befehls-Schnittstelle (Report 15).".to_string()
            }),
        }
    }
    #[cfg(not(target_os = "linux"))]
    {
        Err("Dieses System ist kein Linux: nur Vorschau.".to_string())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sim_apply_roundtrip() {
        let mut sim = SimController::new();
        let mut s = Settings::default();
        s.style = Style::Wave;
        let rep = apply(&mut sim, &s, true, false, &Target::default()).unwrap();
        assert_eq!(rep.packets_sent, 6);
        assert_eq!(sim.rom_saves, 1);
        let expect = serialize_light_write(&build_animation(&s, None));
        assert_eq!(sim.light_bytes(), &expect[..]);
    }

    #[test]
    fn hid_msi_bound_skips_read_back() {
        // like a Claw A8 on SteamOS 3.11: the kernel driver swallows read replies
        let mut sim = SimController::new();
        sim.swallow_reads = true;
        let mut s = Settings::default();
        s.color_mode = ColorMode::Custom;
        s.style_colors_mut()[0] = RED;
        let c = Candidate {
            path: "/dev/hidraw0".into(),
            hid_id: "0003:00000DB0:00001901".into(),
            hid_name: String::new(),
            pid: 0x1901,
            has_command_report: true,
            driver: "hid-msi".into(),
            firmware: Some(0x0314),
        };
        let target = c.target();
        assert!(!target.read_back);
        assert_eq!(target.offset, 586);
        let rep = apply(&mut sim, &s, true, false, &target).unwrap();
        assert_eq!(rep.packets_sent, 6);
        assert!(sim.sent.iter().all(|p| p[4] != CMD_READ_PROFILE));
        assert_eq!(sim.sent.iter().filter(|p| p[4] == CMD_SYNC_TO_ROM).count(), 1);
        let expect = serialize_light_write(&build_animation(&s, None));
        assert_eq!(sim.light_bytes(), &expect[..]);
    }

    #[test]
    fn descriptor_scan() {
        // report id 15, output item
        let d = [0x06, 0x00, 0xFF, 0x09, 0x01, 0xA1, 0x01, 0x85, 0x0F, 0x95, 0x3F, 0x91, 0x02, 0xC0];
        assert!(descriptor_has_output_report(&d, 15));
        let d2 = [0x85, 0x05, 0x91, 0x02];
        assert!(!descriptor_has_output_report(&d2, 15));
    }
}
