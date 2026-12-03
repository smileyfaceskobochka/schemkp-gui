//! Ядро `schemkp-gui`: доступ к FT245R и протокол модуля `USBBridge`.
//!
//! Библиотека не зависит от GUI: её используют окно (Slint) и автономные
//! сценарии `--status` / `--cell-test`. Модули соответствуют слоям:
//!
//! * [`usb`] — открытие FT245R (`ftdi-nusb`/`nusb`), сброс bitmode,
//!   чтение и запись;
//! * [`bridge`] — транзакции, карта регистров, форматирование чисел.

pub mod bridge;
pub mod usb;

pub use bridge::*;
pub use usb::*;
