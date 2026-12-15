use core::{
    slice,
    sync::atomic::{AtomicBool, Ordering},
};

use crate::memory::{
    bitmap::{Bitmap, BitmapError},
    hhdm::physical_range_to_virtual,
    page_map::PageMap,
    regions::{PAGE_SIZE, RegionList},
    reservations::{ReservationList, ReservationReason},
};

static INITIALIZED: AtomicBool = AtomicBool::new(false);

fn acquire_initialization_guard() -> Result<(), PermanentError> {
    INITIALIZED
        .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
        .map_err(|_| PermanentError::AlreadyInitialized)?;

    Ok(())
}

fn release_initialization_guard() {
    INITIALIZED.store(false, Ordering::Release);
}

#[derive(Debug)]
pub enum PermanentError {
    AlreadyInitialized,
    InvalidPageCount,
    InvalidStorageLength,
    StorageTooSmall,
    AddressValidationFailed,
    AddressNotRepresentable,
    ReservationListInvalid,
    BitmapReservationMismatch,
    PageMapRegionMismatch,
    ReservationMissing(u64),
    PageMapTranslationFailed(u64),
    BootstrapPageNotReserved(u64),
    BitmapInitializationFailed(BitmapError),
    BitmapCopyFailed(BitmapError),
    VerificationFailed(u64),
}

struct ValidatedStorage {
    virtual_start: usize,
    storage_length: usize,
}

/// Perform every check that must pass before the permanent bitmap storage is
/// accessed. This function only calculates and validates addresses; it does
/// not dereference or modify physical memory.
fn validate_storage(
    regions: &RegionList,
    page_map: &PageMap,
    reservations: &ReservationList,
    hhdm_offset: u64,
    physical_start: u64,
    length: u64,
    page_count: u64,
    bootstrap: &Bitmap<'_>,
) -> Result<ValidatedStorage, PermanentError> {
    if page_count == 0 || bootstrap.page_count() as u64 != page_count {
        return Err(PermanentError::InvalidPageCount);
    }

    // The PageMap and RegionList must describe the same compact physical layout.
    if !page_map.matches_regions(regions) {
        return Err(PermanentError::PageMapRegionMismatch);
    }

    if length == 0 || length % PAGE_SIZE != 0 || physical_start % PAGE_SIZE != 0 {
        return Err(PermanentError::InvalidStorageLength);
    }

    let required_bytes =
        Bitmap::required_bytes(page_count).ok_or(PermanentError::InvalidPageCount)?;

    if length < required_bytes as u64 {
        return Err(PermanentError::StorageTooSmall);
    }

    let storage_length =
        usize::try_from(length).map_err(|_| PermanentError::AddressNotRepresentable)?;

    // Rust slices are limited to isize::MAX bytes.
    if storage_length > isize::MAX as usize {
        return Err(PermanentError::AddressNotRepresentable);
    }

    reservations
        .validate()
        .map_err(|_| PermanentError::ReservationListInvalid)?;

    let expected_end = physical_start
        .checked_add(length)
        .ok_or(PermanentError::InvalidStorageLength)?;

    // Require exactly one dedicated Bitmap reservation matching this range.
    if reservations.count_by_reason(ReservationReason::Bitmap) != 1 {
        return Err(PermanentError::BitmapReservationMismatch);
    }

    let bitmap_reservation = reservations
        .find_by_reason(ReservationReason::Bitmap)
        .ok_or(PermanentError::BitmapReservationMismatch)?;

    if bitmap_reservation.start != physical_start
        || bitmap_reservation.end != expected_end
        || bitmap_reservation.reason != ReservationReason::Bitmap
    {
        return Err(PermanentError::BitmapReservationMismatch);
    }

    let storage_pages = length / PAGE_SIZE;

    for page_offset in 0..storage_pages {
        let physical_address = page_offset
            .checked_mul(PAGE_SIZE)
            .and_then(|offset| physical_start.checked_add(offset))
            .ok_or(PermanentError::InvalidStorageLength)?;

        let page_index = page_map
            .physical_to_index(physical_address)
            .ok_or(PermanentError::PageMapTranslationFailed(physical_address))?;

        let page_index = usize::try_from(page_index)
            .map_err(|_| PermanentError::PageMapTranslationFailed(physical_address))?;

        let reserved = reservations
            .is_page_reserved(physical_address)
            .map_err(|_| PermanentError::ReservationMissing(physical_address))?;

        if !reserved {
            return Err(PermanentError::ReservationMissing(physical_address));
        }

        let is_free = bootstrap
            .is_free(page_index)
            .map_err(|_| PermanentError::VerificationFailed(physical_address))?;

        if is_free {
            return Err(PermanentError::BootstrapPageNotReserved(physical_address));
        }
    }

    let virtual_start = physical_range_to_virtual(regions, hhdm_offset, physical_start, length)
        .ok_or(PermanentError::AddressValidationFailed)?;

    if virtual_start == 0 || virtual_start % PAGE_SIZE as usize != 0 {
        return Err(PermanentError::AddressValidationFailed);
    }

    virtual_start
        .checked_add(storage_length)
        .ok_or(PermanentError::AddressNotRepresentable)?;

    Ok(ValidatedStorage {
        virtual_start,
        storage_length,
    })
}

/// Initialise the permanent bitmap in HHDM-backed physical memory.
///
/// # Safety
///
/// The caller must guarantee that the HHDM mapping covers the complete
/// physical range and remains valid for the lifetime of the returned bitmap.
/// The range must be exclusively reserved for this bitmap.
pub unsafe fn initialize(
    regions: &RegionList,
    page_map: &PageMap,
    reservations: &ReservationList,
    hhdm_offset: u64,
    physical_start: u64,
    length: u64,
    page_count: u64,
    bootstrap: &Bitmap<'_>,
) -> Result<Bitmap<'static>, PermanentError> {
    let validated = validate_storage(
        regions,
        page_map,
        reservations,
        hhdm_offset,
        physical_start,
        length,
        page_count,
        bootstrap,
    )?;

    // All pre-write checks have passed. Acquire the one-time initialisation guard.
    acquire_initialization_guard()?;

    let result = (|| -> Result<Bitmap<'static>, PermanentError> {
        let pointer = validated.virtual_start as *mut u8;

        // SAFETY:
        // The caller guarantees that the HHDM mapping is valid and
        // the entire physical range is exclusively reserved.
        let storage = unsafe { slice::from_raw_parts_mut(pointer, validated.storage_length) };

        // FIRST PHYSICAL RAM WRITE OCCURS HERE:
        // Bitmap::new initialises its required storage bytes.
        let mut permanent =
            Bitmap::new(storage, page_count).map_err(PermanentError::BitmapInitializationFailed)?;

        permanent
            .copy_from(bootstrap)
            .map_err(PermanentError::BitmapCopyFailed)?;

        for index in 0..page_count {
            let page_index =
                usize::try_from(index).map_err(|_| PermanentError::VerificationFailed(index))?;

            let source_free = bootstrap
                .is_free(page_index)
                .map_err(|_| PermanentError::VerificationFailed(index))?;

            let destination_free = permanent
                .is_free(page_index)
                .map_err(|_| PermanentError::VerificationFailed(index))?;

            if source_free != destination_free {
                return Err(PermanentError::VerificationFailed(index));
            }
        }

        Ok(permanent)
    })();

    if result.is_err() {
        release_initialization_guard();
    }

    result
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::regions::{MemoryRegion, RegionKind};

    fn acquire_initialization_guard() -> Result<(), PermanentError> {
        INITIALIZED
            .compare_exchange(false, true, Ordering::AcqRel, Ordering::Acquire)
            .map_err(|_| PermanentError::AlreadyInitialized)?;

        Ok(())
    }

    const REGION_START: u64 = 0x10_0000;
    const REGION_PAGES: u64 = 16;
    const STORAGE_LENGTH: u64 = PAGE_SIZE;
    const HHDM_OFFSET: u64 = 0xFFFF_8000_0000_0000;

    struct Fixture {
        regions: RegionList,
        page_map: PageMap,
        reservations: ReservationList,
        bootstrap_storage: [u8; 2],
    }

    impl Fixture {
        fn new() -> Self {
            let mut regions = RegionList::new();
            regions
                .push(MemoryRegion {
                    start: REGION_START,
                    end: REGION_START + REGION_PAGES * PAGE_SIZE,
                    kind: RegionKind::Usable,
                })
                .unwrap();

            let mut page_map = PageMap::new();
            assert!(page_map.build(&regions).is_some());

            let mut reservations = ReservationList::new();
            reservations
                .add(REGION_START, STORAGE_LENGTH, ReservationReason::Bitmap)
                .unwrap();

            Self {
                regions,
                page_map,
                reservations,
                bootstrap_storage: [0xFF; 2],
            }
        }

        fn validate(&mut self, hhdm_offset: u64) -> Result<ValidatedStorage, PermanentError> {
            let bootstrap = Bitmap::new(&mut self.bootstrap_storage, REGION_PAGES).unwrap();
            validate_storage(
                &self.regions,
                &self.page_map,
                &self.reservations,
                hhdm_offset,
                REGION_START,
                STORAGE_LENGTH,
                REGION_PAGES,
                &bootstrap,
            )
        }
    }

    #[test]
    fn accepts_valid_storage_without_dereferencing_hhdm_address() {
        let mut fixture = Fixture::new();
        let validated = fixture.validate(HHDM_OFFSET).unwrap();

        assert_eq!(
            validated.virtual_start,
            (HHDM_OFFSET + REGION_START) as usize
        );
        assert_eq!(validated.storage_length, STORAGE_LENGTH as usize);
    }

    #[test]
    fn rejects_page_map_region_mismatch() {
        let mut fixture = Fixture::new();
        let mut different_regions = RegionList::new();
        different_regions
            .push(MemoryRegion {
                start: 0x20_0000,
                end: 0x20_0000 + REGION_PAGES * PAGE_SIZE,
                kind: RegionKind::Usable,
            })
            .unwrap();
        fixture.regions = different_regions;

        assert!(matches!(
            fixture.validate(HHDM_OFFSET),
            Err(PermanentError::PageMapRegionMismatch)
        ));
    }

    #[test]
    fn rejects_missing_bitmap_reservation() {
        let mut fixture = Fixture::new();
        fixture.reservations = ReservationList::new();

        assert!(matches!(
            fixture.validate(HHDM_OFFSET),
            Err(PermanentError::BitmapReservationMismatch)
        ));
    }

    #[test]
    fn rejects_duplicate_bitmap_reservations() {
        let mut fixture = Fixture::new();
        fixture
            .reservations
            .add(0x10_4000, PAGE_SIZE, ReservationReason::Bitmap)
            .unwrap();

        assert!(matches!(
            fixture.validate(HHDM_OFFSET),
            Err(PermanentError::BitmapReservationMismatch)
        ));
    }

    #[test]
    fn rejects_bitmap_reservation_with_wrong_range() {
        let mut fixture = Fixture::new();
        fixture.reservations = ReservationList::new();
        fixture
            .reservations
            .add(
                REGION_START + PAGE_SIZE,
                STORAGE_LENGTH,
                ReservationReason::Bitmap,
            )
            .unwrap();

        assert!(matches!(
            fixture.validate(HHDM_OFFSET),
            Err(PermanentError::BitmapReservationMismatch)
        ));
    }

    #[test]
    fn rejects_storage_page_marked_free_in_bootstrap_bitmap() {
        let mut fixture = Fixture::new();

        let mut bootstrap = Bitmap::new(&mut fixture.bootstrap_storage, REGION_PAGES).unwrap();

        // Mark the first page free AFTER bitmap initialization.
        bootstrap.mark_free(0).unwrap();

        assert!(matches!(
            validate_storage(
                &fixture.regions,
                &fixture.page_map,
                &fixture.reservations,
                HHDM_OFFSET,
                REGION_START,
                STORAGE_LENGTH,
                REGION_PAGES,
                &bootstrap,
            ),
            Err(PermanentError::BootstrapPageNotReserved(REGION_START))
        ));
    }

    #[test]
    fn rejects_hhdm_address_overflow() {
        let mut fixture = Fixture::new();

        assert!(matches!(
            fixture.validate(0xFFFF_FFFF_FFFF_F000),
            Err(PermanentError::AddressValidationFailed)
        ));
    }

    #[test]
    fn rejects_unaligned_hhdm_offset() {
        let mut fixture = Fixture::new();

        assert!(matches!(
            fixture.validate(HHDM_OFFSET + 1),
            Err(PermanentError::AddressValidationFailed)
        ));
    }

    #[test]
    fn rejects_unaligned_physical_storage_start() {
        let mut fixture = Fixture::new();
        let bootstrap = Bitmap::new(&mut fixture.bootstrap_storage, REGION_PAGES).unwrap();

        assert!(matches!(
            validate_storage(
                &fixture.regions,
                &fixture.page_map,
                &fixture.reservations,
                HHDM_OFFSET,
                REGION_START + 1,
                STORAGE_LENGTH,
                REGION_PAGES,
                &bootstrap,
            ),
            Err(PermanentError::InvalidStorageLength)
        ));
    }

    #[test]
    fn initialization_guard_rejects_double_initialization_and_allows_recovery() {
        // First initialization must succeed.
        assert!(acquire_initialization_guard().is_ok());

        // A second initialization must be rejected.
        assert!(matches!(
            acquire_initialization_guard(),
            Err(PermanentError::AlreadyInitialized)
        ));

        // Simulate recovery after an initialization failure.
        release_initialization_guard();

        // A new initialization must now succeed.
        assert!(acquire_initialization_guard().is_ok());

        // Leave the global guard clean for other tests.
        release_initialization_guard();
    }
}
