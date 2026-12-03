//! Окно лабораторного интерфейса на Slint.
//!
//! Состав и поведение повторяют исходную `SchemKP.exe` и прежнюю
//! egui-версию: «ШиВх», «ШиВых», «Управляющие сигналы», «Осведомительные
//! сигналы», «Стробы», «Флаги», «Режим (сигнал Mode)», «Формат чисел с ПЗ»
//! и кнопки. Обмен идёт асинхронно: запись отправляется сразу, ответ моста
//! забирается таймером раз в 100 мс.
//!
//! Вся логика (протокол, разбор полей, правила стробов) — здесь; файл
//! `ui/app.slint` описывает только раскладку и обратные вызовы.

use crate::AppWindow;
use schemkp_core::bridge::{
    fmt_bin, fmt_dec, fmt_dk, fmt_hex, fmt_ok, fmt_pk, fmt_pz, Bridge, Code, FieldOrder, PzFormat,
    STROBE_OCLK, STROBE_RESET, STROBE_X, STROBE_Z,
};
use slint::{ComponentHandle, Model, ModelRc, Timer, TimerMode, VecModel};
use std::cell::RefCell;
use std::rc::Rc;
use std::time::{Duration, Instant};

const POLL_INTERVAL: Duration = Duration::from_millis(100);

/// Что именно редактирует пользователь.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Source {
    Hex,
    Dec,
    Bin,
    Pk,
    Ok,
    Dk,
    Pz,
}

impl Source {
    fn from_index(index: i32) -> Option<Self> {
        Some(match index {
            0 => Self::Hex,
            1 => Self::Dec,
            2 => Self::Bin,
            3 => Self::Pk,
            4 => Self::Ok,
            5 => Self::Dk,
            6 => Self::Pz,
            _ => return None,
        })
    }
}

/// Состояние инструмента: то же, что было в egui-приложении, но без
/// немедленного режима отрисовки. Модели Y/P — `Rc<VecModel<bool>>`, чтобы
/// 64 флажка не превращались в 64 свойства.
struct AppState {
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

    y_model: Rc<VecModel<bool>>,
    p_model: Rc<VecModel<bool>>,
}

impl AppState {
    fn new() -> Self {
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
            in_hex: String::new(),
            in_dec: String::new(),
            in_bin: String::new(),
            in_pk: String::new(),
            in_ok: String::new(),
            in_dk: String::new(),
            in_pz: String::new(),
            out_hex: String::new(),
            out_dec: String::new(),
            out_bin: String::new(),
            out_pk: String::new(),
            out_ok: String::new(),
            out_dk: String::new(),
            out_pz: String::new(),
            format: PzFormat::default(),
            last_poll: Instant::now(),
            y_model: Rc::new(VecModel::from(vec![false; 64])),
            p_model: Rc::new(VecModel::from(vec![false; 64])),
        };
        app.sync_input_fields();
        app.sync_output_fields();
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
                self.link = "Плата стенда не подключена!".to_owned();
                self.error = true;
                self.status = format!("Проверьте USB, питание и положение MODE ({err})");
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

    /// Забирает ответы моста не чаще раза в 100 мс и раскладывает их по
    /// полям. Возвращает `true`, если состояние изменилось.
    fn poll_bridge(&mut self) -> bool {
        if self.last_poll.elapsed() < POLL_INTERVAL {
            return false;
        }
        self.last_poll = Instant::now();
        let Some(bridge) = self.bridge.as_mut() else {
            return false;
        };
        let pairs = match bridge.poll() {
            Ok(pairs) => pairs,
            Err(err) => {
                self.fail(format!("Ошибка чтения моста: {err}"));
                return true;
            }
        };

        let mut in_changed = false;
        let mut out_changed = false;
        let mut p_changed = false;
        let mut changed = false;
        for (reg, value) in pairs {
            changed = true;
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
                    p_changed = true;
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
        if p_changed {
            self.sync_p_model();
        }
        changed
    }

    // -- действия ----------------------------------------------------------

    /// Разбор редактируемого поля и запись `BusIn`. `false` — значение не
    /// разобрано; в этом случае текст остаётся как ввёл пользователь.
    fn apply_busin(&mut self, ui: &AppWindow, source: Source) -> bool {
        let parsed = match source {
            Source::Hex => parse_hex(&ui.get_in_hex()),
            Source::Dec => parse_dec(&ui.get_in_dec()),
            Source::Bin => parse_bin(&ui.get_in_bin()),
            Source::Pk => parse_code(&ui.get_in_pk(), Code::Pk),
            Source::Ok => parse_code(&ui.get_in_ok(), Code::Ok),
            Source::Dk => parse_code(&ui.get_in_dk(), Code::Dk),
            Source::Pz => parse_pz(&ui.get_in_pz()),
        };
        let Some(value) = parsed else {
            // В оригинале сообщение зависит от поля: у ПЗ — про
            // шестнадцатеричный код, у остальных — общее.
            if source == Source::Pz {
                self.fail("Ошибка преобразования шестнадцатеричного числа");
            } else {
                self.fail("Неправильно введено число!");
            }
            return false;
        };

        self.busin = value;
        self.sync_input_fields();
        if let Some(bridge) = self.bridge.as_mut() {
            match bridge.set_busin(value) {
                Ok(()) => self.ok(format!("ШиВх ← 0x{value:08X}")),
                Err(err) => self.fail(format!("Ошибка записи ШиВх: {err}")),
            }
        }
        true
    }

    fn set_y_bit(&mut self, index: i32, on: bool) {
        if !(0..64).contains(&index) {
            return;
        }
        let index = index as usize;
        if on {
            self.y |= 1 << index;
        } else {
            self.y &= !(1 << index);
        }
        self.y_model.set_row_data(index, on);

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
    fn set_strobe(&mut self, index: i32, on: bool) {
        let bit = match index {
            0 => STROBE_RESET,
            1 => STROBE_OCLK,
            2 => STROBE_X,
            3 => STROBE_Z,
            _ => return,
        };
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

    fn set_mode(&mut self, mode: i32) {
        self.mode = (mode as u8) & 1;
        if let Some(bridge) = self.bridge.as_mut() {
            match bridge.set_mode(self.mode) {
                Ok(()) => self.ok(format!("Режим ← {}", mode_name(self.mode))),
                Err(err) => self.fail(format!("Ошибка записи режима: {err}")),
            }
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
        for i in 0..64 {
            self.y_model.set_row_data(i, false);
        }
        if let Some(bridge) = self.bridge.as_mut() {
            match bridge.reset_y() {
                Ok(()) => self.ok("Все Y сброшены"),
                Err(err) => self.fail(format!("Ошибка записи Y: {err}")),
            }
        }
    }

    fn set_format(&mut self, order: i32, characteristic: i32, mantissa: i32, exponent: i32) {
        self.format = PzFormat {
            order: if order == 1 {
                FieldOrder::Sfe
            } else {
                FieldOrder::Sef
            },
            characteristic: characteristic == 1,
            mantissa: code_from_index(mantissa),
            exponent: code_from_index(exponent),
        };
        self.sync_formats();
    }

    // -- синхронизация -----------------------------------------------------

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

    /// Обновляет модель P после чтения регистров. `bool`-модель — единый
    /// источник для 64 индикаторов.
    fn sync_p_model(&self) {
        for i in 0..64 {
            let on = (self.p >> i) & 1 == 1;
            if self.p_model.row_data(i) != Some(on) {
                self.p_model.set_row_data(i, on);
            }
        }
    }
}

/// Подключает обработчики Slint к состоянию и возвращает состояние.
fn attach(ui: &AppWindow) -> Rc<RefCell<AppState>> {
    let state = Rc::new(RefCell::new(AppState::new()));
    {
        let state = state.borrow();
        ui.set_y_bits(ModelRc::from(state.y_model.clone()));
        ui.set_p_bits(ModelRc::from(state.p_model.clone()));
    }

    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_field_committed(move |index| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let Some(source) = Source::from_index(index) else { return };
        let mut state = st.borrow_mut();
        if state.apply_busin(&ui, source) {
            push_all(&ui, &state);
        } else {
            push_status(&ui, &state);
        }
    });

    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_y_toggled(move |index, on| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let mut state = st.borrow_mut();
        state.set_y_bit(index, on);
        push_status(&ui, &state);
    });

    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_strobe_toggled(move |index, on| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let mut state = st.borrow_mut();
        state.set_strobe(index, on);
        push_all(&ui, &state);
    });

    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_mode_changed(move |mode| {
        let Some(ui) = ui_weak.upgrade() else { return };
        let mut state = st.borrow_mut();
        state.set_mode(mode);
        push_all(&ui, &state);
    });

    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_pz_changed(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        let mut state = st.borrow_mut();
        state.set_format(
            ui.get_pz_order(),
            ui.get_pz_characteristic(),
            ui.get_pz_mantissa(),
            ui.get_pz_exponent(),
        );
        push_all(&ui, &state);
    });

    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_refresh_output(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        let mut state = st.borrow_mut();
        state.refresh_output();
        push_status(&ui, &state);
    });

    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_refresh_p(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        let mut state = st.borrow_mut();
        state.refresh_p();
        push_status(&ui, &state);
    });

    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_reset_y(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        let mut state = st.borrow_mut();
        state.reset_y();
        push_all(&ui, &state);
    });

    let ui_weak = ui.as_weak();
    let st = state.clone();
    ui.on_reconnect(move || {
        let Some(ui) = ui_weak.upgrade() else { return };
        let mut state = st.borrow_mut();
        state.connect();
        push_all(&ui, &state);
    });

    state
}

/// Запускает окно: начальное подключение, таймер опроса, smoke/скриншот.
pub fn run(
    ui: AppWindow,
    smoke: bool,
    screenshot: Option<String>,
) -> Result<(), slint::PlatformError> {
    let state = attach(&ui);
    {
        let mut state = state.borrow_mut();
        state.connect();
        push_all(&ui, &state);
    }

    // Мост отвечает асинхронно — опрашиваем его раз в 100 мс.
    let poll_timer = Timer::default();
    {
        let ui_weak = ui.as_weak();
        let state = state.clone();
        poll_timer.start(TimerMode::Repeated, POLL_INTERVAL, move || {
            let Some(ui) = ui_weak.upgrade() else { return };
            let mut state = state.borrow_mut();
            if state.poll_bridge() {
                push_all(&ui, &state);
            }
        });
    }

    if smoke {
        Timer::single_shot(Duration::from_millis(1200), || {
            let _ = slint::quit_event_loop();
        });
    }

    // Снимок окна: ждём несколько кадров, затем сохраняем PPM и закрываемся.
    let shot_timer = Timer::default();
    if let Some(path) = screenshot {
        let ui_weak = ui.as_weak();
        let mut frames = 0u32;
        let mut done = false;
        shot_timer.start(TimerMode::Repeated, Duration::from_millis(100), move || {
            if done {
                return;
            }
            frames += 1;
            if frames < 8 {
                return;
            }
            done = true;
            let Some(ui) = ui_weak.upgrade() else {
                let _ = slint::quit_event_loop();
                return;
            };
            match ui.window().take_snapshot() {
                Ok(buffer) => match write_ppm(&path, &buffer) {
                    Ok(()) => eprintln!("снимок сохранён: {path}"),
                    Err(err) => eprintln!("не удалось сохранить снимок: {err}"),
                },
                Err(err) => eprintln!("не удалось получить снимок окна: {err}"),
            }
            let _ = slint::quit_event_loop();
        });
    }

    ui.run()
}

// -- обновление свойств Slint ---------------------------------------------

fn push_status(ui: &AppWindow, state: &AppState) {
    ui.set_connected(state.bridge.is_some());
    ui.set_link(state.link.clone().into());
    ui.set_status(state.status.clone().into());
    ui.set_status_error(state.error);
}

fn push_all(ui: &AppWindow, state: &AppState) {
    push_status(ui, state);

    ui.set_flags(i32::from(state.flags));
    ui.set_strobes(i32::from(state.strobes));
    ui.set_mode(i32::from(state.mode));
    ui.set_mode_label(mode_name(state.mode).into());
    ui.set_flags_label(format!("флаги {:02X}", state.flags).into());
    ui.set_strobes_label(format!("стробы {:02X}", state.strobes).into());

    ui.set_strobe_reset(state.strobes & STROBE_RESET != 0);
    ui.set_strobe_oclk(state.strobes & STROBE_OCLK != 0);
    ui.set_strobe_x(state.strobes & STROBE_X != 0);
    ui.set_strobe_z(state.strobes & STROBE_Z != 0);

    ui.set_flag_rdy(state.flags & 1 != 0);
    ui.set_flag_zf(state.flags & 2 != 0);
    ui.set_flag_sf(state.flags & 4 != 0);
    ui.set_flag_cf(state.flags & 8 != 0);
    ui.set_flag_prs(state.flags & 16 != 0);
    ui.set_flag_div0(state.flags & 32 != 0);

    ui.set_in_hex(state.in_hex.clone().into());
    ui.set_in_dec(state.in_dec.clone().into());
    ui.set_in_bin(state.in_bin.clone().into());
    ui.set_in_pk(state.in_pk.clone().into());
    ui.set_in_ok(state.in_ok.clone().into());
    ui.set_in_dk(state.in_dk.clone().into());
    ui.set_in_pz(state.in_pz.clone().into());

    ui.set_out_hex(state.out_hex.clone().into());
    ui.set_out_dec(state.out_dec.clone().into());
    ui.set_out_bin(state.out_bin.clone().into());
    ui.set_out_pk(state.out_pk.clone().into());
    ui.set_out_ok(state.out_ok.clone().into());
    ui.set_out_dk(state.out_dk.clone().into());
    ui.set_out_pz(state.out_pz.clone().into());

    ui.set_pz_order(match state.format.order {
        FieldOrder::Sef => 0,
        FieldOrder::Sfe => 1,
    });
    ui.set_pz_characteristic(if state.format.characteristic { 1 } else { 0 });
    ui.set_pz_mantissa(code_index(state.format.mantissa));
    ui.set_pz_exponent(code_index(state.format.exponent));
}

fn mode_name(mode: u8) -> &'static str {
    if mode & 1 == 1 {
        "Генератор (1)"
    } else {
        "Ручной (0)"
    }
}

fn code_index(code: Code) -> i32 {
    match code {
        Code::Dk => 0,
        Code::Pk => 1,
        Code::Ok => 2,
    }
}

fn code_from_index(index: i32) -> Code {
    match index {
        1 => Code::Pk,
        2 => Code::Ok,
        _ => Code::Dk,
    }
}

// -- сохранение снимка ------------------------------------------------------

/// Сохраняет RGBA-снимок Slint в PPM (P6) — без внешних зависимостей.
fn write_ppm(
    path: &str,
    image: &slint::SharedPixelBuffer<slint::Rgba8Pixel>,
) -> std::io::Result<()> {
    let width = image.width();
    let height = image.height();
    let mut out = Vec::with_capacity((width * height * 3 + 32) as usize);
    out.extend_from_slice(format!("P6\n{width} {height}\n255\n").as_bytes());
    for pixel in image.as_slice() {
        out.extend_from_slice(&[pixel.r, pixel.g, pixel.b]);
    }
    std::fs::write(path, out)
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
    if trimmed.is_empty() || trimmed.len() > 8 || !trimmed.chars().all(|c| c.is_ascii_hexdigit()) {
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
        assert_eq!(Source::from_index(0), Some(Source::Hex));
        assert_eq!(Source::from_index(6), Some(Source::Pz));
        assert_eq!(Source::from_index(7), None);
    }

    #[test]
    fn strobe_rules() {
        let mut app = AppState::new();

        app.set_strobe(1, true);
        assert_eq!(app.strobes, STROBE_OCLK);

        // X и Z взаимоисключающие.
        app.set_strobe(2, true);
        assert_eq!(app.strobes, STROBE_OCLK | STROBE_X);
        app.set_strobe(3, true);
        assert_eq!(app.strobes, STROBE_OCLK | STROBE_Z);

        // Снятие X/Z локально снимает уровень (в плату не пишется).
        app.set_strobe(2, false);
        assert_eq!(app.strobes, STROBE_OCLK | STROBE_Z);

        // Reset гасит OCLK/X/Z.
        app.set_strobe(0, true);
        assert_eq!(app.strobes, STROBE_RESET);
        app.set_strobe(0, false);
        assert_eq!(app.strobes, 0);
    }

    #[test]
    fn y_bits_update_model() {
        let mut app = AppState::new();
        app.set_y_bit(3, true);
        assert_eq!(app.y, 1 << 3);
        assert_eq!(app.y_model.row_data(3), Some(true));

        app.set_y_bit(3, false);
        assert_eq!(app.y, 0);
        assert_eq!(app.y_model.row_data(3), Some(false));

        app.set_y_bit(1, true);
        app.reset_y();
        assert_eq!(app.y, 0);
        assert_eq!(app.y_model.row_data(1), Some(false));
    }
}
