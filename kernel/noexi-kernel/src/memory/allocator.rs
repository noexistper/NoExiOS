use crate::memory::{
    bitmap::{Bitmap, BitmapError},
    page_map::PageMap,
    regions::PAGE_SIZE,
    reservations::ReservationList,
};

/// Errors returned by the NAMA physical page allocator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum AllocatorError {
    InvalidPageCount,
    ReservationListInvalid,
    OutOfMemory,
    PageMapTranslationFailed(u64),
    IndexNotRepresentable(u64),
    BitmapOperationFailed(BitmapError),
    ReservationCheckFailed(u64),
    ReservedPageMarkedFree(u64),
    ReservedPage(u64),
    AlreadyFree(u64),
    UnalignedPhysicalAddress(u64),
}

/// Bitmap-backed physical page allocator.
///
/// This implementation uses first-fit allocation and is intended for the
/// current single-core kernel bootstrap stage. It is not SMP-safe.
pub struct PhysicalPageAllocator<'a, 'storage> {
    page_map: &'a PageMap,
    reservations: &'a ReservationList,
    bitmap: &'a mut Bitmap<'storage>,
}

impl<'a, 'storage> PhysicalPageAllocator<'a, 'storage> {
    /// Create an allocator using the active permanent bitmap.
    ///
    /// Every reserved page represented by the PageMap must already be marked
    /// used in the bitmap. This validates the allocator's initial invariant
    /// before it is allowed to allocate or release pages.
    pub fn new(
        page_map: &'a PageMap,
        reservations: &'a ReservationList,
        bitmap: &'a mut Bitmap<'storage>,
    ) -> Result<Self, AllocatorError> {
        if page_map.total_pages() == 0
            || u64::try_from(bitmap.page_count()).ok() != Some(page_map.total_pages())
        {
            return Err(AllocatorError::InvalidPageCount);
        }

        reservations
            .validate()
            .map_err(|_| AllocatorError::ReservationListInvalid)?;

        // Validate the complete initial bitmap/reservation relationship.
        // A reserved page marked free could otherwise be returned to callers.
        for page_index in 0..page_map.total_pages() {
            let bitmap_index = usize::try_from(page_index)
                .map_err(|_| AllocatorError::IndexNotRepresentable(page_index))?;

            let physical_address = page_map
                .index_to_physical(page_index)
                .ok_or(AllocatorError::PageMapTranslationFailed(page_index))?;

            let is_reserved = reservations
                .is_page_reserved(physical_address)
                .map_err(|_| AllocatorError::ReservationCheckFailed(physical_address))?;

            if is_reserved
                && bitmap
                    .is_free(bitmap_index)
                    .map_err(AllocatorError::BitmapOperationFailed)?
            {
                return Err(AllocatorError::ReservedPageMarkedFree(physical_address));
            }
        }

        Ok(Self {
            page_map,
            reservations,
            bitmap,
        })
    }

    /// Allocate one physical page.
    ///
    /// Returns the page-aligned physical base address of the allocated page.
    pub fn allocate_page(&mut self) -> Result<u64, AllocatorError> {
        for page_index in 0..self.page_map.total_pages() {
            let bitmap_index = usize::try_from(page_index)
                .map_err(|_| AllocatorError::IndexNotRepresentable(page_index))?;

            let is_free = self
                .bitmap
                .is_free(bitmap_index)
                .map_err(AllocatorError::BitmapOperationFailed)?;

            if !is_free {
                continue;
            }

            let physical_address = self
                .page_map
                .index_to_physical(page_index)
                .ok_or(AllocatorError::PageMapTranslationFailed(page_index))?;

            // A reserved page must never be allocated, even if the bitmap
            // unexpectedly reports it as free after initialization.
            let is_reserved = self
                .reservations
                .is_page_reserved(physical_address)
                .map_err(|_| AllocatorError::ReservationCheckFailed(physical_address))?;

            if is_reserved {
                return Err(AllocatorError::ReservedPageMarkedFree(physical_address));
            }

            // Mark used before returning the physical address.
            self.bitmap
                .mark_used(bitmap_index)
                .map_err(AllocatorError::BitmapOperationFailed)?;

            return Ok(physical_address);
        }

        Err(AllocatorError::OutOfMemory)
    }

    /// Release an allocated physical page.
    pub fn free_page(&mut self, physical_address: u64) -> Result<(), AllocatorError> {
        // Do not allow an interior address to release its containing page.
        if physical_address % PAGE_SIZE != 0 {
            return Err(AllocatorError::UnalignedPhysicalAddress(physical_address));
        }

        let page_index = self
            .page_map
            .physical_to_index(physical_address)
            .ok_or(AllocatorError::PageMapTranslationFailed(physical_address))?;

        let bitmap_index = usize::try_from(page_index)
            .map_err(|_| AllocatorError::IndexNotRepresentable(page_index))?;

        // Never release pages recorded in ReservationList.
        let is_reserved = self
            .reservations
            .is_page_reserved(physical_address)
            .map_err(|_| AllocatorError::ReservationCheckFailed(physical_address))?;

        if is_reserved {
            return Err(AllocatorError::ReservedPage(physical_address));
        }

        // Reject double frees.
        let is_free = self
            .bitmap
            .is_free(bitmap_index)
            .map_err(AllocatorError::BitmapOperationFailed)?;

        if is_free {
            return Err(AllocatorError::AlreadyFree(physical_address));
        }

        self.bitmap
            .mark_free(bitmap_index)
            .map_err(AllocatorError::BitmapOperationFailed)?;

        Ok(())
    }

    /// Return the total number of currently free pages.
    ///
    /// Also verifies that no reserved page is marked free. This prevents an
    /// inconsistent bitmap from inflating the reported available-page count.
    pub fn free_pages(&self) -> Result<u64, AllocatorError> {
        let mut count = 0u64;

        for page_index in 0..self.page_map.total_pages() {
            let bitmap_index = usize::try_from(page_index)
                .map_err(|_| AllocatorError::IndexNotRepresentable(page_index))?;

            let is_free = self
                .bitmap
                .is_free(bitmap_index)
                .map_err(AllocatorError::BitmapOperationFailed)?;

            if !is_free {
                continue;
            }

            let physical_address = self
                .page_map
                .index_to_physical(page_index)
                .ok_or(AllocatorError::PageMapTranslationFailed(page_index))?;

            let is_reserved = self
                .reservations
                .is_page_reserved(physical_address)
                .map_err(|_| AllocatorError::ReservationCheckFailed(physical_address))?;

            if is_reserved {
                return Err(AllocatorError::ReservedPageMarkedFree(physical_address));
            }

            count = count
                .checked_add(1)
                .ok_or(AllocatorError::InvalidPageCount)?;
        }

        Ok(count)
    }

    /// Count used pages that are not permanently reserved.
    ///
    /// This is the number of pages currently allocated through the bitmap,
    /// excluding pages reserved for kernel metadata. A reserved page marked
    /// free is treated as an invariant violation rather than silently ignored.
    pub fn allocated_pages(&self) -> Result<u64, AllocatorError> {
        let mut count = 0u64;

        for page_index in 0..self.page_map.total_pages() {
            let bitmap_index = usize::try_from(page_index)
                .map_err(|_| AllocatorError::IndexNotRepresentable(page_index))?;

            let is_free = self
                .bitmap
                .is_free(bitmap_index)
                .map_err(AllocatorError::BitmapOperationFailed)?;

            let physical_address = self
                .page_map
                .index_to_physical(page_index)
                .ok_or(AllocatorError::PageMapTranslationFailed(page_index))?;

            let is_reserved = self
                .reservations
                .is_page_reserved(physical_address)
                .map_err(|_| AllocatorError::ReservationCheckFailed(physical_address))?;

            if is_reserved {
                if is_free {
                    return Err(AllocatorError::ReservedPageMarkedFree(physical_address));
                }
                continue;
            }

            if !is_free {
                count = count
                    .checked_add(1)
                    .ok_or(AllocatorError::InvalidPageCount)?;
            }
        }

        Ok(count)
    }

    /// Return the total number of pages tracked by the allocator.
    pub fn total_pages(&self) -> u64 {
        self.page_map.total_pages()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::memory::{
        regions::{MemoryRegion, RegionKind, RegionList},
        reservations::{ReservationList, ReservationReason},
    };

    const START: u64 = 0x10_0000;
    const PAGE_COUNT: u64 = 4;

    struct Fixture {
        page_map: PageMap,
        reservations: ReservationList,
        bitmap_storage: [u8; 1],
    }

    impl Fixture {
        fn new() -> Self {
            let mut regions = RegionList::new();
            regions
                .push(MemoryRegion {
                    start: START,
                    end: START + PAGE_COUNT * PAGE_SIZE,
                    kind: RegionKind::Usable,
                })
                .unwrap();

            let mut page_map = PageMap::new();
            page_map.build(&regions).unwrap();

            let mut reservations = ReservationList::new();
            reservations
                .add(START, PAGE_SIZE, ReservationReason::Kernel)
                .unwrap();

            Self {
                page_map,
                reservations,
                bitmap_storage: [0; 1],
            }
        }
    }

    fn bitmap_with_free_pages(storage: &mut [u8; 1]) -> Bitmap<'_> {
        let mut bitmap = Bitmap::new(storage, PAGE_COUNT).unwrap();
        bitmap.mark_free(1).unwrap();
        bitmap.mark_free(2).unwrap();
        bitmap.mark_free(3).unwrap();
        bitmap
    }

    #[test]
    fn allocator_rejects_reserved_page_marked_free_at_initialization() {
        let mut fixture = Fixture::new();
        let mut bitmap = Bitmap::new(&mut fixture.bitmap_storage, PAGE_COUNT).unwrap();
        bitmap.mark_free(0).unwrap();

        let result =
            PhysicalPageAllocator::new(&fixture.page_map, &fixture.reservations, &mut bitmap);

        assert!(matches!(
            result,
            Err(AllocatorError::ReservedPageMarkedFree(START))
        ));
    }

    #[test]
    fn allocator_accepts_consistent_initial_bitmap() {
        let mut fixture = Fixture::new();
        let mut bitmap = bitmap_with_free_pages(&mut fixture.bitmap_storage);

        let allocator =
            PhysicalPageAllocator::new(&fixture.page_map, &fixture.reservations, &mut bitmap);

        assert!(allocator.is_ok());
    }

    #[test]
    fn allocates_first_available_unreserved_page() {
        let mut fixture = Fixture::new();
        let mut bitmap = bitmap_with_free_pages(&mut fixture.bitmap_storage);
        let mut allocator =
            PhysicalPageAllocator::new(&fixture.page_map, &fixture.reservations, &mut bitmap)
                .unwrap();

        assert_eq!(allocator.allocate_page(), Ok(START + PAGE_SIZE));
    }

    #[test]
    fn rejects_unaligned_free_address() {
        let mut fixture = Fixture::new();
        let mut bitmap = bitmap_with_free_pages(&mut fixture.bitmap_storage);
        let mut allocator =
            PhysicalPageAllocator::new(&fixture.page_map, &fixture.reservations, &mut bitmap)
                .unwrap();

        assert_eq!(
            allocator.free_page(START + PAGE_SIZE + 1),
            Err(AllocatorError::UnalignedPhysicalAddress(
                START + PAGE_SIZE + 1
            ))
        );
        assert_eq!(allocator.free_pages(), Ok(3));
    }

    #[test]
    fn rejects_free_of_reserved_page() {
        let mut fixture = Fixture::new();
        let mut bitmap = bitmap_with_free_pages(&mut fixture.bitmap_storage);
        let mut allocator =
            PhysicalPageAllocator::new(&fixture.page_map, &fixture.reservations, &mut bitmap)
                .unwrap();

        assert_eq!(
            allocator.free_page(START),
            Err(AllocatorError::ReservedPage(START))
        );
    }

    #[test]
    fn rejects_double_free() {
        let mut fixture = Fixture::new();
        let mut bitmap = bitmap_with_free_pages(&mut fixture.bitmap_storage);
        let mut allocator =
            PhysicalPageAllocator::new(&fixture.page_map, &fixture.reservations, &mut bitmap)
                .unwrap();

        // The fixture starts this page as free, so allocate it before testing
        // the valid release followed by a double-free attempt.
        assert_eq!(allocator.allocate_page(), Ok(START + PAGE_SIZE));
        assert_eq!(allocator.free_page(START + PAGE_SIZE), Ok(()));
        assert_eq!(
            allocator.free_page(START + PAGE_SIZE),
            Err(AllocatorError::AlreadyFree(START + PAGE_SIZE))
        );
    }

    #[test]
    fn rejects_reserved_page_marked_free_during_accounting() {
        let mut fixture = Fixture::new();
        let mut bitmap = bitmap_with_free_pages(&mut fixture.bitmap_storage);
        let mut allocator =
            PhysicalPageAllocator::new(&fixture.page_map, &fixture.reservations, &mut bitmap)
                .unwrap();

        // Simulate corruption after construction.
        allocator.bitmap.mark_free(0).unwrap();

        assert_eq!(
            allocator.free_pages(),
            Err(AllocatorError::ReservedPageMarkedFree(START))
        );
        assert_eq!(
            allocator.allocated_pages(),
            Err(AllocatorError::ReservedPageMarkedFree(START))
        );
    }

    #[test]
    fn allocation_and_free_restore_accounting() {
        let mut fixture = Fixture::new();
        let mut bitmap = bitmap_with_free_pages(&mut fixture.bitmap_storage);
        let mut allocator =
            PhysicalPageAllocator::new(&fixture.page_map, &fixture.reservations, &mut bitmap)
                .unwrap();

        assert_eq!(allocator.free_pages(), Ok(3));
        assert_eq!(allocator.allocated_pages(), Ok(0));

        let page = allocator.allocate_page().unwrap();
        assert_eq!(allocator.free_pages(), Ok(2));
        assert_eq!(allocator.allocated_pages(), Ok(1));

        allocator.free_page(page).unwrap();
        assert_eq!(allocator.free_pages(), Ok(3));
        assert_eq!(allocator.allocated_pages(), Ok(0));
    }

    #[test]
    fn reports_out_of_memory_when_no_pages_are_free() {
        let mut fixture = Fixture::new();
        let mut bitmap = Bitmap::new(&mut fixture.bitmap_storage, PAGE_COUNT).unwrap();
        let mut allocator =
            PhysicalPageAllocator::new(&fixture.page_map, &fixture.reservations, &mut bitmap)
                .unwrap();

        assert_eq!(allocator.allocate_page(), Err(AllocatorError::OutOfMemory));
    }

    #[test]
    fn rejects_address_outside_tracked_memory() {
        let mut fixture = Fixture::new();
        let mut bitmap = bitmap_with_free_pages(&mut fixture.bitmap_storage);
        let mut allocator =
            PhysicalPageAllocator::new(&fixture.page_map, &fixture.reservations, &mut bitmap)
                .unwrap();

        assert_eq!(
            allocator.free_page(START + PAGE_COUNT * PAGE_SIZE),
            Err(AllocatorError::PageMapTranslationFailed(
                START + PAGE_COUNT * PAGE_SIZE
            ))
        );
    }

    #[test]
    fn rejects_allocation_when_reserved_page_becomes_free() {
        let mut fixture = Fixture::new();
        let mut bitmap = bitmap_with_free_pages(&mut fixture.bitmap_storage);

        let mut allocator =
            PhysicalPageAllocator::new(&fixture.page_map, &fixture.reservations, &mut bitmap)
                .unwrap();

        // Simulate bitmap corruption after allocator construction.
        allocator.bitmap.mark_free(0).unwrap();

        assert_eq!(
            allocator.allocate_page(),
            Err(AllocatorError::ReservedPageMarkedFree(START))
        );
    }

    #[test]
    fn never_allocates_the_same_page_twice() {
        let mut fixture = Fixture::new();
        let mut bitmap = bitmap_with_free_pages(&mut fixture.bitmap_storage);

        let mut allocator =
            PhysicalPageAllocator::new(&fixture.page_map, &fixture.reservations, &mut bitmap)
                .unwrap();

        let first = allocator.allocate_page().unwrap();
        let second = allocator.allocate_page().unwrap();
        let third = allocator.allocate_page().unwrap();

        assert_ne!(first, second);
        assert_ne!(first, third);
        assert_ne!(second, third);

        assert_eq!(allocator.free_pages(), Ok(0));
        assert_eq!(allocator.allocated_pages(), Ok(3));
        assert_eq!(allocator.allocate_page(), Err(AllocatorError::OutOfMemory));
    }

    #[test]
    fn shuffled_releases_restore_original_accounting() {
        let mut fixture = Fixture::new();
        let mut bitmap = bitmap_with_free_pages(&mut fixture.bitmap_storage);

        let mut allocator =
            PhysicalPageAllocator::new(&fixture.page_map, &fixture.reservations, &mut bitmap)
                .unwrap();

        let first = allocator.allocate_page().unwrap();
        let second = allocator.allocate_page().unwrap();
        let third = allocator.allocate_page().unwrap();

        assert_eq!(allocator.free_pages(), Ok(0));
        assert_eq!(allocator.allocated_pages(), Ok(3));

        allocator.free_page(second).unwrap();
        assert_eq!(allocator.free_pages(), Ok(1));
        assert_eq!(allocator.allocated_pages(), Ok(2));

        allocator.free_page(first).unwrap();
        allocator.free_page(third).unwrap();

        assert_eq!(allocator.free_pages(), Ok(3));
        assert_eq!(allocator.allocated_pages(), Ok(0));
    }

    #[test]
    fn rejected_free_operations_preserve_accounting() {
        let mut fixture = Fixture::new();
        let mut bitmap = bitmap_with_free_pages(&mut fixture.bitmap_storage);

        let mut allocator =
            PhysicalPageAllocator::new(&fixture.page_map, &fixture.reservations, &mut bitmap)
                .unwrap();

        assert_eq!(allocator.free_pages(), Ok(3));
        assert_eq!(allocator.allocated_pages(), Ok(0));

        assert_eq!(
            allocator.free_page(START + 1),
            Err(AllocatorError::UnalignedPhysicalAddress(START + 1))
        );

        assert_eq!(
            allocator.free_page(START),
            Err(AllocatorError::ReservedPage(START))
        );

        assert_eq!(
            allocator.free_page(START + PAGE_COUNT * PAGE_SIZE),
            Err(AllocatorError::PageMapTranslationFailed(
                START + PAGE_COUNT * PAGE_SIZE
            ))
        );

        assert_eq!(allocator.free_pages(), Ok(3));
        assert_eq!(allocator.allocated_pages(), Ok(0));
    }
}
