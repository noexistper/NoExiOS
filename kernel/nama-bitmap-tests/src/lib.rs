
// Import the actual NoExiOS production Bitmap implementation.
#[path = "../../noexi-kernel/src/memory/bitmap.rs"]
pub mod bitmap;

pub use bitmap::Bitmap;

// Import the actual NoExiOS production RegionList implementation.
#[path = "../../noexi-kernel/src/memory/regions.rs"]
pub mod regions;

// Import the actual NoExiOS HHDM implementation.
#[path = "../../noexi-kernel/src/memory/hhdm.rs"]
mod hhdm;

// Keep the production PageMap import path compatible.
pub mod memory {
    pub use crate::bitmap;
    pub use crate::regions;
}

// Import the actual NoExiOS PageMap implementation.
#[path = "../../noexi-kernel/src/memory/page_map.rs"]
mod page_map;

// Import the actual NoExiOS reservation implementation.
#[path = "../../noexi-kernel/src/memory/reservations.rs"]
mod reservations;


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
