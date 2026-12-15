use core::{
    ptr, slice,
    sync::atomic::{AtomicBool, Ordering},
};

use crate::memory::bitmap::{Bitmap, BitmapError};

/// Maximum storage reserved for the early bootstrap bitmap: 2 MiB.
///
/// One bit represents one 4 KiB physical page.
/// This supports approximately 64 GiB of physical memory.
pub const BOOTSTRAP_BITMAP_CAPACITY_BYTES: usize = 2 * 1024 * 1024;

const BOOTSTRAP_MAX_PAGES: u64 = (BOOTSTRAP_BITMAP_CAPACITY_BYTES as u64) * 8;

/// Static storage lives in the kernel's BSS and is therefore
/// part of the kernel image reserved by the bootloader.
#[used]
static mut BOOTSTRAP_BITMAP_STORAGE: [u8; BOOTSTRAP_BITMAP_CAPACITY_BYTES] =
    [0; BOOTSTRAP_BITMAP_CAPACITY_BYTES];

static INITIALIZED: AtomicBool = AtomicBool::new(false);

#[derive(Debug)]
pub enum BootstrapError {
    ZeroPages,
    CapacityExceeded,
    AlreadyInitialized,
    BitmapInitializationFailed(BitmapError),
}

/// Initialise the bootstrap bitmap.
///
/// Call exactly once during early kernel initialisation,
/// before enabling concurrent access to memory management.
pub fn initialize(page_count: u64) -> Result<Bitmap<'static>, BootstrapError> {
    if page_count == 0 {
        return Err(BootstrapError::ZeroPages);
    }

    if page_count > BOOTSTRAP_MAX_PAGES {
        return Err(BootstrapError::CapacityExceeded);
    }

    let required_bytes =
        Bitmap::required_bytes(page_count).ok_or(BootstrapError::CapacityExceeded)?;

    if required_bytes > BOOTSTRAP_BITMAP_CAPACITY_BYTES {
        return Err(BootstrapError::CapacityExceeded);
    }

    INITIALIZED
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .map_err(|_| BootstrapError::AlreadyInitialized)?;

    // SAFETY:
    // - INITIALIZED ensures this function runs only once.
    // - The kernel is still in its single-core bootstrap phase.
    // - The returned mutable slice is the sole reference to this storage.
    // - The slice length is bounded by the static storage capacity.
    let storage = unsafe {
        let pointer = ptr::addr_of_mut!(BOOTSTRAP_BITMAP_STORAGE).cast::<u8>();
        slice::from_raw_parts_mut(pointer, required_bytes)
    };

    match Bitmap::new(storage, page_count) {
        Ok(bitmap) => Ok(bitmap),

        Err(error) => {
            INITIALIZED.store(false, Ordering::Release);

            Err(BootstrapError::BitmapInitializationFailed(error))
        }
    }
}
