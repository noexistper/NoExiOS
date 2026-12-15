pub const PAGE_SIZE: u64 = 4096;
pub const MAX_RESERVATIONS: usize = 64;

/// Why a physical memory range must remain unavailable.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReservationReason {
    Kernel,
    Bootloader,
    Modules,
    Framebuffer,
    Firmware,
    Bitmap,
    PageTables,
    AllocatorMetadata,
    Other,
}

/// A physical memory range.
///
/// The end address is exclusive.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Reservation {
    pub start: u64,
    pub end: u64,
    pub reason: ReservationReason,
}

impl Reservation {
    /// Return the number of bytes in this reservation.
    pub const fn size(&self) -> u64 {
        self.end - self.start
    }

    /// Return the page-aligned range covered by this reservation.
    ///
    /// The start is rounded down and the end is rounded up.
    /// This conservatively protects every page touched by the range.
    pub fn covered_page_range(&self) -> Option<(u64, u64)> {
        if self.start >= self.end {
            return None;
        }

        let aligned_start = self.start - (self.start % PAGE_SIZE);
        let remainder = self.end % PAGE_SIZE;

        let aligned_end = if remainder == 0 {
            self.end
        } else {
            self.end.checked_add(PAGE_SIZE - remainder)?
        };

        Some((aligned_start, aligned_end))
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum ReservationError {
    InvalidRange,
    AddressOverflow,
    CapacityExceeded,
}

/// Fixed-capacity collection of physical memory reservations.
pub struct ReservationList {
    reservations: [Option<Reservation>; MAX_RESERVATIONS],
    len: usize,
}

impl ReservationList {
    pub const fn new() -> Self {
        Self {
            reservations: [None; MAX_RESERVATIONS],
            len: 0,
        }
    }

    /// Add a reservation using a start address and byte length.
    pub fn add(
        &mut self,
        start: u64,
        length: u64,
        reason: ReservationReason,
    ) -> Result<(), ReservationError> {
        if length == 0 {
            return Err(ReservationError::InvalidRange);
        }

        let end = start
            .checked_add(length)
            .ok_or(ReservationError::AddressOverflow)?;

        if self.len >= MAX_RESERVATIONS {
            return Err(ReservationError::CapacityExceeded);
        }

        self.reservations[self.len] = Some(Reservation { start, end, reason });

        self.len += 1;

        Ok(())
    }

    pub const fn len(&self) -> usize {
        self.len
    }

    pub const fn is_empty(&self) -> bool {
        self.len == 0
    }

    pub fn get(&self, index: usize) -> Option<&Reservation> {
        if index >= self.len {
            return None;
        }

        self.reservations[index].as_ref()
    }

    /// Find the first reservation matching the supplied reason.
    ///
    /// Returns `None` when no reservation has that reason.
    pub fn find_by_reason(&self, reason: ReservationReason) -> Option<&Reservation> {
        for index in 0..self.len {
            let reservation = self.reservations[index].as_ref()?;

            if reservation.reason == reason {
                return Some(reservation);
            }
        }

        None
    }

    /// Count reservations matching the supplied reason.
    ///
    /// This allows callers to detect missing or duplicate reservations.
    pub fn count_by_reason(&self, reason: ReservationReason) -> usize {
        let mut count = 0;

        for index in 0..self.len {
            if let Some(reservation) = self.reservations[index].as_ref() {
                if reservation.reason == reason {
                    count += 1;
                }
            }
        }

        count
    }

    /// Check that all stored reservations have valid boundaries.
    pub fn validate(&self) -> Result<(), ReservationError> {
        if self.len > MAX_RESERVATIONS {
            return Err(ReservationError::CapacityExceeded);
        }

        for index in 0..self.len {
            let reservation = self.reservations[index].ok_or(ReservationError::InvalidRange)?;

            if reservation.start >= reservation.end {
                return Err(ReservationError::InvalidRange);
            }
        }

        Ok(())
    }

    /// Check whether a physical page overlaps any reservation.
    ///
    /// The page address must be aligned to PAGE_SIZE.
    /// Any overlap reserves the entire physical page.
    pub fn is_page_reserved(&self, page_start: u64) -> Result<bool, ReservationError> {
        if page_start % PAGE_SIZE != 0 {
            return Err(ReservationError::InvalidRange);
        }

        let page_end = page_start
            .checked_add(PAGE_SIZE)
            .ok_or(ReservationError::AddressOverflow)?;

        for index in 0..self.len {
            let reservation = self.reservations[index].ok_or(ReservationError::InvalidRange)?;

            if reservation.start >= reservation.end {
                return Err(ReservationError::InvalidRange);
            }

            // Check whether the page and reservation overlap.
            if reservation.start < page_end && reservation.end > page_start {
                return Ok(true);
            }
        }

        Ok(false)
    }
}

// ==========================================
// RESERVATION LIST TESTS
// ==========================================

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn adds_valid_reservation() {
        let mut list = ReservationList::new();

        assert_eq!(list.add(0x1000, 0x2000, ReservationReason::Kernel), Ok(()));

        assert_eq!(list.len(), 1);

        let reservation = list.get(0).unwrap();

        assert_eq!(reservation.start, 0x1000);
        assert_eq!(reservation.end, 0x3000);
        assert_eq!(reservation.reason, ReservationReason::Kernel);
    }

    #[test]
    fn finds_reservation_by_reason() {
        let mut list = ReservationList::new();

        list.add(0x1000, 0x1000, ReservationReason::Kernel).unwrap();
        list.add(0x3000, 0x2000, ReservationReason::Bitmap).unwrap();

        let reservation = list.find_by_reason(ReservationReason::Bitmap).unwrap();

        assert_eq!(reservation.start, 0x3000);
        assert_eq!(reservation.end, 0x5000);
        assert_eq!(reservation.reason, ReservationReason::Bitmap);
    }

    #[test]
    fn returns_none_when_reason_is_not_found() {
        let mut list = ReservationList::new();

        list.add(0x1000, 0x1000, ReservationReason::Kernel).unwrap();

        assert!(list.find_by_reason(ReservationReason::Bitmap).is_none());
    }

    #[test]
    fn counts_reservations_by_reason() {
        let mut list = ReservationList::new();

        list.add(0x1000, 0x1000, ReservationReason::Bitmap).unwrap();
        list.add(0x3000, 0x1000, ReservationReason::Kernel).unwrap();
        list.add(0x5000, 0x1000, ReservationReason::Bitmap).unwrap();

        assert_eq!(list.count_by_reason(ReservationReason::Bitmap), 2);
        assert_eq!(list.count_by_reason(ReservationReason::Kernel), 1);
        assert_eq!(list.count_by_reason(ReservationReason::Firmware), 0);
    }

    #[test]
    fn rejects_zero_length_reservation() {
        let mut list = ReservationList::new();

        assert_eq!(
            list.add(0x1000, 0, ReservationReason::Kernel),
            Err(ReservationError::InvalidRange)
        );

        assert!(list.is_empty());
    }

    #[test]
    fn rejects_address_overflow() {
        let mut list = ReservationList::new();

        assert_eq!(
            list.add(u64::MAX - 10, 20, ReservationReason::Other),
            Err(ReservationError::AddressOverflow)
        );

        assert!(list.is_empty());
    }

    #[test]
    fn rejects_capacity_exceeded() {
        let mut list = ReservationList::new();

        for _ in 0..MAX_RESERVATIONS {
            list.add(0x1000, 0x1000, ReservationReason::Other).unwrap();
        }

        assert_eq!(
            list.add(0x2000, 0x1000, ReservationReason::Other),
            Err(ReservationError::CapacityExceeded)
        );

        assert_eq!(list.len(), MAX_RESERVATIONS);
    }

    #[test]
    fn allows_overlapping_reservations() {
        let mut list = ReservationList::new();

        list.add(0x1000, 0x3000, ReservationReason::Kernel).unwrap();
        list.add(0x2000, 0x1000, ReservationReason::Bitmap).unwrap();

        assert_eq!(list.len(), 2);
        assert_eq!(list.validate(), Ok(()));
    }

    #[test]
    fn rounds_coverage_outward_to_page_boundaries() {
        let reservation = Reservation {
            start: 0x1800,
            end: 0x2800,
            reason: ReservationReason::Kernel,
        };

        assert_eq!(reservation.covered_page_range(), Some((0x1000, 0x3000)));
    }

    #[test]
    fn preserves_already_aligned_boundaries() {
        let reservation = Reservation {
            start: 0x2000,
            end: 0x5000,
            reason: ReservationReason::Framebuffer,
        };

        assert_eq!(reservation.covered_page_range(), Some((0x2000, 0x5000)));
    }

    #[test]
    fn rejects_page_range_rounding_overflow() {
        let reservation = Reservation {
            start: u64::MAX - 10,
            end: u64::MAX,
            reason: ReservationReason::Other,
        };

        assert_eq!(reservation.covered_page_range(), None);
    }
}

// ==========================================
// PAGE RESERVATION TESTS
// ==========================================

#[cfg(test)]
mod page_reservation_tests {
    use super::*;

    #[test]
    fn detects_page_fully_inside_reservation() {
        let mut list = ReservationList::new();

        list.add(0x2000, 0x2000, ReservationReason::Kernel).unwrap();

        assert_eq!(list.is_page_reserved(0x2000), Ok(true));
        assert_eq!(list.is_page_reserved(0x3000), Ok(true));
    }

    #[test]
    fn detects_partial_page_overlap() {
        let mut list = ReservationList::new();

        list.add(0x1800, 0x100, ReservationReason::Other).unwrap();

        assert_eq!(list.is_page_reserved(0x1000), Ok(true));
        assert_eq!(list.is_page_reserved(0x2000), Ok(false));
    }

    #[test]
    fn leaves_unreserved_pages_available() {
        let mut list = ReservationList::new();

        list.add(0x3000, 0x1000, ReservationReason::Kernel).unwrap();

        assert_eq!(list.is_page_reserved(0x1000), Ok(false));
        assert_eq!(list.is_page_reserved(0x2000), Ok(false));
        assert_eq!(list.is_page_reserved(0x3000), Ok(true));
        assert_eq!(list.is_page_reserved(0x4000), Ok(false));
    }

    #[test]
    fn detects_overlapping_reservations() {
        let mut list = ReservationList::new();

        list.add(0x2000, 0x2000, ReservationReason::Kernel).unwrap();
        list.add(0x3000, 0x1000, ReservationReason::Bootloader)
            .unwrap();

        assert_eq!(list.is_page_reserved(0x3000), Ok(true));
    }

    #[test]
    fn rejects_unaligned_page_address() {
        let list = ReservationList::new();

        assert_eq!(
            list.is_page_reserved(0x1001),
            Err(ReservationError::InvalidRange)
        );
    }

    #[test]
    fn rejects_page_address_overflow() {
        let list = ReservationList::new();

        assert_eq!(
            list.is_page_reserved(u64::MAX - (PAGE_SIZE - 1)),
            Err(ReservationError::AddressOverflow)
        );
    }
}
