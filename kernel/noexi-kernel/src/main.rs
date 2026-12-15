#![no_std]
#![no_main]

mod boot;
mod graphics;
mod input;
mod kernel;
mod logging;
mod memory;

use core::{arch::asm, panic::PanicInfo};

use crate::memory::regions::RegionListError;

use limine::{
    BaseRevision, RequestsEndMarker, RequestsStartMarker,
    request::{
        BootloaderInfoRequest, ExecutableAddressRequest, FramebufferRequest, HhdmRequest,
        MemmapRequest,
    },
};

// ==========================================
// SERIAL COMMUNICATION
// ==========================================

const SERIAL_PORT: u16 = 0x3F8;

fn outb(port: u16, value: u8) {
    unsafe {
        asm!(
            "out dx, al",
            in("dx") port,
            in("al") value,
            options(nomem, nostack, preserves_flags)
        );
    }
}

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

fn serial_init() {
    outb(SERIAL_PORT + 1, 0x00);
    outb(SERIAL_PORT + 3, 0x80);
    outb(SERIAL_PORT, 0x03);
    outb(SERIAL_PORT + 1, 0x00);
    outb(SERIAL_PORT + 3, 0x03);
    outb(SERIAL_PORT + 2, 0xC7);
    outb(SERIAL_PORT + 4, 0x0B);
}

fn serial_write_byte(byte: u8) {
    let mut attempts = 0;

    while (inb(SERIAL_PORT + 5) & 0x20) == 0 {
        attempts += 1;

        if attempts > 100000 {
            return;
        }

        core::hint::spin_loop();
    }

    outb(SERIAL_PORT, byte);
}

pub(crate) fn serial_write(message: &str) {
    for byte in message.bytes() {
        if byte == b'\n' {
            serial_write_byte(b'\r');
        }

        serial_write_byte(byte);
    }
}

pub(crate) fn serial_write_u64(mut value: u64) {
    let mut buffer = [0u8; 20];
    let mut index = buffer.len();

    if value == 0 {
        serial_write("0");
        return;
    }

    while value > 0 {
        index -= 1;
        buffer[index] = b'0' + (value % 10) as u8;
        value /= 10;
    }

    for byte in &buffer[index..] {
        serial_write_byte(*byte);
    }
}

// ==========================================
// LIMINE BOOT REQUESTS
// ==========================================

#[used]
#[unsafe(link_section = ".requests_start")]
static REQUESTS_START: RequestsStartMarker = RequestsStartMarker::new();

#[used]
#[unsafe(link_section = ".requests")]
static BASE_REVISION: BaseRevision = BaseRevision::new();

#[used]
#[unsafe(link_section = ".requests")]
static BOOTLOADER_INFO: BootloaderInfoRequest = BootloaderInfoRequest::new();

#[used]
#[unsafe(link_section = ".requests")]
pub(crate) static MEMORY_MAP: MemmapRequest = MemmapRequest::new();

#[used]
#[unsafe(link_section = ".requests")]
pub(crate) static HHDM: HhdmRequest = HhdmRequest::new();

#[used]
#[unsafe(link_section = ".requests")]
static EXECUTABLE_ADDRESS: ExecutableAddressRequest = ExecutableAddressRequest::new();

#[used]
#[unsafe(link_section = ".requests")]
static FRAMEBUFFER: FramebufferRequest = FramebufferRequest::new();

#[used]
#[unsafe(link_section = ".requests_end")]
static REQUESTS_END: RequestsEndMarker = RequestsEndMarker::new();

// ==========================================
// KERNEL ENTRY POINT
// ==========================================

#[unsafe(no_mangle)]
pub extern "C" fn _start() -> ! {
    serial_init();

    serial_write("\n");
    serial_write("================================\n");
    serial_write("             NoExiOS\n");
    serial_write("================================\n");

    serial_write("Kernel successfully started.\n");
    serial_write("Architecture: x86_64\n");
    serial_write("Bootloader: Limine\n");
    serial_write("Status: Running\n");

    kernel_main()
}

// ==========================================
// KERNEL MAIN
// ==========================================

fn kernel_main() -> ! {
    serial_write("\nKernel main function entered.\n");

    // ======================================
    // LIMINE BASE REVISION VALIDATION
    // ======================================

    serial_write("\nLIMINE BASE REVISION\n");

    serial_write("Requested revision: ");
    serial_write_u64(BaseRevision::MAX_SUPPORTED);
    serial_write("\n");

    serial_write("Request accepted: ");
    serial_write(if BASE_REVISION.is_supported() {
        "YES\n"
    } else {
        "NO\n"
    });

    match BASE_REVISION.actual_revision() {
        Some(revision) => {
            serial_write("Actual revision: ");
            serial_write_u64(revision);
            serial_write("\n");
        }
        None => {
            serial_write("Actual revision: UNAVAILABLE\n");
        }
    }

    // ======================================
    // KERNEL EXECUTABLE ADDRESS
    // ======================================

    serial_write("\nNAMA KERNEL ADDRESS DIAGNOSTIC\n");

    let executable_address = match EXECUTABLE_ADDRESS.response() {
        Some(response) => response,
        None => {
            serial_write("STATUS: FAILED\n");
            serial_write("ERROR: Executable address response unavailable.\n");

            loop {
                unsafe {
                    core::arch::asm!("hlt");
                }
            }
        }
    };

    serial_write("STATUS: AVAILABLE\n");

    serial_write("Physical kernel base: ");
    serial_write_u64(executable_address.physical_base);
    serial_write("\n");

    serial_write("Virtual kernel base: ");
    serial_write_u64(executable_address.virtual_base);
    serial_write("\n");

    memory::map::inspect();
    memory::map::inspect_hhdm();
    memory::regions::inspect();
    let region_list = match memory::regions::collect_regions() {
        Ok(regions) => regions,
        Err(_) => {
            serial_write("NAMA ERROR: Failed to collect memory regions.\n");
            loop {
                unsafe {
                    core::arch::asm!("hlt");
                }
            }
        }
    };

    serial_write("\nNAMA REGION VALIDATION\n");

    match region_list.validate() {
        Ok(()) => {
            serial_write("STATUS: PASSED\n");
            serial_write("All memory regions passed validation.\n");
        }
        Err(error) => {
            serial_write("STATUS: FAILED\n");

            match error {
                memory::regions::RegionListError::MemoryMapUnavailable => {
                    serial_write("ERROR: Memory map unavailable.\n");
                }
                memory::regions::RegionListError::CapacityExceeded => {
                    serial_write("ERROR: Region capacity exceeded.\n");
                }
                memory::regions::RegionListError::EmptyRegionList => {
                    serial_write("ERROR: Region list is empty.\n");
                }
                memory::regions::RegionListError::InvalidRegion => {
                    serial_write("ERROR: Invalid memory region.\n");
                }
                memory::regions::RegionListError::UnalignedRegion => {
                    serial_write("ERROR: Unaligned allocatable region.\n");
                }
                memory::regions::RegionListError::ZeroPageRegion => {
                    serial_write("ERROR: Allocatable region has zero pages.\n");
                }
                RegionListError::UnsortedRegions => {
                    serial_write("ERROR: Memory regions are not sorted.\n");
                }
                RegionListError::InvalidEntry => {
                    serial_write("ERROR: Invalid memory map entry or address overflow.\n");
                }
                RegionListError::OverlappingRegions => {
                    serial_write("ERROR: Memory regions overlap.\n");
                }
            }

            loop {
                unsafe {
                    core::arch::asm!("hlt");
                }
            }
        }
    }

    // ======================================
    // NAMA COMPACT PAGE MAP
    // ======================================

    serial_write("\nNAMA COMPACT PAGE MAP\n");

    let mut page_map = memory::page_map::PageMap::new();

    match page_map.build(&region_list) {
        Some(()) => {
            serial_write("STATUS: PASSED\n");
        }
        None => {
            serial_write("STATUS: FAILED\n");
            serial_write("ERROR: Could not build compact page map.\n");

            loop {
                unsafe {
                    core::arch::asm!("hlt");
                }
            }
        }
    }

    let total_pages = page_map.total_pages();

    let bitmap_bytes = match memory::bitmap::Bitmap::required_bytes(total_pages) {
        Some(bytes) => bytes,
        None => {
            serial_write("ERROR: Bitmap size calculation failed.\n");

            loop {
                unsafe {
                    core::arch::asm!("hlt");
                }
            }
        }
    };

    serial_write("Total allocatable pages: ");
    serial_write_u64(total_pages);
    serial_write("\n");

    serial_write("Required bitmap storage (bytes): ");
    serial_write_u64(bitmap_bytes as u64);
    serial_write("\n");

    serial_write("Required bitmap storage (KiB): ");
    serial_write_u64((bitmap_bytes as u64 + 1023) / 1024);
    serial_write("\n");

    // ======================================
    // NAMA BOOTSTRAP BITMAP
    // ======================================

    serial_write("\nNAMA BOOTSTRAP BITMAP\n");

    let mut reservations = memory::reservations::ReservationList::new();

    if reservations.validate().is_err() {
        serial_write("ERROR: Reservation list validation failed.\n");

        loop {
            unsafe {
                core::arch::asm!("hlt");
            }
        }
    }

    let mut bootstrap_bitmap = match memory::bootstrap::initialize(total_pages) {
        Ok(bitmap) => {
            serial_write("STATUS: INITIALISED\n");

            serial_write("Bootstrap bitmap capacity (bytes): ");
            serial_write_u64(memory::bootstrap::BOOTSTRAP_BITMAP_CAPACITY_BYTES as u64);
            serial_write("\n");

            serial_write("Pages tracked: ");
            serial_write_u64(bitmap.page_count() as u64);
            serial_write("\n");

            bitmap
        }

        Err(_) => {
            serial_write("STATUS: FAILED\n");
            serial_write("ERROR: Bootstrap bitmap initialisation failed.\n");

            loop {
                unsafe {
                    core::arch::asm!("hlt");
                }
            }
        }
    };

    // ======================================
    // NAMA INITIAL FREE-PAGE DISCOVERY
    // ======================================

    serial_write("\nNAMA INITIAL FREE-PAGE DISCOVERY\n");

    let mut free_pages = 0u64;
    let mut reserved_pages = 0u64;

    for page_index in 0..total_pages {
        let physical_address = match page_map.index_to_physical(page_index) {
            Some(address) => address,
            None => {
                serial_write("ERROR: Page index translation failed.\n");

                loop {
                    unsafe {
                        core::arch::asm!("hlt");
                    }
                }
            }
        };

        let is_reserved = match reservations.is_page_reserved(physical_address) {
            Ok(result) => result,
            Err(_) => {
                serial_write("ERROR: Reservation check failed.\n");

                loop {
                    unsafe {
                        core::arch::asm!("hlt");
                    }
                }
            }
        };

        if is_reserved {
            reserved_pages += 1;
        } else {
            let index = match usize::try_from(page_index) {
                Ok(value) => value,
                Err(_) => {
                    serial_write("ERROR: Bitmap index conversion failed.\n");

                    loop {
                        unsafe {
                            core::arch::asm!("hlt");
                        }
                    }
                }
            };

            if bootstrap_bitmap.mark_free(index).is_err() {
                serial_write("ERROR: Failed to mark page free.\n");

                loop {
                    unsafe {
                        core::arch::asm!("hlt");
                    }
                }
            }

            free_pages += 1;
        }
    }

    serial_write("STATUS: COMPLETED\n");

    serial_write("Total tracked pages: ");
    serial_write_u64(total_pages);
    serial_write("\n");

    serial_write("Free pages: ");
    serial_write_u64(free_pages);
    serial_write("\n");

    serial_write("Reserved pages: ");
    serial_write_u64(reserved_pages);
    serial_write("\n");

    serial_write("Bitmap storage used (bytes): ");
    serial_write_u64(bootstrap_bitmap.storage_size() as u64);
    serial_write("\n");

    // ======================================
    // NAMA BOOTSTRAP BITMAP VERIFICATION
    // ======================================

    serial_write("\nNAMA BOOTSTRAP BITMAP VERIFICATION\n");

    let mut verified_free_pages = 0u64;
    let mut verified_reserved_pages = 0u64;

    let mut verification_failed = false;

    for page_index in 0..total_pages {
        let index = match usize::try_from(page_index) {
            Ok(value) => value,
            Err(_) => {
                verification_failed = true;
                break;
            }
        };

        match bootstrap_bitmap.is_free(index) {
            Ok(true) => {
                verified_free_pages += 1;
            }

            Ok(false) => {
                verified_reserved_pages += 1;
            }

            Err(_) => {
                verification_failed = true;
                break;
            }
        }
    }

    if verification_failed {
        serial_write("STATUS: FAILED\n");
        serial_write("ERROR: Could not verify bitmap contents.\n");

        loop {
            unsafe {
                core::arch::asm!("hlt");
            }
        }
    }

    serial_write("Pages checked: ");
    serial_write_u64(total_pages);
    serial_write("\n");

    serial_write("Verified free pages: ");
    serial_write_u64(verified_free_pages);
    serial_write("\n");

    serial_write("Verified reserved pages: ");
    serial_write_u64(verified_reserved_pages);
    serial_write("\n");

    if verified_free_pages != free_pages || verified_reserved_pages != reserved_pages {
        serial_write("STATUS: FAILED\n");
        serial_write("ERROR: Bitmap count mismatch detected.\n");

        loop {
            unsafe {
                core::arch::asm!("hlt");
            }
        }
    }

    serial_write("STATUS: PASSED\n");
    serial_write("Bitmap contents match discovery results.\n");

    // ======================================
    // NAMA PERMANENT BITMAP CANDIDATE SEARCH
    // ======================================

    serial_write("\nNAMA PERMANENT BITMAP CANDIDATE SEARCH\n");

    let required_bitmap_pages = match page_map.bitmap_storage_pages() {
        Some(pages) => pages,
        None => {
            serial_write("STATUS: FAILED\n");
            serial_write("ERROR: Could not calculate bitmap storage pages.\n");

            loop {
                unsafe {
                    core::arch::asm!("hlt");
                }
            }
        }
    };

    serial_write("Required physical pages: ");
    serial_write_u64(required_bitmap_pages);
    serial_write("\n");

    let candidate_address =
        match page_map.find_contiguous_free_pages(&bootstrap_bitmap, required_bitmap_pages) {
            Some(address) => address,
            None => {
                serial_write("STATUS: FAILED\n");
                serial_write("ERROR: No suitable contiguous memory found.\n");

                loop {
                    unsafe {
                        core::arch::asm!("hlt");
                    }
                }
            }
        };

    let candidate_size_bytes = match required_bitmap_pages.checked_mul(memory::regions::PAGE_SIZE) {
        Some(size) if size > 0 => size,
        _ => {
            serial_write("STATUS: FAILED\n");
            serial_write("ERROR: Candidate reservation size overflow.\n");

            loop {
                unsafe {
                    core::arch::asm!("hlt");
                }
            }
        }
    };

    serial_write("Candidate physical address: ");
    serial_write_u64(candidate_address);
    serial_write("\n");

    serial_write("Candidate size (bytes): ");
    serial_write_u64(candidate_size_bytes);
    serial_write("\n");

    serial_write("STATUS: CANDIDATE FOUND\n");
    // ======================================
    // NAMA PERMANENT BITMAP RESERVATION TEST
    // ======================================

    serial_write("\nNAMA PERMANENT BITMAP RESERVATION TEST\n");

    // PASS 1: Validate the complete candidate range before changing the bitmap.

    let mut reservation_valid = true;

    for page_offset in 0..required_bitmap_pages {
        let physical_address = match page_offset
            .checked_mul(memory::regions::PAGE_SIZE)
            .and_then(|offset| candidate_address.checked_add(offset))
        {
            Some(address) => address,
            None => {
                reservation_valid = false;
                break;
            }
        };

        let page_index = match page_map.physical_to_index(physical_address) {
            Some(index) => index,
            None => {
                reservation_valid = false;
                break;
            }
        };

        let page_index = match usize::try_from(page_index) {
            Ok(index) => index,
            Err(_) => {
                reservation_valid = false;
                break;
            }
        };

        match bootstrap_bitmap.is_free(page_index) {
            Ok(true) => {}
            _ => {
                reservation_valid = false;
                break;
            }
        }
    }

    if !reservation_valid {
        serial_write("STATUS: FAILED\n");
        serial_write("ERROR: Candidate range validation failed.\n");

        loop {
            unsafe {
                core::arch::asm!("hlt");
            }
        }
    }

    // PASS 2: All pages passed validation. Mark them as used.

    for page_offset in 0..required_bitmap_pages {
        let physical_address = match page_offset
            .checked_mul(memory::regions::PAGE_SIZE)
            .and_then(|offset| candidate_address.checked_add(offset))
        {
            Some(address) => address,
            None => {
                serial_write("STATUS: FAILED\n");
                serial_write("ERROR: Candidate address calculation failed.\n");

                loop {
                    unsafe {
                        core::arch::asm!("hlt");
                    }
                }
            }
        };

        let page_index = match page_map.physical_to_index(physical_address) {
            Some(index) => index,
            None => {
                serial_write("STATUS: FAILED\n");
                serial_write("ERROR: Page index conversion failed.\n");

                loop {
                    unsafe {
                        core::arch::asm!("hlt");
                    }
                }
            }
        };

        let page_index = match usize::try_from(page_index) {
            Ok(index) => index,
            Err(_) => {
                serial_write("STATUS: FAILED\n");
                serial_write("ERROR: Page index is too large.\n");

                loop {
                    unsafe {
                        core::arch::asm!("hlt");
                    }
                }
            }
        };

        if bootstrap_bitmap.mark_used(page_index).is_err() {
            serial_write("STATUS: FAILED\n");
            serial_write("ERROR: Could not reserve candidate page.\n");

            loop {
                unsafe {
                    core::arch::asm!("hlt");
                }
            }
        }
    }

    // PASS 3: Verify that every candidate page is now marked as used.

    let mut reservation_verified = true;

    for page_offset in 0..required_bitmap_pages {
        let physical_address = match page_offset
            .checked_mul(memory::regions::PAGE_SIZE)
            .and_then(|offset| candidate_address.checked_add(offset))
        {
            Some(address) => address,
            None => {
                reservation_verified = false;
                break;
            }
        };

        let page_index = match page_map.physical_to_index(physical_address) {
            Some(index) => index,
            None => {
                reservation_verified = false;
                break;
            }
        };

        let page_index = match usize::try_from(page_index) {
            Ok(index) => index,
            Err(_) => {
                reservation_verified = false;
                break;
            }
        };

        match bootstrap_bitmap.is_free(page_index) {
            Ok(false) => {}
            _ => {
                reservation_verified = false;
                break;
            }
        }
    }

    if !reservation_verified {
        serial_write("STATUS: FAILED\n");
        serial_write("ERROR: Candidate reservation verification failed.\n");

        loop {
            unsafe {
                core::arch::asm!("hlt");
            }
        }
    }

    serial_write("Pages reserved in bootstrap bitmap: ");
    serial_write_u64(required_bitmap_pages);
    serial_write("\n");

    serial_write("STATUS: RESERVATION VERIFIED\n");
    serial_write("Physical memory contents have not been modified.\n");

    // PASS 4: Record the verified physical range in ReservationList.
    // This is metadata bookkeeping only; physical RAM is not accessed here.

    if reservations
        .add(
            candidate_address,
            candidate_size_bytes,
            memory::reservations::ReservationReason::Bitmap,
        )
        .is_err()
    {
        serial_write("STATUS: FAILED\n");
        serial_write("ERROR: Could not register bitmap reservation.\n");

        loop {
            unsafe {
                core::arch::asm!("hlt");
            }
        }
    }

    if reservations.validate().is_err() {
        serial_write("STATUS: FAILED\n");
        serial_write("ERROR: Reservation list validation failed after registration.\n");

        loop {
            unsafe {
                core::arch::asm!("hlt");
            }
        }
    }

    serial_write("STATUS: REGISTERED\n");
    serial_write("Permanent bitmap candidate recorded in ReservationList.\n");
    serial_write("Reservation entries: ");
    serial_write_u64(reservations.len() as u64);
    serial_write("\n");

    // ======================================
    // NAMA RESERVATION-AWARE VERIFICATION
    // ======================================

    serial_write("\nNAMA RESERVATION-AWARE VERIFICATION\n");

    // PASS 1: Verify that the registered reservation
    // matches the permanent bitmap candidate.

    // Verify that exactly one reservation is registered for the bitmap.
    let bitmap_reservation_count =
        reservations.count_by_reason(memory::reservations::ReservationReason::Bitmap);

    if bitmap_reservation_count != 1 {
        serial_write("STATUS: FAILED\n");
        serial_write("ERROR: Expected exactly one bitmap reservation.\n");

        loop {
            unsafe {
                core::arch::asm!("hlt");
            }
        }
    }

    // Retrieve the reservation by its reason, not by its list position.
    let registered =
        match reservations.find_by_reason(memory::reservations::ReservationReason::Bitmap) {
            Some(entry) => entry,
            None => {
                serial_write("STATUS: FAILED\n");
                serial_write("ERROR: Bitmap reservation entry missing.\n");

                loop {
                    unsafe {
                        core::arch::asm!("hlt");
                    }
                }
            }
        };

    let expected_end = match candidate_address.checked_add(candidate_size_bytes) {
        Some(end) => end,
        None => {
            serial_write("STATUS: FAILED\n");
            serial_write("ERROR: Candidate end address overflow.\n");

            loop {
                unsafe {
                    core::arch::asm!("hlt");
                }
            }
        }
    };

    if registered.start != candidate_address
        || registered.end != expected_end
        || registered.reason != memory::reservations::ReservationReason::Bitmap
    {
        serial_write("STATUS: FAILED\n");
        serial_write("ERROR: Reservation range mismatch.\n");

        loop {
            unsafe {
                core::arch::asm!("hlt");
            }
        }
    }

    serial_write("Reservation range: VERIFIED\n");

    // PASS 2: Check every tracked page against the
    // ReservationList and bootstrap bitmap.

    let mut verified_reservation_pages = 0u64;
    let mut reservation_check_failed = false;

    for page_index in 0..total_pages {
        let physical_address = match page_map.index_to_physical(page_index) {
            Some(address) => address,
            None => {
                reservation_check_failed = true;
                break;
            }
        };

        let is_reserved = match reservations.is_page_reserved(physical_address) {
            Ok(value) => value,
            Err(_) => {
                reservation_check_failed = true;
                break;
            }
        };

        if is_reserved {
            let bitmap_index = match usize::try_from(page_index) {
                Ok(index) => index,
                Err(_) => {
                    reservation_check_failed = true;
                    break;
                }
            };

            match bootstrap_bitmap.is_free(bitmap_index) {
                Ok(false) => {
                    verified_reservation_pages += 1;
                }
                _ => {
                    reservation_check_failed = true;
                    break;
                }
            }
        }
    }

    if reservation_check_failed || verified_reservation_pages != required_bitmap_pages {
        serial_write("STATUS: FAILED\n");
        serial_write("ERROR: Reservation and bitmap do not match.\n");

        loop {
            unsafe {
                core::arch::asm!("hlt");
            }
        }
    }

    serial_write("Pages checked: ");
    serial_write_u64(total_pages);
    serial_write("\n");

    serial_write("Verified reserved pages: ");
    serial_write_u64(verified_reservation_pages);
    serial_write("\n");

    serial_write("STATUS: PASSED\n");
    serial_write("ReservationList matches bootstrap bitmap.\n");

    // ======================================
    // NAMA HHDM ADDRESS VALIDATION
    // ======================================

    serial_write("\nNAMA HHDM ADDRESS VALIDATION\n");

    // Retrieve the HHDM response supplied by Limine.
    let hhdm_response = match HHDM.response() {
        Some(response) => response,
        None => {
            serial_write("STATUS: FAILED\n");
            serial_write("ERROR: HHDM response unavailable.\n");

            loop {
                unsafe {
                    core::arch::asm!("hlt");
                }
            }
        }
    };

    let hhdm_offset = hhdm_response.offset;

    serial_write("HHDM offset: ");
    serial_write_u64(hhdm_offset);
    serial_write("\n");

    // Validate the complete permanent bitmap candidate range.
    // This calculates an address only. It does not access memory.
    let candidate_virtual_address = match memory::hhdm::physical_range_to_virtual(
        &region_list,
        hhdm_offset,
        candidate_address,
        candidate_size_bytes,
    ) {
        Some(address) => address,
        None => {
            serial_write("STATUS: FAILED\n");
            serial_write("ERROR: HHDM candidate validation failed.\n");

            loop {
                unsafe {
                    core::arch::asm!("hlt");
                }
            }
        }
    };

    serial_write("Candidate physical address: ");
    serial_write_u64(candidate_address);
    serial_write("\n");

    serial_write("Candidate virtual address: ");
    serial_write_u64(candidate_virtual_address as u64);
    serial_write("\n");

    serial_write("Candidate range size: ");
    serial_write_u64(candidate_size_bytes);
    serial_write(" bytes\n");

    serial_write("STATUS: PASSED\n");
    // ======================================
    // STAGE 9.6 — SAFE QEMU CHECKPOINT
    // ======================================

    #[cfg(feature = "stage-96-boot-check")]
    {
        serial_write("\nNAMA STAGE 9.6 BOOT CHECKPOINT\n");
        serial_write("STATUS: PASSED\n");
        serial_write("Memory map validation: PASSED\n");
        serial_write("PageMap validation: PASSED\n");
        serial_write("Bootstrap bitmap verification: PASSED\n");
        serial_write("Reservation verification: PASSED\n");
        serial_write("HHDM range validation: PASSED\n");
        serial_write("Permanent bitmap initialisation: NOT EXECUTED\n");
        serial_write("Stage 10 has not started.\n");

        loop {
            unsafe {
                core::arch::asm!("hlt");
            }
        }
    }
    serial_write("Complete candidate range passed HHDM validation.\n");
    serial_write("Physical memory contents remain unchanged.\n");

    // ======================================
    // NAMA PERMANENT BITMAP INITIALISATION
    // ======================================

    serial_write("\nNAMA PERMANENT BITMAP INITIALISATION\n");
    serial_write("WARNING: The next operation writes to the reserved HHDM range.\n");

    // SAFETY CONDITIONS established above:
    // - The candidate range belongs to one usable memory region.
    // - Every candidate page is marked used in the bootstrap bitmap.
    // - The complete range is recorded in ReservationList.
    // - The HHDM address calculation validated the complete range.
    // - The kernel is still in its single-core bootstrap phase.
    //
    // permanent::initialize creates a mutable HHDM slice, initialises
    // the permanent bitmap storage, copies the bootstrap state, and
    // verifies every tracked page before returning the new bitmap.
    let permanent_bitmap = match unsafe {
        memory::permanent::initialize(
            &region_list,
            &page_map,
            &reservations,
            hhdm_offset,
            candidate_address,
            candidate_size_bytes,
            total_pages,
            &bootstrap_bitmap,
        )
    } {
        Ok(bitmap) => {
            serial_write("STATUS: INITIALISED\n");
            bitmap
        }
        Err(_) => {
            serial_write("STATUS: FAILED\n");
            serial_write("ERROR: Permanent bitmap initialisation failed.\n");

            loop {
                unsafe {
                    core::arch::asm!("hlt");
                }
            }
        }
    };

    serial_write("Permanent bitmap pages tracked: ");
    serial_write_u64(permanent_bitmap.page_count() as u64);
    serial_write("\n");

    serial_write("Permanent bitmap storage used (bytes): ");
    serial_write_u64(permanent_bitmap.storage_size() as u64);
    serial_write("\n");

    serial_write("STATUS: PASSED\n");
    serial_write("Permanent bitmap copied and verified.\n");

    // ======================================
    // NAMA BOOTSTRAP-TO-PERMANENT HANDOVER
    // ======================================

    serial_write("\nNAMA BITMAP HANDOVER\n");

    // Keep the bootstrap bitmap intact while validating the permanent
    // bitmap once more at the handover boundary.
    let mut active_bitmap = permanent_bitmap;

    if active_bitmap.page_count() as u64 != total_pages {
        serial_write("STATUS: FAILED\n");
        serial_write("ERROR: Active bitmap page count mismatch.\n");

        loop {
            unsafe {
                core::arch::asm!("hlt");
            }
        }
    }

    let mut handover_free_pages = 0u64;
    let mut handover_reserved_pages = 0u64;
    let mut handover_failed = false;

    for page_index in 0..total_pages {
        let index = match usize::try_from(page_index) {
            Ok(value) => value,
            Err(_) => {
                handover_failed = true;
                break;
            }
        };

        let bootstrap_free = match bootstrap_bitmap.is_free(index) {
            Ok(value) => value,
            Err(_) => {
                handover_failed = true;
                break;
            }
        };

        let permanent_free = match active_bitmap.is_free(index) {
            Ok(value) => value,
            Err(_) => {
                handover_failed = true;
                break;
            }
        };

        if bootstrap_free != permanent_free {
            handover_failed = true;
            break;
        }

        if permanent_free {
            handover_free_pages += 1;
        } else {
            handover_reserved_pages += 1;
        }
    }

    let handover_total_pages = handover_free_pages.checked_add(handover_reserved_pages);

    if handover_failed || handover_total_pages != Some(total_pages) {
        serial_write("STATUS: FAILED\n");
        serial_write("ERROR: Bootstrap/permanent handover verification failed.\n");

        loop {
            unsafe {
                core::arch::asm!("hlt");
            }
        }
    }

    serial_write("Pages checked: ");
    serial_write_u64(total_pages);
    serial_write("\n");

    serial_write("Verified free pages: ");
    serial_write_u64(handover_free_pages);
    serial_write("\n");

    serial_write("Verified reserved pages: ");
    serial_write_u64(handover_reserved_pages);
    serial_write("\n");

    // From this point onward, the kernel's active bitmap handle is the
    // permanent HHDM-backed bitmap. The bootstrap bitmap remains intact
    // as a safety reference until a later allocator owner takes over.
    serial_write("ACTIVE BITMAP: PERMANENT\n");
    serial_write("STATUS: PASSED\n");
    serial_write("Bootstrap bitmap retained for transition safety.\n");

    // ======================================
    // NAMA PHYSICAL PAGE ALLOCATOR TEST
    // ======================================

    serial_write("\nNAMA PHYSICAL PAGE ALLOCATOR\n");

    {
        let mut allocator = match memory::allocator::PhysicalPageAllocator::new(
            &page_map,
            &reservations,
            &mut active_bitmap,
        ) {
            Ok(value) => value,
            Err(_) => {
                serial_write("STATUS: FAILED\n");
                serial_write("ERROR: Physical allocator initialisation failed.\n");

                loop {
                    unsafe {
                        core::arch::asm!("hlt");
                    }
                }
            }
        };

        // Record the initial number of free pages.
        let free_before = match allocator.free_pages() {
            Ok(value) => value,
            Err(_) => {
                serial_write("ERROR: Could not read initial free-page count.\n");

                loop {
                    unsafe {
                        core::arch::asm!("hlt");
                    }
                }
            }
        };

        serial_write("Initial free pages: ");
        serial_write_u64(free_before);
        serial_write("\n");

        // Allocate exactly one physical page.
        let allocated_address = match allocator.allocate_page() {
            Ok(address) => address,
            Err(_) => {
                serial_write("STATUS: FAILED\n");
                serial_write("ERROR: Physical page allocation failed.\n");

                loop {
                    unsafe {
                        core::arch::asm!("hlt");
                    }
                }
            }
        };

        serial_write("Allocated physical address: ");
        serial_write_u64(allocated_address);
        serial_write("\n");

        // Release the same page.
        if allocator.free_page(allocated_address).is_err() {
            serial_write("STATUS: FAILED\n");
            serial_write("ERROR: Physical page release failed.\n");

            loop {
                unsafe {
                    core::arch::asm!("hlt");
                }
            }
        }

        serial_write("Page successfully released.\n");

        // Verify that the original free-page count was restored.
        let free_after = match allocator.free_pages() {
            Ok(value) => value,
            Err(_) => {
                serial_write("ERROR: Could not read final free-page count.\n");

                loop {
                    unsafe {
                        core::arch::asm!("hlt");
                    }
                }
            }
        };

        serial_write("Final free pages: ");
        serial_write_u64(free_after);
        serial_write("\n");

        if free_after != free_before {
            serial_write("STATUS: FAILED\n");
            serial_write("ERROR: Free-page count was not restored.\n");

            loop {
                unsafe {
                    core::arch::asm!("hlt");
                }
            }
        }

        serial_write("STATUS: PASSED\n");
        serial_write("One-page allocation and release verified.\n");
    }

    // ======================================
    // NAMA MANAGED BUDDY ALLOCATOR RUNTIME TEST
    // ======================================

    serial_write("\nNAMA MANAGED BUDDY ALLOCATOR\n");

    {
        let mut buddy = match memory::buddy::BuddyAllocator::new(
            &region_list,
            &page_map,
            &reservations,
            &mut active_bitmap,
            hhdm_offset,
        ) {
            Ok(value) => value,
            Err(_) => {
                serial_write("STATUS: FAILED\n");
                serial_write("ERROR: Buddy allocator construction failed.\n");
                loop {
                    unsafe {
                        core::arch::asm!("hlt");
                    }
                }
            }
        };

        if buddy.initialize().is_err() {
            serial_write("STATUS: FAILED\n");
            serial_write("ERROR: Buddy allocator initialization failed.\n");
            loop {
                unsafe {
                    core::arch::asm!("hlt");
                }
            }
        }

        serial_write("STATUS: BUDDY INITIALISED\n");

        // Fixed-capacity metadata storage; this does not use the heap.
        let mut ownership_registry = memory::ownership::OwnershipRegistry::<32>::new();

        let mut managed = memory::managed::ManagedBuddy::new(&mut buddy, &mut ownership_registry);

        let free_before = match managed.free_pages() {
            Ok(value) => value,
            Err(_) => {
                serial_write("STATUS: FAILED\n");
                serial_write("ERROR: Initial free-page count failed.\n");
                loop {
                    unsafe {
                        core::arch::asm!("hlt");
                    }
                }
            }
        };

        serial_write("Initial free pages: ");
        serial_write_u64(free_before);
        serial_write("\n");

        // Allocate one page for the kernel.
        let kernel_allocation = match managed.allocate(
            0,
            memory::ownership::MemoryOwner::Kernel,
            memory::ownership::MemoryPurpose::KernelStack,
        ) {
            Ok(record) => record,
            Err(_) => {
                serial_write("STATUS: FAILED\n");
                serial_write("ERROR: Managed order-0 allocation failed.\n");
                loop {
                    unsafe {
                        core::arch::asm!("hlt");
                    }
                }
            }
        };

        serial_write("Kernel allocation ID: ");
        serial_write_u64(kernel_allocation.id);
        serial_write("\n");

        serial_write("Kernel allocation address: ");
        serial_write_u64(kernel_allocation.physical_address);
        serial_write("\n");

        if kernel_allocation.order != 0
            || kernel_allocation.owner != memory::ownership::MemoryOwner::Kernel
            || kernel_allocation.purpose != memory::ownership::MemoryPurpose::KernelStack
        {
            serial_write("STATUS: FAILED\n");
            serial_write("ERROR: Kernel allocation metadata mismatch.\n");
            loop {
                unsafe {
                    core::arch::asm!("hlt");
                }
            }
        }

        // Allocate a two-page block for process 1.
        let process_allocation = match managed.allocate(
            1,
            memory::ownership::MemoryOwner::Process(1),
            memory::ownership::MemoryPurpose::UserMemory,
        ) {
            Ok(record) => record,
            Err(_) => {
                serial_write("STATUS: FAILED\n");
                serial_write("ERROR: Managed order-1 allocation failed.\n");
                loop {
                    unsafe {
                        core::arch::asm!("hlt");
                    }
                }
            }
        };

        serial_write("Process allocation ID: ");
        serial_write_u64(process_allocation.id);
        serial_write("\n");

        serial_write("Process allocation address: ");
        serial_write_u64(process_allocation.physical_address);
        serial_write("\n");

        if process_allocation.order != 1
            || process_allocation.owner != memory::ownership::MemoryOwner::Process(1)
            || process_allocation.purpose != memory::ownership::MemoryPurpose::UserMemory
        {
            serial_write("STATUS: FAILED\n");
            serial_write("ERROR: Process allocation metadata mismatch.\n");
            loop {
                unsafe {
                    core::arch::asm!("hlt");
                }
            }
        }

        if managed.allocation_count() != 2 {
            serial_write("STATUS: FAILED\n");
            serial_write("ERROR: Ownership record count mismatch.\n");
            loop {
                unsafe {
                    core::arch::asm!("hlt");
                }
            }
        }

        serial_write("Ownership records registered: ");
        serial_write_u64(managed.allocation_count() as u64);
        serial_write("\n");

        // ======================================
        // NAMA STAGE 7: LIVE MEMORY STATISTICS
        // ======================================

        serial_write("\nNAMA MEMORY STATISTICS\n");

        let memory_stats = match managed.stats() {
            Ok(stats) => stats,
            Err(_) => {
                serial_write("STATUS: FAILED\n");
                serial_write("ERROR: Could not collect memory statistics.\n");
                loop {
                    unsafe {
                        core::arch::asm!("hlt");
                    }
                }
            }
        };

        serial_write("Free physical pages: ");
        serial_write_u64(memory_stats.free_pages);
        serial_write("\n");

        serial_write("Free physical bytes: ");
        serial_write_u64(memory_stats.free_pages * memory::regions::PAGE_SIZE);
        serial_write("\n");

        serial_write("Tracked allocated pages: ");
        serial_write_u64(memory_stats.allocated_pages);
        serial_write("\n");

        serial_write("Tracked allocated bytes: ");
        serial_write_u64(memory_stats.allocated_pages * memory::regions::PAGE_SIZE);
        serial_write("\n");

        serial_write("Active ownership records: ");
        serial_write_u64(memory_stats.allocation_count as u64);
        serial_write("\n");

        serial_write("Available ownership slots: ");
        serial_write_u64(memory_stats.available_records as u64);
        serial_write("\n");

        serial_write("Free Buddy blocks: ");
        serial_write_u64(memory_stats.free_blocks);
        serial_write("\n");

        match memory_stats.largest_free_order {
            Some(order) => {
                serial_write("Largest free Buddy order: ");
                serial_write_u64(order as u64);
                serial_write(" (pages: ");
                serial_write_u64(1u64 << order);
                serial_write(")\n");
                serial_write("Largest free block bytes: ");
                serial_write_u64((1u64 << order) * memory::regions::PAGE_SIZE);
                serial_write("\n");
            }
            None => serial_write("Largest free Buddy block: NONE\n"),
        }

        serial_write("Free block histogram (order: blocks):\n");
        for order in 0..=memory::buddy::MAX_ORDER {
            let blocks = memory_stats.free_blocks_by_order[order];
            if blocks != 0 {
                serial_write("  ");
                serial_write_u64(order as u64);
                serial_write(": ");
                serial_write_u64(blocks);
                serial_write("\n");
            }
        }

        serial_write("Active allocation ownership details:\n");
        for record in managed.allocation_records() {
            serial_write("  ID=");
            serial_write_u64(record.id);
            serial_write(" ADDRESS=");
            serial_write_u64(record.physical_address);
            serial_write(" ORDER=");
            serial_write_u64(record.order as u64);
            serial_write(" PAGES=");
            serial_write_u64(record.page_count().unwrap_or(0));
            serial_write("\n");
        }

        // The live snapshot must account for both known managed allocations.
        if memory_stats.allocation_count != 2
            || memory_stats.allocated_pages != 3
            || memory_stats.free_pages + memory_stats.allocated_pages != free_before
        {
            serial_write("STATUS: FAILED\n");
            serial_write("ERROR: Memory statistics do not match live allocations.\n");
            loop {
                unsafe {
                    core::arch::asm!("hlt");
                }
            }
        }

        serial_write("STATUS: PASSED\n");
        serial_write("Buddy histogram and ownership statistics verified.\n");

        // A different owner must not be allowed to release the kernel block.
        let wrong_owner_result = managed.release(
            kernel_allocation.id,
            kernel_allocation.physical_address,
            memory::ownership::MemoryOwner::Driver(1),
        );

        match wrong_owner_result {
            Err(memory::managed::ManagedAllocationError::Ownership(
                memory::ownership::OwnershipError::OwnerMismatch,
            )) => {}
            _ => {
                serial_write("STATUS: FAILED\n");
                serial_write("ERROR: Incorrect owner was not rejected.\n");
                loop {
                    unsafe {
                        core::arch::asm!("hlt");
                    }
                }
            }
        }

        if managed.allocation_count() != 2 {
            serial_write("STATUS: FAILED\n");
            serial_write("ERROR: Wrong-owner attempt changed registry.\n");
            loop {
                unsafe {
                    core::arch::asm!("hlt");
                }
            }
        }

        serial_write("STATUS: WRONG OWNER REJECTED\n");

        // Release the process allocation.
        if managed
            .release(
                process_allocation.id,
                process_allocation.physical_address,
                memory::ownership::MemoryOwner::Process(1),
            )
            .is_err()
        {
            serial_write("STATUS: FAILED\n");
            serial_write("ERROR: Process allocation release failed.\n");
            loop {
                unsafe {
                    core::arch::asm!("hlt");
                }
            }
        }

        // Release the kernel allocation.
        if managed
            .release(
                kernel_allocation.id,
                kernel_allocation.physical_address,
                memory::ownership::MemoryOwner::Kernel,
            )
            .is_err()
        {
            serial_write("STATUS: FAILED\n");
            serial_write("ERROR: Kernel allocation release failed.\n");
            loop {
                unsafe {
                    core::arch::asm!("hlt");
                }
            }
        }

        serial_write("Both managed allocations released.\n");

        if managed.allocation_count() != 0 {
            serial_write("STATUS: FAILED\n");
            serial_write("ERROR: Ownership registry is not empty.\n");
            loop {
                unsafe {
                    core::arch::asm!("hlt");
                }
            }
        }

        let free_after = match managed.free_pages() {
            Ok(value) => value,
            Err(_) => {
                serial_write("STATUS: FAILED\n");
                serial_write("ERROR: Final free-page count failed.\n");
                loop {
                    unsafe {
                        core::arch::asm!("hlt");
                    }
                }
            }
        };

        serial_write("Final free pages: ");
        serial_write_u64(free_after);
        serial_write("\n");

        if free_after != free_before {
            serial_write("STATUS: FAILED\n");
            serial_write("ERROR: Physical pages were not restored.\n");
            loop {
                unsafe {
                    core::arch::asm!("hlt");
                }
            }
        }

        serial_write("Ownership records remaining: ");
        serial_write_u64(managed.allocation_count() as u64);
        serial_write("\n");

        let final_stats = match managed.stats() {
            Ok(stats) => stats,
            Err(_) => {
                serial_write("STATUS: FAILED\n");
                serial_write("ERROR: Final memory statistics failed.\n");
                loop {
                    unsafe {
                        core::arch::asm!("hlt");
                    }
                }
            }
        };

        if final_stats.allocated_pages != 0
            || final_stats.allocation_count != 0
            || final_stats.free_pages != free_before
        {
            serial_write("STATUS: FAILED\n");
            serial_write("ERROR: Final memory statistics are inconsistent.\n");
            loop {
                unsafe {
                    core::arch::asm!("hlt");
                }
            }
        }

        serial_write("Final tracked allocated pages: ");
        serial_write_u64(final_stats.allocated_pages);
        serial_write("\n");
        serial_write("Final free pages verified: ");
        serial_write_u64(final_stats.free_pages);
        serial_write("\n");

        serial_write("STATUS: PASSED\n");
        serial_write("Managed allocation, ownership validation and release verified.\n");
    }

    serial_write("\nNAMA REGION COLLECTION\n");
    serial_write("Regions retained: ");
    serial_write_u64(region_list.len() as u64);
    serial_write("\n");

    for index in 0..region_list.len() {
        if let Some(region) = region_list.get(index) {
            serial_write("[NAMA REGION ");
            serial_write_u64(index as u64);
            serial_write("] ");

            serial_write("START: ");
            serial_write_u64(region.start);

            serial_write(" END: ");
            serial_write_u64(region.end);

            serial_write(" SIZE: ");
            serial_write_u64(region.size());

            serial_write(" PAGES: ");
            serial_write_u64(region.page_count());

            serial_write(" ALLOCATABLE: ");
            serial_write(if region.is_allocatable() { "YES" } else { "NO" });

            serial_write(" PAGE ALIGNED: ");
            serial_write(if region.is_page_aligned() {
                "YES"
            } else {
                "NO"
            });

            serial_write("\n");
        }
    }

    serial_write("Collection capacity: ");
    serial_write_u64(memory::regions::MAX_MEMORY_REGIONS as u64);
    serial_write("\n");

    // Retrieve framebuffer response.
    let response = match FRAMEBUFFER.response() {
        Some(response) => response,
        None => {
            serial_write("ERROR: No framebuffer response.\n");

            loop {
                core::hint::spin_loop();
            }
        }
    };

    // Retrieve available framebuffers.
    let framebuffers = response.framebuffers();

    let framebuffer = match framebuffers.first() {
        Some(framebuffer) => *framebuffer,
        None => {
            serial_write("ERROR: No framebuffer available.\n");

            loop {
                core::hint::spin_loop();
            }
        }
    };

    // Initialise framebuffer writer.
    let mut display = match graphics::framebuffer::FramebufferWriter::new(framebuffer) {
        Some(display) => display,
        None => {
            serial_write("ERROR: Unsupported framebuffer format.\n");

            loop {
                core::hint::spin_loop();
            }
        }
    };

    // ======================================
    // DISPLAY INFORMATION
    // ======================================

    serial_write("Framebuffer detected.\n");

    serial_write("Display width: ");
    serial_write_u64(display.info().width);
    serial_write("\n");

    serial_write("Display height: ");
    serial_write_u64(display.info().height);
    serial_write("\n");

    serial_write("Display pitch: ");
    serial_write_u64(display.info().pitch);
    serial_write("\n");

    serial_write("Bits per pixel: ");
    serial_write_u64(display.info().bpp as u64);
    serial_write("\n");

    // ======================================
    // BOOT MANAGER STATE
    // ======================================

    let mut advanced_menu = false;

    let mut main_selected: usize = 0;
    let mut advanced_selected: usize = 0;

    // NoExiOS boot configuration.
    let mut boot_config = boot::BootConfig::new();
    logging::startup(&boot_config);

    // Track extended PS/2 scan codes.
    let mut extended = false;

    // Draw main menu.
    graphics::boot_screen::BootScreen::draw(&mut display, main_selected);

    serial_write("\nNoExiOS Boot Manager initialised.\n");
    serial_write("Keyboard navigation enabled.\n");

    // ======================================
    // KEYBOARD EVENT LOOP
    // ======================================

    loop {
        let scancode = match input::keyboard::read_scancode() {
            Some(code) => code,
            None => {
                core::hint::spin_loop();
                continue;
            }
        };

        // Extended scan-code prefix.
        if scancode == 0xE0 {
            extended = true;
            continue;
        }

        // Ignore key-release events.
        if scancode & 0x80 != 0 {
            extended = false;
            continue;
        }

        // Decode keyboard input.
        let key = if extended {
            extended = false;

            match scancode {
                0x48 => input::keyboard::Key::Up,
                0x50 => input::keyboard::Key::Down,
                _ => input::keyboard::Key::Other,
            }
        } else {
            input::keyboard::decode_scancode(scancode)
        };

        // ==================================
        // ADVANCED OPTIONS MENU
        // ==================================

        if advanced_menu {
            match key {
                input::keyboard::Key::Up => {
                    if advanced_selected > 0 {
                        advanced_selected -= 1;
                    }
                }

                input::keyboard::Key::Down => {
                    if advanced_selected < 3 {
                        advanced_selected += 1;
                    }
                }

                input::keyboard::Key::Enter => {
                    match advanced_selected {
                        0 => {
                            boot_config.normal();
                            kernel::initialise(&boot_config);
                            serial_write("BOOT MODE: NORMAL\n");
                        }

                        1 => {
                            boot_config.safe();
                            kernel::initialise(&boot_config);
                            serial_write("BOOT MODE: SAFE\n");
                        }

                        2 => {
                            boot_config.verbose();
                            kernel::initialise(&boot_config);
                            serial_write("BOOT MODE: VERBOSE\n");
                        }

                        3 => {
                            advanced_menu = false;
                            serial_write("Returning to main menu.\n");
                        }

                        _ => {}
                    }

                    if advanced_selected != 3 {
                        serial_write("CONFIGURATION: ");
                        serial_write(boot_config.name());
                        serial_write("\n");
                    }
                }

                input::keyboard::Key::Escape => {
                    advanced_menu = false;
                    serial_write("Advanced Options closed.\n");
                }

                input::keyboard::Key::Other => {}
            }

            // Redraw the appropriate screen.
            if advanced_menu {
                graphics::boot_screen::BootScreen::draw_advanced(&mut display, advanced_selected);
            } else {
                graphics::boot_screen::BootScreen::draw(&mut display, main_selected);
            }

            continue;
        }

        // ==================================
        // MAIN MENU
        // ==================================

        match key {
            input::keyboard::Key::Up => {
                if main_selected > 0 {
                    main_selected -= 1;
                }
            }

            input::keyboard::Key::Down => {
                if main_selected < 3 {
                    main_selected += 1;
                }
            }

            input::keyboard::Key::Enter => match main_selected {
                0 => {
                    serial_write("BOOT NOEXIOS DEFAULT SELECTED.\n");
                    serial_write("Normal boot is not implemented yet.\n");
                }

                1 => {
                    advanced_menu = true;
                    advanced_selected = 0;

                    serial_write("Opening Advanced Options.\n");
                }

                2 => {
                    serial_write("SYSTEM RECOVERY SELECTED.\n");
                    serial_write("Recovery is not implemented yet.\n");
                }

                3 => {
                    serial_write("KERNEL DEBUG VERBOSE SELECTED.\n");
                }

                _ => {}
            },

            input::keyboard::Key::Escape => {
                serial_write("ESCAPE PRESSED.\n");
            }

            input::keyboard::Key::Other => {}
        }

        // Redraw main menu.
        if !advanced_menu {
            graphics::boot_screen::BootScreen::draw(&mut display, main_selected);
        } else {
            graphics::boot_screen::BootScreen::draw_advanced(&mut display, advanced_selected);
        }
    }
}

// ==========================================
// KERNEL PANIC HANDLER
// ==========================================

#[cfg(not(test))]
#[panic_handler]
fn panic(_info: &PanicInfo) -> ! {
    serial_write("\nKERNEL PANIC!\n");

    loop {
        unsafe {
            core::arch::asm!("hlt");
        }
    }
}
