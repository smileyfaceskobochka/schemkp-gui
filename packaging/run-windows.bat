@echo off
rem run-windows.bat — собрать release и запустить schemkp-gui под Windows.
rem Требуется Rust MSVC toolchain. Для FT245R нужен WinUSB-драйвер (Zadig);
rem Quartus Programmer использует FTDI-драйвер, поэтому драйвер переключают
rem перед проверкой и возвращают обратно после.
setlocal
cd /d "%~dp0\.."
if not exist "target\release\schemkp-gui.exe" (
    cargo build --release || exit /b 1
)
start "" "target\release\schemkp-gui.exe" %*
