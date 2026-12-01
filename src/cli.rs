//! Command-line use, without a window (for scripts, autostart or a terminal).

use crate::device::*;
use crate::protocol::*;

pub const HELP: &str = "claw-licht: RGB-Licht des MSI Claw unter Linux/SteamOS

Ohne Optionen öffnet sich das Fenster.

  claw-licht --detect
      Zeigt alle gefundenen Claw-Controller-Schnittstellen.
  claw-licht --diagnose [datei]
      Schreibt einen Diagnose-Bericht (Standard: ~/claw-diagnose.txt);
      fragt den Controller nur ab, ändert nichts.
  claw-licht --apply <stil> [Optionen]
      stil: off | steady | breath | cycle | wave | info
      --colors ff0000,00ff00   eigene Farben (sonst MSI-Regenbogen)
      --speed slow|medium|fast
      --ccw                    Welle gegen den Uhrzeigersinn
      --brightness 0-100       (MSI nutzt nur 0 oder 100)
      --save                   dauerhaft im Controller speichern
      --force                  auch schreiben, wenn die Prüfung fehlschlägt
      --dry-run                nur zeigen, was gesendet würde
  claw-licht --screenshot bild.png | --self-test ergebnis.json
";

pub fn parse_settings(args: &[String]) -> Result<(Settings, bool, bool, bool), String> {
    let mut s = Settings::default();
    let mut save = false;
    let mut force = false;
    let mut dry = false;
    let mut i = 0;
    let style_name = args
        .iter()
        .position(|a| a == "--apply")
        .and_then(|p| args.get(p + 1))
        .ok_or("Nach --apply fehlt der Stil.")?;
    s.style = Style::from_cli(style_name).ok_or(format!("Unbekannter Stil: {style_name}"))?;
    while i < args.len() {
        match args[i].as_str() {
            "--colors" => {
                let v = args.get(i + 1).ok_or("Nach --colors fehlen Farben.")?;
                let cols: Vec<Rgb> = v
                    .split(',')
                    .map(|c| Rgb::parse(c).ok_or(format!("Keine Farbe: {c}")))
                    .collect::<Result<_, _>>()?;
                s.color_mode = ColorMode::Custom;
                let slots = s.style.color_slots().max(1);
                let dst = s.style_colors_mut();
                for k in 0..slots {
                    dst[k] = cols[k.min(cols.len() - 1)];
                }
                i += 1;
            }
            "--speed" => {
                let v = args.get(i + 1).ok_or("Nach --speed fehlt der Wert.")?;
                s.speed = Speed::from_cli(v).ok_or(format!("Unbekanntes Tempo: {v}"))?;
                i += 1;
            }
            "--brightness" => {
                let v = args.get(i + 1).ok_or("Nach --brightness fehlt der Wert.")?;
                s.brightness = v.parse::<u8>().map_err(|_| "Helligkeit 0-100")?.min(100);
                i += 1;
            }
            "--ccw" => s.direction = Direction::CounterClockwise,
            "--save" => save = true,
            "--force" => force = true,
            "--dry-run" => dry = true,
            _ => {}
        }
        i += 1;
    }
    Ok((s, save, force, dry))
}

pub fn detect() -> i32 {
    let c = find_candidates();
    if c.is_empty() {
        println!("Kein Claw-Controller (USB-Hersteller 0DB0) gefunden.");
        if !cfg!(target_os = "linux") {
            println!("(Dieses System ist kein Linux.)");
        }
        return 1;
    }
    for x in &c {
        println!("{}", x.describe());
    }
    match pick(&c) {
        Some(p) => {
            println!("→ Licht-Befehle gehen an {}", p.path);
            0
        }
        None => {
            println!("→ Keine passende Befehls-Schnittstelle dabei.");
            1
        }
    }
}

/// How saving went, for messages.
pub fn save_text(r: &ApplyReport) -> &'static str {
    if r.save_unconfirmed {
        ", Speichern gesendet (ohne Bestätigung vom Controller)"
    } else if r.saved {
        ", dauerhaft gespeichert"
    } else {
        ""
    }
}

pub fn run_apply(args: &[String]) -> i32 {
    let (s, save, force, dry) = match parse_settings(args) {
        Ok(v) => v,
        Err(e) => {
            eprintln!("{e}");
            return 2;
        }
    };
    if dry {
        let a = build_animation(&s, Some(GamepadMode::XInput));
        for p in write_packets(&serialize_light_write(&a), LIGHT_OFFSET) {
            println!("{}", hex_bytes(&p));
        }
        if save {
            println!("{}", hex_bytes(&sync_to_rom_packet()));
        }
        return 0;
    }
    let (mut dev, target) = match open_device() {
        Ok(d) => d,
        Err(e) => {
            eprintln!("{e}");
            return 1;
        }
    };
    match apply(dev.as_mut(), &s, save, force, &target) {
        Ok(r) => {
            if !r.check.is_empty() {
                println!("{}", r.check);
            }
            println!(
                "Fertig: {} Pakete an {} gesendet{}.",
                r.packets_sent,
                dev.name(),
                save_text(&r)
            );
            0
        }
        Err(e) => {
            eprintln!("{e}");
            1
        }
    }
}
