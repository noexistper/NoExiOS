use crate::memory::buddy::MAX_ORDER;
use crate::memory::regions::PAGE_SIZE;

/// Identifies which kernel subsystem or process owns an allocation.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemoryOwner {
    Kernel,
    MemoryManager,
    Process(u64),
    Driver(u32),
    Bootloader,
}

/// Describes why a physical memory block was allocated.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MemoryPurpose {
    KernelImage,
    KernelStack,
    PageTable,
    Heap,
    UserMemory,
    DriverMemory,
    General,
}

/// One active physical memory allocation record.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct AllocationRecord {
    pub id: u64,
    pub physical_address: u64,
    pub order: usize,
    pub owner: MemoryOwner,
    pub purpose: MemoryPurpose,
}

impl AllocationRecord {
    /// Number of physical pages represented by this allocation.
    pub fn page_count(&self) -> Option<u64> {
        1u64.checked_shl(self.order as u32)
    }

    /// Total allocation size in bytes.
    pub fn size_bytes(&self) -> Option<u64> {
        self.page_count()?.checked_mul(PAGE_SIZE)
    }

    /// Exclusive end address of the allocation.
    pub fn end_address(&self) -> Option<u64> {
        self.physical_address.checked_add(self.size_bytes()?)
    }
}

/// Errors returned by the ownership registry.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OwnershipError {
    InvalidOrder,
    InvalidAddress,
    ArithmeticOverflow,
    CapacityExhausted,
    AllocationIdExhausted,
    DuplicateAllocation,
    OverlappingAllocation,
    AllocationNotFound,
    AddressMismatch,
    OwnerMismatch,
}

/// Fixed-capacity allocation ownership registry.
///
/// This registry does not allocate physical memory and does not use
/// the heap. It records allocations made by the physical allocator.
pub struct OwnershipRegistry<const N: usize> {
    records: [Option<AllocationRecord>; N],
    count: usize,
    next_id: u64,
}

impl<const N: usize> OwnershipRegistry<N> {
    /// Create an empty registry.
    pub const fn new() -> Self {
        Self {
            records: [None; N],
            count: 0,
            next_id: 1,
        }
    }

    /// Register a physical allocation and return its unique ID.
    pub fn register(
        &mut self,
        physical_address: u64,
        order: usize,
        owner: MemoryOwner,
        purpose: MemoryPurpose,
    ) -> Result<u64, OwnershipError> {
        if order > MAX_ORDER {
            return Err(OwnershipError::InvalidOrder);
        }

        if physical_address % PAGE_SIZE != 0 {
            return Err(OwnershipError::InvalidAddress);
        }

        let page_count = 1u64
            .checked_shl(order as u32)
            .ok_or(OwnershipError::ArithmeticOverflow)?;

        let size = page_count
            .checked_mul(PAGE_SIZE)
            .ok_or(OwnershipError::ArithmeticOverflow)?;

        let end = physical_address
            .checked_add(size)
            .ok_or(OwnershipError::ArithmeticOverflow)?;

        // Check for duplicate or overlapping active allocations.
        for record in self.records.iter().flatten() {
            if record.physical_address == physical_address {
                return Err(OwnershipError::DuplicateAllocation);
            }

            let existing_end = record
                .end_address()
                .ok_or(OwnershipError::ArithmeticOverflow)?;

            if physical_address < existing_end && record.physical_address < end {
                return Err(OwnershipError::OverlappingAllocation);
            }
        }

        let slot = self
            .records
            .iter()
            .position(Option::is_none)
            .ok_or(OwnershipError::CapacityExhausted)?;

        let id = self.next_id;

        let next_id = id
            .checked_add(1)
            .ok_or(OwnershipError::AllocationIdExhausted)?;

        let record = AllocationRecord {
            id,
            physical_address,
            order,
            owner,
            purpose,
        };

        self.records[slot] = Some(record);
        self.count += 1;
        self.next_id = next_id;

        Ok(id)
    }

    /// Iterate over the currently active allocation records.
    ///
    /// The iterator borrows the registry and performs no allocation.
    pub fn records(&self) -> impl Iterator<Item = &AllocationRecord> {
        self.records.iter().filter_map(Option::as_ref)
    }

    /// Find an allocation by its unique ID.
    pub fn get(&self, id: u64) -> Option<&AllocationRecord> {
        self.records.iter().flatten().find(|record| record.id == id)
    }

    /// Validate that a caller is allowed to release an allocation.
    ///
    /// This method does not remove the record or free physical memory.
    pub fn validate_release(
        &self,
        id: u64,
        physical_address: u64,
        owner: MemoryOwner,
    ) -> Result<AllocationRecord, OwnershipError> {
        let record = self
            .get(id)
            .copied()
            .ok_or(OwnershipError::AllocationNotFound)?;

        if record.physical_address != physical_address {
            return Err(OwnershipError::AddressMismatch);
        }

        if record.owner != owner {
            return Err(OwnershipError::OwnerMismatch);
        }

        Ok(record)
    }

    /// Remove a record after the physical allocation has been freed.
    ///
    /// The caller must first successfully free the corresponding block
    /// through the physical allocator.
    pub fn complete_release(
        &mut self,
        id: u64,
        physical_address: u64,
        owner: MemoryOwner,
    ) -> Result<AllocationRecord, OwnershipError> {
        let record = self.validate_release(id, physical_address, owner)?;

        let slot = self
            .records
            .iter()
            .position(|entry| entry.map(|item| item.id) == Some(id))
            .ok_or(OwnershipError::AllocationNotFound)?;

        self.records[slot] = None;
        self.count -= 1;

        Ok(record)
    }

    /// Number of currently registered allocations.
    pub const fn len(&self) -> usize {
        self.count
    }

    /// Maximum number of allocations this registry can track.
    pub const fn capacity(&self) -> usize {
        N
    }

    /// Whether the registry contains no active allocations.
    pub const fn is_empty(&self) -> bool {
        self.count == 0
    }

    /// Whether the registry has reached its capacity.
    pub const fn is_full(&self) -> bool {
        self.count == N
    }
}

impl<const N: usize> Default for OwnershipRegistry<N> {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    type TestRegistry = OwnershipRegistry<4>;

    #[test]
    fn registers_allocation() {
        let mut registry = TestRegistry::new();

        let id = registry
            .register(0x100000, 0, MemoryOwner::Kernel, MemoryPurpose::KernelStack)
            .unwrap();

        assert_eq!(id, 1);
        assert_eq!(registry.len(), 1);

        let record = registry.get(id).unwrap();

        assert_eq!(record.physical_address, 0x100000);
        assert_eq!(record.order, 0);
        assert_eq!(record.owner, MemoryOwner::Kernel);
        assert_eq!(record.purpose, MemoryPurpose::KernelStack);
    }

    #[test]
    fn allocation_ids_are_unique() {
        let mut registry = TestRegistry::new();

        let first = registry
            .register(0x100000, 0, MemoryOwner::Kernel, MemoryPurpose::Heap)
            .unwrap();

        let second = registry
            .register(
                0x200000,
                0,
                MemoryOwner::Driver(1),
                MemoryPurpose::DriverMemory,
            )
            .unwrap();

        assert_ne!(first, second);
        assert_eq!(first, 1);
        assert_eq!(second, 2);
    }

    #[test]
    fn rejects_duplicate_allocation() {
        let mut registry = TestRegistry::new();

        registry
            .register(0x100000, 1, MemoryOwner::Kernel, MemoryPurpose::Heap)
            .unwrap();

        let result = registry.register(0x100000, 1, MemoryOwner::Kernel, MemoryPurpose::Heap);

        assert_eq!(result, Err(OwnershipError::DuplicateAllocation));

        assert_eq!(registry.len(), 1);
    }

    #[test]
    fn rejects_overlapping_allocations() {
        let mut registry = TestRegistry::new();

        registry
            .register(0x100000, 2, MemoryOwner::Kernel, MemoryPurpose::Heap)
            .unwrap();

        // First allocation occupies 0x100000..0x104000.
        let result = registry.register(
            0x102000,
            0,
            MemoryOwner::Driver(1),
            MemoryPurpose::DriverMemory,
        );

        assert_eq!(result, Err(OwnershipError::OverlappingAllocation));
    }

    #[test]
    fn allows_adjacent_allocations() {
        let mut registry = TestRegistry::new();

        registry
            .register(0x100000, 1, MemoryOwner::Kernel, MemoryPurpose::Heap)
            .unwrap();

        let result = registry.register(
            0x102000,
            0,
            MemoryOwner::Driver(1),
            MemoryPurpose::DriverMemory,
        );

        assert!(result.is_ok());
        assert_eq!(registry.len(), 2);
    }

    #[test]
    fn rejects_unaligned_address() {
        let mut registry = TestRegistry::new();

        let result = registry.register(0x100001, 0, MemoryOwner::Kernel, MemoryPurpose::Heap);

        assert_eq!(result, Err(OwnershipError::InvalidAddress));
    }

    #[test]
    fn rejects_invalid_order() {
        let mut registry = TestRegistry::new();

        let result = registry.register(
            0x100000,
            MAX_ORDER + 1,
            MemoryOwner::Kernel,
            MemoryPurpose::Heap,
        );

        assert_eq!(result, Err(OwnershipError::InvalidOrder));
    }

    #[test]
    fn rejects_address_overflow() {
        let mut registry = TestRegistry::new();

        let result = registry.register(
            u64::MAX - 0xFFF,
            1,
            MemoryOwner::Kernel,
            MemoryPurpose::Heap,
        );

        assert_eq!(result, Err(OwnershipError::ArithmeticOverflow));
    }

    #[test]
    fn rejects_capacity_exhaustion() {
        let mut registry = TestRegistry::new();

        for index in 0..4 {
            registry
                .register(
                    0x100000 + index * 0x1000,
                    0,
                    MemoryOwner::Kernel,
                    MemoryPurpose::General,
                )
                .unwrap();
        }

        let result = registry.register(0x200000, 0, MemoryOwner::Kernel, MemoryPurpose::General);

        assert_eq!(result, Err(OwnershipError::CapacityExhausted));

        assert_eq!(registry.len(), 4);
        assert!(registry.is_full());
    }

    #[test]
    fn rejects_release_with_wrong_address() {
        let mut registry = TestRegistry::new();

        let id = registry
            .register(0x100000, 0, MemoryOwner::Kernel, MemoryPurpose::Heap)
            .unwrap();

        let result = registry.validate_release(id, 0x200000, MemoryOwner::Kernel);

        assert_eq!(result, Err(OwnershipError::AddressMismatch));
    }

    #[test]
    fn rejects_release_with_wrong_owner() {
        let mut registry = TestRegistry::new();

        let id = registry
            .register(0x100000, 0, MemoryOwner::Kernel, MemoryPurpose::Heap)
            .unwrap();

        let result = registry.validate_release(id, 0x100000, MemoryOwner::Driver(1));

        assert_eq!(result, Err(OwnershipError::OwnerMismatch));
    }

    #[test]
    fn release_validation_does_not_remove_record() {
        let mut registry = TestRegistry::new();

        let id = registry
            .register(0x100000, 0, MemoryOwner::Kernel, MemoryPurpose::Heap)
            .unwrap();

        registry
            .validate_release(id, 0x100000, MemoryOwner::Kernel)
            .unwrap();

        assert_eq!(registry.len(), 1);
        assert!(registry.get(id).is_some());
    }

    #[test]
    fn complete_release_removes_record() {
        let mut registry = TestRegistry::new();

        let id = registry
            .register(0x100000, 1, MemoryOwner::Kernel, MemoryPurpose::Heap)
            .unwrap();

        let released = registry
            .complete_release(id, 0x100000, MemoryOwner::Kernel)
            .unwrap();

        assert_eq!(released.id, id);
        assert_eq!(released.order, 1);
        assert_eq!(registry.len(), 0);
        assert!(registry.is_empty());
        assert!(registry.get(id).is_none());
    }

    #[test]
    fn released_slot_can_be_reused() {
        let mut registry = TestRegistry::new();

        let first = registry
            .register(0x100000, 0, MemoryOwner::Kernel, MemoryPurpose::Heap)
            .unwrap();

        registry
            .complete_release(first, 0x100000, MemoryOwner::Kernel)
            .unwrap();

        let second = registry
            .register(
                0x200000,
                0,
                MemoryOwner::Driver(1),
                MemoryPurpose::DriverMemory,
            )
            .unwrap();

        assert_ne!(first, second);
        assert_eq!(registry.len(), 1);
    }

    #[test]
    fn rejects_unknown_allocation_id() {
        let registry = TestRegistry::new();

        let result = registry.validate_release(999, 0x100000, MemoryOwner::Kernel);

        assert_eq!(result, Err(OwnershipError::AllocationNotFound));
    }

    #[test]
    fn reports_allocation_size_correctly() {
        let record = AllocationRecord {
            id: 1,
            physical_address: 0x100000,
            order: 2,
            owner: MemoryOwner::Kernel,
            purpose: MemoryPurpose::Heap,
        };

        assert_eq!(record.page_count(), Some(4));
        assert_eq!(record.size_bytes(), Some(16384));
        assert_eq!(record.end_address(), Some(0x104000));
    }
}
