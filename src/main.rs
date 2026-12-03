//! schemkp-gui — замена SchemKP.exe для стенда miniDiLaB-CIII.
//!
//! Сборка:  cargo build --release
//! Запуск:  ./target/release/schemkp-gui
//! Автономно (без окна):  --status / --cell-test
//! Проверка запуска без платы: ./target/release/schemkp-gui --smoke

mod app;
mod bridge;
mod cli;
mod usb;

use eframe::egui;

/// Действие автономного режима, выполняется без создания окна.
enum Headless {
    Status,
    CellTest,
}

fn main() -> eframe::Result<()> {
    let mut args = std::env::args().skip(1);
    let mut smoke = false;
    let mut screenshot = None;
    let mut headless = None;
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--smoke" => smoke = true,
            "--screenshot" => screenshot = args.next(),
            "--status" => headless = Some(Headless::Status),
            "--cell-test" => headless = Some(Headless::CellTest),
            _ => {}
        }
    }

    // Автономные сценарии не создают окно: они нужны для program.sh --probe
    // и для проверки ячейки, когда GUI не требуется.
    if let Some(action) = headless {
        let code = match action {
            Headless::Status => cli::status(),
            Headless::CellTest => cli::cell_test(),
        };
        std::process::exit(code);
    }

    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default()
            .with_title("Схемотехника ЭВМ. Синтез ОЧ АЛУ — SchemKP (Linux)")
            .with_inner_size([960.0, 660.0])
            .with_min_inner_size([880.0, 600.0]),
        ..Default::default()
    };

    eframe::run_native(
        "schemkp-gui",
        options,
        Box::new(move |cc| Ok(Box::new(app::App::new(cc, smoke, screenshot)))),
    )
}
