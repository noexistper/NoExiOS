
use limine::memmap;

/// NoExiOS physical memory page size.
pub const PAGE_SIZE: u64 = 4096;

/// NoExiOS reserves the first 1 MiB of physical memory.
pub const LOW_MEMORY_RESERVED_END: u64 = 0x10_0000;

/// Classification of a physical memory region.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegionKind {
    Usable,
    Reserved,
    AcpiReclaimable,
    AcpiNvs,
    BadMemory,
    BootloaderReclaimable,
    KernelModules,
    Framebuffer,
    MappedReserved,
    Unknown,
}

/// A page-aligned physical memory range.
///
/// `end` is exclusive.
#[derive(Debug, Clone, Copy)]
pub struct MemoryRegion {
    pub start: u64,
    pub end: u64,
    pub kind: RegionKind,
}

impl MemoryRegion {
    /// Size of this physical memory region.
    pub const fn size(&self) -> u64 {
        self.end - self.start
    }

    /// Number of complete pages in this region.
    pub const fn page_count(&self) -> u64 {
        self.size() / PAGE_SIZE
    }

    /// Whether this region is eligible for physical allocation.
    pub const fn is_allocatable(&self) -> bool {
        matches!(self.kind, RegionKind::Usable)
    }

    /// Whether both boundaries are page-aligned.
    pub const fn is_page_aligned(&self) -> bool {
        self.start % PAGE_SIZE == 0
            && self.end % PAGE_SIZE == 0
    }
}

/// Statistics collected during memory classification.
#[derive(Debug, Clone, Copy, Default)]
pub struct RegionStats {
    pub total_regions: u64,
    pub usable_regions: u64,
    pub reserved_regions: u64,
    pub invalid_regions: u64,
    pub usable_bytes: u64,
    pub usable_pages: u64,
}

/// Maximum number of physical memory regions NAMA can initially track.
pub const MAX_MEMORY_REGIONS: usize = 64;

/// Errors that can occur while collecting or validating memory regions.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RegionListError {
    MemoryMapUnavailable,
    CapacityExceeded,
    EmptyRegionList,
    InvalidEntry,
    InvalidRegion,
    UnalignedRegion,
    ZeroPageRegion,
    UnsortedRegions,
    OverlappingRegions,
}

/// Fixed-capacity collection of classified physical memory regions.
///
/// This structure does not use heap allocation.
#[derive(Clone, Copy)]
pub struct RegionList {
    regions: [Option<MemoryRegion>; MAX_MEMORY_REGIONS],
    len: usize,
}

impl RegionList {
    /// Create an empty region collection.
    pub const fn new() -> Self {
        Self {
            regions: [None; MAX_MEMORY_REGIONS],
            len: 0,
        }
    }

    /// Add a region to the collection.
    pub fn push(
        &mut self,
        region: MemoryRegion,
    ) -> Result<(), RegionListError> {
        if self.len >= MAX_MEMORY_REGIONS {
            return Err(RegionListError::CapacityExceeded);
        }

        self.regions[self.len] = Some(region);
        self.len += 1;

        Ok(())
    }

    /// Number of stored regions.
    pub const fn len(&self) -> usize {
        self.len
    }

    /// Check whether the collection is empty.
    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    /// Retrieve a region by index.
    pub fn get(&self, index: usize) -> Option<&MemoryRegion> {
        if index >= self.len {
            return None;
        }

        self.regions[index].as_ref()
    }

    /// Validate all regions before they are passed to an allocator.
    ///
    /// Checks:
    /// - The collection is not empty.
    /// - Every stored region has valid boundaries.
    /// - Regions are sorted by physical start address.
    /// - Regions do not overlap.
    /// - Allocatable regions are page-aligned and contain at least one page.
    pub fn validate(&self) -> Result<(), RegionListError> {
        if self.is_empty() {
            return Err(RegionListError::EmptyRegionList);
        }

        let mut previous: Option<MemoryRegion> = None;

        for index in 0..self.len {
            let region = self.regions[index]
                .as_ref()
                .ok_or(RegionListError::InvalidRegion)?;

            if region.start >= region.end {
                return Err(RegionListError::InvalidRegion);
            }

            // Check physical ordering and overlapping ranges.
            if let Some(prev) = previous {
                if region.start < prev.start {
                    return Err(RegionListError::UnsortedRegions);
                }

                if region.start < prev.end {
                    return Err(RegionListError::OverlappingRegions);
                }
            }

            // Allocatable regions must be page-aligned.
            if region.is_allocatable() {
                if !region.is_page_aligned() {
                    return Err(RegionListError::UnalignedRegion);
                }

                if region.page_count() == 0 {
                    return Err(RegionListError::ZeroPageRegion);
                }
            }

            previous = Some(*region);
        }

        Ok(())
    }
}

/// Convert Limine's memory type into a NoExiOS classification.
pub fn classify_type(memory_type: u64) -> RegionKind {
    match memory_type {
        memmap::MEMMAP_USABLE => RegionKind::Usable,
        memmap::MEMMAP_RESERVED => RegionKind::Reserved,
        memmap::MEMMAP_ACPI_RECLAIMABLE => RegionKind::AcpiReclaimable,
        memmap::MEMMAP_ACPI_NVS => RegionKind::AcpiNvs,
        memmap::MEMMAP_BAD_MEMORY => RegionKind::BadMemory,
        memmap::MEMMAP_BOOTLOADER_RECLAIMABLE => {
            RegionKind::BootloaderReclaimable
        }
        memmap::MEMMAP_EXECUTABLE_AND_MODULES => RegionKind::KernelModules,
        memmap::MEMMAP_FRAMEBUFFER => RegionKind::Framebuffer,
        memmap::MEMMAP_MAPPED_RESERVED => RegionKind::MappedReserved,
        _ => RegionKind::Unknown,
    }
}

/// Align a value upward to the next page boundary.
fn align_up(value: u64) -> Option<u64> {
    value
        .checked_add(PAGE_SIZE - 1)
        .map(|value| value & !(PAGE_SIZE - 1))
}

/// Convert a Limine entry into a safe page-aligned region.
///
/// Returns:
/// - Ok(Some(region)) for a valid region.
/// - Ok(None) for an intentionally excluded or empty region.
/// - Err(InvalidEntry) for malformed entries or arithmetic overflow.
///
/// Only explicitly usable memory is eligible for allocation.
/// The first 1 MiB of physical memory is always excluded.
pub fn from_entry(
    base: u64,
    length: u64,
    memory_type: u64,
) -> Result<Option<MemoryRegion>, RegionListError> {
    if length == 0 {
        return Ok(None);
    }

    let original_end = base
        .checked_add(length)
        .ok_or(RegionListError::InvalidEntry)?;

    let kind = classify_type(memory_type);

    if kind == RegionKind::Usable {
        let safe_base = base.max(LOW_MEMORY_RESERVED_END);

        let start = align_up(safe_base)
            .ok_or(RegionListError::InvalidEntry)?;

        let end = original_end & !(PAGE_SIZE - 1);

        if start >= end {
            return Ok(None);
        }

        return Ok(Some(MemoryRegion {
            start,
            end,
            kind,
        }));
    }

    Ok(Some(MemoryRegion {
        start: base,
        end: original_end,
        kind,
    }))
}

/// Collect classified regions from the Limine memory map.
///
/// No physical memory is allocated or modified.
#[cfg(target_os = "none")]
pub fn collect_regions() -> Result<RegionList, RegionListError> {
    let response = crate::MEMORY_MAP
        .response()
        .ok_or(RegionListError::MemoryMapUnavailable)?;

    let mut list = RegionList::new();

    for entry in response.entries() {
        let region = from_entry(
            entry.base,
            entry.length,
            entry.type_,
        )?;

        if let Some(region) = region {
            list.push(region)?;
        }
    }

    Ok(list)
}

/// Inspect and classify the Limine memory map.
///
/// This function does not allocate or modify physical memory.
#[cfg(target_os = "none")]
pub fn inspect() {
    crate::serial_write("\n====================================\n");
    crate::serial_write("       NAMA REGION CLASSIFICATION\n");
    crate::serial_write("====================================\n");

    let response = match crate::MEMORY_MAP.response() {
        Some(response) => response,
        None => {
            crate::serial_write("ERROR: Memory map unavailable.\n");
            return;
        }
    };

    let entries = response.entries();
    let mut stats = RegionStats::default();

    stats.total_regions = entries.len() as u64;

    for (index, entry) in entries.iter().enumerate() {
        let region = match from_entry(
            entry.base,
            entry.length,
            entry.type_,
        ) {
            Ok(Some(region)) => region,

            Ok(None) => continue,

            Err(_) => {
                stats.invalid_regions += 1;
                continue;
            }
        };

        if region.kind == RegionKind::Usable {
            stats.usable_regions += 1;

            stats.usable_bytes =
                match stats.usable_bytes.checked_add(region.size()) {
                    Some(value) => value,
                    None => {
                        stats.invalid_regions += 1;
                        continue;
                    }
                };

            stats.usable_pages =
                match stats.usable_pages.checked_add(region.page_count()) {
                    Some(value) => value,
                    None => {
                        stats.invalid_regions += 1;
                        continue;
                    }
                };

            crate::serial_write("[CANDIDATE ");
            crate::serial_write_u64(index as u64);
            crate::serial_write("]\n  Start: ");
            crate::serial_write_u64(region.start);
            crate::serial_write("\n  End: ");
            crate::serial_write_u64(region.end);
            crate::serial_write("\n  Pages: ");
            crate::serial_write_u64(region.page_count());
            crate::serial_write("\n\n");
        } else {
            stats.reserved_regions += 1;
        }
    }

    crate::serial_write("------------------------------------\n");
    crate::serial_write("TOTAL REGIONS: ");
    crate::serial_write_u64(stats.total_regions);
    crate::serial_write("\nUSABLE REGIONS: ");
    crate::serial_write_u64(stats.usable_regions);
    crate::serial_write("\nRESERVED REGIONS: ");
    crate::serial_write_u64(stats.reserved_regions);
    crate::serial_write("\nINVALID REGIONS: ");
    crate::serial_write_u64(stats.invalid_regions);
    crate::serial_write("\nCANDIDATE USABLE BYTES: ");
    crate::serial_write_u64(stats.usable_bytes);
    crate::serial_write("\nCANDIDATE USABLE PAGES: ");
    crate::serial_write_u64(stats.usable_pages);
    crate::serial_write("\n====================================\n");
}
