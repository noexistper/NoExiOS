
use limine::memmap;

/// Inspect the physical memory map supplied by Limine.
/// This function does not modify physical memory.
pub fn inspect() {
    crate::serial_write("\n====================================\n");
    crate::serial_write("       NOEXIOS MEMORY MAP\n");
    crate::serial_write("====================================\n");

    let response = match crate::MEMORY_MAP.response() {
        Some(response) => response,
        None => {
            crate::serial_write("ERROR: Memory map unavailable.\n");
            return;
        }
    };

    let entries = response.entries();
    let mut usable_total: u64 = 0;

    crate::serial_write("Memory regions detected: ");
    crate::serial_write_u64(entries.len() as u64);
    crate::serial_write("\n\n");

    for (index, entry) in entries.iter().enumerate() {
        let memory_type = match entry.type_ {
            memmap::MEMMAP_USABLE => "USABLE",
            memmap::MEMMAP_RESERVED => "RESERVED",
            memmap::MEMMAP_ACPI_RECLAIMABLE => "ACPI RECLAIMABLE",
            memmap::MEMMAP_ACPI_NVS => "ACPI NVS",
            memmap::MEMMAP_BAD_MEMORY => "BAD MEMORY",
            memmap::MEMMAP_BOOTLOADER_RECLAIMABLE => "BOOTLOADER RECLAIMABLE",
            memmap::MEMMAP_EXECUTABLE_AND_MODULES => "KERNEL/MODULES",
            memmap::MEMMAP_FRAMEBUFFER => "FRAMEBUFFER",
            memmap::MEMMAP_MAPPED_RESERVED => "MAPPED RESERVED",
            _ => "UNKNOWN",
        };

        crate::serial_write("[REGION ");
        crate::serial_write_u64(index as u64);
        crate::serial_write("] ");
        crate::serial_write(memory_type);
        crate::serial_write("\n  Base address: ");
        crate::serial_write_u64(entry.base);
        crate::serial_write(" bytes\n  Length: ");
        crate::serial_write_u64(entry.length);
        crate::serial_write(" bytes\n\n");

        if entry.type_ == memmap::MEMMAP_USABLE {
            usable_total = usable_total.saturating_add(entry.length);
        }
    }

    crate::serial_write("------------------------------------\n");
    crate::serial_write("TOTAL USABLE MEMORY: ");
    crate::serial_write_u64(usable_total);
    crate::serial_write(" bytes\n");
    crate::serial_write("====================================\n");
}

/// Inspect the Higher Half Direct Map provided by Limine.
/// This function does not access or modify mapped physical memory.
pub fn inspect_hhdm() {
    crate::serial_write("\n====================================\n");
    crate::serial_write("       NOEXIOS HHDM DIAGNOSTIC\n");
    crate::serial_write("====================================\n");

    let response = match crate::HHDM.response() {
        Some(response) => response,
        None => {
            crate::serial_write("ERROR: HHDM response unavailable.\n");
            return;
        }
    };

    let offset = response.offset;

    crate::serial_write("HHDM response: AVAILABLE\n");
    crate::serial_write("HHDM offset: ");
    crate::serial_write_u64(offset);
    crate::serial_write("\n");

    if offset % 4096 == 0 {
        crate::serial_write("Page alignment: VALID\n");
    } else {
        crate::serial_write("Page alignment: INVALID\n");
    }

    crate::serial_write("HHDM diagnostic completed.\n");
    crate::serial_write("====================================\n");
}
