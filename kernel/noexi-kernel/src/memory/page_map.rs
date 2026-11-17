
use crate::memory::regions::{RegionList, PAGE_SIZE};
use crate::memory::bitmap::Bitmap;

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

        let storage_pages = bitmap_bytes
            .checked_add(PAGE_SIZE - 1)?
            / PAGE_SIZE;

        if storage_pages == 0 {
            return None;
        }

        Some(storage_pages)
    }

}
