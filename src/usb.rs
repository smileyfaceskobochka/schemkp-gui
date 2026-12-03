//! Доступ к FT245R без C-библиотек.
//!
//! Используется `ftdi-nusb` — чистый Rust поверх `nusb` (usbfs на Linux).
//! libftdi1/libusb не нужны: устройство открывается напрямую, интерфейс A
//! захватывается, обмен идёт через bulk-конечные точки.
//!
//! Мост FT245R работает как FIFO: содержимое регистров определяет не скорость
//! обмена, а сами байты, поэтому baud rate и битбанг не настраиваются.
//! Настройки повторяют исходную SchemKP.exe: буферы 16 КиБ, таймауты 5 мс,
//! очистка обеих очередей при открытии.

use ftdi_nusb::blocking::FtdiDevice;
use ftdi_nusb::types::Interface;
use ftdi_nusb::{BitMode, Error as FtdiError};
use std::time::Duration;

/// Пары VID:PID, под которыми стенд виден в системе: обычная FT245R и её
/// Altera-версия (плата с прошитым USB-Blaster EEPROM).
pub const CANDIDATES: [(u16, u16); 3] = [
    (0x0403, 0x6001),
    (0x09FB, 0x6001),
    (0x0403, 0x6010),
];

/// Таймаут одного чтения. Задаёт максимальную задержку опроса, когда мост
/// молчит; при наличии данных `read_data` возвращается сразу.
const READ_TIMEOUT: Duration = Duration::from_millis(5);

pub struct Device {
    dev: FtdiDevice,
}

impl Device {
    /// Пробует все известные VID:PID и возвращает первое открывшееся
    /// устройство вместе с его идентификаторами.
    pub fn open() -> Result<(Self, u16, u16), String> {
        let mut last = String::from("FT245R не найден на шине USB");

        for (vid, pid) in CANDIDATES {
            match FtdiDevice::open_with_interface(vid, pid, Interface::A) {
                Ok(mut dev) => {
                    // Оригинальный SchemKP.exe при открытии делает
                    // `FT_SetBitMode(0xFF, 0)` — сброс микросхемы в обычный
                    // FIFO-режим. Без этого FT245R может остаться в режиме
                    // битбанга после jtagd/Quartus (они работают с той же
                    // микросхемой в положении перемычек (а)), и мост молчит:
                    // запись уходит, ответа нет. Сброс идемпотентен.
                    dev.set_bitmode(0xFF, BitMode::Reset)
                        .map_err(|err| format!("FT_SetBitMode(0xFF, RESET): {err}"))?;

                    // Как и оригинал: очищаем обе очереди при открытии.
                    // Повторять очистку перед каждой транзакцией нельзя —
                    // вместе с мусором пропадут и ответы моста.
                    dev.set_read_timeout(READ_TIMEOUT);
                    dev.set_write_timeout(Duration::from_millis(100));
                    let _ = dev.flush_all();
                    return Ok((Self { dev }, vid, pid));
                }
                Err(err) => last = format!("{vid:04x}:{pid:04x}: {err}"),
            }
        }
        Err(last)
    }

    pub fn write(&mut self, data: &[u8]) -> Result<(), String> {
        self.dev.write_all(data).map_err(|err| err.to_string())
    }

    /// Забирает всё, что уже пришло от моста (не более `max` байт).
    ///
    /// Ожидание ограничено `READ_TIMEOUT`: если очередь пуста, возвращается
    /// пустой вектор, а не ошибка.
    pub fn read_ready(&mut self, max: usize) -> Result<Vec<u8>, String> {
        let mut buf = [0u8; 256];
        let want = max.clamp(1, buf.len());
        match self.dev.read_data(&mut buf[..want]) {
            Ok(0) => Ok(Vec::new()),
            Ok(n) => Ok(buf[..n].to_vec()),
            Err(FtdiError::Timeout(_)) => Ok(Vec::new()),
            Err(err) => Err(err.to_string()),
        }
    }
}
