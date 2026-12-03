//! Доступ к FT245R.
//!
//! Linux: `ftdi-nusb` — чистый Rust поверх `nusb` (usbfs), без libftdi/libusb.
//! Windows: FTDI **D2XX** (`ftd2xx.dll`/`ftd2xx64.dll`) — тот же драйвер, что
//! у Quartus Programmer и штатной `SchemKP.exe`, поэтому WinUSB/Zadig не нужны.
//!
//! Мост FT245R работает как FIFO: содержимое регистров определяет не скорость
//! обмена, а сами байты, поэтому baud rate и битбанг не настраиваются.
//! Настройки повторяют исходную SchemKP.exe: таймауты 5 мс, сброс в FIFO
//! (`FT_SetBitMode(0xFF, 0)`) и очистка обеих очередей при открытии.

#[cfg(not(windows))]
use ftdi_nusb::blocking::FtdiDevice;
#[cfg(not(windows))]
use ftdi_nusb::types::Interface;
#[cfg(not(windows))]
use ftdi_nusb::{BitMode, Error as FtdiError};
#[cfg(not(windows))]
use std::time::Duration;

#[cfg(windows)]
#[path = "d2xx.rs"]
mod d2xx;

/// Пары VID:PID, под которыми стенд виден в системе: обычная FT245R и её
/// Altera-версия (плата с прошитым USB-Blaster EEPROM). На Windows устройство
/// ищет D2XX.
#[cfg(not(windows))]
pub const CANDIDATES: [(u16, u16); 3] = [
    (0x0403, 0x6001),
    (0x09FB, 0x6001),
    (0x0403, 0x6010),
];

/// Таймаут одного чтения. Задаёт максимальную задержку опроса, когда мост
/// молчит; при наличии данных чтение возвращается сразу.
#[cfg(not(windows))]
const READ_TIMEOUT: Duration = Duration::from_millis(5);

pub struct Device {
    backend: Backend,
}

enum Backend {
    #[cfg(not(windows))]
    Nusb(FtdiDevice),
    #[cfg(windows)]
    D2xx(d2xx::D2xxDevice),
}

impl Device {
    /// Открывает FT245R и сбрасывает её в обычный FIFO-режим.
    ///
    /// Возвращает устройство вместе с VID/PID для статусной строки.
    pub fn open() -> Result<(Self, u16, u16), String> {
        #[cfg(not(windows))]
        {
            let mut last = String::from("FT245R не найден на шине USB");

            for (vid, pid) in CANDIDATES {
                match FtdiDevice::open_with_interface(vid, pid, Interface::A) {
                    Ok(mut dev) => {
                        // Оригинальный SchemKP.exe при открытии делает
                        // `FT_SetBitMode(0xFF, 0)` — сброс микросхемы в
                        // обычный FIFO-режим. Без этого FT245R может остаться
                        // в режиме битбанга после jtagd/Quartus (они работают
                        // с той же микросхемой в положении перемычек (а)), и
                        // мост молчит: запись уходит, ответа нет.
                        dev.set_bitmode(0xFF, BitMode::Reset)
                            .map_err(|err| format!("FT_SetBitMode(0xFF, RESET): {err}"))?;

                        // Как и оригинал: очищаем обе очереди при открытии.
                        // Повторять очистку перед каждой транзакцией нельзя —
                        // вместе с мусором пропадут и ответы моста.
                        dev.set_read_timeout(READ_TIMEOUT);
                        dev.set_write_timeout(Duration::from_millis(100));
                        let _ = dev.flush_all();
                        return Ok((Self { backend: Backend::Nusb(dev) }, vid, pid));
                    }
                    Err(err) => last = format!("{vid:04x}:{pid:04x}: {err}"),
                }
            }
            Err(last)
        }

        #[cfg(windows)]
        {
            let dev = d2xx::D2xxDevice::open()?;
            // Плата стенда — Altera-версия FT245R; D2XX открывает устройство
            // по индексу, а не по VID/PID, поэтому для статуса возвращаем
            // известные идентификаторы стенда.
            Ok((Self { backend: Backend::D2xx(dev) }, 0x09FB, 0x6001))
        }
    }

    pub fn write(&mut self, data: &[u8]) -> Result<(), String> {
        match &mut self.backend {
            #[cfg(not(windows))]
            Backend::Nusb(dev) => dev.write_all(data).map_err(|err| err.to_string()),
            #[cfg(windows)]
            Backend::D2xx(dev) => dev.write(data),
        }
    }

    /// Забирает всё, что уже пришло от моста (не более `max` байт).
    ///
    /// Ожидание ограничено таймаутом чтения: если очередь пуста, возвращается
    /// пустой вектор, а не ошибка.
    pub fn read_ready(&mut self, max: usize) -> Result<Vec<u8>, String> {
        match &mut self.backend {
            #[cfg(not(windows))]
            Backend::Nusb(dev) => {
                let mut buf = [0u8; 256];
                let want = max.clamp(1, buf.len());
                match dev.read_data(&mut buf[..want]) {
                    Ok(0) => Ok(Vec::new()),
                    Ok(n) => Ok(buf[..n].to_vec()),
                    Err(FtdiError::Timeout(_)) => Ok(Vec::new()),
                    Err(err) => Err(err.to_string()),
                }
            }
            #[cfg(windows)]
            Backend::D2xx(dev) => dev.read_ready(max),
        }
    }
}
