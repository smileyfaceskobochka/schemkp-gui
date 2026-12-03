//! Протокол модуля `USBBridge` стенда miniDiLaB-CIII.
//!
//! Обмен восстановлен по дизассемблеру исходной `SchemKP.exe`. Каждая
//! транзакция — ровно два байта: адрес и данные.
//!
//! * запись регистра `N`: `0x80 | N`, затем байт данных;
//! * чтение регистра `N`: байт `N`, затем `0x00` (заглушка); мост отвечает
//!   парой `[N & 0x7F, данные]`.
//!
//! Транзакции можно объединять в один USB-пакет: например, запись `BusIn`
//! отправляется восемью байтами, а запрос `P` — шестнадцатью.
//!
//! Карта регистров (адрес — младшие 5 бит):
//!
//! | адрес   | регистр     | назначение                                  |
//! |---------|-------------|---------------------------------------------|
//! | 0x00–03 | `BusIn`     | входная шина данных                         |
//! | 0x04–07 | `BusOut`    | шина результата                             |
//! | 0x08–0F | `P`         | осведомительные сигналы                     |
//! | 0x11    | `DOStrobes` | бит 0 — Reset, 1 — OCLK, 2 — X, 3 — Z       |
//! | 0x12    | `Flags`     | RDY, ZF, SF, CF, ПРС, Дел/0                 |
//! | 0x13    | `DOMode`    | 0 — ручной режим, 1 — «Генератор»           |
//! | 0x14–1B | `DOY`       | управляющие сигналы Y0…Y63                  |

use crate::usb::Device;

pub const REG_BUSIN: u8 = 0x00;
pub const REG_BUSOUT: u8 = 0x04;
pub const REG_P: u8 = 0x08;
pub const REG_STROBES: u8 = 0x11;
pub const REG_FLAGS: u8 = 0x12;
pub const REG_MODE: u8 = 0x13;
pub const REG_Y: u8 = 0x14;

pub const STROBE_RESET: u8 = 1 << 0;
pub const STROBE_OCLK: u8 = 1 << 1;
pub const STROBE_X: u8 = 1 << 2;
pub const STROBE_Z: u8 = 1 << 3;

/// Подписи флагов в порядке битов регистра `Flags`.
pub const FLAG_NAMES: [&str; 6] = ["RDY", "ZF", "SF", "CF", "ПРС", "Дел/0"];

pub struct Bridge {
    dev: Device,
    vid: u16,
    pid: u16,
    /// Ожидаемый адрес ответа: `None` — ждём байт адреса, `Some` — байт данных.
    pending_reg: Option<u8>,
}

impl Bridge {
    /// Открывает первое доступное устройство и очищает очереди.
    pub fn open() -> Result<Self, String> {
        let (dev, vid, pid) = Device::open()?;
        Ok(Self {
            dev,
            vid,
            pid,
            pending_reg: None,
        })
    }

    pub fn vid(&self) -> u16 {
        self.vid
    }

    pub fn pid(&self) -> u16 {
        self.pid
    }

    fn send(&mut self, bytes: &[u8]) -> Result<(), String> {
        self.dev.write(bytes)
    }

    /// Отправка подготовленной партии транзакций одним USB-пакетом.
    pub fn send_batch(&mut self, bytes: &[u8]) -> Result<(), String> {
        self.send(bytes)
    }

    /// Запись одного регистра: `[0x80|N, value]`.
    pub fn write_reg(&mut self, reg: u8, value: u8) -> Result<(), String> {
        self.send(&[0x80 | (reg & 0x7F), value])
    }

    /// Запрос чтения регистра: `[N, 0x00]`. Ответ придёт асинхронно и будет
    /// разобран `poll`.
    pub fn request_reg(&mut self, reg: u8) -> Result<(), String> {
        self.send(&[reg & 0x7F, 0x00])
    }

    /// Запись `BusIn[31:0]` одним пакетом из четырёх транзакций.
    pub fn set_busin(&mut self, value: u32) -> Result<(), String> {
        let mut buf = [0u8; 8];
        for i in 0..4 {
            buf[2 * i] = 0x80 | (REG_BUSIN + i as u8);
            buf[2 * i + 1] = (value >> (8 * i)) as u8;
        }
        self.send(&buf)
    }

    /// Запись одного байта `Y` (регистры `0x14…0x1B`).
    pub fn set_y_byte(&mut self, index: u8, value: u8) -> Result<(), String> {
        self.write_reg(REG_Y + (index & 0x07), value)
    }

    /// Обнуление всех `Y` (шестнадцать байт, как в оригинале).
    pub fn reset_y(&mut self) -> Result<(), String> {
        let mut buf = [0u8; 16];
        for i in 0..8 {
            buf[2 * i] = 0x80 | (REG_Y + i as u8);
            buf[2 * i + 1] = 0x00;
        }
        self.send(&buf)
    }

    pub fn set_strobes(&mut self, mask: u8) -> Result<(), String> {
        self.write_reg(REG_STROBES, mask)
    }

    pub fn set_mode(&mut self, mode: u8) -> Result<(), String> {
        self.write_reg(REG_MODE, mode & 1)
    }

    /// «Обновить флаги и ШиВых»: сначала запрос флагов, затем `BusOut`.
    pub fn request_output(&mut self) -> Result<(), String> {
        self.request_reg(REG_FLAGS)?;
        self.send(&[REG_BUSOUT, 0x00, REG_BUSOUT + 1, 0x00, REG_BUSOUT + 2, 0x00, REG_BUSOUT + 3, 0x00])
    }

    /// «Обновить осведомительные сигналы»: запрос `P[63:0]`.
    pub fn request_p(&mut self) -> Result<(), String> {
        let mut buf = [0u8; 16];
        for i in 0..8 {
            buf[2 * i] = REG_P + i as u8;
            buf[2 * i + 1] = 0x00;
        }
        self.send(&buf)
    }

    /// Забирает накопившиеся ответы и разбирает их на пары `(регистр, данные)`.
    ///
    /// Мост отвечает на каждую транзакцию двумя байтами, поэтому парсер
    /// хранит состояние между вызовами: пакет может прийти по частям.
    pub fn poll(&mut self) -> Result<Vec<(u8, u8)>, String> {
        let bytes = self.dev.read_ready(64)?;
        let mut out = Vec::with_capacity(bytes.len() / 2);
        for byte in bytes {
            match self.pending_reg.take() {
                None => self.pending_reg = Some(byte & 0x7F),
                Some(reg) => out.push((reg, byte)),
            }
        }
        Ok(out)
    }
}

// -- форматирование чисел ---------------------------------------------------

/// Порядок полей в поле «2сс» и в разборе числа с ПЗ.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum FieldOrder {
    /// S - E - F: знак, степень, мантисса.
    Sef,
    /// S - F - E: знак, мантисса, степень.
    Sfe,
}

/// Способ представления знакового поля.
#[derive(Clone, Copy, PartialEq, Eq)]
pub enum Code {
    /// Дополнительный код.
    Dk,
    /// Прямой код.
    Pk,
    /// Обратный код.
    Ok,
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub struct PzFormat {
    pub order: FieldOrder,
    pub mantissa: Code,
    /// `true` — «Характеристика» (смещённый порядок), `false` — «Порядок».
    pub characteristic: bool,
    pub exponent: Code,
}

impl Default for PzFormat {
    fn default() -> Self {
        Self {
            order: FieldOrder::Sef,
            mantissa: Code::Dk,
            characteristic: false,
            exponent: Code::Dk,
        }
    }
}

pub fn fmt_hex(v: u32) -> String {
    format!("{v:08X}")
}

pub fn fmt_dec(v: u32) -> String {
    format!("{v}")
}

fn bit(v: u32, i: u32) -> char {
    if (v >> i) & 1 == 1 {
        '1'
    } else {
        '0'
    }
}

/// Двоичное представление с разделителями полей.
///
/// Как и в оригинале, биты выводятся начиная с младшего: первый символ —
/// бит 0, затем поле из 8 или 23 бит, затем оставшиеся биты.
pub fn fmt_bin(v: u32, order: FieldOrder) -> String {
    let mut s = String::with_capacity(34);
    s.push(bit(v, 0));
    s.push('.');
    match order {
        FieldOrder::Sef => {
            for i in 1..=8 {
                s.push(bit(v, i));
            }
            s.push('.');
            for i in 9..32 {
                s.push(bit(v, i));
            }
        }
        FieldOrder::Sfe => {
            for i in 1..=23 {
                s.push(bit(v, i));
            }
            s.push('.');
            for i in 24..32 {
                s.push(bit(v, i));
            }
        }
    }
    s
}

/// Прямой код: знак и модуль как дробь со старшим разрядом 2^-1.
pub fn fmt_pk(v: u32) -> String {
    if v == 0x8000_0000 {
        return "Ошибка: -0".to_owned();
    }
    let sign = if v & 0x8000_0000 != 0 { "-" } else { "" };
    let magnitude = f64::from(v & 0x7FFF_FFFF) / 2_147_483_648.0;
    format!("{sign}{magnitude:.10}")
}

/// Обратный код.
pub fn fmt_ok(v: u32) -> String {
    if v == 0xFFFF_FFFF {
        return "Ошибка: -0".to_owned();
    }
    if v & 0x8000_0000 != 0 {
        let magnitude = f64::from(!v & 0x7FFF_FFFF) / 2_147_483_648.0;
        format!("-{magnitude:.10}")
    } else {
        format!("{:.10}", f64::from(v) / 2_147_483_648.0)
    }
}

/// Дополнительный код: знаковая дробь.
pub fn fmt_dk(v: u32) -> String {
    let value = f64::from(v as i32) / 2_147_483_648.0;
    format!("{value:.10}")
}

/// Строки сообщений об ошибках формата чисел с ПЗ (адреса 0x45AE50 и 0x45AE74).
const ERR_MANTISSA: &str = "Ошибка мантиссы!";
const ERR_EXPONENT: &str = "Ошибка порядка!";

/// Маска вывода числа с ПЗ (0x45AE98): FormatFloat `0.00000000E+00` —
/// знак, один разряд, 8 знаков после запятой, экспонента со знаком
/// и не менее чем двумя цифрами.
fn fmt_float_mask(value: f64) -> String {
    let s = format!("{value:.8e}");
    let (mant, exp) = s.split_once('e').expect("у `{:.8e}` есть экспонента");
    let exp: i32 = exp.parse().unwrap_or(0);
    let sign = if exp < 0 { '-' } else { '+' };
    let mag = exp.abs().to_string();
    let padded = if mag.len() < 2 { format!("0{mag}") } else { mag };
    format!("{mant}E{sign}{padded}")
}

/// Число с плавающей запятой в выбранном формате полей.
///
/// Точный порт подпрограммы SchemKP.exe (0x45AC2C):
/// - весь код равен нулю — сразу `0.00000000E+00`;
/// - порядок полей: «С-П-М» (знак 31, степень 30…23, мантисса 22…0) или
///   «С-М-П» (знак 31, мантисса 30…8, степень 7…0);
/// - мантисса — 24-разрядное поле (знак в бите 23), значение = поле / 2^23;
/// - характеристика (если отмечено) — смещение степени на −128 (0x80),
///   иначе степень расшифровывается выбранным кодом, причём «−0»
///   ( ПК 0x80, ОК 0xFF) даёт ошибку;
/// - нормализация мантиссы: в ПК бит 22 проверяется у уже знакового значения,
///   в ДК/ОК — пара битов 23:22, комбинация «11» считается ошибкой, а в ОК
///   все единицы («−0») дают ту же ошибку.
pub fn fmt_pz(v: u32, format: PzFormat) -> String {
    if v == 0 {
        return "0.00000000E+00".to_owned();
    }

    let (exp_field, mantissa_field) = match format.order {
        FieldOrder::Sef => ((v >> 23) & 0xFF, (v & 0x7F_FFFF) | (((v >> 31) & 1) << 23)),
        FieldOrder::Sfe => (v & 0xFF, v >> 8),
    };

    // -- мантисса: проверка нормализации и расшифровка -----------------------
    // (Точки проверок — точно как в оригинале: в ПК бит 22 проверяется уже у
    // знакового значения; ОК и ДК проверяют пару битов 23:22 = «11».)
    let mantissa: f64 = match format.mantissa {
        Code::Pk => {
            // Прямой код: знак (бит 23) отделён от модуля (биты 0…22), модуль
            // отрицательного числа переводится в дополнение до 32 разрядов.
            let sign = mantissa_field & 0x80_0000 != 0;
            let mag = if sign {
                -((mantissa_field & 0x7F_FFFF) as i32)
            } else {
                mantissa_field as i32
            };
            if mag & 0x40_0000 == 0 {
                return ERR_MANTISSA.to_owned();
            }
            f64::from(mag) / 8_388_608.0
        }
        Code::Ok => {
            // Обратный код: «−0» (все единицы), как и пара битов 23:22 = «11»,
            // даёт «Ошибка мантиссы!»; модуль отрицательного числа — инверсия.
            if mantissa_field == 0xFF_FFFF || (mantissa_field >> 22) & 3 == 3 {
                return ERR_MANTISSA.to_owned();
            }
            let mag = if mantissa_field & 0x80_0000 != 0 {
                -((!mantissa_field & 0x7F_FFFF) as i32)
            } else {
                mantissa_field as i32
            };
            f64::from(mag) / 8_388_608.0
        }
        Code::Dk => {
            // Дополнительный код: знаковое расширение до 32 разрядов.
            let packed = if mantissa_field & 0x80_0000 != 0 {
                mantissa_field | 0xFF00_0000
            } else {
                mantissa_field
            };
            if (packed >> 22) & 3 == 3 {
                return ERR_MANTISSA.to_owned();
            }
            f64::from(packed as i32) / 8_388_608.0
        }
    };

    // -- степень --------------------------------------------------------------
    let exponent = if format.characteristic {
        exp_field as i32 - 128
    } else {
        match format.exponent {
            Code::Dk => {
                let e = exp_field as i32;
                if e & 0x80 != 0 {
                    e | 0xFF00_0000u32 as i32
                } else {
                    e
                }
            }
            Code::Pk => {
                if exp_field == 0x80 {
                    return ERR_EXPONENT.to_owned();
                }
                if exp_field & 0x80 != 0 {
                    -((exp_field & 0x7F) as i32)
                } else {
                    exp_field as i32
                }
            }
            Code::Ok => {
                if exp_field == 0xFF {
                    return ERR_EXPONENT.to_owned();
                }
                if exp_field & 0x80 != 0 {
                    -((!exp_field & 0x7F) as i32)
                } else {
                    exp_field as i32
                }
            }
        }
    };

    fmt_float_mask(mantissa * 2f64.powi(exponent))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hex_and_dec() {
        assert_eq!(fmt_hex(0x1234_ABCD), "1234ABCD");
        assert_eq!(fmt_dec(0xFFFF_FFFF), "4294967295");
    }

    #[test]
    fn binary_layout() {
        assert_eq!(fmt_bin(0, FieldOrder::Sef), "0.00000000.00000000000000000000000");
        assert_eq!(fmt_bin(0, FieldOrder::Sfe), "0.00000000000000000000000.00000000");
        // Единица в младшем бите — первый символ.
        assert!(fmt_bin(1, FieldOrder::Sef).starts_with('1'));
        // Бит 31 — последний символ.
        assert!(fmt_bin(0x8000_0000, FieldOrder::Sef).ends_with('1'));
    }

    #[test]
    fn codes_match_reference() {
        assert_eq!(fmt_pk(0), "0.0000000000");
        assert_eq!(fmt_pk(0x8000_0001), "-0.0000000005");
        assert_eq!(fmt_ok(0xFFFF_FFFE), "-0.0000000005");
        assert_eq!(fmt_dk(0x8000_0000), "-1.0000000000");
        assert_eq!(fmt_dk(0x7FFF_FFFF), "0.9999999995");
    }

    #[test]
    fn pz_zero_is_masked() {
        assert_eq!(fmt_pz(0, PzFormat::default()), "0.00000000E+00");
    }

    #[test]
    fn pz_normalization_errors() {
        // ДК: пара битов 23:22 = «11» в поле мантиссы — «Ошибка мантиссы!».
        assert_eq!(fmt_pz(0x8040_0000, PzFormat::default()), "Ошибка мантиссы!");
        // ОК: мантисса «−0» (все единицы) — ошибка.
        let mut ok = PzFormat::default();
        ok.mantissa = Code::Ok;
        assert_eq!(fmt_pz(0x807F_FFFF, ok), "Ошибка мантиссы!");
        // ПК: степень «−0» (0x80) — «Ошибка порядка!».
        let mut pk = PzFormat::default();
        pk.mantissa = Code::Pk;
        pk.exponent = Code::Pk;
        assert_eq!(fmt_pz(0x4040_0000, pk), "Ошибка порядка!");
        // ОК: степень «−0» (0xFF) — та же ошибка.
        let mut okexp = PzFormat::default();
        okexp.exponent = Code::Ok;
        assert_eq!(fmt_pz(0x7F80_0000, okexp), "Ошибка порядка!");
    }

    #[test]
    fn pz_values_use_e_mask() {
        let f = PzFormat::default();
        // ДК: знаковое поле −0x800000 / 2^23 = −1 при степени 0.
        assert_eq!(fmt_pz(0x8000_0000, f), "-1.00000000E+00");
        // ПК: модуль 0x400000 / 2^23 = 0.5.
        let mut pk = f;
        pk.mantissa = Code::Pk;
        assert_eq!(fmt_pz(0x0040_0000, pk), "5.00000000E-01");
        // Особенность оригинала: у ПК бит 22 проверяется у уже знакового
        // значения, поэтому −0.25 проходит, а −0.75 «нормализация».
        assert_eq!(fmt_pz(0x8020_0000, pk), "-2.50000000E-01");
        assert_eq!(fmt_pz(0x8060_0000, pk), "Ошибка мантиссы!");
        // Характеристика: смещение −128 (степень 0x80 → 0).
        let mut ch = f;
        ch.characteristic = true;
        assert_eq!(fmt_pz(0x4040_0000, ch), "5.00000000E-01");
        // С-М-П: мантисса = v>>8, степень = v & 0xFF.
        let mut sfe = f;
        sfe.order = FieldOrder::Sfe;
        assert_eq!(fmt_pz(0x0000_0100, sfe), "1.19209290E-07");
    }
}
