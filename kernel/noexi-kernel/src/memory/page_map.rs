use crate::memory::bitmap::Bitmap;
use crate::memory::regions::{PAGE_SIZE, RegionList};

/// Maps usable physical memory pages to compact bitmap indexes.
pub struct PageMap {
    regions: RegionList,
    total_pages: u64,
}

impl PageMap {
    pub const fn new() -> Self {
        Self {
            regions: RegionList::new(),
            total_pages: 0,
        }
    }

    pub const fn total_pages(&self) -> u64 {
        self.total_pages
    }

    /// Build a compact page map from validated memory regions.
    pub fn build(&mut self, regions: &RegionList) -> Option<()> {
        regions.validate().ok()?;

        let mut total = 0u64;

        for index in 0..regions.len() {
            let region = regions.get(index)?;

            if !region.is_allocatable() {
                continue;
            }

            total = total.checked_add(region.page_count())?;
        }

        self.regions = *regions;
        self.total_pages = total;

        Some(())
    }

    /// Translate a physical page address into a compact bitmap index.
    pub fn physical_to_index(&self, address: u64) -> Option<u64> {
        if address % PAGE_SIZE != 0 {
            return None;
        }

        let mut index = 0u64;

        for region_index in 0..self.regions.len() {
            let region = self.regions.get(region_index)?;

            if !region.is_allocatable() {
                continue;
            }

            if address >= region.start && address < region.end {
                let offset = address.checked_sub(region.start)?;
                return index.checked_add(offset / PAGE_SIZE);
            }

            index = index.checked_add(region.page_count())?;
        }

        None
    }

    /// Translate a compact bitmap index into a physical page address.
    pub fn index_to_physical(&self, target: u64) -> Option<u64> {
        if target >= self.total_pages {
            return None;
        }

        let mut index = 0u64;

        for region_index in 0..self.regions.len() {
            let region = self.regions.get(region_index)?;

            if !region.is_allocatable() {
                continue;
            }

            let pages = region.page_count();
            let end_index = index.checked_add(pages)?;

            if target >= index && target < end_index {
                let local_index = target.checked_sub(index)?;
                let offset = local_index.checked_mul(PAGE_SIZE)?;

                return region.start.checked_add(offset);
            }

            index = end_index;
        }

        None
    }

    /// Check that this map describes exactly the allocatable regions supplied
    /// to an allocator, including each region boundary and compact index.
    ///
    /// Equal total page counts are not sufficient: different physical layouts
    /// can have the same number of pages but produce different buddy pools.
    pub fn matches_regions(&self, regions: &RegionList) -> bool {
        if regions.validate().is_err() {
            return false;
        }

        let mut compact_start = 0u64;

        for region_index in 0..regions.len() {
            let Some(region) = regions.get(region_index) else {
                return false;
            };

            if !region.is_allocatable() {
                continue;
            }

            let Some(last_compact_index) = compact_start
                .checked_add(region.page_count())
                .and_then(|end| end.checked_sub(1))
            else {
                return false;
            };

            if self.index_to_physical(compact_start) != Some(region.start)
                || self.index_to_physical(last_compact_index) != region.end.checked_sub(PAGE_SIZE)
            {
                return false;
            }

            compact_start = match compact_start.checked_add(region.page_count()) {
                Some(value) => value,
                None => return false,
            };
        }

        compact_start == self.total_pages && compact_start == self.total_pages()
    }

    /// Find contiguous pages that are marked free in the bootstrap bitmap.
    ///
    /// The returned range is contained within one allocatable region.
    /// This function does not reserve or modify any pages.
    pub fn find_contiguous_free_pages(
        &self,
        bitmap: &Bitmap<'_>,
        required_pages: u64,
    ) -> Option<u64> {
        if required_pages == 0 {
            return None;
        }

        let mut compact_index = 0u64;

        for region_index in 0..self.regions.len() {
            let region = self.regions.get(region_index)?;

            if !region.is_allocatable() {
                continue;
            }

            let mut run_start = 0u64;
            let mut run_length = 0u64;

            for local_index in 0..region.page_count() {
                let bitmap_index = compact_index.checked_add(local_index)?;
                let bitmap_index = usize::try_from(bitmap_index).ok()?;

                match bitmap.is_free(bitmap_index) {
                    Ok(true) => {
                        if run_length == 0 {
                            run_start = local_index;
                        }

                        run_length += 1;

                        if run_length == required_pages {
                            let offset = run_start.checked_mul(PAGE_SIZE)?;
                            return region.start.checked_add(offset);
                        }
                    }

                    Ok(false) => {
                        run_length = 0;
                    }

                    Err(_) => return None,
                }
            }

            compact_index = compact_index.checked_add(region.page_count())?;
        }

        None
    }

    /// Calculate the number of physical pages needed
    /// to store the compact page bitmap.
    pub fn bitmap_storage_pages(&self) -> Option<u64> {
        if self.total_pages == 0 {
            return None;
        }

        let bitmap_bytes = self.total_pages.checked_add(7)? / 8;

        let storage_pages = bitmap_bytes.checked_add(PAGE_SIZE - 1)? / PAGE_SIZE;

        if storage_pages == 0 {
            return None;
        }

        Some(storage_pages)
    }
}

#[cfg(test)]
mod tests {
    use super::PageMap;
    use crate::memory::regions::{MemoryRegion, PAGE_SIZE, RegionKind, RegionList};

    fn push_region(list: &mut RegionList, start: u64, end: u64, kind: RegionKind) {
        list.push(MemoryRegion { start, end, kind })
            .expect("test region list should have capacity");
    }

    fn usable_region(list: &mut RegionList, start: u64, pages: u64) {
        let end = start + pages * PAGE_SIZE;
        push_region(list, start, end, RegionKind::Usable);
    }

    #[test]
    fn matches_identical_allocatable_layout() {
        let mut regions = RegionList::new();
        usable_region(&mut regions, 0x10_0000, 4);
        usable_region(&mut regions, 0x20_0000, 2);

        let mut map = PageMap::new();
        assert!(map.build(&regions).is_some());

        assert!(map.matches_regions(&regions));
    }

    #[test]
    fn rejects_different_physical_start_with_same_page_count() {
        let mut mapped_regions = RegionList::new();
        usable_region(&mut mapped_regions, 0x10_0000, 4);

        let mut candidate_regions = RegionList::new();
        usable_region(&mut candidate_regions, 0x30_0000, 4);

        let mut map = PageMap::new();
        assert!(map.build(&mapped_regions).is_some());

        assert_eq!(map.total_pages(), 4);
        assert!(!map.matches_regions(&candidate_regions));
    }

    #[test]
    fn rejects_different_region_layout_with_same_total_pages() {
        let mut mapped_regions = RegionList::new();
        usable_region(&mut mapped_regions, 0x10_0000, 2);
        usable_region(&mut mapped_regions, 0x30_0000, 2);

        let mut candidate_regions = RegionList::new();
        usable_region(&mut candidate_regions, 0x10_0000, 1);
        usable_region(&mut candidate_regions, 0x30_0000, 3);

        let mut map = PageMap::new();
        assert!(map.build(&mapped_regions).is_some());

        assert_eq!(map.total_pages(), 4);
        assert!(!map.matches_regions(&candidate_regions));
    }

    #[test]
    fn ignores_non_allocatable_regions_when_matching_compact_layout() {
        let mut regions = RegionList::new();
        usable_region(&mut regions, 0x10_0000, 2);
        push_region(
            &mut regions,
            0x20_0000,
            0x20_0000 + PAGE_SIZE,
            RegionKind::Reserved,
        );
        usable_region(&mut regions, 0x30_0000, 3);

        let mut map = PageMap::new();
        assert!(map.build(&regions).is_some());

        assert_eq!(map.total_pages(), 5);
        assert!(map.matches_regions(&regions));
        assert_eq!(map.index_to_physical(2), Some(0x30_0000));
    }

    #[test]
    fn rejects_invalid_region_list() {
        let mut mapped_regions = RegionList::new();
        usable_region(&mut mapped_regions, 0x10_0000, 2);

        let mut invalid_regions = RegionList::new();
        push_region(
            &mut invalid_regions,
            0x30_0000,
            0x30_0000,
            RegionKind::Usable,
        );

        let mut map = PageMap::new();
        assert!(map.build(&mapped_regions).is_some());

        assert!(!map.matches_regions(&invalid_regions));
    }
}
