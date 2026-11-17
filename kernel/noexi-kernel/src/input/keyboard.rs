
use core::arch::asm;

// PS/2 keyboard controller ports.
const DATA_PORT: u16 = 0x60;
const STATUS_PORT: u16 = 0x64;

/// Read one byte from an I/O port.
fn inb(port: u16) -> u8 {
    let value: u8;

    unsafe {
        asm!(
            "in al, dx",
            in("dx") port,
            lateout("al") value,
            options(nomem, nostack, preserves_flags)
        );
    }

    value
}

/// Check whether the keyboard has sent data.
pub fn has_input() -> bool {
    (inb(STATUS_PORT) & 1) != 0
}

/// Read one keyboard scan code.
///
/// Returns None when no keyboard data is available.
pub fn read_scancode() -> Option<u8> {
    if has_input() {
        Some(inb(DATA_PORT))
    } else {
        None
    }
}

/// Keyboard events used by the boot manager.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    Up,
    Down,
    Enter,
    Escape,
    Other,
}

/// Convert common PS/2 Set 1 scan codes into keys.
pub fn decode_scancode(scancode: u8) -> Key {
    match scancode {
        0x48 => Key::Up,
        0x50 => Key::Down,
        0x1C => Key::Enter,
        0x01 => Key::Escape,
        _ => Key::Other,
    }
}
