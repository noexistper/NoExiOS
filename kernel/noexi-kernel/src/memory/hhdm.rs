
use crate::memory::regions::{RegionList, PAGE_SIZE};

/// Safely calculate an HHDM virtual address for a physical range.
///
/// The complete physical range must:
/// - Be non-empty.
/// - Be page-aligned.
/// - Fit inside one validated usable memory region.
/// - Not overflow during address calculations.
///
/// This function calculates an address only.
/// It does not dereference or modify physical memory.
pub fn physical_range_to_virtual(
    regions: &RegionList,
    hhdm_offset: u64,
    physical_start: u64,
    length: u64,
) -> Option<usize> {
    if length == 0 {
        return None;
    }

    if hhdm_offset % PAGE_SIZE != 0 {
        return None;
    }

    if physical_start % PAGE_SIZE != 0 {
        return None;
    }

    if length % PAGE_SIZE != 0 {
        return None;
    }

    let physical_end = physical_start.checked_add(length)?;

    // Require the entire range to fit inside one usable region.
    let mut contained_in_usable_region = false;

    for index in 0..regions.len() {
        let region = regions.get(index)?;

        if region.is_allocatable()
            && physical_start >= region.start
            && physical_end <= region.end
        {
            contained_in_usable_region = true;
            break;
        }
    }

    if !contained_in_usable_region {
        return None;
    }

    let virtual_start = hhdm_offset.checked_add(physical_start)?;
    let virtual_end = virtual_start.checked_add(length)?;

    // Ensure both boundaries fit the current architecture's pointer width.
    let _ = usize::try_from(virtual_start).ok()?;
    let _ = usize::try_from(virtual_end).ok()?;

    Some(virtual_start as usize)
}
