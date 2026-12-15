
// Import the actual NoExiOS production Bitmap implementation.
#[path = "../../noexi-kernel/src/memory/bitmap.rs"]
pub mod bitmap;

pub use bitmap::Bitmap;

// Import the actual NoExiOS production RegionList implementation.
#[path = "../../noexi-kernel/src/memory/regions.rs"]
pub mod regions;

// Import the actual NoExiOS HHDM implementation.
#[path = "../../noexi-kernel/src/memory/hhdm.rs"]
pub mod hhdm;

// Import the actual production PageMap implementation.
#[path = "../../noexi-kernel/src/memory/page_map.rs"]
pub mod page_map;

// Import the actual production reservation implementation.
#[path = "../../noexi-kernel/src/memory/reservations.rs"]
pub mod reservations;

// Import the actual production physical page allocator.
#[path = "../../noexi-kernel/src/memory/allocator.rs"]
pub mod allocator;

// Import the actual production buddy allocator.
#[path = "../../noexi-kernel/src/memory/buddy.rs"]
pub mod buddy;

// Import the actual NoExiOS production ownership registry.
#[path = "../../noexi-kernel/src/memory/ownership.rs"]
pub mod ownership;

#[path = "../../noexi-kernel/src/memory/managed.rs"]
pub mod managed;

// Expose production modules through the same paths used by the kernel.
pub mod memory {
    pub use crate::allocator;
    pub use crate::bitmap;
    pub use crate::buddy;
    pub use crate::page_map;
    pub use crate::regions;
    pub use crate::reservations;
    pub use crate::hhdm;
    pub use crate::ownership;
    pub use crate::managed;
}


// ==========================================
// PAGE MAP TESTS
// ==========================================

#[cfg(test)]
mod page_map_tests {
    use super::memory::regions::{
        MemoryRegion,
        RegionKind,
        RegionList,
    };

    use super::page_map::PageMap;
    use super::Bitmap;

    fn test_regions() -> RegionList {
        let mut regions = RegionList::new();

        regions.push(MemoryRegion {
            start: 0x1000,
            end: 0x5000,
            kind: RegionKind::Usable,
        }).unwrap();

        regions.push(MemoryRegion {
            start: 0x5000,
            end: 0x9000,
            kind: RegionKind::Reserved,
        }).unwrap();

        regions.push(MemoryRegion {
            start: 0x9000,
            end: 0x11000,
            kind: RegionKind::Usable,
        }).unwrap();

        regions
    }

    #[test]
    fn page_map_counts_only_usable_pages() {
        let regions = test_regions();
        let mut map = PageMap::new();

        map.build(&regions).unwrap();

        assert_eq!(map.total_pages(), 12);
    }

    #[test]
    fn physical_address_translates_to_compact_index() {
        let regions = test_regions();
        let mut map = PageMap::new();

        map.build(&regions).unwrap();

        assert_eq!(map.physical_to_index(0x1000), Some(0));
        assert_eq!(map.physical_to_index(0x2000), Some(1));
        assert_eq!(map.physical_to_index(0x9000), Some(4));
        assert_eq!(map.physical_to_index(0xA000), Some(5));
    }

    #[test]
    fn compact_index_translates_to_physical_address() {
        let regions = test_regions();
        let mut map = PageMap::new();

        map.build(&regions).unwrap();

        assert_eq!(map.index_to_physical(0), Some(0x1000));
        assert_eq!(map.index_to_physical(3), Some(0x4000));
        assert_eq!(map.index_to_physical(4), Some(0x9000));
        assert_eq!(map.index_to_physical(11), Some(0x10000));
    }

    #[test]
    fn reserved_gap_is_rejected() {
        let regions = test_regions();
        let mut map = PageMap::new();

        map.build(&regions).unwrap();

        assert_eq!(map.physical_to_index(0x5000), None);
        assert_eq!(map.physical_to_index(0x7000), None);
    }

    #[test]
    fn invalid_addresses_and_indexes_are_rejected() {
        let regions = test_regions();
        let mut map = PageMap::new();

        map.build(&regions).unwrap();

        assert_eq!(map.physical_to_index(0x1001), None);
        assert_eq!(map.index_to_physical(12), None);
    }

    // ==========================================
    // CONTIGUOUS FREE PAGE TESTS
    // ==========================================

    #[test]
    fn finds_contiguous_free_pages_in_first_region() {
        let regions = test_regions();
        let mut map = PageMap::new();

        map.build(&regions).unwrap();

        let mut storage = [0u8; 2];
        let mut bitmap = Bitmap::new(&mut storage, 12).unwrap();

        for index in 0..12 {
            bitmap.mark_free(index).unwrap();
        }

        assert_eq!(
            map.find_contiguous_free_pages(&bitmap, 3),
            Some(0x1000)
        );
    }

    #[test]
    fn does_not_cross_reserved_memory_gap() {
        let regions = test_regions();
        let mut map = PageMap::new();

        map.build(&regions).unwrap();

        let mut storage = [0u8; 2];
        let mut bitmap = Bitmap::new(&mut storage, 12).unwrap();

        for index in 0..12 {
            bitmap.mark_free(index).unwrap();
        }

        assert_eq!(
            map.find_contiguous_free_pages(&bitmap, 5),
            Some(0x9000)
        );
    }

    #[test]
    fn rejects_zero_contiguous_page_request() {
        let regions = test_regions();
        let mut map = PageMap::new();

        map.build(&regions).unwrap();

        let mut storage = [0u8; 2];
        let mut bitmap = Bitmap::new(&mut storage, 12).unwrap();

        for index in 0..12 {
            bitmap.mark_free(index).unwrap();
        }

        assert_eq!(
            map.find_contiguous_free_pages(&bitmap, 0),
            None
        );
    }

    #[test]
    fn rejects_request_larger_than_any_contiguous_region() {
        let regions = test_regions();
        let mut map = PageMap::new();

        map.build(&regions).unwrap();

        let mut storage = [0u8; 2];
        let mut bitmap = Bitmap::new(&mut storage, 12).unwrap();

        for index in 0..12 {
            bitmap.mark_free(index).unwrap();
        }

        assert_eq!(
            map.find_contiguous_free_pages(&bitmap, 9),
            None
        );
    }

    // ==========================================
    // BITMAP STORAGE SIZE TESTS
    // ==========================================

    #[test]
    fn calculates_bitmap_storage_pages() {
        let regions = test_regions();
        let mut map = PageMap::new();

        map.build(&regions).unwrap();

        assert_eq!(map.bitmap_storage_pages(), Some(1));
    }
}


// ==========================================
// REGION VALIDATION TESTS
// ==========================================

#[cfg(test)]
mod region_validation_tests {
    use super::regions::{
        MemoryRegion,
        RegionKind,
        RegionList,
        RegionListError,
    };

    fn region(start: u64, end: u64) -> MemoryRegion {
        MemoryRegion {
            start,
            end,
            kind: RegionKind::Usable,
        }
    }

    #[test]
    fn accepts_correctly_ordered_regions() {
        let mut regions = RegionList::new();

        regions.push(region(0x1000, 0x5000)).unwrap();
        regions.push(region(0x9000, 0xD000)).unwrap();

        assert_eq!(regions.validate(), Ok(()));
    }

    #[test]
    fn accepts_adjacent_regions() {
        let mut regions = RegionList::new();

        regions.push(region(0x1000, 0x5000)).unwrap();
        regions.push(region(0x5000, 0x9000)).unwrap();

        assert_eq!(regions.validate(), Ok(()));
    }

    #[test]
    fn rejects_unsorted_regions() {
        let mut regions = RegionList::new();

        regions.push(region(0x9000, 0xD000)).unwrap();
        regions.push(region(0x1000, 0x5000)).unwrap();

        assert_eq!(
            regions.validate(),
            Err(RegionListError::UnsortedRegions)
        );
    }

    #[test]
    fn rejects_overlapping_regions() {
        let mut regions = RegionList::new();

        regions.push(region(0x1000, 0x6000)).unwrap();
        regions.push(region(0x5000, 0x9000)).unwrap();

        assert_eq!(
            regions.validate(),
            Err(RegionListError::OverlappingRegions)
        );
    }

    #[test]
    fn rejects_invalid_region_boundaries() {
        let mut regions = RegionList::new();

        regions.push(region(0x5000, 0x5000)).unwrap();

        assert_eq!(
            regions.validate(),
            Err(RegionListError::InvalidRegion)
        );
    }
}


// ==========================================
// RESERVATION-AWARE BITMAP TESTS
// ==========================================

#[cfg(test)]
mod reservation_aware_bitmap_tests {
    use super::Bitmap;
    use super::regions::{
        MemoryRegion,
        RegionKind,
        RegionList,
    };
    use super::page_map::PageMap;
    use super::reservations::{
        ReservationList,
        ReservationReason,
    };

    fn initialise_bitmap(
        bitmap: &mut Bitmap,
        page_map: &PageMap,
        reservations: &ReservationList,
    ) -> Result<(), &'static str> {
        if bitmap.page_count() as u64 != page_map.total_pages() {
            return Err("Bitmap and PageMap capacity mismatch");
        }

        for index in 0..bitmap.page_count() {
            let physical_address = page_map
                .index_to_physical(index as u64)
                .ok_or("Invalid PageMap index")?;

            let reserved = reservations
                .is_page_reserved(physical_address)
                .map_err(|_| "Reservation check failed")?;

            if !reserved {
                bitmap
                    .mark_free(index)
                    .map_err(|_| "Bitmap update failed")?;
            }
        }

        Ok(())
    }

    fn test_page_map() -> PageMap {
        let mut regions = RegionList::new();

        regions.push(MemoryRegion {
            start: 0x1000,
            end: 0x5000,
            kind: RegionKind::Usable,
        }).unwrap();

        let mut map = PageMap::new();
        map.build(&regions).unwrap();

        map
    }

    #[test]
    fn reserved_pages_remain_unavailable() {
        let map = test_page_map();

        let mut reservations = ReservationList::new();
        reservations.add(
            0x2000,
            4096,
            ReservationReason::Kernel,
        ).unwrap();

        let mut storage = [0u8; 1];
        let mut bitmap = Bitmap::new(&mut storage, 4).unwrap();

        initialise_bitmap(&mut bitmap, &map, &reservations).unwrap();

        assert_eq!(bitmap.is_free(0), Ok(true));
        assert_eq!(bitmap.is_free(1), Ok(false));
        assert_eq!(bitmap.is_free(2), Ok(true));
        assert_eq!(bitmap.is_free(3), Ok(true));
    }

    #[test]
    fn unreserved_pages_become_available() {
        let map = test_page_map();
        let reservations = ReservationList::new();

        let mut storage = [0u8; 1];
        let mut bitmap = Bitmap::new(&mut storage, 4).unwrap();

        initialise_bitmap(&mut bitmap, &map, &reservations).unwrap();

        for index in 0..4 {
            assert_eq!(bitmap.is_free(index), Ok(true));
        }
    }

    #[test]
    fn partial_page_reservation_keeps_entire_page_reserved() {
        let map = test_page_map();

        let mut reservations = ReservationList::new();
        reservations.add(
            0x2800,
            512,
            ReservationReason::Framebuffer,
        ).unwrap();

        let mut storage = [0u8; 1];
        let mut bitmap = Bitmap::new(&mut storage, 4).unwrap();

        initialise_bitmap(&mut bitmap, &map, &reservations).unwrap();

        assert_eq!(bitmap.is_free(0), Ok(true));
        assert_eq!(bitmap.is_free(1), Ok(false));
        assert_eq!(bitmap.is_free(2), Ok(true));
        assert_eq!(bitmap.is_free(3), Ok(true));
    }
}


// ==========================================
// HHDM ADDRESS CONVERSION TESTS
// ==========================================

#[cfg(test)]
mod hhdm_tests {
    use super::hhdm::physical_range_to_virtual;
    use super::regions::{
        MemoryRegion,
        RegionKind,
        RegionList,
    };

    const HHDM_OFFSET: u64 = 0xFFFF_8000_0000_0000;

    fn test_regions() -> RegionList {
        let mut regions = RegionList::new();

        regions.push(MemoryRegion {
            start: 0x1000,
            end: 0x5000,
            kind: RegionKind::Usable,
        }).unwrap();

        regions.push(MemoryRegion {
            start: 0x5000,
            end: 0x9000,
            kind: RegionKind::Reserved,
        }).unwrap();

        regions.push(MemoryRegion {
            start: 0x9000,
            end: 0xD000,
            kind: RegionKind::Usable,
        }).unwrap();

        regions
    }

    #[test]
    fn converts_valid_usable_physical_address() {
        let regions = test_regions();

        let result = physical_range_to_virtual(
            &regions,
            HHDM_OFFSET,
            0x1000,
            4096,
        );

        assert_eq!(
            result,
            Some((HHDM_OFFSET + 0x1000) as usize)
        );
    }

    #[test]
    fn accepts_range_inside_second_usable_region() {
        let regions = test_regions();

        let result = physical_range_to_virtual(
            &regions,
            HHDM_OFFSET,
            0x9000,
            8192,
        );

        assert_eq!(
            result,
            Some((HHDM_OFFSET + 0x9000) as usize)
        );
    }

    #[test]
    fn rejects_reserved_memory() {
        let regions = test_regions();

        let result = physical_range_to_virtual(
            &regions,
            HHDM_OFFSET,
            0x5000,
            4096,
        );

        assert_eq!(result, None);
    }

    #[test]
    fn rejects_range_crossing_into_reserved_memory() {
        let regions = test_regions();

        let result = physical_range_to_virtual(
            &regions,
            HHDM_OFFSET,
            0x4000,
            8192,
        );

        assert_eq!(result, None);
    }

    #[test]
    fn rejects_unaligned_physical_address() {
        let regions = test_regions();

        let result = physical_range_to_virtual(
            &regions,
            HHDM_OFFSET,
            0x1001,
            4096,
        );

        assert_eq!(result, None);
    }

    #[test]
    fn rejects_unaligned_length() {
        let regions = test_regions();

        let result = physical_range_to_virtual(
            &regions,
            HHDM_OFFSET,
            0x1000,
            4097,
        );

        assert_eq!(result, None);
    }

    #[test]
    fn rejects_unaligned_hhdm_offset() {
        let regions = test_regions();

        let result = physical_range_to_virtual(
            &regions,
            HHDM_OFFSET + 1,
            0x1000,
            4096,
        );

        assert_eq!(result, None);
    }

    #[test]
    fn rejects_zero_length() {
        let regions = test_regions();

        let result = physical_range_to_virtual(
            &regions,
            HHDM_OFFSET,
            0x1000,
            0,
        );

        assert_eq!(result, None);
    }

    #[test]
    fn rejects_physical_range_overflow() {
        let regions = test_regions();

        let result = physical_range_to_virtual(
            &regions,
            HHDM_OFFSET,
            0xFFFF_FFFF_FFFF_F000,
            8192,
        );

        assert_eq!(result, None);
    }

    #[test]
    fn rejects_virtual_address_overflow() {
        let regions = test_regions();

        let result = physical_range_to_virtual(
            &regions,
            0xFFFF_FFFF_FFFF_F000,
            0x1000,
            4096,
        );

        assert_eq!(result, None);
    }
}


// ==========================================
// PHYSICAL PAGE ALLOCATOR TESTS
// ==========================================

#[cfg(test)]
mod physical_page_allocator_tests {
    use super::allocator::{
        AllocatorError,
        PhysicalPageAllocator,
    };
    use super::bitmap::Bitmap;
    use super::page_map::PageMap;
    use super::regions::{
        MemoryRegion,
        RegionKind,
        RegionList,
    };
    use super::reservations::{
        ReservationList,
        ReservationReason,
    };

    fn test_page_map() -> PageMap {
        let mut regions = RegionList::new();

        regions.push(MemoryRegion {
            start: 0x1000,
            end: 0x5000,
            kind: RegionKind::Usable,
        }).unwrap();

        let mut map = PageMap::new();
        map.build(&regions).unwrap();
        map
    }

    fn test_reservations() -> ReservationList {
        let mut reservations = ReservationList::new();

        reservations.add(
            0x2000,
            4096,
            ReservationReason::Kernel,
        ).unwrap();

        reservations
    }

    #[test]
    fn allocates_first_available_physical_page() {
        let map = test_page_map();
        let reservations = ReservationList::new();

        let mut storage = [0u8; 1];
        let mut bitmap = Bitmap::new(&mut storage, 4).unwrap();

        for index in 0..4 {
            bitmap.mark_free(index).unwrap();
        }

        let mut allocator = PhysicalPageAllocator::new(
            &map,
            &reservations,
            &mut bitmap,
        ).unwrap();

        assert_eq!(allocator.allocate_page(), Ok(0x1000));
    }

    #[test]
    fn skips_reserved_pages_during_allocation() {
        let map = test_page_map();
        let reservations = test_reservations();

        let mut storage = [0u8; 1];
        let mut bitmap = Bitmap::new(&mut storage, 4).unwrap();

        bitmap.mark_free(0).unwrap();
        bitmap.mark_free(2).unwrap();
        bitmap.mark_free(3).unwrap();

        let mut allocator = PhysicalPageAllocator::new(
            &map,
            &reservations,
            &mut bitmap,
        ).unwrap();

        assert_eq!(allocator.allocate_page(), Ok(0x1000));
        assert_eq!(allocator.allocate_page(), Ok(0x3000));
        assert_eq!(allocator.allocate_page(), Ok(0x4000));
        assert_eq!(
            allocator.allocate_page(),
            Err(AllocatorError::OutOfMemory),
        );
    }

    #[test]
    fn multiple_allocations_never_return_the_same_page() {
        let map = test_page_map();
        let reservations = ReservationList::new();

        let mut storage = [0u8; 1];
        let mut bitmap = Bitmap::new(&mut storage, 4).unwrap();

        for index in 0..4 {
            bitmap.mark_free(index).unwrap();
        }

        let mut allocator = PhysicalPageAllocator::new(
            &map,
            &reservations,
            &mut bitmap,
        ).unwrap();

        let first = allocator.allocate_page().unwrap();
        let second = allocator.allocate_page().unwrap();
        let third = allocator.allocate_page().unwrap();
        let fourth = allocator.allocate_page().unwrap();

        assert_ne!(first, second);
        assert_ne!(first, third);
        assert_ne!(first, fourth);
        assert_ne!(second, third);
        assert_ne!(second, fourth);
        assert_ne!(third, fourth);
    }

    #[test]
    fn frees_allocated_page_and_allows_reallocation() {
        let map = test_page_map();
        let reservations = ReservationList::new();

        let mut storage = [0u8; 1];
        let mut bitmap = Bitmap::new(&mut storage, 4).unwrap();

        bitmap.mark_free(0).unwrap();
        bitmap.mark_free(1).unwrap();

        let mut allocator = PhysicalPageAllocator::new(
            &map,
            &reservations,
            &mut bitmap,
        ).unwrap();

        let allocated = allocator.allocate_page().unwrap();
        assert_eq!(allocated, 0x1000);

        assert_eq!(allocator.free_page(allocated), Ok(()));
        assert_eq!(allocator.allocate_page(), Ok(0x1000));
    }

    #[test]
    fn rejects_double_free() {
        let map = test_page_map();
        let reservations = ReservationList::new();

        let mut storage = [0u8; 1];
        let mut bitmap = Bitmap::new(&mut storage, 4).unwrap();

        bitmap.mark_free(0).unwrap();

        let mut allocator = PhysicalPageAllocator::new(
            &map,
            &reservations,
            &mut bitmap,
        ).unwrap();

        assert_eq!(allocator.free_page(0x1000), Err(
            AllocatorError::AlreadyFree(0x1000),
        ));
    }

    #[test]
    fn refuses_to_free_reserved_page() {
        let map = test_page_map();
        let reservations = test_reservations();

        let mut storage = [0u8; 1];
        let mut bitmap = Bitmap::new(&mut storage, 4).unwrap();

        let mut allocator = PhysicalPageAllocator::new(
            &map,
            &reservations,
            &mut bitmap,
        ).unwrap();

        assert_eq!(allocator.free_page(0x2000), Err(
            AllocatorError::ReservedPage(0x2000),
        ));
    }

    #[test]
    fn detects_reserved_page_incorrectly_marked_free() {
        let map = test_page_map();
        let reservations = test_reservations();

        let mut storage = [0u8; 1];
        let mut bitmap = Bitmap::new(&mut storage, 4).unwrap();

        // Deliberately create an inconsistent state for this safety test.
        bitmap.mark_free(1).unwrap();

        let mut allocator = PhysicalPageAllocator::new(
            &map,
            &reservations,
            &mut bitmap,
        ).unwrap();

        assert_eq!(
            allocator.allocate_page(),
            Err(AllocatorError::ReservedPageMarkedFree(0x2000)),
        );
    }

    #[test]
    fn rejects_bitmap_and_page_map_capacity_mismatch() {
        let map = test_page_map();
        let reservations = ReservationList::new();

        let mut storage = [0u8; 1];
        let mut bitmap = Bitmap::new(&mut storage, 3).unwrap();

        assert!(matches!(
            PhysicalPageAllocator::new(
                &map,
                &reservations,
                &mut bitmap,
            ),
            Err(AllocatorError::InvalidPageCount),
        ));
    }

    #[test]
    fn returns_out_of_memory_when_all_pages_are_used() {
        let map = test_page_map();
        let reservations = ReservationList::new();

        let mut storage = [0u8; 1];
        let mut bitmap = Bitmap::new(&mut storage, 4).unwrap();

        let mut allocator = PhysicalPageAllocator::new(
            &map,
            &reservations,
            &mut bitmap,
        ).unwrap();

        assert_eq!(
            allocator.allocate_page(),
            Err(AllocatorError::OutOfMemory),
        );
    }

    #[test]
    fn reports_free_and_allocated_page_counts() {
        let map = test_page_map();
        let reservations = test_reservations();

        let mut storage = [0u8; 1];
        let mut bitmap = Bitmap::new(&mut storage, 4).unwrap();

        bitmap.mark_free(0).unwrap();
        bitmap.mark_free(2).unwrap();
        bitmap.mark_free(3).unwrap();

        let mut allocator = PhysicalPageAllocator::new(
            &map,
            &reservations,
            &mut bitmap,
        ).unwrap();

        assert_eq!(allocator.free_pages(), Ok(3));
        assert_eq!(allocator.allocated_pages(), Ok(0));

        allocator.allocate_page().unwrap();

        assert_eq!(allocator.free_pages(), Ok(2));
        assert_eq!(allocator.allocated_pages(), Ok(1));
        assert_eq!(allocator.total_pages(), 4);
    }
}

// ==========================================
// BUDDY ALLOCATOR TESTS
// ==========================================

#[cfg(test)]
mod buddy_allocator_tests {
    use super::bitmap::Bitmap;
    use super::buddy::BuddyAllocator;
    use super::page_map::PageMap;
    use super::regions::{
        MemoryRegion,
        RegionKind,
        RegionList,
    };
    use super::reservations::ReservationList;

    use std::alloc::{alloc_zeroed, dealloc, Layout};

    const PAGE_SIZE: usize = 4096;
    const PHYSICAL_BASE: u64 = 0x1000;
    const TEST_PAGES: usize = 8;

    struct AlignedMemory {
        ptr: *mut u8,
        layout: Layout,
    }

    impl AlignedMemory {
        fn new(pages: usize) -> Self {
            let layout = Layout::from_size_align(
                pages * PAGE_SIZE,
                PAGE_SIZE,
            ).unwrap();

            let ptr = unsafe { alloc_zeroed(layout) };

            assert!(!ptr.is_null(), "Test memory allocation failed");

            Self { ptr, layout }
        }

        fn hhdm_offset(&self) -> u64 {
            (self.ptr as u64) - PHYSICAL_BASE
        }
    }

    impl Drop for AlignedMemory {
        fn drop(&mut self) {
            unsafe {
                dealloc(self.ptr, self.layout);
            }
        }
    }

    fn test_regions() -> RegionList {
        let mut regions = RegionList::new();

        regions.push(MemoryRegion {
            start: PHYSICAL_BASE,
            end: PHYSICAL_BASE + (TEST_PAGES as u64 * PAGE_SIZE as u64),
            kind: RegionKind::Usable,
        }).unwrap();

        regions
    }

    #[test]
    fn initializes_eight_pages_as_one_order_three_block() {
        let memory = AlignedMemory::new(TEST_PAGES);

        let regions = test_regions();

        let mut page_map = PageMap::new();
        page_map.build(&regions).unwrap();

        let reservations = ReservationList::new();

        let mut bitmap_storage = [0u8; 1];
        let mut bitmap = Bitmap::new(
            &mut bitmap_storage,
            TEST_PAGES as u64,
        ).unwrap();

        for index in 0..TEST_PAGES {
            bitmap.mark_free(index).unwrap();
        }

        let mut allocator = BuddyAllocator::new(
            &regions,
            &page_map,
            &reservations,
            &mut bitmap,
            memory.hhdm_offset(),
        ).unwrap();

        allocator.initialize().unwrap();

        assert_eq!(allocator.free_pages().unwrap(), 8);

        assert_eq!(
            allocator.largest_free_order().unwrap(),
            Some(3),
        );

        drop(allocator);
    }

    #[test]
    fn allocates_and_splits_blocks_correctly() {
        let memory = AlignedMemory::new(TEST_PAGES);
        let regions = test_regions();

        let mut page_map = PageMap::new();
        page_map.build(&regions).unwrap();

        let reservations = ReservationList::new();

        let mut bitmap_storage = [0u8; 1];
        let mut bitmap = Bitmap::new(
            &mut bitmap_storage,
            TEST_PAGES as u64,
        ).unwrap();

        for index in 0..TEST_PAGES {
            bitmap.mark_free(index).unwrap();
        }

        let mut allocator = BuddyAllocator::new(
            &regions,
            &page_map,
            &reservations,
            &mut bitmap,
            memory.hhdm_offset(),
        ).unwrap();

        allocator.initialize().unwrap();

        let first = allocator.allocate(0).unwrap();

        assert_eq!(allocator.free_pages().unwrap(), 7);

        let second = allocator.allocate(0).unwrap();

        assert_ne!(first, second);
        assert_eq!(allocator.free_pages().unwrap(), 6);

        allocator.free(first, 0).unwrap();

        assert_eq!(allocator.free_pages().unwrap(), 7);

        drop(allocator);
    }


    #[test]
    fn coalesces_two_free_buddy_pages() {
        let memory = AlignedMemory::new(TEST_PAGES);
        let regions = test_regions();

        let mut page_map = PageMap::new();
        page_map.build(&regions).unwrap();

        let reservations = ReservationList::new();

        let mut bitmap_storage = [0u8; 1];
        let mut bitmap = Bitmap::new(
            &mut bitmap_storage,
            TEST_PAGES as u64,
        ).unwrap();

        for index in 0..TEST_PAGES {
            bitmap.mark_free(index).unwrap();
        }

        let mut allocator = BuddyAllocator::new(
            &regions,
            &page_map,
            &reservations,
            &mut bitmap,
            memory.hhdm_offset(),
        ).unwrap();

        allocator.initialize().unwrap();

        let first = allocator.allocate(0).unwrap();
        let second = allocator.allocate(0).unwrap();

        allocator.free(first, 0).unwrap();
        allocator.free(second, 0).unwrap();

        assert_eq!(allocator.free_pages().unwrap(), 8);

        assert_eq!(
            allocator.largest_free_order().unwrap(),
            Some(3),
        );

        drop(allocator);
    }
        #[test]
    fn rejects_double_free() {
        let memory = AlignedMemory::new(TEST_PAGES);
        let regions = test_regions();

        let mut page_map = PageMap::new();
        page_map.build(&regions).unwrap();

        let reservations = ReservationList::new();

        let mut bitmap_storage = [0u8; 1];
        let mut bitmap = Bitmap::new(
            &mut bitmap_storage,
            TEST_PAGES as u64,
        ).unwrap();

        for index in 0..TEST_PAGES {
            bitmap.mark_free(index).unwrap();
        }

        let mut allocator = BuddyAllocator::new(
            &regions,
            &page_map,
            &reservations,
            &mut bitmap,
            memory.hhdm_offset(),
        ).unwrap();

        allocator.initialize().unwrap();

        let address = allocator.allocate(0).unwrap();

        allocator.free(address, 0).unwrap();

        assert_eq!(
            allocator.free(address, 0),
            Err(super::buddy::BuddyError::PageAlreadyFree(address)),
        );

        assert_eq!(allocator.free_pages().unwrap(), 8);

        drop(allocator);
    }
        #[test]
    fn rejects_invalid_allocation_order() {
        let memory = AlignedMemory::new(TEST_PAGES);
        let regions = test_regions();

        let mut page_map = PageMap::new();
        page_map.build(&regions).unwrap();

        let reservations = ReservationList::new();

        let mut bitmap_storage = [0u8; 1];
        let mut bitmap = Bitmap::new(
            &mut bitmap_storage,
            TEST_PAGES as u64,
        ).unwrap();

        for index in 0..TEST_PAGES {
            bitmap.mark_free(index).unwrap();
        }

        let mut allocator = BuddyAllocator::new(
            &regions,
            &page_map,
            &reservations,
            &mut bitmap,
            memory.hhdm_offset(),
        ).unwrap();

        allocator.initialize().unwrap();

        assert_eq!(
            allocator.allocate(super::buddy::MAX_ORDER + 1),
            Err(super::buddy::BuddyError::InvalidOrder),
        );

        assert_eq!(allocator.free_pages().unwrap(), 8);

        drop(allocator);
    }
        #[test]
    fn rejects_free_address_outside_pool() {
        let memory = AlignedMemory::new(TEST_PAGES);
        let regions = test_regions();

        let mut page_map = PageMap::new();
        page_map.build(&regions).unwrap();

        let reservations = ReservationList::new();

        let mut bitmap_storage = [0u8; 1];
        let mut bitmap = Bitmap::new(
            &mut bitmap_storage,
            TEST_PAGES as u64,
        ).unwrap();

        for index in 0..TEST_PAGES {
            bitmap.mark_free(index).unwrap();
        }

        let mut allocator = BuddyAllocator::new(
            &regions,
            &page_map,
            &reservations,
            &mut bitmap,
            memory.hhdm_offset(),
        ).unwrap();

        allocator.initialize().unwrap();

        let invalid_address =
            PHYSICAL_BASE + (TEST_PAGES as u64 * PAGE_SIZE as u64);

        assert_eq!(
            allocator.free(invalid_address, 0),
            Err(super::buddy::BuddyError::AddressNotInPool(
                invalid_address
            )),
        );

        assert_eq!(allocator.free_pages().unwrap(), 8);

        drop(allocator);
    }
        #[test]
    fn rejects_unaligned_free_address() {
        let memory = AlignedMemory::new(TEST_PAGES);
        let regions = test_regions();

        let mut page_map = PageMap::new();
        page_map.build(&regions).unwrap();

        let reservations = ReservationList::new();
        let mut bitmap_storage = [0u8; 1];
        let mut bitmap = Bitmap::new(
            &mut bitmap_storage,
            TEST_PAGES as u64,
        ).unwrap();

        for index in 0..TEST_PAGES {
            bitmap.mark_free(index).unwrap();
        }

        let mut allocator = BuddyAllocator::new(
            &regions, &page_map, &reservations,
            &mut bitmap, memory.hhdm_offset(),
        ).unwrap();

        allocator.initialize().unwrap();

        let address = PHYSICAL_BASE + 1;

        assert_eq!(
            allocator.free(address, 0),
            Err(super::buddy::BuddyError::AddressNotAligned(address)),
        );

        assert_eq!(allocator.free_pages().unwrap(), 8);
        drop(allocator);
    }

    #[test]
    fn rejects_free_address_misaligned_for_order() {
        let memory = AlignedMemory::new(TEST_PAGES);
        let regions = test_regions();

        let mut page_map = PageMap::new();
        page_map.build(&regions).unwrap();

        let reservations = ReservationList::new();
        let mut bitmap_storage = [0u8; 1];
        let mut bitmap = Bitmap::new(
            &mut bitmap_storage,
            TEST_PAGES as u64,
        ).unwrap();

        for index in 0..TEST_PAGES {
            bitmap.mark_free(index).unwrap();
        }

        let mut allocator = BuddyAllocator::new(
            &regions, &page_map, &reservations,
            &mut bitmap, memory.hhdm_offset(),
        ).unwrap();

        allocator.initialize().unwrap();

        let address = PHYSICAL_BASE + PAGE_SIZE as u64;

        assert_eq!(
            allocator.free(address, 1),
            Err(super::buddy::BuddyError::AddressNotAligned(address)),
        );

        assert_eq!(allocator.free_pages().unwrap(), 8);
        drop(allocator);
    }

    #[test]
    fn rejects_invalid_free_order() {
        let memory = AlignedMemory::new(TEST_PAGES);
        let regions = test_regions();

        let mut page_map = PageMap::new();
        page_map.build(&regions).unwrap();

        let reservations = ReservationList::new();
        let mut bitmap_storage = [0u8; 1];
        let mut bitmap = Bitmap::new(
            &mut bitmap_storage,
            TEST_PAGES as u64,
        ).unwrap();

        for index in 0..TEST_PAGES {
            bitmap.mark_free(index).unwrap();
        }

        let mut allocator = BuddyAllocator::new(
            &regions, &page_map, &reservations,
            &mut bitmap, memory.hhdm_offset(),
        ).unwrap();

        allocator.initialize().unwrap();

        assert_eq!(
            allocator.free(PHYSICAL_BASE, super::buddy::MAX_ORDER + 1),
            Err(super::buddy::BuddyError::InvalidOrder),
        );

        assert_eq!(allocator.free_pages().unwrap(), 8);
        drop(allocator);
    }

    #[test]
    fn returns_out_of_memory_for_block_larger_than_pool() {
        let memory = AlignedMemory::new(TEST_PAGES);
        let regions = test_regions();

        let mut page_map = PageMap::new();
        page_map.build(&regions).unwrap();

        let reservations = ReservationList::new();
        let mut bitmap_storage = [0u8; 1];
        let mut bitmap = Bitmap::new(
            &mut bitmap_storage,
            TEST_PAGES as u64,
        ).unwrap();

        for index in 0..TEST_PAGES {
            bitmap.mark_free(index).unwrap();
        }

        let mut allocator = BuddyAllocator::new(
            &regions, &page_map, &reservations,
            &mut bitmap, memory.hhdm_offset(),
        ).unwrap();

        allocator.initialize().unwrap();

        assert_eq!(
            allocator.allocate(4),
            Err(super::buddy::BuddyError::OutOfMemory),
        );

        assert_eq!(allocator.free_pages().unwrap(), 8);
        drop(allocator);
    }

    #[test]
    fn allocates_and_frees_entire_order_three_block() {
        let memory = AlignedMemory::new(TEST_PAGES);
        let regions = test_regions();

        let mut page_map = PageMap::new();
        page_map.build(&regions).unwrap();

        let reservations = ReservationList::new();
        let mut bitmap_storage = [0u8; 1];
        let mut bitmap = Bitmap::new(
            &mut bitmap_storage,
            TEST_PAGES as u64,
        ).unwrap();

        for index in 0..TEST_PAGES {
            bitmap.mark_free(index).unwrap();
        }

        let mut allocator = BuddyAllocator::new(
            &regions, &page_map, &reservations,
            &mut bitmap, memory.hhdm_offset(),
        ).unwrap();

        allocator.initialize().unwrap();

        let address = allocator.allocate(3).unwrap();

        assert_eq!(allocator.free_pages().unwrap(), 0);
        assert_eq!(allocator.allocate(0), Err(super::buddy::BuddyError::OutOfMemory));

        allocator.free(address, 3).unwrap();

        assert_eq!(allocator.free_pages().unwrap(), 8);
        assert_eq!(allocator.largest_free_order().unwrap(), Some(3));

        drop(allocator);
    }

    #[test]
    fn refuses_to_free_reserved_page() {
        let memory = AlignedMemory::new(TEST_PAGES);
        let regions = test_regions();

        let mut page_map = PageMap::new();
        page_map.build(&regions).unwrap();

        let mut reservations = ReservationList::new();
        reservations.add(
            PHYSICAL_BASE,
            PAGE_SIZE as u64,
            super::reservations::ReservationReason::Kernel,
        ).unwrap();

        let mut bitmap_storage = [0u8; 1];
        let mut bitmap = Bitmap::new(
            &mut bitmap_storage,
            TEST_PAGES as u64,
        ).unwrap();

        for index in 1..TEST_PAGES {
            bitmap.mark_free(index).unwrap();
        }

        let mut allocator = BuddyAllocator::new(
            &regions, &page_map, &reservations,
            &mut bitmap, memory.hhdm_offset(),
        ).unwrap();

        allocator.initialize().unwrap();

        assert_eq!(
            allocator.free(PHYSICAL_BASE, 0),
            Err(super::buddy::BuddyError::ReservedPage(PHYSICAL_BASE)),
        );

        assert_eq!(allocator.free_pages().unwrap(), 7);
        drop(allocator);
    }

    #[test]
    fn rejects_operations_before_initialization() {
        let memory = AlignedMemory::new(TEST_PAGES);
        let regions = test_regions();

        let mut page_map = PageMap::new();
        page_map.build(&regions).unwrap();

        let reservations = ReservationList::new();
        let mut bitmap_storage = [0u8; 1];
        let mut bitmap = Bitmap::new(
            &mut bitmap_storage,
            TEST_PAGES as u64,
        ).unwrap();

        let mut allocator = BuddyAllocator::new(
            &regions, &page_map, &reservations,
            &mut bitmap, memory.hhdm_offset(),
        ).unwrap();

        assert_eq!(
            allocator.allocate(0),
            Err(super::buddy::BuddyError::NotInitialized),
        );

        assert_eq!(
            allocator.free_pages(),
            Err(super::buddy::BuddyError::NotInitialized),
        );

        assert_eq!(
            allocator.largest_free_order(),
            Err(super::buddy::BuddyError::NotInitialized),
        );

        drop(allocator);
    }

    #[test]
    fn rejects_second_initialization() {
        let memory = AlignedMemory::new(TEST_PAGES);
        let regions = test_regions();

        let mut page_map = PageMap::new();
        page_map.build(&regions).unwrap();

        let reservations = ReservationList::new();
        let mut bitmap_storage = [0u8; 1];
        let mut bitmap = Bitmap::new(
            &mut bitmap_storage,
            TEST_PAGES as u64,
        ).unwrap();

        for index in 0..TEST_PAGES {
            bitmap.mark_free(index).unwrap();
        }

        let mut allocator = BuddyAllocator::new(
            &regions, &page_map, &reservations,
            &mut bitmap, memory.hhdm_offset(),
        ).unwrap();

        allocator.initialize().unwrap();

        assert_eq!(
            allocator.initialize(),
            Err(super::buddy::BuddyError::AlreadyInitialized),
        );

        assert_eq!(allocator.free_pages().unwrap(), 8);

        drop(allocator);
    }

    #[test]
    fn preserves_free_pages_after_failed_allocation() {
        let memory = AlignedMemory::new(TEST_PAGES);
        let regions = test_regions();

        let mut page_map = PageMap::new();
        page_map.build(&regions).unwrap();

        let reservations = ReservationList::new();
        let mut bitmap_storage = [0u8; 1];
        let mut bitmap = Bitmap::new(
            &mut bitmap_storage,
            TEST_PAGES as u64,
        ).unwrap();

        for index in 0..TEST_PAGES {
            bitmap.mark_free(index).unwrap();
        }

        let mut allocator = BuddyAllocator::new(
            &regions, &page_map, &reservations,
            &mut bitmap, memory.hhdm_offset(),
        ).unwrap();

        allocator.initialize().unwrap();

        let result = allocator.allocate(4);

        assert_eq!(
            result,
            Err(super::buddy::BuddyError::OutOfMemory),
        );

        assert_eq!(allocator.free_pages().unwrap(), 8);
        assert_eq!(allocator.largest_free_order().unwrap(), Some(3));

        drop(allocator);
    }
        #[test]
    fn exhausts_all_pages_and_recovers_them() {
        let memory = AlignedMemory::new(TEST_PAGES);
        let regions = test_regions();

        let mut page_map = PageMap::new();
        page_map.build(&regions).unwrap();

        let reservations = ReservationList::new();
        let mut bitmap_storage = [0u8; 1];
        let mut bitmap = Bitmap::new(
            &mut bitmap_storage,
            TEST_PAGES as u64,
        ).unwrap();

        for index in 0..TEST_PAGES {
            bitmap.mark_free(index).unwrap();
        }

        let mut allocator = BuddyAllocator::new(
            &regions, &page_map, &reservations,
            &mut bitmap, memory.hhdm_offset(),
        ).unwrap();

        allocator.initialize().unwrap();

        let mut addresses = [0u64; TEST_PAGES];

        for index in 0..TEST_PAGES {
            addresses[index] = allocator.allocate(0).unwrap();
        }

        assert_eq!(allocator.free_pages().unwrap(), 0);
        assert_eq!(
            allocator.allocate(0),
            Err(super::buddy::BuddyError::OutOfMemory),
        );

        for address in addresses {
            allocator.free(address, 0).unwrap();
        }

        assert_eq!(allocator.free_pages().unwrap(), 8);
        assert_eq!(allocator.largest_free_order().unwrap(), Some(3));

        drop(allocator);
    }
        #[test]
    fn handles_mixed_allocation_orders() {
        let memory = AlignedMemory::new(TEST_PAGES);
        let regions = test_regions();

        let mut page_map = PageMap::new();
        page_map.build(&regions).unwrap();

        let reservations = ReservationList::new();
        let mut bitmap_storage = [0u8; 1];
        let mut bitmap = Bitmap::new(
            &mut bitmap_storage,
            TEST_PAGES as u64,
        ).unwrap();

        for index in 0..TEST_PAGES {
            bitmap.mark_free(index).unwrap();
        }

        let mut allocator = BuddyAllocator::new(
            &regions, &page_map, &reservations,
            &mut bitmap, memory.hhdm_offset(),
        ).unwrap();

        allocator.initialize().unwrap();

        let block_order_2 = allocator.allocate(2).unwrap();
        let block_order_1 = allocator.allocate(1).unwrap();
        let block_order_0 = allocator.allocate(0).unwrap();

        assert_eq!(allocator.free_pages().unwrap(), 1);

        allocator.free(block_order_1, 1).unwrap();
        allocator.free(block_order_0, 0).unwrap();

        assert_eq!(allocator.free_pages().unwrap(), 4);

        allocator.free(block_order_2, 2).unwrap();

        assert_eq!(allocator.free_pages().unwrap(), 8);
        assert_eq!(allocator.largest_free_order().unwrap(), Some(3));

        drop(allocator);
    }
    #[test]
    fn tracks_fragmentation_and_coalescing() {
        let memory = AlignedMemory::new(TEST_PAGES);
        let regions = test_regions();

        let mut page_map = PageMap::new();
        page_map.build(&regions).unwrap();

        let reservations = ReservationList::new();
        let mut bitmap_storage = [0u8; 1];
        let mut bitmap = Bitmap::new(
            &mut bitmap_storage,
            TEST_PAGES as u64,
        ).unwrap();

        for index in 0..TEST_PAGES {
            bitmap.mark_free(index).unwrap();
        }

        let mut allocator = BuddyAllocator::new(
            &regions, &page_map, &reservations,
            &mut bitmap, memory.hhdm_offset(),
        ).unwrap();

        allocator.initialize().unwrap();

        let a = allocator.allocate(0).unwrap();
        let b = allocator.allocate(0).unwrap();
        let c = allocator.allocate(0).unwrap();
        let d = allocator.allocate(0).unwrap();

        allocator.free(a, 0).unwrap();
        allocator.free(c, 0).unwrap();

        assert_eq!(allocator.largest_free_order().unwrap(), Some(2));

        allocator.free(b, 0).unwrap();

        assert_eq!(allocator.largest_free_order().unwrap(), Some(2));

        allocator.free(d, 0).unwrap();

        assert_eq!(allocator.free_pages().unwrap(), 8);
        assert_eq!(allocator.largest_free_order().unwrap(), Some(3));

        drop(allocator);
    }
    #[test]
    fn survives_repeated_allocation_cycles() {
        let memory = AlignedMemory::new(TEST_PAGES);
        let regions = test_regions();

        let mut page_map = PageMap::new();
        page_map.build(&regions).unwrap();

        let reservations = ReservationList::new();
        let mut bitmap_storage = [0u8; 1];
        let mut bitmap = Bitmap::new(
            &mut bitmap_storage,
            TEST_PAGES as u64,
        ).unwrap();

        for index in 0..TEST_PAGES {
            bitmap.mark_free(index).unwrap();
        }

        let mut allocator = BuddyAllocator::new(
            &regions, &page_map, &reservations,
            &mut bitmap, memory.hhdm_offset(),
        ).unwrap();

        allocator.initialize().unwrap();

        for _ in 0..100 {
            let a = allocator.allocate(0).unwrap();
            let b = allocator.allocate(1).unwrap();
            let c = allocator.allocate(0).unwrap();

            assert_eq!(allocator.free_pages().unwrap(), 4);

            allocator.free(b, 1).unwrap();
            allocator.free(a, 0).unwrap();
            allocator.free(c, 0).unwrap();

            assert_eq!(allocator.free_pages().unwrap(), 8);
            assert_eq!(allocator.largest_free_order().unwrap(), Some(3));
        }

        drop(allocator);
    }

}

// ==========================================
// ADDITIONAL BUDDY ALLOCATOR TESTS
// ==========================================
//
// These tests supplement the existing buddy_allocator_tests module.
// They intentionally use the production allocator, PageMap, Bitmap,
// RegionList and ReservationList implementations.

#[cfg(test)]
mod buddy_allocator_extended_tests {
    use super::bitmap::Bitmap;
    use super::buddy::{BuddyAllocator, BuddyError};
    use super::page_map::PageMap;
    use super::regions::{MemoryRegion, RegionKind, RegionList};
    use super::reservations::{ReservationList, ReservationReason};

    use std::alloc::{alloc_zeroed, dealloc, Layout};

    const PAGE_SIZE: usize = 4096;
    const PHYSICAL_BASE: u64 = 0x1000;
    const PAGE_COUNT: usize = 8;

    struct AlignedMemory {
        ptr: *mut u8,
        layout: Layout,
    }

    impl AlignedMemory {
        fn new(pages: usize) -> Self {
            let layout = Layout::from_size_align(
                pages * PAGE_SIZE,
                PAGE_SIZE,
            ).unwrap();

            let ptr = unsafe { alloc_zeroed(layout) };
            assert!(!ptr.is_null(), "Test memory allocation failed");

            Self { ptr, layout }
        }

        fn hhdm_offset(&self) -> u64 {
            (self.ptr as u64) - PHYSICAL_BASE
        }
    }

    impl Drop for AlignedMemory {
        fn drop(&mut self) {
            unsafe {
                dealloc(self.ptr, self.layout);
            }
        }
    }

    macro_rules! with_single_pool {
        ($free_mask:expr, $reservations:expr, |$allocator:ident| $body:block) => {{
            let memory = AlignedMemory::new(PAGE_COUNT);

            let mut regions = RegionList::new();
            regions.push(MemoryRegion {
                start: PHYSICAL_BASE,
                end: PHYSICAL_BASE + (PAGE_COUNT as u64 * PAGE_SIZE as u64),
                kind: RegionKind::Usable,
            }).unwrap();

            let mut page_map = PageMap::new();
            page_map.build(&regions).unwrap();

            let reservations = $reservations;

            let mut bitmap_storage = [0u8; 1];
            let mut bitmap = Bitmap::new(
                &mut bitmap_storage,
                PAGE_COUNT as u64,
            ).unwrap();

            let free_mask: u8 = $free_mask;

            for index in 0..PAGE_COUNT {
                if (free_mask & (1u8 << index)) != 0 {
                    bitmap.mark_free(index).unwrap();
                }
            }

            let mut $allocator = BuddyAllocator::new(
                &regions,
                &page_map,
                &reservations,
                &mut bitmap,
                memory.hhdm_offset(),
            ).unwrap();

            $allocator.initialize().unwrap();

            $body
        }};
    }

    #[test]
    fn keeps_multiple_physical_regions_as_separate_pools() {
        // Two four-page regions separated by a four-page physical gap.
        let memory = AlignedMemory::new(12);

        let mut regions = RegionList::new();
        regions.push(MemoryRegion {
            start: 0x1000,
            end: 0x5000,
            kind: RegionKind::Usable,
        }).unwrap();
        regions.push(MemoryRegion {
            start: 0x9000,
            end: 0xD000,
            kind: RegionKind::Usable,
        }).unwrap();
        regions.validate().unwrap();

        let mut page_map = PageMap::new();
        page_map.build(&regions).unwrap();
        assert_eq!(page_map.total_pages(), 8);
        assert_eq!(page_map.physical_to_index(0x1000), Some(0));
        assert_eq!(page_map.physical_to_index(0x9000), Some(4));
        assert_eq!(page_map.physical_to_index(0x5000), None);

        let reservations = ReservationList::new();
        let mut bitmap_storage = [0u8; 1];
        let mut bitmap = Bitmap::new(&mut bitmap_storage, 8).unwrap();

        for index in 0..8 {
            bitmap.mark_free(index).unwrap();
        }

        let mut allocator = BuddyAllocator::new(
            &regions,
            &page_map,
            &reservations,
            &mut bitmap,
            memory.hhdm_offset(),
        ).unwrap();

        allocator.initialize().unwrap();

        assert_eq!(allocator.free_pages().unwrap(), 8);
        assert_eq!(allocator.largest_free_order().unwrap(), Some(2));

        let first = allocator.allocate(2).unwrap();
        let second = allocator.allocate(2).unwrap();

        assert_ne!(first, second);
        assert!(
            (first == 0x1000 && second == 0x9000)
                || (first == 0x9000 && second == 0x1000)
        );

        assert_eq!(allocator.free_pages().unwrap(), 0);
        assert_eq!(allocator.allocate(3), Err(BuddyError::OutOfMemory));

        allocator.free(first, 2).unwrap();
        allocator.free(second, 2).unwrap();

        assert_eq!(allocator.free_pages().unwrap(), 8);
        assert_eq!(allocator.largest_free_order().unwrap(), Some(2));
    }

    #[test]
    fn initializes_fragmented_free_runs_without_crossing_used_pages() {
        // Free runs are pages 0-2 and 5-7; pages 3-4 remain allocated.
        with_single_pool!(0b1110_0111, ReservationList::new(), |allocator| {
            assert_eq!(allocator.free_pages().unwrap(), 6);
            assert_eq!(allocator.largest_free_order().unwrap(), Some(1));

            assert_eq!(allocator.allocate(2), Err(BuddyError::OutOfMemory));

            let block = allocator.allocate(1).unwrap();
            assert!(block == 0x1000 || block == 0x7000);

            assert_eq!(allocator.free_pages().unwrap(), 4);
            allocator.free(block, 1).unwrap();

            assert_eq!(allocator.free_pages().unwrap(), 6);
            assert_eq!(allocator.largest_free_order().unwrap(), Some(1));
        });
    }

    #[test]
    fn handles_pool_with_no_free_pages() {
        with_single_pool!(0, ReservationList::new(), |allocator| {
            assert_eq!(allocator.free_pages().unwrap(), 0);
            assert_eq!(allocator.largest_free_order().unwrap(), None);
            assert_eq!(allocator.allocate(0), Err(BuddyError::OutOfMemory));
        });
    }

    #[test]
    fn rejects_bitmap_that_marks_a_reserved_page_free_during_initialization() {
        let memory = AlignedMemory::new(PAGE_COUNT);

        let mut regions = RegionList::new();
        regions.push(MemoryRegion {
            start: PHYSICAL_BASE,
            end: PHYSICAL_BASE + (PAGE_COUNT as u64 * PAGE_SIZE as u64),
            kind: RegionKind::Usable,
        }).unwrap();

        let mut page_map = PageMap::new();
        page_map.build(&regions).unwrap();

        let mut reservations = ReservationList::new();
        reservations.add(
            PHYSICAL_BASE,
            PAGE_SIZE as u64,
            ReservationReason::Kernel,
        ).unwrap();

        let mut bitmap_storage = [0u8; 1];
        let mut bitmap = Bitmap::new(
            &mut bitmap_storage,
            PAGE_COUNT as u64,
        ).unwrap();

        // Deliberately mark every page free, including the reserved first page.
        for index in 0..PAGE_COUNT {
            bitmap.mark_free(index).unwrap();
        }

        let mut allocator = BuddyAllocator::new(
            &regions,
            &page_map,
            &reservations,
            &mut bitmap,
            memory.hhdm_offset(),
        ).unwrap();

        assert_eq!(
            allocator.initialize(),
            Err(BuddyError::ReservedPageMarkedFree(PHYSICAL_BASE)),
        );
    }

    #[test]
    fn excludes_reserved_page_from_free_runs() {
        let mut reservations = ReservationList::new();
        reservations.add(
            PHYSICAL_BASE + (3 * PAGE_SIZE as u64),
            PAGE_SIZE as u64,
            ReservationReason::Kernel,
        ).unwrap();

        with_single_pool!(0b1111_0111, reservations, |allocator| {
            assert_eq!(allocator.free_pages().unwrap(), 7);

            let mut allocated = [0u64; 7];
            for slot in allocated.iter_mut() {
                *slot = allocator.allocate(0).unwrap();
                assert_ne!(
                    *slot,
                    PHYSICAL_BASE + (3 * PAGE_SIZE as u64),
                );
            }

            assert_eq!(allocator.free_pages().unwrap(), 0);
            assert_eq!(allocator.allocate(0), Err(BuddyError::OutOfMemory));

            for address in allocated {
                allocator.free(address, 0).unwrap();
            }

            assert_eq!(allocator.free_pages().unwrap(), 7);
        });
    }

    #[test]
    fn rejects_free_block_that_would_extend_beyond_pool() {
        // Use a seven-page pool so page 6 is order-1 aligned relative to
        // the pool, but its two-page block would extend past the pool end.
        let memory = AlignedMemory::new(7);

        let mut regions = RegionList::new();
        regions.push(MemoryRegion {
            start: PHYSICAL_BASE,
            end: PHYSICAL_BASE + (7 * PAGE_SIZE as u64),
            kind: RegionKind::Usable,
        }).unwrap();

        let mut page_map = PageMap::new();
        page_map.build(&regions).unwrap();

        let reservations = ReservationList::new();
        let mut bitmap_storage = [0u8; 1];
        let mut bitmap = Bitmap::new(&mut bitmap_storage, 7).unwrap();

        for index in 0..7 {
            bitmap.mark_free(index).unwrap();
        }

        let mut allocator = BuddyAllocator::new(
            &regions,
            &page_map,
            &reservations,
            &mut bitmap,
            memory.hhdm_offset(),
        ).unwrap();
        allocator.initialize().unwrap();

        let page_six = PHYSICAL_BASE + (6 * PAGE_SIZE as u64);
        assert_eq!(
            allocator.free(page_six, 1),
            Err(BuddyError::BlockOutsidePool),
        );
        assert_eq!(allocator.free_pages().unwrap(), 7);
    }

    #[test]
    fn rejects_free_of_a_page_that_is_already_free() {
        with_single_pool!(0b1111_1111, ReservationList::new(), |allocator| {
            assert_eq!(
                allocator.free(PHYSICAL_BASE, 0),
                Err(BuddyError::PageAlreadyFree(PHYSICAL_BASE)),
            );

            assert_eq!(allocator.free_pages().unwrap(), 8);
        });
    }

    #[test]
    fn allocation_and_release_keep_bitmap_and_free_list_counts_consistent() {
        with_single_pool!(0b1111_1111, ReservationList::new(), |allocator| {
            let block = allocator.allocate(2).unwrap();
            assert_eq!(allocator.free_pages().unwrap(), 4);
            assert_eq!(allocator.largest_free_order().unwrap(), Some(2));

            let page_a = allocator.allocate(0).unwrap();
            let page_b = allocator.allocate(0).unwrap();
            assert_ne!(page_a, page_b);
            assert_eq!(allocator.free_pages().unwrap(), 2);

            allocator.free(page_a, 0).unwrap();
            assert_eq!(allocator.free_pages().unwrap(), 3);

            allocator.free(page_b, 0).unwrap();
            assert_eq!(allocator.free_pages().unwrap(), 4);

            allocator.free(block, 2).unwrap();
            assert_eq!(allocator.free_pages().unwrap(), 8);
            assert_eq!(allocator.largest_free_order().unwrap(), Some(3));
        });
    }

    #[test]
    fn constructor_rejects_bitmap_page_count_mismatch() {
        let memory = AlignedMemory::new(PAGE_COUNT);

        let mut regions = RegionList::new();
        regions.push(MemoryRegion {
            start: PHYSICAL_BASE,
            end: PHYSICAL_BASE + (PAGE_COUNT as u64 * PAGE_SIZE as u64),
            kind: RegionKind::Usable,
        }).unwrap();

        let mut page_map = PageMap::new();
        page_map.build(&regions).unwrap();

        let reservations = ReservationList::new();
        let mut bitmap_storage = [0u8; 1];
        let mut bitmap = Bitmap::new(&mut bitmap_storage, 7).unwrap();

        assert!(matches!(
            BuddyAllocator::new(
                &regions,
                &page_map,
                &reservations,
                &mut bitmap,
                memory.hhdm_offset(),
            ),
            Err(BuddyError::InvalidPageCount),
        ));
    }

    #[test]
    fn constructor_rejects_unaligned_hhdm_offset() {
        let memory = AlignedMemory::new(PAGE_COUNT);

        let mut regions = RegionList::new();
        regions.push(MemoryRegion {
            start: PHYSICAL_BASE,
            end: PHYSICAL_BASE + (PAGE_COUNT as u64 * PAGE_SIZE as u64),
            kind: RegionKind::Usable,
        }).unwrap();

        let mut page_map = PageMap::new();
        page_map.build(&regions).unwrap();

        let reservations = ReservationList::new();
        let mut bitmap_storage = [0u8; 1];
        let mut bitmap = Bitmap::new(
            &mut bitmap_storage,
            PAGE_COUNT as u64,
        ).unwrap();

        let invalid_offset = memory.hhdm_offset() + 1;

        assert_eq!(
            BuddyAllocator::new(
                &regions,
                &page_map,
                &reservations,
                &mut bitmap,
                invalid_offset,
            ).err(),
            Some(BuddyError::HhdmTranslationFailed(invalid_offset)),
        );
    }
}


// ==========================================
// MANAGED BUDDY ALLOCATOR INTEGRATION TESTS
// ==========================================

#[cfg(test)]
mod managed_buddy_tests {
    use super::bitmap::Bitmap;
    use super::buddy::BuddyAllocator;
    use super::managed::{
        ManagedAllocationError,
        ManagedBuddy,
    };
    use super::ownership::{
        MemoryOwner,
        MemoryPurpose,
        OwnershipError,
        OwnershipRegistry,
    };
    use super::page_map::PageMap;
    use super::regions::{
        MemoryRegion,
        RegionKind,
        RegionList,
    };
    use super::reservations::ReservationList;

    use std::alloc::{alloc_zeroed, dealloc, Layout};

    const PAGE_SIZE: usize = 4096;
    const PHYSICAL_BASE: u64 = 0x1000;
    const TEST_PAGES: usize = 8;

    struct AlignedMemory {
        ptr: *mut u8,
        layout: Layout,
    }

    impl AlignedMemory {
        fn new(pages: usize) -> Self {
            let layout = Layout::from_size_align(
                pages * PAGE_SIZE,
                PAGE_SIZE,
            ).unwrap();

            let ptr = unsafe { alloc_zeroed(layout) };

            assert!(!ptr.is_null());

            Self { ptr, layout }
        }

        fn hhdm_offset(&self) -> u64 {
            (self.ptr as u64) - PHYSICAL_BASE
        }
    }

    impl Drop for AlignedMemory {
        fn drop(&mut self) {
            unsafe {
                dealloc(self.ptr, self.layout);
            }
        }
    }

    fn test_regions() -> RegionList {
        let mut regions = RegionList::new();

        regions.push(MemoryRegion {
            start: PHYSICAL_BASE,
            end: PHYSICAL_BASE
                + (TEST_PAGES as u64 * PAGE_SIZE as u64),
            kind: RegionKind::Usable,
        }).unwrap();

        regions
    }

    fn create_buddy<'a, 'storage>(
        memory: &'a AlignedMemory,
        regions: &'a RegionList,
        page_map: &'a PageMap,
        reservations: &'a ReservationList,
        bitmap: &'a mut Bitmap<'storage>,
    ) -> BuddyAllocator<'a, 'storage> {
        let mut buddy = BuddyAllocator::new(
            regions,
            page_map,
            reservations,
            bitmap,
            memory.hhdm_offset(),
        ).unwrap();

        buddy.initialize().unwrap();

        buddy
    }

    #[test]
    fn managed_allocation_registers_owner_and_purpose() {
        let memory = AlignedMemory::new(TEST_PAGES);
        let regions = test_regions();

        let mut page_map = PageMap::new();
        page_map.build(&regions).unwrap();

        let reservations = ReservationList::new();

        let mut bitmap_storage = [0u8; 1];
        let mut bitmap = Bitmap::new(
            &mut bitmap_storage,
            TEST_PAGES as u64,
        ).unwrap();

        for index in 0..TEST_PAGES {
            bitmap.mark_free(index).unwrap();
        }

        let mut buddy = create_buddy(
            &memory,
            &regions,
            &page_map,
            &reservations,
            &mut bitmap,
        );

        let mut registry = OwnershipRegistry::<4>::new();

        let initial_free_pages = buddy.free_pages().unwrap();

        let mut managed = ManagedBuddy::new(
            &mut buddy,
            &mut registry,
        );

        let record = managed.allocate(
            0,
            MemoryOwner::Kernel,
            MemoryPurpose::KernelStack,
        ).unwrap();

        assert_eq!(record.id, 1);
        assert_eq!(record.order, 0);
        assert_eq!(record.owner, MemoryOwner::Kernel);
        assert_eq!(record.purpose, MemoryPurpose::KernelStack);

        assert_eq!(managed.allocation_count(), 1);
        assert_eq!(managed.available_records(), 3);
        assert_eq!(managed.free_pages().unwrap(), initial_free_pages - 1);
    }

    #[test]
    fn managed_release_restores_physical_pages_and_registry() {
        let memory = AlignedMemory::new(TEST_PAGES);
        let regions = test_regions();

        let mut page_map = PageMap::new();
        page_map.build(&regions).unwrap();

        let reservations = ReservationList::new();

        let mut bitmap_storage = [0u8; 1];
        let mut bitmap = Bitmap::new(
            &mut bitmap_storage,
            TEST_PAGES as u64,
        ).unwrap();

        for index in 0..TEST_PAGES {
            bitmap.mark_free(index).unwrap();
        }

        let mut buddy = create_buddy(
            &memory,
            &regions,
            &page_map,
            &reservations,
            &mut bitmap,
        );

        let mut registry = OwnershipRegistry::<4>::new();
        let initial_free_pages = buddy.free_pages().unwrap();

        let mut managed = ManagedBuddy::new(
            &mut buddy,
            &mut registry,
        );

        let record = managed.allocate(
            1,
            MemoryOwner::Process(42),
            MemoryPurpose::UserMemory,
        ).unwrap();

        assert_eq!(managed.free_pages().unwrap(), initial_free_pages - 2);
        assert_eq!(managed.allocation_count(), 1);

        let released = managed.release(
            record.id,
            record.physical_address,
            MemoryOwner::Process(42),
        ).unwrap();

        assert_eq!(released, record);
        assert_eq!(managed.allocation_count(), 0);
        assert_eq!(managed.available_records(), 4);
        assert_eq!(managed.free_pages().unwrap(), initial_free_pages);
    }

    #[test]
    fn managed_release_rejects_wrong_owner_without_freeing_memory() {
        let memory = AlignedMemory::new(TEST_PAGES);
        let regions = test_regions();

        let mut page_map = PageMap::new();
        page_map.build(&regions).unwrap();

        let reservations = ReservationList::new();

        let mut bitmap_storage = [0u8; 1];
        let mut bitmap = Bitmap::new(
            &mut bitmap_storage,
            TEST_PAGES as u64,
        ).unwrap();

        for index in 0..TEST_PAGES {
            bitmap.mark_free(index).unwrap();
        }

        let mut buddy = create_buddy(
            &memory,
            &regions,
            &page_map,
            &reservations,
            &mut bitmap,
        );

        let mut registry = OwnershipRegistry::<4>::new();
        let initial_free_pages = buddy.free_pages().unwrap();

        let mut managed = ManagedBuddy::new(
            &mut buddy,
            &mut registry,
        );

        let record = managed.allocate(
            0,
            MemoryOwner::Kernel,
            MemoryPurpose::Heap,
        ).unwrap();

        let result = managed.release(
            record.id,
            record.physical_address,
            MemoryOwner::Driver(7),
        );

        assert_eq!(
            result,
            Err(ManagedAllocationError::Ownership(
                OwnershipError::OwnerMismatch
            ))
        );

        assert_eq!(managed.allocation_count(), 1);
        assert_eq!(managed.free_pages().unwrap(), initial_free_pages - 1);

        // The legitimate owner can still release the allocation.
        managed.release(
            record.id,
            record.physical_address,
            MemoryOwner::Kernel,
        ).unwrap();

        assert_eq!(managed.allocation_count(), 0);
        assert_eq!(managed.free_pages().unwrap(), initial_free_pages);
    }

    #[test]
    fn registry_capacity_exhaustion_does_not_leak_physical_pages() {
        let memory = AlignedMemory::new(TEST_PAGES);
        let regions = test_regions();

        let mut page_map = PageMap::new();
        page_map.build(&regions).unwrap();

        let reservations = ReservationList::new();

        let mut bitmap_storage = [0u8; 1];
        let mut bitmap = Bitmap::new(
            &mut bitmap_storage,
            TEST_PAGES as u64,
        ).unwrap();

        for index in 0..TEST_PAGES {
            bitmap.mark_free(index).unwrap();
        }

        let mut buddy = create_buddy(
            &memory,
            &regions,
            &page_map,
            &reservations,
            &mut bitmap,
        );

        let mut registry = OwnershipRegistry::<1>::new();
        let initial_free_pages = buddy.free_pages().unwrap();

        let mut managed = ManagedBuddy::new(
            &mut buddy,
            &mut registry,
        );

        let first = managed.allocate(
            0,
            MemoryOwner::Kernel,
            MemoryPurpose::Heap,
        ).unwrap();

        assert_eq!(managed.allocation_count(), 1);

        let second = managed.allocate(
            0,
            MemoryOwner::Driver(1),
            MemoryPurpose::DriverMemory,
        );

        assert_eq!(
            second,
            Err(ManagedAllocationError::Ownership(
                OwnershipError::CapacityExhausted
            ))
        );

        // The failed request must not consume another physical page.
        assert_eq!(managed.free_pages().unwrap(), initial_free_pages - 1);
        assert_eq!(managed.allocation_count(), 1);

        managed.release(
            first.id,
            first.physical_address,
            MemoryOwner::Kernel,
        ).unwrap();

        assert_eq!(managed.free_pages().unwrap(), initial_free_pages);
        assert_eq!(managed.allocation_count(), 0);
    }

    #[test]
    fn repeated_managed_allocations_and_releases_remain_consistent() {
        let memory = AlignedMemory::new(TEST_PAGES);
        let regions = test_regions();

        let mut page_map = PageMap::new();
        page_map.build(&regions).unwrap();

        let reservations = ReservationList::new();

        let mut bitmap_storage = [0u8; 1];
        let mut bitmap = Bitmap::new(
            &mut bitmap_storage,
            TEST_PAGES as u64,
        ).unwrap();

        for index in 0..TEST_PAGES {
            bitmap.mark_free(index).unwrap();
        }

        let mut buddy = create_buddy(
            &memory,
            &regions,
            &page_map,
            &reservations,
            &mut bitmap,
        );

        let mut registry = OwnershipRegistry::<4>::new();
        let initial_free_pages = buddy.free_pages().unwrap();

        let mut managed = ManagedBuddy::new(
            &mut buddy,
            &mut registry,
        );

        for cycle in 0..20 {
            let owner = MemoryOwner::Process(cycle);

            let record = managed.allocate(
                0,
                owner,
                MemoryPurpose::UserMemory,
            ).unwrap();

            assert_eq!(managed.allocation_count(), 1);
            assert_eq!(managed.free_pages().unwrap(), initial_free_pages - 1);

            managed.release(
                record.id,
                record.physical_address,
                owner,
            ).unwrap();

            assert_eq!(managed.allocation_count(), 0);
            assert_eq!(managed.free_pages().unwrap(), initial_free_pages);
        }
    }
}


// ==========================================
// BUDDY ALLOCATOR STRESS TESTS — STAGE 7.5
// ==========================================

#[cfg(test)]
mod buddy_allocator_stress_tests {
    use super::bitmap::Bitmap;
    use super::buddy::BuddyAllocator;
    use super::page_map::PageMap;
    use super::regions::{
        MemoryRegion,
        RegionKind,
        RegionList,
    };
    use super::reservations::ReservationList;

    use std::alloc::{alloc_zeroed, dealloc, Layout};

    const PAGE_SIZE: usize = 4096;
    const PHYSICAL_BASE: u64 = 0x1000;
    const PAGE_COUNT: usize = 256;
    const OPERATIONS: usize = 5000;

    struct AlignedMemory {
        ptr: *mut u8,
        layout: Layout,
    }

    impl AlignedMemory {
        fn new(pages: usize) -> Self {
            let layout = Layout::from_size_align(
                pages * PAGE_SIZE,
                PAGE_SIZE,
            )
            .unwrap();

            let ptr = unsafe { alloc_zeroed(layout) };

            assert!(
                !ptr.is_null(),
                "Stress-test memory allocation failed"
            );

            Self { ptr, layout }
        }

        fn hhdm_offset(&self) -> u64 {
            (self.ptr as u64) - PHYSICAL_BASE
        }
    }

    impl Drop for AlignedMemory {
        fn drop(&mut self) {
            unsafe {
                dealloc(self.ptr, self.layout);
            }
        }
    }

    struct LiveAllocation {
        address: u64,
        order: usize,
    }

    fn next_random(state: &mut u64) -> u64 {
        // Deterministic xorshift64 generator.
        *state ^= *state << 13;
        *state ^= *state >> 7;
        *state ^= *state << 17;
        *state
    }

    fn assert_no_live_overlaps(
        allocations: &[LiveAllocation],
    ) {
        for i in 0..allocations.len() {
            let a_start = allocations[i].address;
            let a_size =
                (1u64 << allocations[i].order)
                * PAGE_SIZE as u64;
            let a_end = a_start + a_size;

            for j in (i + 1)..allocations.len() {
                let b_start = allocations[j].address;
                let b_size =
                    (1u64 << allocations[j].order)
                    * PAGE_SIZE as u64;
                let b_end = b_start + b_size;

                assert!(
                    a_end <= b_start || b_end <= a_start,
                    "Overlapping allocations: {:#x} and {:#x}",
                    a_start,
                    b_start
                );
            }
        }
    }

    #[test]
    fn deterministic_mixed_order_stress_test() {
        // 1. Allocate page-aligned backing memory.
        let memory = AlignedMemory::new(PAGE_COUNT);

        // 2. Create one usable physical memory region.
        let mut regions = RegionList::new();

        regions.push(MemoryRegion {
            start: PHYSICAL_BASE,
            end: PHYSICAL_BASE
                + (PAGE_COUNT as u64 * PAGE_SIZE as u64),
            kind: RegionKind::Usable,
        }).unwrap();

        // 3. Build the production PageMap.
        let mut page_map = PageMap::new();
        page_map.build(&regions).unwrap();

        assert_eq!(
            page_map.total_pages(),
            PAGE_COUNT as u64
        );

        // 4. Create an empty reservation list.
        let reservations = ReservationList::new();

        // 5. Initialise the production Bitmap.
        let mut bitmap_storage = [0u8; PAGE_COUNT / 8];

        let mut bitmap = Bitmap::new(
            &mut bitmap_storage,
            PAGE_COUNT as u64,
        ).unwrap();

        for index in 0..PAGE_COUNT {
            bitmap.mark_free(index).unwrap();
        }

        // 6. Initialise the production BuddyAllocator.
        let mut allocator = BuddyAllocator::new(
            &regions,
            &page_map,
            &reservations,
            &mut bitmap,
            memory.hhdm_offset(),
        ).unwrap();

        allocator.initialize().unwrap();

        let baseline_free_pages =
            allocator.free_pages().unwrap();

        assert_eq!(
            baseline_free_pages,
            PAGE_COUNT as u64
        );

        // 7. Prepare deterministic stress-test state.
        let mut live: Vec<LiveAllocation> = Vec::new();

        let mut random_state =
            0x4E41_4D41_2026_0001u64;

        let mut allocated_pages = 0u64;

        // 8. Perform 5,000 mixed allocation/release operations.
        for operation in 0..OPERATIONS {
            let random = next_random(&mut random_state);

            let should_allocate =
                live.is_empty() || random % 100 < 65;

            if should_allocate {
                // Test allocation orders 0 through 4.
                let order = ((random >> 8) % 5) as usize;
                let pages = 1u64 << order;

                if let Ok(address) = allocator.allocate(order) {
                    live.push(LiveAllocation {
                        address,
                        order,
                    });

                    allocated_pages += pages;
                }
            } else {
                // Release a randomly selected live allocation.
                let index =
                    (random as usize) % live.len();

                let allocation = live.swap_remove(index);

                allocator.free(
                    allocation.address,
                    allocation.order,
                ).unwrap();

                allocated_pages -=
                    1u64 << allocation.order;
            }

            // 9. Check that live allocations never overlap.
            assert_no_live_overlaps(&live);

            // 10. Check physical page accounting.
            let expected_free =
                baseline_free_pages - allocated_pages;

            assert_eq!(
                allocator.free_pages().unwrap(),
                expected_free,
                "Free-page mismatch at operation {}",
                operation
            );

            // 11. Check allocator diagnostic statistics.
            let stats = allocator.stats().unwrap();

            assert_eq!(
                stats.free_pages,
                expected_free,
                "Statistics mismatch at operation {}",
                operation
            );

            // 12. Independently calculate free pages
            // from the per-order histogram.
            let histogram_pages: u64 = stats
                .free_blocks_by_order
                .iter()
                .enumerate()
                .map(|(order, count)| {
                    count * (1u64 << order)
                })
                .sum();

            assert_eq!(
                histogram_pages,
                expected_free,
                "Histogram mismatch at operation {}",
                operation
            );
        }

        // 13. Release every remaining live allocation.
        for allocation in live.drain(..) {
            allocator.free(
                allocation.address,
                allocation.order,
            ).unwrap();
        }

        // 14. Verify complete memory recovery.
        assert_eq!(
            allocator.free_pages().unwrap(),
            baseline_free_pages
        );

        let final_stats = allocator.stats().unwrap();

        assert_eq!(
            final_stats.free_pages,
            baseline_free_pages
        );

        // 15. Verify the allocator has fully coalesced.
        assert_eq!(
            final_stats.free_blocks,
            1
        );

        assert_eq!(
            final_stats.largest_free_order,
            Some(8)
        );

        assert_eq!(
            final_stats.free_blocks_by_order[8],
            1
        );

        for order in 0..8 {
            assert_eq!(
                final_stats.free_blocks_by_order[order],
                0,
                "Unexpected remaining block at order {}",
                order
            );
        }
    }
}



#[cfg(test)]
mod buddy_allocator_stage_76_tests {
    use super::bitmap::Bitmap;
    use super::buddy::BuddyAllocator;
    use super::page_map::PageMap;
    use super::regions::{
        MemoryRegion,
        RegionKind,
        RegionList,
    };
    use super::reservations::ReservationList;

    use std::alloc::{alloc_zeroed, dealloc, Layout};

    const PAGE_SIZE: usize = 4096;
    const PHYSICAL_BASE: u64 = 0x1000;

    struct AlignedMemory {
        ptr: *mut u8,
        layout: Layout,
    }

    impl AlignedMemory {
        fn new(pages: usize) -> Self {
            let layout = Layout::from_size_align(
                pages * PAGE_SIZE,
                PAGE_SIZE,
            ).unwrap();

            let ptr = unsafe { alloc_zeroed(layout) };

            assert!(!ptr.is_null());

            Self { ptr, layout }
        }

        fn hhdm_offset(&self) -> u64 {
            (self.ptr as u64) - PHYSICAL_BASE
        }
    }

    impl Drop for AlignedMemory {
        fn drop(&mut self) {
            unsafe {
                dealloc(self.ptr, self.layout);
            }
        }
    }

    struct LiveAllocation {
        address: u64,
        order: usize,
    }

    fn next_random(state: &mut u64) -> u64 {
        *state ^= *state << 13;
        *state ^= *state >> 7;
        *state ^= *state << 17;
        *state
    }

    fn assert_no_overlaps(allocations: &[LiveAllocation]) {
        for i in 0..allocations.len() {
            let a_start = allocations[i].address;
            let a_size =
                (1u64 << allocations[i].order) * PAGE_SIZE as u64;
            let a_end = a_start + a_size;

            for j in (i + 1)..allocations.len() {
                let b_start = allocations[j].address;
                let b_size =
                    (1u64 << allocations[j].order) * PAGE_SIZE as u64;
                let b_end = b_start + b_size;

                assert!(
                    a_end <= b_start || b_end <= a_start,
                    "Overlapping allocations: {:#x} and {:#x}",
                    a_start,
                    b_start
                );
            }
        }
    }

    macro_rules! setup_allocator {
        ($pages:expr, $allocator:ident) => {
            let page_count: usize = $pages;

            let memory = AlignedMemory::new(page_count);

            let mut regions = RegionList::new();

            regions.push(MemoryRegion {
                start: PHYSICAL_BASE,
                end: PHYSICAL_BASE
                    + page_count as u64 * PAGE_SIZE as u64,
                kind: RegionKind::Usable,
            }).unwrap();

            let mut page_map = PageMap::new();
            page_map.build(&regions).unwrap();

            assert_eq!(
                page_map.total_pages(),
                page_count as u64
            );

            let reservations = ReservationList::new();

            let mut bitmap_storage =
                vec![0u8; (page_count + 7) / 8];

            let mut bitmap = Bitmap::new(
                &mut bitmap_storage,
                page_count as u64,
            ).unwrap();

            for index in 0..page_count {
                bitmap.mark_free(index).unwrap();
            }

            let mut $allocator = BuddyAllocator::new(
                &regions,
                &page_map,
                &reservations,
                &mut bitmap,
                memory.hhdm_offset(),
            ).unwrap();

            $allocator.initialize().unwrap();
        };
    }

    fn verify_statistics(
        allocator: &BuddyAllocator<'_, '_>,
        expected_free_pages: u64,
        operation: usize,
    ) {
        let stats = allocator.stats().unwrap();

        assert_eq!(
            allocator.free_pages().unwrap(),
            expected_free_pages,
            "Free-page mismatch at operation {}",
            operation
        );

        assert_eq!(
            stats.free_pages,
            expected_free_pages,
            "Statistics mismatch at operation {}",
            operation
        );

        let histogram_pages: u64 = stats
            .free_blocks_by_order
            .iter()
            .enumerate()
            .map(|(order, count)| {
                count * (1u64 << order)
            })
            .sum();

        assert_eq!(
            histogram_pages,
            expected_free_pages,
            "Histogram mismatch at operation {}",
            operation
        );
    }

    // --------------------------------------------------
    // TEST 1: LARGE MEMORY POOL INITIALIZATION
    // --------------------------------------------------

    #[test]
    fn large_pool_initializes_with_correct_statistics() {
        setup_allocator!(4096, allocator);

        let stats = allocator.stats().unwrap();

        assert_eq!(stats.free_pages, 4096);
        assert_eq!(stats.free_blocks, 1);
        assert_eq!(stats.largest_free_order, Some(12));
        assert_eq!(stats.free_blocks_by_order[12], 1);

        for order in 0..12 {
            assert_eq!(
                stats.free_blocks_by_order[order],
                0
            );
        }
    }

    // --------------------------------------------------
    // TEST 2: LARGEST BLOCK ALLOCATION AND RECOVERY
    // --------------------------------------------------

    #[test]
    fn allocates_and_recovers_largest_order_twelve_block() {
        setup_allocator!(4096, allocator);

        let address = allocator.allocate(12).unwrap();

        assert_eq!(
            allocator.free_pages().unwrap(),
            0
        );

        assert_eq!(
            allocator.allocate(0),
            Err(super::buddy::BuddyError::OutOfMemory)
        );

        allocator.free(address, 12).unwrap();

        let stats = allocator.stats().unwrap();

        assert_eq!(stats.free_pages, 4096);
        assert_eq!(stats.free_blocks, 1);
        assert_eq!(stats.largest_free_order, Some(12));
        assert_eq!(stats.free_blocks_by_order[12], 1);
    }

    // --------------------------------------------------
    // TEST 3: ALL ALLOCATION ORDERS
    // --------------------------------------------------

    #[test]
    fn tests_all_orders_from_zero_through_twelve() {
        setup_allocator!(4096, allocator);

        for order in 0..=12 {
            let address = allocator.allocate(order).unwrap();
            let expected_remaining = 4096 - (1u64 << order);

            assert_eq!(
                allocator.free_pages().unwrap(),
                expected_remaining,
                "Incorrect free-page count for order {}",
                order
            );

            allocator.free(address, order).unwrap();

            assert_eq!(
                allocator.free_pages().unwrap(),
                4096,
                "Failed to recover pages after order {}",
                order
            );

            assert_eq!(
                allocator.largest_free_order().unwrap(),
                Some(12),
                "Failed to coalesce after order {}",
                order
            );
        }

        let stats = allocator.stats().unwrap();

        assert_eq!(stats.free_pages, 4096);
        assert_eq!(stats.free_blocks, 1);
        assert_eq!(stats.largest_free_order, Some(12));
        assert_eq!(stats.free_blocks_by_order[12], 1);
    }

    // --------------------------------------------------
    // TEST 4: MIXED ORDERS WITH EXACT POOL EXHAUSTION
    // --------------------------------------------------

    #[test]
    fn mixed_orders_exhaust_and_recover_large_pool() {
        setup_allocator!(4096, allocator);

        let mut allocations = Vec::new();

        // Allocate 2048 + 1024 + ... + 1 = 4095 pages.
        for order in (0..12).rev() {
            let address = allocator.allocate(order).unwrap();

            allocations.push(LiveAllocation {
                address,
                order,
            });
        }

        // Allocate the final remaining page.
        let final_page = allocator.allocate(0).unwrap();

        allocations.push(LiveAllocation {
            address: final_page,
            order: 0,
        });

        assert_no_overlaps(&allocations);

        assert_eq!(
            allocator.free_pages().unwrap(),
            0
        );

        assert_eq!(
            allocator.allocate(0),
            Err(super::buddy::BuddyError::OutOfMemory)
        );

        // Release every allocation.
        for allocation in allocations.drain(..).rev() {
            allocator.free(
                allocation.address,
                allocation.order,
            ).unwrap();
        }

        let stats = allocator.stats().unwrap();

        assert_eq!(stats.free_pages, 4096);
        assert_eq!(stats.free_blocks, 1);
        assert_eq!(stats.largest_free_order, Some(12));
        assert_eq!(stats.free_blocks_by_order[12], 1);
    }

    // --------------------------------------------------
    // TEST 5: REPEATED FULL EXHAUSTION AND RECOVERY
    // --------------------------------------------------

    #[test]
    fn survives_repeated_large_pool_exhaustion_cycles() {
        setup_allocator!(4096, allocator);

        for cycle in 0..10 {
            let mut allocations = Vec::new();

            loop {
                match allocator.allocate(0) {
                    Ok(address) => allocations.push(address),
                    Err(super::buddy::BuddyError::OutOfMemory) => break,
                    Err(error) => panic!(
                        "Unexpected allocation error in cycle {}: {:?}",
                        cycle,
                        error
                    ),
                }
            }

            assert_eq!(allocations.len(), 4096);
            assert_eq!(allocator.free_pages().unwrap(), 0);

            for address in allocations.into_iter().rev() {
                allocator.free(address, 0).unwrap();
            }

            verify_statistics(
                &allocator,
                4096,
                cycle,
            );

            let stats = allocator.stats().unwrap();

            assert_eq!(stats.free_blocks, 1);
            assert_eq!(stats.largest_free_order, Some(12));
        }
    }

    // --------------------------------------------------
    // TEST 6: MULTIPLE DETERMINISTIC RANDOM PATTERNS
    // --------------------------------------------------

    #[test]
    fn multiple_seed_stress_testing() {
        const SEEDS: [u64; 4] = [
            0x4E41_4D41_0000_0001,
            0x4E41_4D41_0000_0002,
            0x4E41_4D41_0000_0003,
            0x4E41_4D41_0000_0004,
        ];

        for seed in SEEDS {
            setup_allocator!(4096, allocator);

            let baseline_free = allocator.free_pages().unwrap();

            let mut live: Vec<LiveAllocation> = Vec::new();

            let mut random_state = seed;
            let mut allocated_pages = 0u64;

            for operation in 0..3000 {
                let random = next_random(&mut random_state);

                let should_allocate =
                    live.is_empty() || random % 100 < 60;

                if should_allocate {
                    let order = ((random >> 8) % 7) as usize;
                    let pages = 1u64 << order;

                    if let Ok(address) = allocator.allocate(order) {
                        live.push(LiveAllocation {
                            address,
                            order,
                        });

                        allocated_pages += pages;
                    }
                } else {
                    let index =
                        (random as usize) % live.len();

                    let allocation = live.swap_remove(index);

                    allocator.free(
                        allocation.address,
                        allocation.order,
                    ).unwrap();

                    allocated_pages -=
                        1u64 << allocation.order;
                }

                assert_no_overlaps(&live);

                verify_statistics(
                    &allocator,
                    baseline_free - allocated_pages,
                    operation,
                );
            }

            for allocation in live.drain(..) {
                allocator.free(
                    allocation.address,
                    allocation.order,
                ).unwrap();
            }

            verify_statistics(
                &allocator,
                baseline_free,
                3000,
            );

            let stats = allocator.stats().unwrap();

            assert_eq!(stats.free_blocks, 1);
            assert_eq!(stats.largest_free_order, Some(12));
            assert_eq!(stats.free_blocks_by_order[12], 1);
        }
    }

    // --------------------------------------------------
    // TEST 7: FRAGMENTATION AND RECOVERY
    // --------------------------------------------------

    #[test]
    fn fragmented_allocations_recover_into_one_large_block() {
        setup_allocator!(4096, allocator);

        let mut allocations = Vec::new();

        // Allocate every page individually.
        for _ in 0..4096 {
            allocations.push(allocator.allocate(0).unwrap());
        }

        assert_eq!(allocator.free_pages().unwrap(), 0);

        // Release alternating pages first.
        for index in (0..allocations.len()).step_by(2) {
            allocator.free(
                allocations[index],
                0,
            ).unwrap();
        }

        let half_free = allocator.free_pages().unwrap();

        assert_eq!(half_free, 2048);

        // Release the remaining pages.
        for index in (1..allocations.len()).step_by(2) {
            allocator.free(
                allocations[index],
                0,
            ).unwrap();
        }

        let stats = allocator.stats().unwrap();

        assert_eq!(stats.free_pages, 4096);
        assert_eq!(stats.free_blocks, 1);
        assert_eq!(stats.largest_free_order, Some(12));
        assert_eq!(stats.free_blocks_by_order[12], 1);
    }

    // --------------------------------------------------
    // TEST 8: RANDOM RELEASE ORDER AND COALESCING
    // --------------------------------------------------

    #[test]
    fn random_release_order_still_coalesces_completely() {
        setup_allocator!(4096, allocator);

        let mut allocations = Vec::new();

        for _ in 0..4096 {
            allocations.push(allocator.allocate(0).unwrap());
        }

        let mut random_state = 0x5245_4C45_4153_4501u64;

        while !allocations.is_empty() {
            let random = next_random(&mut random_state);

            let index = (random as usize) % allocations.len();

            let address = allocations.swap_remove(index);

            allocator.free(address, 0).unwrap();
        }

        let stats = allocator.stats().unwrap();

        assert_eq!(stats.free_pages, 4096);
        assert_eq!(stats.free_blocks, 1);
        assert_eq!(stats.largest_free_order, Some(12));
        assert_eq!(stats.free_blocks_by_order[12], 1);
    }
}



// ==========================================
// BUDDY ALLOCATOR INVARIANT / CORRUPTION TESTS — STAGE 7.7
// ==========================================

#[cfg(test)]
mod buddy_allocator_stage_77_tests {
    use super::bitmap::Bitmap;
    use super::buddy::{BuddyAllocator, BuddyError};
    use super::page_map::PageMap;
    use super::regions::{MemoryRegion, RegionKind, RegionList};
    use super::reservations::ReservationList;

    use std::alloc::{alloc_zeroed, dealloc, Layout};
    use std::ptr;

    const PAGE_SIZE: usize = 4096;
    const PAGE_COUNT: usize = 8;
    const PHYSICAL_BASE: u64 = 0x1000;

    struct AlignedMemory {
        ptr: *mut u8,
        layout: Layout,
    }

    impl AlignedMemory {
        fn new(pages: usize) -> Self {
            let layout = Layout::from_size_align(
                pages * PAGE_SIZE,
                PAGE_SIZE,
            ).unwrap();

            let ptr = unsafe { alloc_zeroed(layout) };
            assert!(!ptr.is_null(), "Stage 7.7 backing memory allocation failed");

            Self { ptr, layout }
        }

        fn hhdm_offset(&self) -> u64 {
            (self.ptr as u64) - PHYSICAL_BASE
        }

        // Free-list nodes contain two u64 physical addresses: next, previous.
        // The test writes only into simulated RAM owned by this test fixture.
        unsafe fn write_node(
            &self,
            physical_address: u64,
            next: u64,
            previous: u64,
        ) {
            let offset = usize::try_from(
                physical_address - PHYSICAL_BASE
            ).unwrap();
            unsafe {
                let node = self.ptr.add(offset).cast::<u64>();
                ptr::write(node, next);
                ptr::write(node.add(1), previous);
            }
        }
    }

    impl Drop for AlignedMemory {
        fn drop(&mut self) {
            unsafe {
                dealloc(self.ptr, self.layout);
            }
        }
    }

    macro_rules! setup_allocator {
        ($allocator:ident, $memory:ident) => {
            let $memory = AlignedMemory::new(PAGE_COUNT);

            let mut regions = RegionList::new();
            regions.push(MemoryRegion {
                start: PHYSICAL_BASE,
                end: PHYSICAL_BASE + (PAGE_COUNT as u64 * PAGE_SIZE as u64),
                kind: RegionKind::Usable,
            }).unwrap();

            let mut page_map = PageMap::new();
            page_map.build(&regions).unwrap();

            let reservations = ReservationList::new();
            let mut bitmap_storage = [0u8; 1];
            let mut bitmap = Bitmap::new(
                &mut bitmap_storage,
                PAGE_COUNT as u64,
            ).unwrap();

            for index in 0..PAGE_COUNT {
                bitmap.mark_free(index).unwrap();
            }

            let mut $allocator = BuddyAllocator::new(
                &regions,
                &page_map,
                &reservations,
                &mut bitmap,
                $memory.hhdm_offset(),
            ).unwrap();

            $allocator.initialize().unwrap();
        };
    }

    #[test]
    fn detects_unaligned_next_pointer_without_dereferencing_it() {
        setup_allocator!(allocator, memory);

        let invalid_next = PHYSICAL_BASE + 1;
        unsafe {
            memory.write_node(PHYSICAL_BASE, invalid_next, 0);
        }

        assert_eq!(
            allocator.free_pages(),
            Err(BuddyError::CorruptFreeList(invalid_next)),
        );

        // Restore the original node and prove validation failure did not poison
        // or otherwise mutate the allocator.
        unsafe {
            memory.write_node(PHYSICAL_BASE, 0, 0);
        }
        assert_eq!(allocator.free_pages().unwrap(), PAGE_COUNT as u64);

        let block = allocator.allocate(0).unwrap();
        allocator.free(block, 0).unwrap();
        assert_eq!(allocator.free_pages().unwrap(), PAGE_COUNT as u64);
    }

    #[test]
    fn detects_next_pointer_beyond_the_pool() {
        setup_allocator!(allocator, memory);

        let outside = PHYSICAL_BASE
            + (PAGE_COUNT as u64 * PAGE_SIZE as u64);
        unsafe {
            memory.write_node(PHYSICAL_BASE, outside, 0);
        }

        assert_eq!(
            allocator.free_pages(),
            Err(BuddyError::CorruptFreeList(outside)),
        );
    }

    #[test]
    fn detects_broken_previous_link_between_free_list_nodes() {
        setup_allocator!(allocator, memory);

        // Allocate all eight pages individually, then free two non-buddy pages
        // so the order-0 list contains two linked nodes.
        let mut allocated = [0u64; PAGE_COUNT];
        for slot in allocated.iter_mut() {
            *slot = allocator.allocate(0).unwrap();
        }

        allocator.free(allocated[0], 0).unwrap();
        allocator.free(allocated[2], 0).unwrap();

        // The second node should point back to the first. Break that backlink.
        unsafe {
            memory.write_node(allocated[0], 0, 0);
        }

        assert_eq!(
            allocator.free_pages(),
            Err(BuddyError::CorruptFreeList(allocated[0])),
        );
    }

    #[test]
    fn detects_self_referential_free_list_link() {
        setup_allocator!(allocator, memory);

        // A self-link must be rejected rather than traversed indefinitely.
        unsafe {
            memory.write_node(PHYSICAL_BASE, PHYSICAL_BASE, 0);
        }

        assert_eq!(
            allocator.free_pages(),
            Err(BuddyError::CorruptFreeList(PHYSICAL_BASE)),
        );
    }

    #[test]
    fn detects_overlapping_free_blocks_across_different_orders() {
        setup_allocator!(allocator, memory);

        // Splitting the original order-3 block for one page leaves:
        // order 0: page 1; order 1: pages 2-3; order 2: pages 4-7.
        let allocated = allocator.allocate(0).unwrap();
        assert_eq!(allocated, PHYSICAL_BASE);

        let order_zero_head = PHYSICAL_BASE + PAGE_SIZE as u64;
        let order_one_head = PHYSICAL_BASE + (2 * PAGE_SIZE) as u64;
        let overlapping_order_zero = PHYSICAL_BASE + (3 * PAGE_SIZE) as u64;

        // Add page 3 as an order-0 list entry while it remains part of the
        // order-1 block beginning at page 2. Each list remains traversable;
        // the cross-order overlap validator must detect the contradiction.
        unsafe {
            memory.write_node(order_zero_head, overlapping_order_zero, 0);
            memory.write_node(overlapping_order_zero, 0, order_zero_head);
        }

        assert_ne!(order_one_head, overlapping_order_zero);
        assert_eq!(
            allocator.free_pages(),
            Err(BuddyError::CorruptFreeList(order_one_head)),
        );
    }

    #[test]
    fn free_rejects_corrupt_buddy_links_before_mutating_allocation() {
        setup_allocator!(allocator, memory);

        let allocated = allocator.allocate(0).unwrap();
        let free_buddy = allocated + PAGE_SIZE as u64;
        let invalid_previous = PHYSICAL_BASE + (7 * PAGE_SIZE) as u64;

        // The order-0 buddy is the free-list head. Give it an invalid backlink.
        unsafe {
            memory.write_node(free_buddy, 0, invalid_previous);
        }

        assert_eq!(
            allocator.free(allocated, 0),
            Err(BuddyError::CorruptFreeList(invalid_previous)),
        );

        // Restore the valid buddy node. The original allocation must still be
        // releasable, proving the rejected free did not partially commit.
        unsafe {
            memory.write_node(free_buddy, 0, 0);
        }

        allocator.free(allocated, 0).unwrap();
        let stats = allocator.stats().unwrap();
        assert_eq!(stats.free_pages, PAGE_COUNT as u64);
        assert_eq!(stats.free_blocks, 1);
        assert_eq!(stats.largest_free_order, Some(3));
        assert_eq!(stats.free_blocks_by_order[3], 1);
    }

    #[test]
    fn allocate_rejects_corrupt_head_before_removing_the_block() {
        setup_allocator!(allocator, memory);

        let invalid_previous = PHYSICAL_BASE + PAGE_SIZE as u64;
        unsafe {
            memory.write_node(PHYSICAL_BASE, 0, invalid_previous);
        }

        assert_eq!(
            allocator.allocate(0),
            Err(BuddyError::CorruptFreeList(invalid_previous)),
        );

        // Repair the node. The original eight-page block must still be intact.
        unsafe {
            memory.write_node(PHYSICAL_BASE, 0, 0);
        }

        assert_eq!(allocator.free_pages().unwrap(), PAGE_COUNT as u64);
        let block = allocator.allocate(0).unwrap();
        allocator.free(block, 0).unwrap();
        assert_eq!(allocator.free_pages().unwrap(), PAGE_COUNT as u64);
    }

    #[test]
    fn detects_head_node_with_nonzero_previous_pointer() {
        setup_allocator!(allocator, memory);

        let invalid_previous = PHYSICAL_BASE + PAGE_SIZE as u64;
        unsafe {
            memory.write_node(PHYSICAL_BASE, 0, invalid_previous);
        }

        assert_eq!(
            allocator.free_pages(),
            Err(BuddyError::CorruptFreeList(PHYSICAL_BASE)),
        );
    }
}


// ==========================================
// NAMA ALLOCATOR RECOVERY / CONSISTENCY TESTS — STAGE 7.8
// ==========================================
//
// Stage 7.8 adds integration-style checks around the existing production
// allocator. It does not modify buddy.rs or any production allocator logic.
//
// Coverage:
//   1. Recoverability after rejected allocation/free operations.
//   2. Exact agreement between live allocations and the backing bitmap.
//   3. Full coalescing after a deliberately mixed-order release sequence.

#[cfg(test)]
mod buddy_allocator_stage_78_tests {
    use super::bitmap::Bitmap;
    use super::buddy::{BuddyAllocator, BuddyError, MAX_ORDER};
    use super::page_map::PageMap;
    use super::regions::{MemoryRegion, RegionKind, RegionList};
    use super::reservations::ReservationList;

    use std::alloc::{alloc_zeroed, dealloc, Layout};

    const PAGE_SIZE: usize = 4096;
    const PHYSICAL_BASE: u64 = 0x20_0000;

    struct AlignedMemory {
        ptr: *mut u8,
        layout: Layout,
    }

    impl AlignedMemory {
        fn new(pages: usize) -> Self {
            let layout = Layout::from_size_align(
                pages * PAGE_SIZE,
                PAGE_SIZE,
            ).unwrap();

            let ptr = unsafe { alloc_zeroed(layout) };
            assert!(!ptr.is_null(), "Stage 7.8 backing allocation failed");

            Self { ptr, layout }
        }

        fn hhdm_offset(&self) -> u64 {
            (self.ptr as u64) - PHYSICAL_BASE
        }
    }

    impl Drop for AlignedMemory {
        fn drop(&mut self) {
            unsafe {
                dealloc(self.ptr, self.layout);
            }
        }
    }

    fn build_regions(pages: usize) -> RegionList {
        let mut regions = RegionList::new();

        regions.push(MemoryRegion {
            start: PHYSICAL_BASE,
            end: PHYSICAL_BASE + pages as u64 * PAGE_SIZE as u64,
            kind: RegionKind::Usable,
        }).unwrap();

        regions
    }

    fn verify_fully_recovered(
        allocator: &BuddyAllocator<'_, '_>,
        pages: u64,
    ) {
        let stats = allocator.stats().unwrap();

        assert_eq!(allocator.free_pages().unwrap(), pages);
        assert_eq!(stats.free_pages, pages);
        assert_eq!(stats.free_blocks, 1);
        assert_eq!(stats.largest_free_order, Some(pages.trailing_zeros() as usize));
        assert_eq!(
            stats.free_blocks_by_order[pages.trailing_zeros() as usize],
            1
        );

        let histogram_pages: u64 = stats
            .free_blocks_by_order
            .iter()
            .enumerate()
            .map(|(order, count)| count * (1u64 << order))
            .sum();

        assert_eq!(histogram_pages, pages);
    }

    macro_rules! setup_allocator {
        ($pages:expr, $memory:ident, $regions:ident, $page_map:ident,
         $reservations:ident, $bitmap_storage:ident, $bitmap:ident,
         $allocator:ident) => {
            let page_count: usize = $pages;
            let $memory = AlignedMemory::new(page_count);
            let $regions = build_regions(page_count);

            let mut $page_map = PageMap::new();
            $page_map.build(&$regions).unwrap();

            let $reservations = ReservationList::new();
            let mut $bitmap_storage = vec![0u8; (page_count + 7) / 8];
            let mut $bitmap = Bitmap::new(
                &mut $bitmap_storage,
                page_count as u64,
            ).unwrap();

            for index in 0..page_count {
                $bitmap.mark_free(index).unwrap();
            }

            let mut $allocator = BuddyAllocator::new(
                &$regions,
                &$page_map,
                &$reservations,
                &mut $bitmap,
                $memory.hhdm_offset(),
            ).unwrap();

            $allocator.initialize().unwrap();
        };
    }

    #[test]
    fn rejected_operations_do_not_prevent_complete_recovery() {
        const PAGES: usize = 8;

        setup_allocator!(
            PAGES,
            memory,
            regions,
            page_map,
            reservations,
            bitmap_storage,
            bitmap,
            allocator
        );

        // Keep one order-1 allocation live while exercising rejected calls.
        let large = allocator.allocate(1).unwrap();
        assert_eq!(allocator.free_pages().unwrap(), 6);

        assert_eq!(
            allocator.allocate(MAX_ORDER + 1),
            Err(BuddyError::InvalidOrder),
        );

        // The pool has only eight pages, so an order-4 request cannot fit.
        assert_eq!(
            allocator.allocate(4),
            Err(BuddyError::OutOfMemory),
        );

        assert_eq!(
            allocator.free(
                PHYSICAL_BASE + PAGES as u64 * PAGE_SIZE as u64,
                0,
            ),
            Err(BuddyError::AddressNotInPool(
                PHYSICAL_BASE + PAGES as u64 * PAGE_SIZE as u64,
            )),
        );

        assert_eq!(
            allocator.free(PHYSICAL_BASE, MAX_ORDER + 1),
            Err(BuddyError::InvalidOrder),
        );

        // Every page not held by `large` must still be allocatable exactly once.
        let mut small_allocations = Vec::new();
        for _ in 0..(PAGES - 2) {
            small_allocations.push(allocator.allocate(0).unwrap());
        }

        assert_eq!(allocator.free_pages().unwrap(), 0);
        assert_eq!(
            allocator.allocate(0),
            Err(BuddyError::OutOfMemory),
        );

        // Recover the small allocations and then the original large block.
        for address in small_allocations.into_iter().rev() {
            allocator.free(address, 0).unwrap();
        }

        assert_eq!(allocator.free_pages().unwrap(), 6);
        allocator.free(large, 1).unwrap();

        verify_fully_recovered(&allocator, PAGES as u64);
    }

    #[test]
    fn backing_bitmap_matches_live_allocations_after_mixed_operations() {
        const PAGES: usize = 16;

        setup_allocator!(
            PAGES,
            memory,
            regions,
            page_map,
            reservations,
            bitmap_storage,
            bitmap,
            allocator
        );

        let released_block = allocator.allocate(2).unwrap(); // 4 pages
        let live_order_one = allocator.allocate(1).unwrap(); // 2 pages

        allocator.free(released_block, 2).unwrap();

        let live_order_zero = allocator.allocate(0).unwrap(); // 1 page

        let live_ranges = [
            (live_order_one, 2u64),
            (live_order_zero, 1u64),
        ];

        let stats = allocator.stats().unwrap();
        assert_eq!(stats.free_pages, 13);

        // Release the allocator borrow before checking the bitmap directly.
        drop(allocator);

        for index in 0..PAGES {
            let physical = PHYSICAL_BASE + index as u64 * PAGE_SIZE as u64;

            let should_be_allocated = live_ranges.iter().any(
                |(start, pages)| {
                    physical >= *start
                        && physical < *start + *pages * PAGE_SIZE as u64
                }
            );

            assert_eq!(
                bitmap.is_free(index).unwrap(),
                !should_be_allocated,
                "Bitmap disagrees with live allocation state at page {}",
                index,
            );
        }

        // Keep these bindings alive through the bitmap assertions.
        let _ = (&memory, &regions, &page_map, &reservations, &bitmap_storage);
    }

    #[test]
    fn mixed_order_release_sequence_recovers_one_maximal_block() {
        const PAGES: usize = 64;

        setup_allocator!(
            PAGES,
            memory,
            regions,
            page_map,
            reservations,
            bitmap_storage,
            bitmap,
            allocator
        );

        // The requests cover the complete 64-page pool:
        // 32 + 16 + 8 + 4 + 2 + 1 + 1 = 64 pages.
        let orders = [5usize, 4, 3, 2, 1, 0, 0];
        let mut allocations = Vec::new();

        for order in orders {
            let address = allocator.allocate(order).unwrap();
            allocations.push((address, order));
        }

        assert_eq!(allocator.free_pages().unwrap(), 0);
        assert_eq!(
            allocator.allocate(0),
            Err(BuddyError::OutOfMemory),
        );

        // A non-address-ordered release pattern exercises coalescing across
        // multiple buddy levels rather than simply freeing in allocation order.
        let release_order = [3usize, 0, 5, 2, 6, 1, 4];

        for index in release_order {
            let (address, order) = allocations[index];
            allocator.free(address, order).unwrap();
        }

        verify_fully_recovered(&allocator, PAGES as u64);

        // Confirm that the recovered maximal block can be allocated again.
        let whole_pool = allocator.allocate(6).unwrap();
        assert_eq!(allocator.free_pages().unwrap(), 0);
        allocator.free(whole_pool, 6).unwrap();

        verify_fully_recovered(&allocator, PAGES as u64);

        let _ = (&memory, &regions, &page_map, &reservations, &bitmap_storage);
    }
}
