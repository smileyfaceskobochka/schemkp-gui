//! Windows-бэкенд FTDI D2XX.
//!
//! Используется тот же драйвер FTDI, что у Quartus Programmer и штатной
//! `SchemKP.exe`, поэтому не нужны WinUSB/Zadig. Нужна только user-mode
//! библиотека D2XX (`ftd2xx64.dll` для 64-битной сборки или `ftd2xx.dll`
//! для 32-битной), положенная рядом с exe или в PATH.

use libloading::Library;
use std::ffi::c_void;

type Status = u32;
type Handle = *mut c_void;

const FT_OK: Status = 0;

type FtOpen = unsafe extern "system" fn(i32, *mut Handle) -> Status;
type FtClose = unsafe extern "system" fn(Handle) -> Status;
type FtSetTimeouts = unsafe extern "system" fn(Handle, u32, u32) -> Status;
type FtSetBitMode = unsafe extern "system" fn(Handle, u8, u8) -> Status;
type FtPurge = unsafe extern "system" fn(Handle, u32) -> Status;
type FtWrite = unsafe extern "system" fn(Handle, *const u8, u32, *mut u32) -> Status;
type FtRead = unsafe extern "system" fn(Handle, *mut u8, u32, *mut u32) -> Status;
type FtGetStatus = unsafe extern "system" fn(Handle, *mut u32, *mut u32, *mut u32) -> Status;

pub struct D2xxDevice {
    // Библиотека должна жить, пока живы указатели на функции.
    _lib: Library,
    handle: Handle,
    ft_close: FtClose,
    ft_write: FtWrite,
    ft_read: FtRead,
    ft_get_status: FtGetStatus,
}

impl D2xxDevice {
    pub fn open() -> Result<Self, String> {
        let lib = load_library()?;

        unsafe {
            let ft_open: FtOpen = *lib
                .get(b"FT_Open\0")
                .map_err(|err| format!("D2XX FT_Open: {err}"))?;
            let ft_close: FtClose = *lib
                .get(b"FT_Close\0")
                .map_err(|err| format!("D2XX FT_Close: {err}"))?;
            let ft_set_timeouts: FtSetTimeouts = *lib
                .get(b"FT_SetTimeouts\0")
                .map_err(|err| format!("D2XX FT_SetTimeouts: {err}"))?;
            let ft_set_bitmode: FtSetBitMode = *lib
                .get(b"FT_SetBitMode\0")
                .map_err(|err| format!("D2XX FT_SetBitMode: {err}"))?;
            let ft_purge: FtPurge = *lib
                .get(b"FT_Purge\0")
                .map_err(|err| format!("D2XX FT_Purge: {err}"))?;
            let ft_write: FtWrite = *lib
                .get(b"FT_Write\0")
                .map_err(|err| format!("D2XX FT_Write: {err}"))?;
            let ft_read: FtRead = *lib
                .get(b"FT_Read\0")
                .map_err(|err| format!("D2XX FT_Read: {err}"))?;
            let ft_get_status: FtGetStatus = *lib
                .get(b"FT_GetStatus\0")
                .map_err(|err| format!("D2XX FT_GetStatus: {err}"))?;

            let mut last = String::from("D2XX: FT_Open не нашёл устройство");
            for index in 0..4 {
                let mut handle: Handle = std::ptr::null_mut();
                let status = ft_open(index, &mut handle);
                if status != FT_OK || handle.is_null() {
                    last = format!("FT_Open({index}) = {status}");
                    continue;
                }

                // Таймауты как в оригинале: 5 мс на чтение и запись.
                let mut failed = None;
                if ft_set_timeouts(handle, 5, 5) != FT_OK {
                    failed = Some("FT_SetTimeouts");
                }
                // Сброс FT245R в обычный FIFO-режим: после jtagd/Quartus она
                // может остаться в битбанге, и мост молчит.
                if failed.is_none() && ft_set_bitmode(handle, 0xFF, 0) != FT_OK {
                    failed = Some("FT_SetBitMode(0xFF, RESET)");
                }
                if failed.is_none() && ft_purge(handle, 3) != FT_OK {
                    failed = Some("FT_Purge(3)");
                }
                if let Some(what) = failed {
                    ft_close(handle);
                    return Err(format!("D2XX {what} failed"));
                }

                return Ok(Self {
                    _lib: lib,
                    handle,
                    ft_close,
                    ft_write,
                    ft_read,
                    ft_get_status,
                });
            }
            Err(last)
        }
    }

    pub fn write(&mut self, data: &[u8]) -> Result<(), String> {
        let mut offset = 0usize;
        while offset < data.len() {
            let chunk = &data[offset..];
            let mut written: u32 = 0;
            let status =
                unsafe { (self.ft_write)(self.handle, chunk.as_ptr(), chunk.len() as u32, &mut written) };
            if status != FT_OK {
                return Err(format!("D2XX FT_Write: status {status}"));
            }
            if written == 0 {
                return Err("D2XX FT_Write: записано 0 байт".to_owned());
            }
            offset += written as usize;
        }
        Ok(())
    }

    pub fn read_ready(&mut self, max: usize) -> Result<Vec<u8>, String> {
        let mut rx: u32 = 0;
        let mut tx: u32 = 0;
        let mut event: u32 = 0;
        let status = unsafe {
            (self.ft_get_status)(self.handle, &mut rx, &mut tx, &mut event)
        };
        if status != FT_OK {
            return Err(format!("D2XX FT_GetStatus: status {status}"));
        }
        if rx == 0 {
            return Ok(Vec::new());
        }

        let want = (max.clamp(1, 256) as u32).min(rx);
        let mut buf = vec![0u8; want as usize];
        let mut got: u32 = 0;
        let status = unsafe { (self.ft_read)(self.handle, buf.as_mut_ptr(), want, &mut got) };
        if status != FT_OK {
            return Err(format!("D2XX FT_Read: status {status}"));
        }
        buf.truncate(got as usize);
        Ok(buf)
    }
}

impl Drop for D2xxDevice {
    fn drop(&mut self) {
        if !self.handle.is_null() {
            unsafe {
                (self.ft_close)(self.handle);
            }
            self.handle = std::ptr::null_mut();
        }
    }
}

fn load_library() -> Result<Library, String> {
    let mut last = String::from("ftd2xx.dll не найден");
    for name in ["ftd2xx64.dll", "ftd2xx.dll"] {
        match unsafe { Library::new(name) } {
            Ok(lib) => return Ok(lib),
            Err(err) => last = format!("{name}: {err}"),
        }
    }
    Err(format!(
        "FTDI D2XX: {last}. Положите ftd2xx64.dll (64-bit) или ftd2xx.dll \
         (32-bit) рядом с schemkp-gui.exe или в PATH."
    ))
}
