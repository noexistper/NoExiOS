use crate::memory::{
    buddy::{BuddyAllocator, BuddyError},
    ownership::{AllocationRecord, MemoryOwner, MemoryPurpose, OwnershipError, OwnershipRegistry},
};

/// Errors from ownership-aware Buddy Allocator operations.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ManagedAllocationError {
    Buddy(BuddyError),
    Ownership(OwnershipError),

    /// Registration failed and returning the physical block to Buddy
    /// also failed. Both errors are retained for diagnosis.
    RollbackFailed {
        registration_error: OwnershipError,
        rollback_error: BuddyError,
    },

    /// Physical memory was released, but metadata removal failed.
    /// This indicates an internal consistency problem.
    RegistryCommitFailed(OwnershipError),
}

/// Combined live statistics for the managed physical-memory allocator.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ManagedMemoryStats {
    pub free_pages: u64,
    pub allocated_pages: u64,
    pub allocation_count: usize,
    pub available_records: usize,
    pub free_blocks: u64,
    pub largest_free_order: Option<usize>,
    pub free_blocks_by_order: [u64; crate::memory::buddy::MAX_ORDER + 1],
}

/// Ownership-aware interface to the physical Buddy Allocator.
///
/// The registry and Buddy Allocator must not be used independently
/// for allocations managed through this interface.
pub struct ManagedBuddy<'b, 'a, 'storage, const N: usize> {
    buddy: &'b mut BuddyAllocator<'a, 'storage>,
    registry: &'b mut OwnershipRegistry<N>,
}

impl<'b, 'a, 'storage, const N: usize> ManagedBuddy<'b, 'a, 'storage, N> {
    pub fn new(
        buddy: &'b mut BuddyAllocator<'a, 'storage>,
        registry: &'b mut OwnershipRegistry<N>,
    ) -> Self {
        Self { buddy, registry }
    }

    /// Allocate physical memory and register its owner and purpose.
    ///
    /// Registry capacity is checked before physical allocation.
    pub fn allocate(
        &mut self,
        order: usize,
        owner: MemoryOwner,
        purpose: MemoryPurpose,
    ) -> Result<AllocationRecord, ManagedAllocationError> {
        if self.registry.is_full() {
            return Err(ManagedAllocationError::Ownership(
                OwnershipError::CapacityExhausted,
            ));
        }

        let physical_address = self
            .buddy
            .allocate(order)
            .map_err(ManagedAllocationError::Buddy)?;

        let id = match self
            .registry
            .register(physical_address, order, owner, purpose)
        {
            Ok(id) => id,

            Err(registration_error) => {
                return match self.buddy.free(physical_address, order) {
                    Ok(()) => Err(ManagedAllocationError::Ownership(registration_error)),

                    Err(rollback_error) => Err(ManagedAllocationError::RollbackFailed {
                        registration_error,
                        rollback_error,
                    }),
                };
            }
        };

        self.registry
            .get(id)
            .copied()
            .ok_or(ManagedAllocationError::RegistryCommitFailed(
                OwnershipError::AllocationNotFound,
            ))
    }

    /// Release a managed allocation.
    ///
    /// The owner and allocation ID must match the original record.
    /// Metadata is removed only after Buddy successfully frees the block.
    pub fn release(
        &mut self,
        id: u64,
        physical_address: u64,
        owner: MemoryOwner,
    ) -> Result<AllocationRecord, ManagedAllocationError> {
        let record = self
            .registry
            .validate_release(id, physical_address, owner)
            .map_err(ManagedAllocationError::Ownership)?;

        self.buddy
            .free(record.physical_address, record.order)
            .map_err(ManagedAllocationError::Buddy)?;

        self.registry
            .complete_release(id, physical_address, owner)
            .map_err(ManagedAllocationError::RegistryCommitFailed)
    }

    /// Number of active ownership records.
    pub fn allocation_count(&self) -> usize {
        self.registry.len()
    }

    /// Available metadata slots.
    pub fn available_records(&self) -> usize {
        self.registry.capacity() - self.registry.len()
    }

    /// Return a consistent snapshot of free-space and ownership metadata.
    pub fn stats(&self) -> Result<ManagedMemoryStats, ManagedAllocationError> {
        let buddy_stats = self.buddy.stats().map_err(ManagedAllocationError::Buddy)?;

        let mut allocated_pages = 0u64;
        for record in self.registry.records() {
            let pages = record
                .page_count()
                .ok_or(ManagedAllocationError::Ownership(
                    OwnershipError::ArithmeticOverflow,
                ))?;
            allocated_pages =
                allocated_pages
                    .checked_add(pages)
                    .ok_or(ManagedAllocationError::Ownership(
                        OwnershipError::ArithmeticOverflow,
                    ))?;
        }

        Ok(ManagedMemoryStats {
            free_pages: buddy_stats.free_pages,
            allocated_pages,
            allocation_count: self.registry.len(),
            available_records: self.registry.capacity() - self.registry.len(),
            free_blocks: buddy_stats.free_blocks,
            largest_free_order: buddy_stats.largest_free_order,
            free_blocks_by_order: buddy_stats.free_blocks_by_order,
        })
    }

    /// Iterate over active ownership records without allocating memory.
    pub fn allocation_records(&self) -> impl Iterator<Item = &AllocationRecord> {
        self.registry.records()
    }

    /// Current number of free physical pages.
    pub fn free_pages(&self) -> Result<u64, BuddyError> {
        self.buddy.free_pages()
    }
}
