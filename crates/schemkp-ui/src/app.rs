//! Окно лабораторного интерфейса (immediate mode, egui).
//!
//! Состав и поведение повторяют исходную `SchemKP.exe`:
//! «ШиВх», «ШиВых», «Управляющие сигналы», «Осведомительные сигналы»,
//! «Стробы», «Флаги», «Режим (сигнал Mode)», «Формат чисел с ПЗ» и три
//! кнопки. Обмен идёт асинхронно: запись отправляется сразу, ответ моста
//! забирается таймером раз в 100 мс.

use schemkp_core::bridge::{
    fmt_bin, fmt_dec, fmt_dk, fmt_hex, fmt_ok, fmt_pk, fmt_pz, Bridge, Code, FieldOrder, PzFormat,
    FLAG_NAMES, STROBE_OCLK, STROBE_RESET, STROBE_X, STROBE_Z,
};
use eframe::egui;
use std::time::{Duration, Instant};

const POLL_INTERVAL: Duration = Duration::from_millis(100);
const FIELD_MONO: f32 = 12.0;

/// Что именно редактирует пользователь.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Source {
    Hex,
    Dec,
    Bin,
    Pk,
    Ok,
    Dk,
    Pz,
}

/// Отложенное действие: UI только собирает события, применяет их `apply`.
enum Action {
    BusIn(Source),
    YBit(usize, bool),
    Strobe(u8, bool),
    Mode(u8),
    RefreshOutput,
    RefreshP,
    ResetY,
    Reconnect,
}

pub struct App {
    bridge: Option<Bridge>,
    link: String,
    status: String,
    error: bool,

    busin: u32,
    busout: u32,
    p: u64,
    y: u64,
    flags: u8,
    mode: u8,
    strobes: u8,

    in_hex: String,
    in_dec: String,
    in_bin: String,
    in_pk: String,
    in_ok: String,
    in_dk: String,
    in_pz: String,

    out_hex: String,
    out_dec: String,
    out_bin: String,
    out_pk: String,
    out_ok: String,
    out_dk: String,
    out_pz: String,

    format: PzFormat,
    last_poll: Instant,
    smoke: bool,
    frames: u32,
    /// Куда сохранить снимок окна (`--screenshot FILE.ppm`).
    screenshot: Option<String>,
    shot_requested: bool,
}

impl App {
    pub fn new(cc: &eframe::CreationContext<'_>, smoke: bool, screenshot: Option<String>) -> Self {
        setup_fonts(&cc.egui_ctx);
        let mut app = Self {
            bridge: None,
            link: "не подключено".to_owned(),
            status: "Готово".to_owned(),
            error: false,
            busin: 0,
            busout: 0,
            p: 0,
            y: 0,
            flags: 0,
            mode: 0,
            strobes: 0,
            in_hex: "00000000".to_owned(),
            in_dec: "0".to_owned(),
            in_bin: fmt_bin(0, FieldOrder::Sef),
            in_pk: fmt_pk(0),
            in_ok: fmt_ok(0),
            in_dk: fmt_dk(0),
            in_pz: fmt_pz(0, PzFormat::default()),
            out_hex: "00000000".to_owned(),
            out_dec: "0".to_owned(),
            out_bin: fmt_bin(0, FieldOrder::Sef),
            out_pk: fmt_pk(0),
            out_ok: fmt_ok(0),
            out_dk: fmt_dk(0),
            out_pz: fmt_pz(0, PzFormat::default()),
            format: PzFormat::default(),
            last_poll: Instant::now(),
            smoke,
            frames: 0,
            screenshot,
            shot_requested: false,
        };
        app.connect();
        app
    }

    // -- связь -------------------------------------------------------------

    fn connect(&mut self) {
        match Bridge::open() {
            Ok(bridge) => {
                self.link = format!("плата {:04X}:{:04X}", bridge.vid(), bridge.pid());
                self.error = false;
                self.status = "Плата подключена".to_owned();
                self.bridge = Some(bridge);
                // Начальное состояние: как в оригинале после FormCreate.
                self.refresh_output();
                self.refresh_p();
            }
            Err(err) => {
                self.link = "не подключено".to_owned();
                self.error = true;
                self.status = format!("Плата стенда не подключена! ({err})");
                self.bridge = None;
            }
        }
    }

    fn fail(&mut self, message: impl Into<String>) {
        self.status = message.into();
        self.error = true;
    }

    fn ok(&mut self, message: impl Into<String>) {
        self.status = message.into();
        self.error = false;
    }

    /// Забирает ответы моста не чаще раза в 100 мс и раскладывает их по полям.
    fn poll_bridge(&mut self) {
        if self.last_poll.elapsed() < POLL_INTERVAL {
            return;
        }
        self.last_poll = Instant::now();
        let Some(bridge) = self.bridge.as_mut() else {
            return;
        };
        let pairs = match bridge.poll() {
            Ok(pairs) => pairs,
            Err(err) => {
                self.fail(format!("Ошибка чтения моста: {err}"));
                return;
            }
        };

        let mut in_changed = false;
        let mut out_changed = false;
        for (reg, value) in pairs {
            match reg {
                0x00..=0x03 => {
                    let shift = 8 * u32::from(reg);
                    self.busin = (self.busin & !(0xFF << shift)) | (u32::from(value) << shift);
                    in_changed = true;
                }
                0x04..=0x07 => {
                    let shift = 8 * u32::from(reg - 0x04);
                    self.busout = (self.busout & !(0xFF << shift)) | (u32::from(value) << shift);
                    out_changed = true;
                }
                0x08..=0x0F => {
                    let shift = 8 * u32::from(reg - 0x08);
                    self.p = (self.p & !(0xFF << shift)) | (u64::from(value) << shift);
                }
                0x11 => {
                    // Мост сообщает фактические уровни X и Z.
                    if value & STROBE_X == 0 {
                        self.strobes &= !STROBE_X;
                    }
                    if value & STROBE_Z == 0 {
                        self.strobes &= !STROBE_Z;
                    }
                }
                0x12 => self.flags = value,
                0x13 => self.mode = value & 1,
                _ => {}
            }
        }

        if in_changed {
            self.sync_input_fields();
        }
        if out_changed {
            self.sync_output_fields();
        }
    }

    // -- действия ----------------------------------------------------------

    fn apply(&mut self, action: Action) {
        match action {
            Action::BusIn(source) => self.apply_busin(source),
            Action::YBit(index, on) => self.set_y_bit(index, on),
            Action::Strobe(bit, on) => self.set_strobe(bit, on),
            Action::Mode(mode) => {
                self.mode = mode & 1;
                if let Some(bridge) = self.bridge.as_mut() {
                    match bridge.set_mode(self.mode) {
                        Ok(()) => self.ok(format!("Режим ← {}", mode_name(self.mode))),
                        Err(err) => self.fail(format!("Ошибка записи режима: {err}")),
                    }
                }
            }
            Action::RefreshOutput => self.refresh_output(),
            Action::RefreshP => self.refresh_p(),
            Action::ResetY => self.reset_y(),
            Action::Reconnect => self.connect(),
        }
    }

    fn refresh_output(&mut self) {
        if let Some(bridge) = self.bridge.as_mut() {
            match bridge.request_output() {
                Ok(()) => self.ok("Запрошены флаги и ШиВых"),
                Err(err) => self.fail(format!("Ошибка запроса: {err}")),
            }
        }
    }

    fn refresh_p(&mut self) {
        if let Some(bridge) = self.bridge.as_mut() {
            match bridge.request_p() {
                Ok(()) => self.ok("Запрошены осведомительные сигналы"),
                Err(err) => self.fail(format!("Ошибка запроса: {err}")),
            }
        }
    }

    fn reset_y(&mut self) {
        self.y = 0;
        if let Some(bridge) = self.bridge.as_mut() {
            match bridge.reset_y() {
                Ok(()) => self.ok("Все Y сброшены"),
                Err(err) => self.fail(format!("Ошибка записи Y: {err}")),
            }
        }
    }

    fn set_y_bit(&mut self, index: usize, on: bool) {
        if index >= 64 {
            return;
        }
        if on {
            self.y |= 1 << index;
        } else {
            self.y &= !(1 << index);
        }
        let byte = (self.y >> (8 * (index / 8))) as u8;
        if let Some(bridge) = self.bridge.as_mut() {
            if let Err(err) = bridge.set_y_byte((index / 8) as u8, byte) {
                self.fail(format!("Ошибка записи Y{index}: {err}"));
            }
        }
    }

    /// Обработка строба повторяет оригинал:
    /// Reset гасит OCLK/X/Z, X и Z взаимно исключаются, а снятие X/Z
    /// не передаётся в плату (уровень снимается только встречным сигналом).
    fn set_strobe(&mut self, bit: u8, on: bool) {
        match bit {
            STROBE_RESET => {
                self.strobes &= !(STROBE_OCLK | STROBE_X | STROBE_Z);
                if on {
                    self.strobes |= STROBE_RESET;
                } else {
                    self.strobes &= !STROBE_RESET;
                }
            }
            STROBE_OCLK => {
                if on {
                    self.strobes |= STROBE_OCLK;
                } else {
                    self.strobes &= !STROBE_OCLK;
                }
            }
            STROBE_X => {
                if on {
                    self.strobes |= STROBE_X;
                    self.strobes &= !STROBE_Z;
                } else {
                    self.strobes &= !STROBE_X;
                    return;
                }
            }
            STROBE_Z => {
                if on {
                    self.strobes |= STROBE_Z;
                    self.strobes &= !STROBE_X;
                } else {
                    self.strobes &= !STROBE_Z;
                    return;
                }
            }
            _ => return,
        }

        if let Some(bridge) = self.bridge.as_mut() {
            match bridge.set_strobes(self.strobes) {
                Ok(()) => self.ok(format!("Стробы ← 0x{:02X}", self.strobes)),
                Err(err) => self.fail(format!("Ошибка записи стробов: {err}")),
            }
        }
    }

    fn apply_busin(&mut self, source: Source) {
        let parsed = match source {
            Source::Hex => parse_hex(&self.in_hex),
            Source::Dec => parse_dec(&self.in_dec),
            Source::Bin => parse_bin(&self.in_bin),
            Source::Pk => parse_code(&self.in_pk, Code::Pk),
            Source::Ok => parse_code(&self.in_ok, Code::Ok),
            Source::Dk => parse_code(&self.in_dk, Code::Dk),
            Source::Pz => parse_pz(&self.in_pz),
        };
        let Some(value) = parsed else {
            // В оригинале сообщение зависит от поля: у ПЗ — про
            // шестнадцатеричный код (0x45A32C), у остальных — общее (0x45C450).
            if source == Source::Pz {
                self.fail("Ошибка преобразования шестнадцатеричного числа");
            } else {
                self.fail("Неправильно введено число!");
            }
            return;
        };

        self.busin = value;
        self.sync_input_fields();
        if let Some(bridge) = self.bridge.as_mut() {
            match bridge.set_busin(value) {
                Ok(()) => self.ok(format!("ШиВх ← 0x{value:08X}")),
                Err(err) => self.fail(format!("Ошибка записи ШиВх: {err}")),
            }
        }
    }

    // -- синхронизация полей ----------------------------------------------

    fn sync_input_fields(&mut self) {
        self.in_hex = fmt_hex(self.busin);
        self.in_dec = fmt_dec(self.busin);
        self.in_bin = fmt_bin(self.busin, self.format.order);
        self.in_pk = fmt_pk(self.busin);
        self.in_ok = fmt_ok(self.busin);
        self.in_dk = fmt_dk(self.busin);
        self.in_pz = fmt_pz(self.busin, self.format);
    }

    fn sync_output_fields(&mut self) {
        self.out_hex = fmt_hex(self.busout);
        self.out_dec = fmt_dec(self.busout);
        self.out_bin = fmt_bin(self.busout, self.format.order);
        self.out_pk = fmt_pk(self.busout);
        self.out_ok = fmt_ok(self.busout);
        self.out_dk = fmt_dk(self.busout);
        self.out_pz = fmt_pz(self.busout, self.format);
    }

    fn sync_formats(&mut self) {
        self.sync_input_fields();
        self.sync_output_fields();
    }

    // -- отрисовка ---------------------------------------------------------

    fn status_bar(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        ui.horizontal(|ui| {
            let color = if self.bridge.is_some() {
                egui::Color32::from_rgb(0x69, 0xC7, 0x7A)
            } else {
                egui::Color32::from_rgb(0xE5, 0x73, 0x73)
            };
            ui.colored_label(color, &self.link);
            ui.separator();
            let text = if self.error {
                egui::RichText::new(&self.status).color(egui::Color32::from_rgb(0xE5, 0x73, 0x73))
            } else {
                egui::RichText::new(&self.status)
            };
            ui.label(text);
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button("Переподключить").clicked() {
                    actions.push(Action::Reconnect);
                }
                ui.monospace(format!("стробы {:02X}", self.strobes));
                ui.monospace(format!("флаги {:02X}", self.flags));
                ui.monospace(mode_name(self.mode));
            });
        });
    }

    fn busin_group(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        group(ui, " ШиВх ", 300.0, |ui| {
            let mut apply = None;
            egui::Grid::new("busin_fields")
                .num_columns(2)
                .spacing([6.0, 4.0])
                .show(ui, |ui| {
                    if edit_row(ui, "16сс", &mut self.in_hex) {
                        apply = Some(Source::Hex);
                    }
                    if edit_row(ui, "10cc", &mut self.in_dec) {
                        apply = Some(Source::Dec);
                    }
                    if edit_row(ui, "2сс", &mut self.in_bin) {
                        apply = Some(Source::Bin);
                    }
                    if edit_row(ui, "ПК", &mut self.in_pk) {
                        apply = Some(Source::Pk);
                    }
                    if edit_row(ui, "ОК", &mut self.in_ok) {
                        apply = Some(Source::Ok);
                    }
                    if edit_row(ui, "ДК", &mut self.in_dk) {
                        apply = Some(Source::Dk);
                    }
                    // Поле «ПЗ» редактируемое, как в оригинале: ввод —
                    // шестнадцатеричный код числа с ПЗ по нажатию Enter.
                    if edit_row(ui, "ПЗ", &mut self.in_pz) {
                        apply = Some(Source::Pz);
                    }
                });
            if let Some(source) = apply {
                actions.push(Action::BusIn(source));
            }
        });
    }

    fn busout_group(&mut self, ui: &mut egui::Ui) {
        group(ui, " ШиВых ", 300.0, |ui| {
            egui::Grid::new("busout_fields")
                .num_columns(2)
                .spacing([6.0, 4.0])
                .show(ui, |ui| {
                    read_row(ui, "16сс", &self.out_hex);
                    read_row(ui, "10cc", &self.out_dec);
                    read_row(ui, "2сс", &self.out_bin);
                    read_row(ui, "ПК", &self.out_pk);
                    read_row(ui, "ОК", &self.out_ok);
                    read_row(ui, "ДК", &self.out_dk);
                    read_row(ui, "ПЗ", &self.out_pz);
                });
        });
    }

    fn y_group(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        group(ui, " Управляющие сигналы ", 648.0, |ui| {
            bit_grid(ui, "y_grid", self.y, true, |index, on| {
                actions.push(Action::YBit(index, on));
            });
        });
    }

    fn p_group(&mut self, ui: &mut egui::Ui) {
        group(ui, " Осведомительные сигналы ", 648.0, |ui| {
            bit_grid(ui, "p_grid", self.p, false, |_, _| {});
        });
    }

    fn buttons(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        ui.add_space(2.0);
        ui.horizontal(|ui| {
            if ui
                .add_sized([230.0, 24.0], egui::Button::new("Обновить флаги и ШиВых"))
                .clicked()
            {
                actions.push(Action::RefreshOutput);
            }
            if ui
                .add_sized([240.0, 24.0], egui::Button::new("Обновить осведомительные сигналы"))
                .clicked()
            {
                actions.push(Action::RefreshP);
            }
            if ui
                .add_sized([185.0, 24.0], egui::Button::new("Сбросить все Y"))
                .clicked()
            {
                actions.push(Action::ResetY);
            }
        });
    }

    fn mode_group(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        group(ui, " Режим (сигнал Mode) ", 236.0, |ui| {
            let mut mode = self.mode;
            ui.radio_value(&mut mode, 0, "Ручной (0)");
            ui.radio_value(&mut mode, 1, "Генератор (1)");
            if mode != self.mode {
                actions.push(Action::Mode(mode));
            }
        });
    }

    fn pz_group(&mut self, ui: &mut egui::Ui) {
        group(ui, " Формат чисел с ПЗ ", 236.0, |ui| {
            let mut changed = false;

            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(egui::RichText::new("Поля").small().weak());
                    let mut order = match self.format.order {
                        FieldOrder::Sef => 0,
                        FieldOrder::Sfe => 1,
                    };
                    changed |= ui.radio_value(&mut order, 0, "S - E - F").changed();
                    changed |= ui.radio_value(&mut order, 1, "S - F - E").changed();
                    self.format.order = if order == 0 {
                        FieldOrder::Sef
                    } else {
                        FieldOrder::Sfe
                    };
                });
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    ui.label(egui::RichText::new("Степень").small().weak());
                    let mut exp = usize::from(self.format.characteristic);
                    changed |= ui.radio_value(&mut exp, 0, "Порядок").changed();
                    changed |= ui.radio_value(&mut exp, 1, "Характеристика").changed();
                    self.format.characteristic = exp == 1;
                });
            });

            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(egui::RichText::new("Мантисса").small().weak());
                    changed |= code_radios(ui, &mut self.format.mantissa);
                });
                ui.add_space(8.0);
                ui.vertical(|ui| {
                    ui.label(egui::RichText::new("Порядок").small().weak());
                    changed |= code_radios(ui, &mut self.format.exponent);
                });
            });

            if changed {
                self.sync_formats();
            }
        });
    }

    fn strobes_group(&mut self, ui: &mut egui::Ui, actions: &mut Vec<Action>) {
        group(ui, " Стробы ", 92.0, |ui| {
            for (mask, name) in [
                (STROBE_RESET, "Reset"),
                (STROBE_OCLK, "OCLK"),
                (STROBE_X, "X"),
                (STROBE_Z, "Z"),
            ] {
                let mut on = self.strobes & mask != 0;
                if ui.checkbox(&mut on, name).changed() {
                    actions.push(Action::Strobe(mask, on));
                }
            }
        });
    }

    fn flags_group(&mut self, ui: &mut egui::Ui) {
        group(ui, " Флаги ", 92.0, |ui| {
            for (bit, name) in FLAG_NAMES.iter().enumerate() {
                let mut on = self.flags >> bit & 1 == 1;
                // Оригинал позволяет «щёлкнуть» флаг, но тут же возвращает
                // состояние из регистра — то есть поле только для чтения.
                let _ = ui.checkbox(&mut on, *name);
            }
        });
    }
}

impl eframe::App for App {
    fn ui(&mut self, ui: &mut egui::Ui, _frame: &mut eframe::Frame) {
        self.poll_bridge();

        let mut actions = Vec::new();

        egui::Panel::bottom("statusbar")
            .resizable(false)
            .show(ui, |ui| self.status_bar(ui, &mut actions));

        egui::CentralPanel::default().show(ui, |ui| {
            egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
                // Раскладка повторяет исходную форму: сверху «ШиВх»,
                // «ШиВых» и столбец «Режим»/«Формат чисел с ПЗ», ниже —
                // «Управляющие сигналы» со «Стробами», затем
                // «Осведомительные сигналы» с «Флагами».
                ui.vertical(|ui| {
                    ui.horizontal_top(|ui| {
                        self.busin_group(ui, &mut actions);
                        ui.add_space(4.0);
                        self.busout_group(ui);
                        ui.add_space(8.0);
                        ui.vertical(|ui| {
                            self.mode_group(ui, &mut actions);
                            ui.add_space(6.0);
                            self.pz_group(ui);
                        });
                    });
                    ui.add_space(6.0);
                    ui.horizontal_top(|ui| {
                        self.y_group(ui, &mut actions);
                        ui.add_space(8.0);
                        self.strobes_group(ui, &mut actions);
                    });
                    ui.add_space(6.0);
                    ui.horizontal_top(|ui| {
                        self.p_group(ui);
                        ui.add_space(8.0);
                        self.flags_group(ui);
                    });
                    self.buttons(ui, &mut actions);
                });
            });
        });

        for action in actions {
            self.apply(action);
        }

        if self.screenshot.is_some() {
            // Снимок делается после того, как окно и шрифты устоялись.
            if self.frames == 12 && !self.shot_requested {
                self.shot_requested = true;
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Screenshot(
                    egui::UserData::default(),
                ));
            }
            let shot = ui.ctx().input(|input| {
                input.events.iter().find_map(|event| match event {
                    egui::Event::Screenshot { image, .. } => Some(image.clone()),
                    _ => None,
                })
            });
            if let Some(image) = shot {
                if let Some(path) = self.screenshot.take() {
                    match write_ppm(&path, &image) {
                        Ok(()) => eprintln!("снимок сохранён: {path}"),
                        Err(err) => eprintln!("не удалось сохранить снимок: {err}"),
                    }
                }
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            }
            self.frames += 1;
            if self.frames > 120 {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }

        if self.smoke {
            self.frames += 1;
            if self.frames > 40 {
                ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }
        // Мост отвечает асинхронно — окно должно проснуться для опроса.
        ui.ctx().request_repaint_after(POLL_INTERVAL);
    }
}

// -- вспомогательные элементы ---------------------------------------------

fn mode_name(mode: u8) -> &'static str {
    if mode & 1 == 1 {
        "Генератор (1)"
    } else {
        "Ручной (0)"
    }
}

/// Рамка группы с заголовком.
fn group<R>(
    ui: &mut egui::Ui,
    title: &str,
    width: f32,
    add: impl FnOnce(&mut egui::Ui) -> R,
) -> R {
    egui::Frame::group(ui.style())
        .inner_margin(egui::Margin::symmetric(8, 6))
        .show(ui, |ui| {
            // Ширина фиксируется, чтобы сетки не растягивались на всё окно.
            ui.allocate_ui_with_layout(
                egui::vec2(width, 0.0),
                egui::Layout::top_down(egui::Align::Min),
                |ui| {
                    ui.set_width(width);
                    ui.label(egui::RichText::new(title).strong());
                    ui.add_space(2.0);
                    add(ui)
                },
            )
            .inner
        })
        .inner
}

fn field_style() -> egui::FontId {
    egui::FontId::monospace(FIELD_MONO)
}

/// Строка редактируемого поля. Возвращает `true`, если нажат Enter.
fn edit_row(ui: &mut egui::Ui, label: &str, text: &mut String) -> bool {
    ui.label(label);
    let response = ui.add(
        egui::TextEdit::singleline(text)
            .font(field_style())
            .desired_width(200.0),
    );
    ui.end_row();
    response.lost_focus() && ui.input(|i| i.key_pressed(egui::Key::Enter))
}

/// Строка поля только для чтения (как `ReadOnly` в оригинале).
fn read_row(ui: &mut egui::Ui, label: &str, text: &str) {
    ui.label(label);
    let mut copy = text.to_owned();
    ui.add(
        egui::TextEdit::singleline(&mut copy)
            .font(field_style())
            .desired_width(250.0)
            .interactive(false),
    );
    ui.end_row();
}

/// Сетка 4×16 чекбоксов «Y0…Y63» / «P0…P63».
fn bit_grid(
    ui: &mut egui::Ui,
    id: &str,
    value: u64,
    editable: bool,
    mut on_change: impl FnMut(usize, bool),
) {
    ui.scope(|ui| {
        // Как в оригинале: 16 ячеек по 40 px в ряд, подпись мелким шрифтом.
        ui.spacing_mut().item_spacing = egui::vec2(2.0, 3.0);
        ui.style_mut().override_text_style = Some(egui::TextStyle::Small);
        egui::Grid::new(id)
            .num_columns(16)
            .spacing([2.0, 3.0])
            .show(ui, |ui| {
                for row in 0..4 {
                    for col in 0..16 {
                        let index = row * 16 + col;
                        let mut on = value >> index & 1 == 1;
                        let prefix = if editable { "Y" } else { "P" };
                        let response = ui.checkbox(&mut on, format!("{prefix}{index}"));
                        if editable && response.changed() {
                            on_change(index, on);
                        }
                    }
                    ui.end_row();
                }
            });
    });
}

fn code_radios(ui: &mut egui::Ui, code: &mut Code) -> bool {
    let mut index = match code {
        Code::Dk => 0,
        Code::Pk => 1,
        Code::Ok => 2,
    };
    let mut changed = false;
    changed |= ui.radio_value(&mut index, 0, "ДК").changed();
    changed |= ui.radio_value(&mut index, 1, "ПК").changed();
    changed |= ui.radio_value(&mut index, 2, "ОК").changed();
    *code = match index {
        1 => Code::Pk,
        2 => Code::Ok,
        _ => Code::Dk,
    };
    changed
}

// -- разбор введённых чисел -------------------------------------------------

fn parse_hex(text: &str) -> Option<u32> {
    let trimmed = text.trim();
    let trimmed = trimmed
        .strip_prefix("0x")
        .or_else(|| trimmed.strip_prefix("0X"))
        .unwrap_or(trimmed);
    u32::from_str_radix(trimmed, 16).ok()
}

/// Разбор поля «ПЗ» (ШиВх): шестнадцатеричный код числа с ПЗ — только
/// цифры 0–9 и латинские a–f/A–F, не более 8 разрядов
/// (порт разборщика 0x45A1F4 из SchemKP.exe).
fn parse_pz(text: &str) -> Option<u32> {
    let trimmed = text.trim();
    if trimmed.is_empty()
        || trimmed.len() > 8
        || !trimmed.chars().all(|c| c.is_ascii_hexdigit())
    {
        return None;
    }
    u32::from_str_radix(trimmed, 16).ok()
}

fn parse_dec(text: &str) -> Option<u32> {
    text.trim().parse::<u32>().ok()
}

/// Разбор поля «2сс»: биты выводятся начиная с младшего, разделители полей
/// игнорируются.
fn parse_bin(text: &str) -> Option<u32> {
    let digits: Vec<bool> = text
        .chars()
        .filter_map(|c| match c {
            '0' => Some(false),
            '1' => Some(true),
            _ => None,
        })
        .collect();
    if digits.len() != 32 {
        return None;
    }
    let mut value = 0u32;
    for (i, bit) in digits.iter().enumerate() {
        if *bit {
            value |= 1 << i;
        }
    }
    Some(value)
}

/// Разбор дробного числа в ПК/ОК/ДК. Запятая и точка равнозначны.
fn parse_code(text: &str, code: Code) -> Option<u32> {
    let trimmed = text.trim().replace(',', ".");
    if trimmed == "Ошибка: -0" {
        return match code {
            Code::Pk => Some(0x8000_0000),
            Code::Ok => Some(0xFFFF_FFFF),
            Code::Dk => None,
        };
    }
    let value: f64 = trimmed.parse().ok()?;
    if !value.is_finite() || value.abs() > 1.0 {
        return None;
    }
    let negative = value.is_sign_negative();
    let magnitude = (value.abs() * 2_147_483_648.0).round() as u64;
    if magnitude > 0x7FFF_FFFF {
        return None;
    }
    let magnitude = magnitude as u32;

    Some(match code {
        Code::Pk => {
            if negative {
                0x8000_0000 | magnitude
            } else {
                magnitude
            }
        }
        Code::Ok => {
            if negative {
                0x8000_0000 | (!magnitude & 0x7FFF_FFFF)
            } else {
                magnitude
            }
        }
        Code::Dk => {
            let signed = if negative {
                -(magnitude as i64)
            } else {
                magnitude as i64
            };
            (signed as i32) as u32
        }
    })
}

/// Сохраняет снимок окна в формате PPM (P6) — без внешних зависимостей.
fn write_ppm(path: &str, image: &egui::ColorImage) -> std::io::Result<()> {
    let [w, h] = image.size;
    let mut out = Vec::with_capacity(w * h * 3 + 32);
    out.extend_from_slice(format!("P6\n{w} {h}\n255\n").as_bytes());
    for pixel in &image.pixels {
        out.extend_from_slice(&[pixel.r(), pixel.g(), pixel.b()]);
    }
    std::fs::write(path, out)
}

fn setup_fonts(ctx: &egui::Context) {
    let mut fonts = egui::FontDefinitions::default();
    for (family, candidates) in [
        (
            egui::FontFamily::Proportional,
            &[
                "/usr/share/fonts/truetype/dejavu/DejaVuSans.ttf",
                "/usr/share/fonts/TTF/DejaVuSans.ttf",
                "/usr/share/fonts/dejavu/DejaVuSans.ttf",
            ][..],
        ),
        (
            egui::FontFamily::Monospace,
            &[
                "/usr/share/fonts/truetype/dejavu/DejaVuSansMono.ttf",
                "/usr/share/fonts/TTF/DejaVuSansMono.ttf",
                "/usr/share/fonts/dejavu/DejaVuSansMono.ttf",
            ][..],
        ),
    ] {
        for path in candidates {
            if let Ok(bytes) = std::fs::read(path) {
                let name = path.rsplit('/').next().unwrap_or("font").to_owned();
                fonts.font_data.insert(
                    name.clone(),
                    std::sync::Arc::new(egui::FontData::from_owned(bytes)),
                );
                fonts.families.entry(family).or_default().insert(0, name);
                break;
            }
        }
    }
    ctx.set_fonts(fonts);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parse_formats() {
        assert_eq!(parse_hex("DEADBEEF"), Some(0xDEAD_BEEF));
        assert_eq!(parse_hex("0x10"), Some(0x10));
        assert_eq!(parse_dec("4294967295"), Some(u32::MAX));
        assert_eq!(parse_bin("1.00000000.00000000000000000000000"), Some(1));
        assert_eq!(parse_code("-0.5", Code::Pk), Some(0x8000_0000 | 0x4000_0000));
        assert_eq!(parse_code("-0.5", Code::Ok), Some(0x8000_0000 | 0x3FFF_FFFF));
        assert_eq!(parse_code("-0.5", Code::Dk), Some(0xC000_0000));
    }
}
