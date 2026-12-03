//! schemkp-gui — замена SchemKP.exe для стенда miniDiLaB-CIII.
//!
//! Сборка:  cargo build --release
//! Запуск:  ./target/release/schemkp-gui
//! Автономно (без окна):  --status / --cell-test
//! Проверка запуска без платы: ./target/release/schemkp-gui --smoke

mod app;
mod cli;

slint::include_modules!();


/// Действие автономного режима, выполняется без создания окна.
enum Headless {
    Status,
    CellTest,
}

fn main() -> Result<(), slint::PlatformError> {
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

    let ui = AppWindow::new()?;
    app::run(ui, smoke, screenshot)
}
