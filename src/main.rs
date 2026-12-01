//! Claw Licht: set the MSI Claw's RGB lights under Linux / SteamOS.
//! The window mirrors MSI Center M's "Mystic Light" page; the commands mirror
//! what MSI Center M sends (see MECHANICS.md).

mod cli;
mod device;
mod diag;
mod protocol;
mod ui;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |f: &str| args.iter().any(|a| a == f);
    let value = |f: &str| {
        args.iter()
            .position(|a| a == f)
            .and_then(|p| args.get(p + 1))
            .cloned()
    };
    if has("--help") || has("-h") {
        print!("{}", cli::HELP);
        return;
    }
    if has("--detect") {
        std::process::exit(cli::detect());
    }
    if has("--diagnose") {
        let file = value("--diagnose").filter(|v| !v.starts_with("--"));
        match diag::write(file) {
            Ok(p) => {
                println!("Diagnose gespeichert: {p}");
                return;
            }
            Err(e) => {
                eprintln!("{e}");
                std::process::exit(1);
            }
        }
    }
    if has("--apply") {
        std::process::exit(cli::run_apply(&args));
    }
    let mode = if let Some(p) = value("--screenshot") {
        ui::RunMode::Screenshot(p)
    } else if let Some(p) = value("--self-test") {
        ui::RunMode::SelfTest(p)
    } else {
        ui::RunMode::Normal
    };
    let conf = macroquad::window::Conf {
        window_title: "Claw Licht".to_string(),
        window_width: 1280,
        window_height: 800,
        high_dpi: false,
        window_resizable: true,
        ..Default::default()
    };
    macroquad::Window::from_config(conf, ui::run(mode));
}
