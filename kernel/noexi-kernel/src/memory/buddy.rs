use core::ptr;

use crate::memory::{
    bitmap::{Bitmap, BitmapError},
    hhdm::physical_range_to_virtual,
    page_map::PageMap,
    regions::{PAGE_SIZE, RegionList},
    reservations::ReservationList,
};

/// Maximum supported buddy order.
///
/// Order 18 represents 2^18 pages (1 GiB with 4 KiB pages).
pub const MAX_ORDER: usize = 18;

/// Read-only snapshot of the Buddy allocator free-space distribution.
///
/// `free_blocks_by_order[n]` is the number of free blocks containing
/// 2^n pages. The snapshot is calculated from the allocator's live free lists.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct BuddyStats {
    pub free_pages: u64,
    pub free_blocks: u64,
    pub largest_free_order: Option<usize>,
    pub free_blocks_by_order: [u64; MAX_ORDER + 1],
}

/// Maximum number of independent usable physical memory regions.
pub const MAX_BUDDY_POOLS: usize = 64;

/// Intrusive free-list node stored at the beginning of a free block.
///
/// The links contain physical addresses, not virtual addresses.
#[repr(C)]
#[derive(Clone, Copy)]
struct FreeBlockNode {
    next: u64,
    previous: u64,
}

/// One independent buddy pool for one usable memory region.
struct BuddyPool {
    region_start: u64,
    page_count: u64,
    free_heads: [u64; MAX_ORDER + 1],
}

impl BuddyPool {
    const fn empty() -> Self {
        Self {
            region_start: 0,
            page_count: 0,
            free_heads: [0; MAX_ORDER + 1],
        }
    }
}

/// Errors returned by the NAMA buddy allocator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BuddyError {
    InvalidPageCount,
    PageMapRegionMismatch,
    InvalidRegionList,
    InvalidReservationList,
    TooManyPools,
    AlreadyInitialized,
    NotInitialized,
    InitializationPoisoned,
    OutOfMemory,
    InvalidOrder,
    InvalidAddress,
    AddressNotInPool(u64),
    AddressNotAligned(u64),
    BlockOutsidePool,
    PageMapTranslationFailed(u64),
    IndexNotRepresentable(u64),
    BitmapOperationFailed(BitmapError),
    ReservationCheckFailed(u64),
    ReservedPageMarkedFree(u64),
    ReservedPage(u64),
    PageAlreadyFree(u64),
    PageAlreadyUsed(u64),
    HhdmTranslationFailed(u64),
    CorruptFreeList(u64),
    ArithmeticOverflow,
}

/// NAMA physical buddy allocator.
///
/// Each usable memory region has its own pool. Blocks are never merged
/// across region boundaries.
///
/// Free-list nodes are stored in the first 16 bytes of each free block.
/// This allocator is intended for the current single-core bootstrap stage.
/// It does not yet provide SMP locking.
pub struct BuddyAllocator<'a, 'storage> {
    regions: &'a RegionList,
    page_map: &'a PageMap,
    reservations: &'a ReservationList,
    bitmap: &'a mut Bitmap<'storage>,
    hhdm_offset: u64,
    pools: [BuddyPool; MAX_BUDDY_POOLS],
    pool_count: usize,
    initialized: bool,
    poisoned: bool,
}

impl<'a, 'storage> BuddyAllocator<'a, 'storage> {
    /// Create an uninitialized buddy allocator.
    pub fn new(
        regions: &'a RegionList,
        page_map: &'a PageMap,
        reservations: &'a ReservationList,
        bitmap: &'a mut Bitmap<'storage>,
        hhdm_offset: u64,
    ) -> Result<Self, BuddyError> {
        if u64::try_from(bitmap.page_count()).ok() != Some(page_map.total_pages()) {
            return Err(BuddyError::InvalidPageCount);
        }

        regions
            .validate()
            .map_err(|_| BuddyError::InvalidRegionList)?;

        reservations
            .validate()
            .map_err(|_| BuddyError::InvalidReservationList)?;

        if !page_map.matches_regions(regions) {
            return Err(BuddyError::PageMapRegionMismatch);
        }

        if hhdm_offset % PAGE_SIZE != 0 {
            return Err(BuddyError::HhdmTranslationFailed(hhdm_offset));
        }

        Ok(Self {
            regions,
            page_map,
            reservations,
            bitmap,
            hhdm_offset,
            pools: [const { BuddyPool::empty() }; MAX_BUDDY_POOLS],
            pool_count: 0,
            initialized: false,
            poisoned: false,
        })
    }

    /// Build buddy free lists from the current bitmap.
    ///
    /// Initialization uses two passes:
    /// 1. Validate the complete input and all free-page HHDM translations.
    /// 2. Construct the pools and free lists.
    ///
    /// No free-list metadata is modified during the validation pass.
    pub fn initialize(&mut self) -> Result<(), BuddyError> {
        if self.poisoned {
            return Err(BuddyError::InitializationPoisoned);
        }

        if self.initialized {
            return Err(BuddyError::AlreadyInitialized);
        }

        // PASS 1: Validate all allocatable pages before modifying free lists.
        let mut compact_start = 0u64;
        let mut allocatable_regions = 0usize;

        for region_index in 0..self.regions.len() {
            let region = self
                .regions
                .get(region_index)
                .ok_or(BuddyError::InvalidRegionList)?;

            if !region.is_allocatable() {
                continue;
            }

            allocatable_regions = allocatable_regions
                .checked_add(1)
                .ok_or(BuddyError::ArithmeticOverflow)?;

            if allocatable_regions > MAX_BUDDY_POOLS {
                return Err(BuddyError::TooManyPools);
            }

            for local_index in 0..region.page_count() {
                let compact_index = compact_start
                    .checked_add(local_index)
                    .ok_or(BuddyError::ArithmeticOverflow)?;

                let bitmap_index = usize::try_from(compact_index)
                    .map_err(|_| BuddyError::IndexNotRepresentable(compact_index))?;

                let physical_address = region
                    .start
                    .checked_add(
                        local_index
                            .checked_mul(PAGE_SIZE)
                            .ok_or(BuddyError::ArithmeticOverflow)?,
                    )
                    .ok_or(BuddyError::ArithmeticOverflow)?;

                let is_free = self
                    .bitmap
                    .is_free(bitmap_index)
                    .map_err(BuddyError::BitmapOperationFailed)?;

                let is_reserved = self
                    .reservations
                    .is_page_reserved(physical_address)
                    .map_err(|_| BuddyError::ReservationCheckFailed(physical_address))?;

                if is_reserved && is_free {
                    return Err(BuddyError::ReservedPageMarkedFree(physical_address));
                }

                // Validate the HHDM mapping for every page that could
                // become the start of a free-list block.
                if is_free {
                    self.node_pointer(physical_address)?;
                }
            }

            compact_start = compact_start
                .checked_add(region.page_count())
                .ok_or(BuddyError::ArithmeticOverflow)?;
        }

        if compact_start != self.page_map.total_pages() {
            return Err(BuddyError::InvalidPageCount);
        }

        // PASS 2: Build pools and free lists only after preflight succeeds.
        // From this point, any failure leaves the allocator poisoned.
        self.poisoned = true;
        self.pools = [const { BuddyPool::empty() }; MAX_BUDDY_POOLS];
        self.pool_count = 0;

        let mut compact_start = 0u64;

        for region_index in 0..self.regions.len() {
            let region = self
                .regions
                .get(region_index)
                .ok_or(BuddyError::InvalidRegionList)?;

            if !region.is_allocatable() {
                continue;
            }

            let pool_index = self.pool_count;

            self.pools[pool_index] = BuddyPool {
                region_start: region.start,
                page_count: region.page_count(),
                free_heads: [0; MAX_ORDER + 1],
            };

            self.pool_count += 1;

            let mut run_start = 0u64;
            let mut run_length = 0u64;

            for local_index in 0..region.page_count() {
                let compact_index = compact_start
                    .checked_add(local_index)
                    .ok_or(BuddyError::ArithmeticOverflow)?;

                let bitmap_index = usize::try_from(compact_index)
                    .map_err(|_| BuddyError::IndexNotRepresentable(compact_index))?;

                let is_free = self
                    .bitmap
                    .is_free(bitmap_index)
                    .map_err(BuddyError::BitmapOperationFailed)?;

                if is_free {
                    if run_length == 0 {
                        run_start = local_index;
                    }

                    run_length = run_length
                        .checked_add(1)
                        .ok_or(BuddyError::ArithmeticOverflow)?;
                } else if run_length != 0 {
                    self.insert_free_run(pool_index, run_start, run_length)?;

                    run_length = 0;
                }
            }

            if run_length != 0 {
                self.insert_free_run(pool_index, run_start, run_length)?;
            }

            compact_start = compact_start
                .checked_add(region.page_count())
                .ok_or(BuddyError::ArithmeticOverflow)?;
        }

        self.initialized = true;
        self.poisoned = false;
        Ok(())
    }

    /// Allocate a contiguous block containing 2^order pages.
    ///
    /// Returns the physical start address of the allocated block.
    pub fn allocate(&mut self, order: usize) -> Result<u64, BuddyError> {
        self.ensure_initialized()?;
        Self::validate_order(order)?;

        let mut selected_pool = None;
        let mut selected_order = None;

        'search: for pool_index in 0..self.pool_count {
            for current_order in order..=MAX_ORDER {
                if self.pools[pool_index].free_heads[current_order] != 0 {
                    selected_pool = Some(pool_index);
                    selected_order = Some(current_order);
                    break 'search;
                }
            }
        }

        let pool_index = selected_pool.ok_or(BuddyError::OutOfMemory)?;
        let found_order = selected_order.ok_or(BuddyError::OutOfMemory)?;

        let block_address = self.pools[pool_index].free_heads[found_order];

        let allocation_pages = 1u64
            .checked_shl(order as u32)
            .ok_or(BuddyError::ArithmeticOverflow)?;

        let allocation_end = block_address
            .checked_add(
                allocation_pages
                    .checked_mul(PAGE_SIZE)
                    .ok_or(BuddyError::ArithmeticOverflow)?,
            )
            .ok_or(BuddyError::ArithmeticOverflow)?;

        let allocation_index = self
            .page_map
            .physical_to_index(block_address)
            .ok_or(BuddyError::PageMapTranslationFailed(block_address))?;

        // Check every page before changing the free lists.
        for offset in 0..allocation_pages {
            let index = allocation_index
                .checked_add(offset)
                .ok_or(BuddyError::ArithmeticOverflow)?;

            let bitmap_index =
                usize::try_from(index).map_err(|_| BuddyError::IndexNotRepresentable(index))?;

            let physical = block_address
                .checked_add(offset * PAGE_SIZE)
                .ok_or(BuddyError::ArithmeticOverflow)?;

            if self
                .reservations
                .is_page_reserved(physical)
                .map_err(|_| BuddyError::ReservationCheckFailed(physical))?
            {
                return Err(BuddyError::ReservedPage(physical));
            }

            if !self
                .bitmap
                .is_free(bitmap_index)
                .map_err(BuddyError::BitmapOperationFailed)?
            {
                return Err(BuddyError::PageAlreadyUsed(physical));
            }
        }

        // Preflight every split before removing the original block.
        // This prevents predictable HHDM and free-list errors
        // from occurring halfway through the split operation.
        for split_order in (order..found_order).rev() {
            let half_pages = 1u64
                .checked_shl(split_order as u32)
                .ok_or(BuddyError::ArithmeticOverflow)?;

            let half_bytes = half_pages
                .checked_mul(PAGE_SIZE)
                .ok_or(BuddyError::ArithmeticOverflow)?;

            let upper_address = block_address
                .checked_add(half_bytes)
                .ok_or(BuddyError::ArithmeticOverflow)?;

            // Validate the physical address and its HHDM mapping.
            let _ = self.node_pointer(upper_address)?;

            // Validate the existing list head for this split order.
            let old_head = self.pools[pool_index].free_heads[split_order];

            if old_head != 0 {
                let old_node = self.read_node(old_head)?;

                if old_node.previous != 0 {
                    return Err(BuddyError::CorruptFreeList(old_head));
                }
            }
        }

        // All predictable split checks have passed.
        // Remove the original block exactly once.
        self.remove_free_block(pool_index, found_order, block_address)?;

        // Guard all remaining mutations. If any operation fails after the
        // original block has been removed, the allocator may be inconsistent.
        let allocation_result = (|| -> Result<u64, BuddyError> {
            let mut current_order = found_order;
            let current_address = block_address;

            while current_order > order {
                current_order -= 1;

                let half_size = (1u64 << current_order)
                    .checked_mul(PAGE_SIZE)
                    .ok_or(BuddyError::ArithmeticOverflow)?;

                let upper_address = current_address
                    .checked_add(half_size)
                    .ok_or(BuddyError::ArithmeticOverflow)?;

                self.insert_free_block(pool_index, current_order, upper_address)?;
            }

            if current_address != block_address || current_address >= allocation_end {
                return Err(BuddyError::CorruptFreeList(current_address));
            }

            for offset in 0..allocation_pages {
                let index = allocation_index
                    .checked_add(offset)
                    .ok_or(BuddyError::ArithmeticOverflow)?;

                let bitmap_index =
                    usize::try_from(index).map_err(|_| BuddyError::IndexNotRepresentable(index))?;

                self.bitmap
                    .mark_used(bitmap_index)
                    .map_err(BuddyError::BitmapOperationFailed)?;
            }

            Ok(current_address)
        })();

        match allocation_result {
            Ok(address) => Ok(address),
            Err(error) => {
                // Prevent further operations on potentially inconsistent state.
                self.poisoned = true;
                Err(error)
            }
        }
    }

    pub fn free(&mut self, physical_address: u64, order: usize) -> Result<(), BuddyError> {
        self.ensure_initialized()?;
        Self::validate_order(order)?;

        if physical_address % PAGE_SIZE != 0 {
            return Err(BuddyError::AddressNotAligned(physical_address));
        }

        let pool_index = self
            .find_pool(physical_address)
            .ok_or(BuddyError::AddressNotInPool(physical_address))?;

        let pool = &self.pools[pool_index];

        let local_offset = physical_address
            .checked_sub(pool.region_start)
            .ok_or(BuddyError::ArithmeticOverflow)?;

        let local_index = local_offset / PAGE_SIZE;
        let block_pages = 1u64 << order;

        if !Self::is_block_aligned(pool.region_start, local_index, block_pages)? {
            return Err(BuddyError::AddressNotAligned(physical_address));
        }

        let block_end = local_index
            .checked_add(block_pages)
            .ok_or(BuddyError::ArithmeticOverflow)?;

        if block_end > pool.page_count {
            return Err(BuddyError::BlockOutsidePool);
        }

        let first_bitmap_index = self
            .page_map
            .physical_to_index(physical_address)
            .ok_or(BuddyError::PageMapTranslationFailed(physical_address))?;

        // Validate every page before changing allocator state.
        for offset in 0..block_pages {
            let index = first_bitmap_index
                .checked_add(offset)
                .ok_or(BuddyError::ArithmeticOverflow)?;

            let bitmap_index =
                usize::try_from(index).map_err(|_| BuddyError::IndexNotRepresentable(index))?;

            let physical = physical_address
                .checked_add(
                    offset
                        .checked_mul(PAGE_SIZE)
                        .ok_or(BuddyError::ArithmeticOverflow)?,
                )
                .ok_or(BuddyError::ArithmeticOverflow)?;

            if self
                .reservations
                .is_page_reserved(physical)
                .map_err(|_| BuddyError::ReservationCheckFailed(physical))?
            {
                return Err(BuddyError::ReservedPage(physical));
            }

            if self
                .bitmap
                .is_free(bitmap_index)
                .map_err(BuddyError::BitmapOperationFailed)?
            {
                return Err(BuddyError::PageAlreadyFree(physical));
            }
        }

        // Phase 1: calculate and validate the complete merge chain.
        let mut merged_index = local_index;
        let mut merged_order = order;

        while merged_order < MAX_ORDER {
            let buddy_pages = 1u64 << merged_order;
            let Some(buddy_index) =
                Self::buddy_local_index(&self.pools[pool_index], merged_index, buddy_pages)?
            else {
                break;
            };

            let buddy_address = self.pools[pool_index]
                .region_start
                .checked_add(
                    buddy_index
                        .checked_mul(PAGE_SIZE)
                        .ok_or(BuddyError::ArithmeticOverflow)?,
                )
                .ok_or(BuddyError::ArithmeticOverflow)?;

            if !self.contains_free_block(pool_index, merged_order, buddy_address)? {
                break;
            }

            // Validate the buddy and both neighbouring links.
            let node = self.read_node(buddy_address)?;
            let head = self.pools[pool_index].free_heads[merged_order];

            if node.previous == 0 {
                if head != buddy_address {
                    return Err(BuddyError::CorruptFreeList(buddy_address));
                }
            } else {
                let previous = self.read_node(node.previous)?;

                if previous.next != buddy_address {
                    return Err(BuddyError::CorruptFreeList(node.previous));
                }
            }

            if node.next != 0 {
                let next = self.read_node(node.next)?;

                if next.previous != buddy_address {
                    return Err(BuddyError::CorruptFreeList(node.next));
                }
            }

            merged_index = merged_index.min(buddy_index);
            merged_order += 1;
        }

        // Validate the final merged block's HHDM mapping.
        let merged_address = self.pools[pool_index]
            .region_start
            .checked_add(
                merged_index
                    .checked_mul(PAGE_SIZE)
                    .ok_or(BuddyError::ArithmeticOverflow)?,
            )
            .ok_or(BuddyError::ArithmeticOverflow)?;

        let _ = self.node_pointer(merged_address)?;

        // Validate the current insertion-list head.
        let final_head = self.pools[pool_index].free_heads[merged_order];

        if final_head != 0 {
            let head_node = self.read_node(final_head)?;

            if head_node.previous != 0 {
                return Err(BuddyError::CorruptFreeList(final_head));
            }

            let _ = self.node_pointer(final_head)?;
        }

        // Phase 2 and 3: commit the preflighted free operation.
        // If an unexpected error occurs after mutation begins, poison the
        // allocator so that potentially inconsistent state cannot be reused.
        let free_result = (|| -> Result<(), BuddyError> {
            let mut removal_index = local_index;
            let mut removal_order = order;

            while removal_order < merged_order {
                let buddy_pages = 1u64 << removal_order;
                let buddy_index =
                    Self::buddy_local_index(&self.pools[pool_index], removal_index, buddy_pages)?
                        .ok_or(BuddyError::BlockOutsidePool)?;

                let buddy_address = self.pools[pool_index]
                    .region_start
                    .checked_add(
                        buddy_index
                            .checked_mul(PAGE_SIZE)
                            .ok_or(BuddyError::ArithmeticOverflow)?,
                    )
                    .ok_or(BuddyError::ArithmeticOverflow)?;

                self.remove_free_block(pool_index, removal_order, buddy_address)?;

                removal_index = removal_index.min(buddy_index);
                removal_order += 1;
            }

            // Insert the merged block.
            self.insert_free_block(pool_index, merged_order, merged_address)?;

            // Update the bitmap after free-list changes.
            for offset in 0..block_pages {
                let index = first_bitmap_index
                    .checked_add(offset)
                    .ok_or(BuddyError::ArithmeticOverflow)?;

                let bitmap_index =
                    usize::try_from(index).map_err(|_| BuddyError::IndexNotRepresentable(index))?;

                self.bitmap
                    .mark_free(bitmap_index)
                    .map_err(BuddyError::BitmapOperationFailed)?;
            }

            Ok(())
        })();

        match free_result {
            Ok(()) => Ok(()),
            Err(error) => {
                // Prevent further operations on potentially inconsistent state.
                self.poisoned = true;
                Err(error)
            }
        }
    }

    /// Return the total number of free physical pages.
    ///
    /// Validates free-list addresses, links, bitmap state and cycles.
    pub fn free_pages(&self) -> Result<u64, BuddyError> {
        self.ensure_initialized()?;

        let mut total = 0u64;

        for pool_index in 0..self.pool_count {
            let pool = &self.pools[pool_index];

            for order in 0..=MAX_ORDER {
                let block_pages = 1u64
                    .checked_shl(order as u32)
                    .ok_or(BuddyError::ArithmeticOverflow)?;

                let mut current = pool.free_heads[order];
                let mut expected_previous = 0u64;
                let mut visited = 0u64;

                while current != 0 {
                    if visited >= pool.page_count {
                        return Err(BuddyError::CorruptFreeList(current));
                    }

                    if current < pool.region_start {
                        return Err(BuddyError::CorruptFreeList(current));
                    }

                    let offset = current
                        .checked_sub(pool.region_start)
                        .ok_or(BuddyError::ArithmeticOverflow)?;

                    if offset % PAGE_SIZE != 0 {
                        return Err(BuddyError::CorruptFreeList(current));
                    }

                    let local_index = offset / PAGE_SIZE;

                    if !Self::is_block_aligned(pool.region_start, local_index, block_pages)? {
                        return Err(BuddyError::CorruptFreeList(current));
                    }

                    let block_end = local_index
                        .checked_add(block_pages)
                        .ok_or(BuddyError::ArithmeticOverflow)?;

                    if block_end > pool.page_count {
                        return Err(BuddyError::CorruptFreeList(current));
                    }

                    let node = self.read_node(current)?;

                    if node.previous != expected_previous {
                        return Err(BuddyError::CorruptFreeList(current));
                    }

                    // Validate the next node before following its pointer.
                    if node.next != 0 {
                        if node.next < pool.region_start {
                            return Err(BuddyError::CorruptFreeList(node.next));
                        }

                        let next_offset = node
                            .next
                            .checked_sub(pool.region_start)
                            .ok_or(BuddyError::ArithmeticOverflow)?;

                        if next_offset % PAGE_SIZE != 0 {
                            return Err(BuddyError::CorruptFreeList(node.next));
                        }

                        let next_local_index = next_offset / PAGE_SIZE;

                        if !Self::is_block_aligned(
                            pool.region_start,
                            next_local_index,
                            block_pages,
                        )? {
                            return Err(BuddyError::CorruptFreeList(node.next));
                        }

                        let next_end = next_local_index
                            .checked_add(block_pages)
                            .ok_or(BuddyError::ArithmeticOverflow)?;

                        if next_end > pool.page_count {
                            return Err(BuddyError::CorruptFreeList(node.next));
                        }
                    }

                    // Verify every page in this block is marked free.
                    for page_offset in 0..block_pages {
                        let physical = current
                            .checked_add(
                                page_offset
                                    .checked_mul(PAGE_SIZE)
                                    .ok_or(BuddyError::ArithmeticOverflow)?,
                            )
                            .ok_or(BuddyError::ArithmeticOverflow)?;

                        let bitmap_index = self
                            .page_map
                            .physical_to_index(physical)
                            .ok_or(BuddyError::PageMapTranslationFailed(physical))?;

                        let bitmap_index = usize::try_from(bitmap_index)
                            .map_err(|_| BuddyError::IndexNotRepresentable(bitmap_index))?;

                        if !self
                            .bitmap
                            .is_free(bitmap_index)
                            .map_err(BuddyError::BitmapOperationFailed)?
                        {
                            return Err(BuddyError::PageAlreadyUsed(physical));
                        }
                    }

                    total = total
                        .checked_add(block_pages)
                        .ok_or(BuddyError::ArithmeticOverflow)?;

                    visited += 1;
                    expected_previous = current;
                    current = node.next;
                }
            }
        }

        self.validate_no_overlapping_blocks()?;

        Ok(total)
    }

    /// Detect overlapping blocks across all free lists.
    ///
    /// This is an integrity check and uses no additional memory.
    fn validate_no_overlapping_blocks(&self) -> Result<(), BuddyError> {
        for pool_index in 0..self.pool_count {
            let pool = &self.pools[pool_index];

            for order in 0..=MAX_ORDER {
                let block_pages = 1u64
                    .checked_shl(order as u32)
                    .ok_or(BuddyError::ArithmeticOverflow)?;

                let mut current = pool.free_heads[order];
                let mut visited = 0u64;

                while current != 0 {
                    if visited >= pool.page_count {
                        return Err(BuddyError::CorruptFreeList(current));
                    }

                    let offset = current
                        .checked_sub(pool.region_start)
                        .ok_or(BuddyError::ArithmeticOverflow)?;

                    if offset % PAGE_SIZE != 0 {
                        return Err(BuddyError::CorruptFreeList(current));
                    }

                    let start = offset / PAGE_SIZE;
                    let end = start
                        .checked_add(block_pages)
                        .ok_or(BuddyError::ArithmeticOverflow)?;

                    if end > pool.page_count {
                        return Err(BuddyError::CorruptFreeList(current));
                    }

                    // Compare this block against every other free-list entry.
                    for other_order in 0..=MAX_ORDER {
                        let other_pages = 1u64
                            .checked_shl(other_order as u32)
                            .ok_or(BuddyError::ArithmeticOverflow)?;

                        let mut other = pool.free_heads[other_order];
                        let mut other_visited = 0u64;

                        while other != 0 {
                            if other_visited >= pool.page_count {
                                return Err(BuddyError::CorruptFreeList(other));
                            }

                            // Skip the current entry itself.
                            if other_order == order && other == current {
                                let node = self.read_node(other)?;
                                other = node.next;
                                other_visited += 1;
                                continue;
                            }

                            let other_offset = other
                                .checked_sub(pool.region_start)
                                .ok_or(BuddyError::ArithmeticOverflow)?;

                            if other_offset % PAGE_SIZE != 0 {
                                return Err(BuddyError::CorruptFreeList(other));
                            }

                            let other_start = other_offset / PAGE_SIZE;
                            let other_end = other_start
                                .checked_add(other_pages)
                                .ok_or(BuddyError::ArithmeticOverflow)?;

                            if other_end > pool.page_count {
                                return Err(BuddyError::CorruptFreeList(other));
                            }

                            // Two ranges overlap if each starts before
                            // the other one ends.
                            if start < other_end && other_start < end {
                                return Err(BuddyError::CorruptFreeList(other));
                            }

                            let node = self.read_node(other)?;
                            other = node.next;
                            other_visited += 1;
                        }
                    }

                    let node = self.read_node(current)?;
                    current = node.next;
                    visited += 1;
                }
            }
        }

        Ok(())
    }

    /// Build a validated snapshot of free blocks at every Buddy order.
    ///
    /// The existing `free_pages` integrity checks run first. The subsequent
    /// traversal counts list nodes and is bounded by each pool's page count,
    /// preventing an accidental infinite loop if a list is corrupt.
    pub fn stats(&self) -> Result<BuddyStats, BuddyError> {
        let free_pages = self.free_pages()?;
        let mut free_blocks_by_order = [0u64; MAX_ORDER + 1];
        let mut free_blocks = 0u64;

        for pool_index in 0..self.pool_count {
            let pool = &self.pools[pool_index];

            for order in 0..=MAX_ORDER {
                let mut current = pool.free_heads[order];
                let mut visited = 0u64;

                while current != 0 {
                    if visited >= pool.page_count {
                        return Err(BuddyError::CorruptFreeList(current));
                    }

                    free_blocks_by_order[order] = free_blocks_by_order[order]
                        .checked_add(1)
                        .ok_or(BuddyError::ArithmeticOverflow)?;
                    free_blocks = free_blocks
                        .checked_add(1)
                        .ok_or(BuddyError::ArithmeticOverflow)?;

                    let node = self.read_node(current)?;
                    current = node.next;
                    visited += 1;
                }
            }
        }

        let largest_free_order = (0..=MAX_ORDER)
            .rev()
            .find(|&order| free_blocks_by_order[order] != 0);

        // Cross-check the histogram against the allocator's validated page count.
        let mut histogram_pages = 0u64;
        for order in 0..=MAX_ORDER {
            let pages_per_block = 1u64
                .checked_shl(order as u32)
                .ok_or(BuddyError::ArithmeticOverflow)?;
            let order_pages = free_blocks_by_order[order]
                .checked_mul(pages_per_block)
                .ok_or(BuddyError::ArithmeticOverflow)?;
            histogram_pages = histogram_pages
                .checked_add(order_pages)
                .ok_or(BuddyError::ArithmeticOverflow)?;
        }

        if histogram_pages != free_pages {
            return Err(BuddyError::CorruptFreeList(0));
        }

        Ok(BuddyStats {
            free_pages,
            free_blocks,
            largest_free_order,
            free_blocks_by_order,
        })
    }

    /// Return the largest order currently available.
    pub fn largest_free_order(&self) -> Result<Option<usize>, BuddyError> {
        self.ensure_initialized()?;

        for order in (0..=MAX_ORDER).rev() {
            for pool_index in 0..self.pool_count {
                if self.pools[pool_index].free_heads[order] != 0 {
                    return Ok(Some(order));
                }
            }
        }

        Ok(None)
    }

    fn ensure_initialized(&self) -> Result<(), BuddyError> {
        if self.poisoned {
            return Err(BuddyError::InitializationPoisoned);
        }

        if !self.initialized {
            return Err(BuddyError::NotInitialized);
        }

        Ok(())
    }

    fn validate_order(order: usize) -> Result<(), BuddyError> {
        if order > MAX_ORDER {
            return Err(BuddyError::InvalidOrder);
        }

        Ok(())
    }

    /// Check alignment using the absolute physical page number.
    fn is_block_aligned(
        region_start: u64,
        local_index: u64,
        block_pages: u64,
    ) -> Result<bool, BuddyError> {
        if block_pages == 0 || !block_pages.is_power_of_two() {
            return Err(BuddyError::InvalidOrder);
        }

        let absolute_pfn = (region_start / PAGE_SIZE)
            .checked_add(local_index)
            .ok_or(BuddyError::ArithmeticOverflow)?;

        Ok(absolute_pfn % block_pages == 0)
    }

    /// Return the local index of the physical buddy for a block.
    ///
    /// Buddy relationships are calculated from absolute physical page
    /// numbers. A pool-relative XOR is incorrect when a region begins at a
    /// physical page number that is not aligned to the requested block size.
    /// `None` means the buddy lies outside this pool (or below its start).
    fn buddy_local_index(
        pool: &BuddyPool,
        local_index: u64,
        block_pages: u64,
    ) -> Result<Option<u64>, BuddyError> {
        let pool_start_pfn = pool.region_start / PAGE_SIZE;
        let absolute_pfn = pool_start_pfn
            .checked_add(local_index)
            .ok_or(BuddyError::ArithmeticOverflow)?;
        let buddy_pfn = absolute_pfn ^ block_pages;
        let Some(buddy_local) = buddy_pfn.checked_sub(pool_start_pfn) else {
            return Ok(None);
        };

        let buddy_end = buddy_local
            .checked_add(block_pages)
            .ok_or(BuddyError::ArithmeticOverflow)?;

        if buddy_end > pool.page_count {
            return Ok(None);
        }

        Ok(Some(buddy_local))
    }

    fn find_pool(&self, address: u64) -> Option<usize> {
        for index in 0..self.pool_count {
            let pool = &self.pools[index];

            let end = pool
                .region_start
                .checked_add(pool.page_count.checked_mul(PAGE_SIZE)?)?;

            if address >= pool.region_start && address < end {
                return Some(index);
            }
        }

        None
    }

    fn insert_free_run(
        &mut self,
        pool_index: usize,
        mut start: u64,
        mut remaining: u64,
    ) -> Result<(), BuddyError> {
        while remaining != 0 {
            let mut order = MAX_ORDER;

            while order > 0 {
                let block_pages = 1u64 << order;

                if block_pages <= remaining
                    && Self::is_block_aligned(
                        self.pools[pool_index].region_start,
                        start,
                        block_pages,
                    )?
                {
                    break;
                }

                order -= 1;
            }

            let block_pages = 1u64 << order;

            let address = self.pools[pool_index]
                .region_start
                .checked_add(
                    start
                        .checked_mul(PAGE_SIZE)
                        .ok_or(BuddyError::ArithmeticOverflow)?,
                )
                .ok_or(BuddyError::ArithmeticOverflow)?;

            self.insert_free_block(pool_index, order, address)?;

            start = start
                .checked_add(block_pages)
                .ok_or(BuddyError::ArithmeticOverflow)?;

            remaining = remaining
                .checked_sub(block_pages)
                .ok_or(BuddyError::ArithmeticOverflow)?;
        }

        Ok(())
    }

    fn node_pointer(&self, physical_address: u64) -> Result<*mut FreeBlockNode, BuddyError> {
        let virtual_address =
            physical_range_to_virtual(self.regions, self.hhdm_offset, physical_address, PAGE_SIZE)
                .ok_or(BuddyError::HhdmTranslationFailed(physical_address))?;

        Ok(virtual_address as *mut FreeBlockNode)
    }

    fn read_node(&self, physical_address: u64) -> Result<FreeBlockNode, BuddyError> {
        let pointer = self.node_pointer(physical_address)?;

        // SAFETY:
        // The complete physical page was validated through the HHDM.
        // The caller must ensure this address is a currently free block.
        // The allocator is currently single-core and has no concurrent
        // free-list readers or writers.
        Ok(unsafe { ptr::read(pointer) })
    }

    fn insert_free_block(
        &mut self,
        pool_index: usize,
        order: usize,
        address: u64,
    ) -> Result<(), BuddyError> {
        if order > MAX_ORDER || pool_index >= self.pool_count {
            return Err(BuddyError::InvalidOrder);
        }

        let old_head = self.pools[pool_index].free_heads[order];

        // Validate and translate every node before modifying memory.
        let new_pointer = self.node_pointer(address)?;

        let old_head_data = if old_head != 0 {
            let node = self.read_node(old_head)?;

            if node.previous != 0 {
                return Err(BuddyError::CorruptFreeList(old_head));
            }

            let pointer = self.node_pointer(old_head)?;

            Some((pointer, node))
        } else {
            None
        };

        // All validation and address translations have succeeded.
        // The following writes cannot return an allocator error.
        unsafe {
            ptr::write(
                new_pointer,
                FreeBlockNode {
                    next: old_head,
                    previous: 0,
                },
            );

            if let Some((pointer, mut node)) = old_head_data {
                node.previous = address;
                ptr::write(pointer, node);
            }
        }

        self.pools[pool_index].free_heads[order] = address;

        Ok(())
    }

    fn remove_free_block(
        &mut self,
        pool_index: usize,
        order: usize,
        address: u64,
    ) -> Result<(), BuddyError> {
        if order > MAX_ORDER || pool_index >= self.pool_count {
            return Err(BuddyError::InvalidOrder);
        }

        let node = self.read_node(address)?;

        let current_head = self.pools[pool_index].free_heads[order];

        let previous_data = if node.previous != 0 {
            if current_head == address {
                return Err(BuddyError::CorruptFreeList(address));
            }

            let previous_node = self.read_node(node.previous)?;

            if previous_node.next != address {
                return Err(BuddyError::CorruptFreeList(node.previous));
            }

            let pointer = self.node_pointer(node.previous)?;

            Some((pointer, previous_node))
        } else {
            if current_head != address {
                return Err(BuddyError::CorruptFreeList(address));
            }

            None
        };

        let next_data = if node.next != 0 {
            let next_node = self.read_node(node.next)?;

            if next_node.previous != address {
                return Err(BuddyError::CorruptFreeList(node.next));
            }

            let pointer = self.node_pointer(node.next)?;

            Some((pointer, next_node))
        } else {
            None
        };

        // Validate all translations before changing any links.
        // No fallible allocator operation remains after this point.
        unsafe {
            if let Some((pointer, mut previous_node)) = previous_data {
                previous_node.next = node.next;
                ptr::write(pointer, previous_node);
            } else {
                self.pools[pool_index].free_heads[order] = node.next;
            }

            if let Some((pointer, mut next_node)) = next_data {
                next_node.previous = node.previous;
                ptr::write(pointer, next_node);
            }
        }

        Ok(())
    }

    fn contains_free_block(
        &self,
        pool_index: usize,
        order: usize,
        address: u64,
    ) -> Result<bool, BuddyError> {
        let mut current = self.pools[pool_index].free_heads[order];
        let mut visited = 0u64;
        let maximum = self.pools[pool_index].page_count;

        while current != 0 {
            if current == address {
                return Ok(true);
            }

            let node = self.read_node(current)?;
            current = node.next;

            visited = visited
                .checked_add(1)
                .ok_or(BuddyError::ArithmeticOverflow)?;

            if visited > maximum {
                return Err(BuddyError::CorruptFreeList(current));
            }
        }

        Ok(false)
    }
}

#[cfg(test)]
mod buddy_alignment_tests {
    use super::{BuddyAllocator, BuddyPool};

    #[test]
    fn absolute_alignment_rejects_pool_relative_false_alignment() {
        let pool = BuddyPool {
            region_start: 0x1000,
            page_count: 16,
            free_heads: [0; super::MAX_ORDER + 1],
        };

        // Local index zero is aligned relative to the pool, but PFN 1 is
        // not aligned to an order-1 (two-page) physical block.
        assert!(!BuddyAllocator::is_block_aligned(pool.region_start, 0, 2,).unwrap());
        assert!(BuddyAllocator::is_block_aligned(pool.region_start, 1, 2,).unwrap());
    }

    #[test]
    fn buddy_lookup_uses_absolute_physical_page_number() {
        let pool = BuddyPool {
            region_start: 0x1000,
            page_count: 16,
            free_heads: [0; super::MAX_ORDER + 1],
        };

        // PFN 1's order-0 buddy is PFN 0, outside this pool.
        assert_eq!(
            BuddyAllocator::buddy_local_index(&pool, 0, 1).unwrap(),
            None,
        );

        // PFN 2 (local index 1) and PFN 3 (local index 2) are buddies.
        assert_eq!(
            BuddyAllocator::buddy_local_index(&pool, 1, 1).unwrap(),
            Some(2),
        );
        assert_eq!(
            BuddyAllocator::buddy_local_index(&pool, 2, 1).unwrap(),
            Some(1),
        );
    }

    #[test]
    fn buddy_lookup_rejects_buddy_beyond_pool_end() {
        let pool = BuddyPool {
            region_start: 0x2000,
            page_count: 3,
            free_heads: [0; super::MAX_ORDER + 1],
        };

        // The block at local index 2 would need a two-page buddy at
        // local index 4, which lies beyond this three-page pool.
        assert_eq!(
            BuddyAllocator::buddy_local_index(&pool, 2, 2).unwrap(),
            None,
        );
    }
}

#[cfg(test)]
mod buddy_integration_tests {
    use super::{BuddyAllocator, BuddyError, MAX_ORDER};
    use crate::memory::{
        bitmap::Bitmap,
        page_map::PageMap,
        regions::{MemoryRegion, PAGE_SIZE, RegionKind, RegionList},
        reservations::ReservationList,
    };

    // Page-aligned host memory used as simulated physical RAM.
    #[repr(align(4096))]
    struct TestMemory([u8; 4096 * 10]);

    fn make_layout(
        memory: &mut TestMemory,
    ) -> (RegionList, PageMap, ReservationList, [u8; 1], u64) {
        let base = memory.0.as_mut_ptr() as u64;
        let base_pfn = base / PAGE_SIZE;

        // Deliberately make the physical region start at an odd PFN.
        let start = if base_pfn % 2 == 0 {
            base + PAGE_SIZE
        } else {
            base
        };

        let end = start + 8 * PAGE_SIZE;

        let mut regions = RegionList::new();
        regions
            .push(MemoryRegion {
                start,
                end,
                kind: RegionKind::Usable,
            })
            .unwrap();

        let mut page_map = PageMap::new();
        assert!(page_map.build(&regions).is_some());

        let reservations = ReservationList::new();

        (regions, page_map, reservations, [0u8; 1], start)
    }

    fn make_free_bitmap(storage: &mut [u8; 1]) -> Bitmap<'_> {
        let mut bitmap = Bitmap::new(storage, 8).unwrap();

        for page in 0..8 {
            bitmap.mark_free(page).unwrap();
        }

        bitmap
    }

    #[test]
    fn initializes_odd_pfn_pool_and_reports_correct_layout() {
        let mut memory = TestMemory([0; 4096 * 10]);

        let (regions, page_map, reservations, mut storage, start) = make_layout(&mut memory);

        assert_eq!((start / PAGE_SIZE) % 2, 1);

        let mut bitmap = make_free_bitmap(&mut storage);

        let mut buddy =
            BuddyAllocator::new(&regions, &page_map, &reservations, &mut bitmap, 0).unwrap();

        buddy.initialize().unwrap();

        let stats = buddy.stats().unwrap();

        assert_eq!(stats.free_pages, 8);
        assert_eq!(stats.free_blocks, 4);
        assert_eq!(stats.largest_free_order, Some(2));

        assert_eq!(stats.free_blocks_by_order[0], 2);
        assert_eq!(stats.free_blocks_by_order[1], 1);
        assert_eq!(stats.free_blocks_by_order[2], 1);

        for order in 3..=MAX_ORDER {
            assert_eq!(stats.free_blocks_by_order[order], 0);
        }
    }

    #[test]
    fn allocates_and_frees_all_pages_then_recovers_original_layout() {
        let mut memory = TestMemory([0; 4096 * 10]);

        let (regions, page_map, reservations, mut storage, _) = make_layout(&mut memory);

        let mut bitmap = make_free_bitmap(&mut storage);

        let mut buddy =
            BuddyAllocator::new(&regions, &page_map, &reservations, &mut bitmap, 0).unwrap();

        buddy.initialize().unwrap();

        let initial = buddy.stats().unwrap();

        let mut allocations = [0u64; 8];

        for slot in &mut allocations {
            *slot = buddy.allocate(0).unwrap();
        }

        assert_eq!(buddy.free_pages().unwrap(), 0);
        assert_eq!(buddy.allocate(0), Err(BuddyError::OutOfMemory));

        for address in allocations {
            buddy.free(address, 0).unwrap();
        }

        let recovered = buddy.stats().unwrap();

        assert_eq!(recovered.free_pages, initial.free_pages);
        assert_eq!(recovered.free_blocks, initial.free_blocks);
        assert_eq!(recovered.free_blocks_by_order, initial.free_blocks_by_order);
        assert_eq!(recovered.largest_free_order, initial.largest_free_order);
    }

    #[test]
    fn order_one_allocation_can_be_freed_and_coalesced() {
        let mut memory = TestMemory([0; 4096 * 10]);

        let (regions, page_map, reservations, mut storage, _) = make_layout(&mut memory);

        let mut bitmap = make_free_bitmap(&mut storage);

        let mut buddy =
            BuddyAllocator::new(&regions, &page_map, &reservations, &mut bitmap, 0).unwrap();

        buddy.initialize().unwrap();

        let initial = buddy.stats().unwrap();

        let address = buddy.allocate(1).unwrap();

        assert_eq!(buddy.free_pages().unwrap(), 6);

        buddy.free(address, 1).unwrap();

        let recovered = buddy.stats().unwrap();

        assert_eq!(recovered.free_pages, initial.free_pages);
        assert_eq!(recovered.free_blocks_by_order, initial.free_blocks_by_order);
    }

    #[test]
    fn rejects_order_one_free_for_odd_physical_pfn() {
        let mut memory = TestMemory([0; 4096 * 10]);

        let (regions, page_map, reservations, mut storage, _) = make_layout(&mut memory);

        let mut bitmap = make_free_bitmap(&mut storage);

        let mut buddy =
            BuddyAllocator::new(&regions, &page_map, &reservations, &mut bitmap, 0).unwrap();

        buddy.initialize().unwrap();

        // The first order-0 allocation comes from the final page.
        let _first = buddy.allocate(0).unwrap();

        // The next order-0 allocation comes from the odd starting PFN.
        let odd_address = buddy.allocate(0).unwrap();

        assert_eq!((odd_address / PAGE_SIZE) % 2, 1);

        assert_eq!(
            buddy.free(odd_address, 1),
            Err(BuddyError::AddressNotAligned(odd_address))
        );

        // The failed free must not damage allocator state.
        assert_eq!(buddy.free_pages().unwrap(), 6);

        buddy.free(odd_address, 0).unwrap();

        assert_eq!(buddy.free_pages().unwrap(), 7);
    }
}

#[cfg(test)]
mod buddy_mixed_order_tests {
    use super::BuddyAllocator;
    use crate::memory::{
        bitmap::Bitmap,
        page_map::PageMap,
        regions::{MemoryRegion, PAGE_SIZE, RegionKind, RegionList},
        reservations::ReservationList,
    };

    #[repr(align(4096))]
    struct TestMemory([u8; 4096 * 10]);

    fn setup(memory: &mut TestMemory) -> (RegionList, PageMap, ReservationList, [u8; 1]) {
        let base = memory.0.as_mut_ptr() as u64;
        let start = if (base / PAGE_SIZE) % 2 == 0 {
            base + PAGE_SIZE
        } else {
            base
        };

        let mut regions = RegionList::new();

        regions
            .push(MemoryRegion {
                start,
                end: start + 8 * PAGE_SIZE,
                kind: RegionKind::Usable,
            })
            .unwrap();

        let mut page_map = PageMap::new();
        assert!(page_map.build(&regions).is_some());

        (regions, page_map, ReservationList::new(), [0u8; 1])
    }

    #[test]
    fn mixed_order_allocations_and_shuffled_frees_restore_layout() {
        let mut memory = TestMemory([0; 4096 * 10]);

        let (regions, page_map, reservations, mut storage) = setup(&mut memory);

        let mut bitmap = Bitmap::new(&mut storage, 8).unwrap();

        for page in 0..8 {
            bitmap.mark_free(page).unwrap();
        }

        let mut buddy =
            BuddyAllocator::new(&regions, &page_map, &reservations, &mut bitmap, 0).unwrap();

        buddy.initialize().unwrap();

        let initial = buddy.stats().unwrap();

        // Repeat the mixed-order cycle to exercise reuse of free-list nodes.
        for _ in 0..5 {
            let order_2 = buddy.allocate(2).unwrap();
            let order_1 = buddy.allocate(1).unwrap();
            let order_0_a = buddy.allocate(0).unwrap();
            let order_0_b = buddy.allocate(0).unwrap();

            assert_eq!(buddy.free_pages().unwrap(), 0);

            // Deliberately free in a different order from allocation.
            buddy.free(order_0_b, 0).unwrap();
            assert_eq!(buddy.free_pages().unwrap(), 1);

            buddy.free(order_2, 2).unwrap();
            assert_eq!(buddy.free_pages().unwrap(), 5);

            buddy.free(order_0_a, 0).unwrap();
            assert_eq!(buddy.free_pages().unwrap(), 6);

            buddy.free(order_1, 1).unwrap();

            let recovered = buddy.stats().unwrap();

            assert_eq!(recovered.free_pages, initial.free_pages);
            assert_eq!(recovered.free_blocks, initial.free_blocks);
            assert_eq!(recovered.free_blocks_by_order, initial.free_blocks_by_order);
            assert_eq!(recovered.largest_free_order, initial.largest_free_order);
        }
    }

    #[test]
    fn mixed_order_allocations_can_be_reused_after_full_recovery() {
        let mut memory = TestMemory([0; 4096 * 10]);

        let (regions, page_map, reservations, mut storage) = setup(&mut memory);

        let mut bitmap = Bitmap::new(&mut storage, 8).unwrap();

        for page in 0..8 {
            bitmap.mark_free(page).unwrap();
        }

        let mut buddy =
            BuddyAllocator::new(&regions, &page_map, &reservations, &mut bitmap, 0).unwrap();

        buddy.initialize().unwrap();

        for _ in 0..10 {
            let large = buddy.allocate(2).unwrap();
            let medium = buddy.allocate(1).unwrap();
            let small_a = buddy.allocate(0).unwrap();
            let small_b = buddy.allocate(0).unwrap();

            buddy.free(medium, 1).unwrap();
            buddy.free(small_a, 0).unwrap();
            buddy.free(large, 2).unwrap();
            buddy.free(small_b, 0).unwrap();

            assert_eq!(buddy.free_pages().unwrap(), 8);

            // Confirm that a large block is available again.
            let large_again = buddy.allocate(2).unwrap();
            buddy.free(large_again, 2).unwrap();

            assert_eq!(buddy.free_pages().unwrap(), 8);
        }
    }
}
