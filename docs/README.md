# SchemKP / schemkp-gui — документация

Этот каталог — документация по инструменту `schemkp-gui`, Linux-замене
штатной `SchemKP.exe` для стенда **miniDiLaB-CIII** (Cyclone III
EP3C5E144C8N).

Кратко: инструмент по USB (FT245R) общается с модулем `USBBridge`,
зашитым в ПЛИС, и даёт доступ к регистрам `BusIn`, `BusOut`, `Y`, `P`,
стробам и флагам. Через него проверяются логические вычислительные
ячейки (ЛР-1), матричные структуры (ЛР-2/3) и АЛУ (ЛР-4/5).

## Статус

- Собран и проверен на живой плате: `--status` читает регистры,
  `--cell-test` — `PASS: 16/16`.
- Прошивка ПЛИС: JTAG ID `0x020F10DD`, `Configuration succeeded`.
- Найден и устранён дефект: инструмент не сбрасывал FT245R в FIFO-режим
  (`FT_SetBitMode(0xFF, RESET)`), из-за чего мост молчал после
  `jtagd`/Quartus. Исправление — в `src/usb.rs`.
- Планируется вынос в отдельный репозиторий с ядром `schemkp-core` и
  UI на Slint; **пока не реализовано** — см. `modernization.md`.

## Документы

| Файл | О чём |
|---|---|
| `usage.md` | какие лабы используют SchemKP, как работать с интерфейсом, ЛР-1 шаг за шагом, CLI, ЛР-4/5 |
| `internals.md` | FT245R, перемычки, протокол `USBBridge`, регистры, сброс bitmode, архитектура |
| `modernization.md` | обсуждение модернизации: egui/iced/Slint/GPUI/Tauri, план отдельного репозитория |
| `defense.md` | как защитить лабу: демонстрация, вопросы преподавателя, слабые места |

## Быстрый старт (текущие пути)

```bash
cd labs/FPGA/lab1
source ../.env

# Перемычки (а): TYPE замкнут (оба контакта), MODE — ближняя к USB пара.
./scripts/program.sh

# Переставить (б): TYPE открыт (колпачок на одной ножке),
# MODE — дальняя от USB пара. НЕ нажимать RESET, НЕ выдёргивать USB.
./scripts/program.sh --probe

./tools/schemkp-gui/target/release/schemkp-gui --status
./tools/schemkp-gui/target/release/schemkp-gui --cell-test
./tools/schemkp-gui/target/release/schemkp-gui          # GUI
```

## Ключевые факты

| Параметр | Значение |
|---|---|
| ПЛИС | Cyclone III EP3C5E144C8N, miniDiLaB-CIII |
| Тактирование | 25 МГц → PLL1 → 1 МГц (`CLKIN` моста) |
| USB | FT245R; в системе видна как `09fb:6001` (Altera EEPROM) |
| Мост | `USBBridge.vhd` (VHDL из заготовки, без изменений) |
| Регистры | `BusIn` 0x00–03, `BusOut` 0x04–07, `P` 0x08–0F, `DOStrobes` 0x11, `Flags` 0x12, `DOMode` 0x13, `DOY` 0x14–1B |
| Транзакция | запись `[0x80 + N, value]`, чтение `[N, 0x00]`, ответ `[N, data]` |
| Ячейка ЛР-1 | `F = b`, `c = x ∧ b`, `d = y ∧ b` |
| Проверка | `PASS: 16/16` (моделирование и стенд) |
| Сборка | 183 LE (4 %), 129 регистров, 22 вывода, 0 ошибок |

## Происхождение документации

Документация импортирована из репозитория CompSci, каталог
`labs/FPGA/lab1/tools/schemkp-gui/docs`. Файлы, на которые она ссылалась
внутри lab1 (README лабораторной, отчёт `report.typ`/`report.pdf`,
`docs/evidence/`, `scripts/program.sh`, `docs/jumpers.md`), остаются в
репозитории CompSci и в этот репозиторий не входят. Инструмент теперь
самостоятельный: сборка и запуск описаны в корневом `README.md`, а
сценарии прошивки/проверки стенда по-прежнему выполняются из lab1.
