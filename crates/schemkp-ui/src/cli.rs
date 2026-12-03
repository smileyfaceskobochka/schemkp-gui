//! Автономный (без графического окна) режим: `--status` и `--cell-test`.
//!
//! Сценарии повторяют прежний `schemkp.py`: дамп всех регистров моста и
//! исчерпывающая проверка ячейки на стенде.

use schemkp_core::bridge::{
    Bridge, FLAG_NAMES, REG_BUSIN, REG_BUSOUT, REG_FLAGS, REG_MODE, REG_P, REG_STROBES, REG_Y,
    STROBE_OCLK, STROBE_Z,
};
use std::time::{Duration, Instant};

/// Ответы моста приходят асинхронно; даём им такое же «окно», как в оригинале
/// (чтение FT245R ждёт до 5 мс за вызов, поэтому цикл успевает опросить много раз).
const REPLY_TIMEOUT: Duration = Duration::from_millis(300);

/// Пауза между заходами опроса, чтобы не крутить цикл впустую.
const POLL_SLICE: Duration = Duration::from_millis(2);

/// Читает перечисленные регистры, собирая ответы по эху адреса.
/// Порядок `regs` определяет порядок результата.
fn read_regs(bridge: &mut Bridge, regs: &[u8]) -> Result<Vec<u8>, String> {
    let mut slot: Vec<Option<u8>> = vec![None; regs.len()];
    for &reg in regs {
        bridge.request_reg(reg)?;
    }

    let deadline = Instant::now() + REPLY_TIMEOUT;
    while slot.iter().any(Option::is_none) {
        for (reg, value) in bridge.poll()? {
            if let Some(pos) = regs.iter().position(|&r| r == reg) {
                slot[pos] = Some(value);
            }
        }
        if Instant::now() >= deadline {
            break;
        }
        std::thread::sleep(POLL_SLICE);
    }

    slot.iter()
        .enumerate()
        .map(|(i, s)| {
            s.ok_or_else(|| {
                format!(
                    "нет ответа для регистра 0x{:02X} (перемычка MODE не в положении (б)?)",
                    regs[i]
                )
            })
        })
        .collect()
}

/// Синхронное чтение одного регистра.
fn read_reg(bridge: &mut Bridge, reg: u8) -> Result<u8, String> {
    Ok(read_regs(bridge, &[reg])?.remove(0))
}

/// Чтение 32-битного регистра из четырёх подряд идущих адресов.
fn read_u32(bridge: &mut Bridge, base: u8) -> Result<u32, String> {
    let bytes = read_regs(bridge, &[base, base + 1, base + 2, base + 3])?;
    Ok(u32::from_le_bytes([bytes[0], bytes[1], bytes[2], bytes[3]]))
}

/// Чтение 64-битного регистра из восьми подряд идущих адресов.
fn read_u64(bridge: &mut Bridge, base: u8) -> Result<u64, String> {
    let mut bytes = [0u8; 8];
    for (i, value) in read_regs(bridge, &(base..base + 8).collect::<Vec<u8>>())?
        .into_iter()
        .enumerate()
    {
        bytes[i] = value;
    }
    Ok(u64::from_le_bytes(bytes))
}

/// Запись 64-битного значения в восемь подряд идущих регистров.
fn write_u64(bridge: &mut Bridge, base: u8, value: u64) -> Result<(), String> {
    let bytes: Vec<u8> = value.to_le_bytes().to_vec();
    let mut batch = Vec::with_capacity(bytes.len() * 2);
    for (i, byte) in bytes.iter().enumerate() {
        batch.push(0x80 | (base + i as u8));
        batch.push(*byte);
    }
    bridge.send_batch(&batch)
}

fn fmt_flags(flags: u8) -> String {
    let on: Vec<&str> = FLAG_NAMES
        .iter()
        .enumerate()
        .filter(|(i, _)| flags >> i & 1 == 1)
        .map(|(_, name)| *name)
        .collect();
    format!(
        "0x{flags:02X} ({})",
        if on.is_empty() { "нет".to_owned() } else { on.join(" ") }
    )
}

/// Импульс(ы) строба OCLK в ручном режиме; Z разрешает защёлкивание BusOut.
fn pulse_oclk(bridge: &mut Bridge, count: u32, with_z: bool) -> Result<(), String> {
    let base = if with_z { STROBE_Z } else { 0 };
    for _ in 0..count {
        bridge.set_strobes(base | STROBE_OCLK)?;
        std::thread::sleep(Duration::from_millis(10));
        bridge.set_strobes(base)?;
        std::thread::sleep(Duration::from_millis(10));
    }
    Ok(())
}

/// `--status`: дамп всех регистров моста. Возвращает код выхода.
pub fn status() -> i32 {
    let mut bridge = match Bridge::open() {
        Ok(bridge) => bridge,
        Err(err) => {
            eprintln!("bridge error: {err}");
            return 1;
        }
    };

    match run_status(&mut bridge) {
        Ok(()) => 0,
        Err(err) => {
            eprintln!("bridge error: {err}");
            1
        }
    }
}

fn run_status(bridge: &mut Bridge) -> Result<(), String> {
    let flags = read_reg(bridge, REG_FLAGS)?;
    let mode = read_reg(bridge, REG_MODE)?;
    let strobes = read_reg(bridge, REG_STROBES)?;
    let busin = read_u32(bridge, REG_BUSIN)?;
    let busout = read_u32(bridge, REG_BUSOUT)?;
    let p = read_u64(bridge, REG_P)?;
    let y = read_u64(bridge, REG_Y)?;

    println!("device          : {:04x}:{:04x}", bridge.vid(), bridge.pid());
    println!("flags           : {}", fmt_flags(flags));
    println!(
        "mode            : {}",
        if mode & 1 == 1 { "Генератор" } else { "Ручной" }
    );
    println!("strobes         : 0x{strobes:02X}");
    println!("BusIn           : 0x{busin:08X}");
    println!(
        "BusOut          : 0x{busout:08X}  (c={}, d={})",
        busout & 1,
        (busout >> 1) & 1
    );
    println!("P[63:0]         : 0x{p:016X}");
    println!("Y[63:0]         : 0x{y:016X}");
    Ok(())
}

/// `--cell-test`: исчерпывающая проверка ячейки варианта 4 на стенде.
/// Возвращает код выхода.
pub fn cell_test() -> i32 {
    let mut bridge = match Bridge::open() {
        Ok(bridge) => bridge,
        Err(err) => {
            eprintln!("bridge error: {err}");
            return 1;
        }
    };

    match run_cell_test(&mut bridge) {
        Ok(code) => code,
        Err(err) => {
            eprintln!("bridge error: {err}");
            1
        }
    }
}

fn run_cell_test(bridge: &mut Bridge) -> Result<i32, String> {
    bridge.set_mode(0)?;
    write_u64(bridge, REG_Y, 0)?;
    bridge.set_strobes(0)?;

    println!("  a b x y | c d | expected | verdict");
    println!(" ---------+-----+----------+--------");

    let mut errors = 0usize;
    // Порядок наборов повторяет itertools.product в прежнем сценарии:
    // младший разряд перебирается первым (a, b, x, y).
    for code in 0u32..16 {
        let a = code & 1;
        let b = (code >> 1) & 1;
        let x = (code >> 2) & 1;
        let y = (code >> 3) & 1;

        bridge.set_busin(a | (b << 1))?;
        write_u64(bridge, REG_Y, u64::from((x << 1) | (y << 2)))?;
        pulse_oclk(bridge, 2, true)?;

        let out = read_u32(bridge, REG_BUSOUT)?;
        let (c, d) = (out & 1, (out >> 1) & 1);
        let (ec, ed) = (x & b, y & b);
        let ok = c == ec && d == ed;
        if !ok {
            errors += 1;
        }
        println!(
            "  {a} {b} {x} {y} | {c} {d} | {ec} {ed}      | {}",
            if ok { "OK" } else { "FAIL" }
        );
    }

    bridge.set_strobes(0)?;
    write_u64(bridge, REG_Y, 0)?;
    bridge.set_busin(0)?;
    println!(
        "\n{}: {}/16 combinations",
        if errors == 0 { "PASS" } else { "FAIL" },
        16 - errors
    );
    Ok(if errors == 0 { 0 } else { 1 })
}
