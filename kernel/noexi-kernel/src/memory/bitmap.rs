
/// NAMA physical memory bitmap.
///
/// Each bit represents one physical memory page:
/// 0 = free
/// 1 = reserved or allocated
///
/// This implementation only manages bitmap storage.
/// It does not access physical memory.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BitmapError {
    InvalidCapacity,
    StorageTooSmall,
    PageIndexOutOfRange,
    PageCountMismatch,
}

/// Bitmap for tracking physical memory pages.
pub struct Bitmap<'a> {
    storage: &'a mut [u8],
    page_count: usize,
}

impl<'a> Bitmap<'a> {
    /// Calculate the number of bytes required for a given page count.
    pub fn required_bytes(page_count: u64) -> Option<usize> {
        let pages = usize::try_from(page_count).ok()?;

        pages.checked_add(7).map(|value| value / 8)
    }

    /// Initialise a bitmap.
    ///
    /// All pages start reserved for safety.
    pub fn new(
        storage: &'a mut [u8],
        page_count: u64,
    ) -> Result<Self, BitmapError> {
        let pages = usize::try_from(page_count)
            .map_err(|_| BitmapError::InvalidCapacity)?;

        if pages == 0 {
            return Err(BitmapError::InvalidCapacity);
        }

        let required = Self::required_bytes(page_count)
            .ok_or(BitmapError::InvalidCapacity)?;

        if storage.len() < required {
            return Err(BitmapError::StorageTooSmall);
        }

        // Initially reserve every page.
        storage[..required].fill(0xFF);

        Ok(Self {
            storage,
            page_count: pages,
        })
    }

    /// Return the number of pages tracked.
    pub fn page_count(&self) -> usize {
        self.page_count
    }

    /// Return the bitmap storage size in bytes.
    pub fn storage_size(&self) -> usize {
        self.page_count / 8
            + usize::from(self.page_count % 8 != 0)
    }

    /// Copy the complete allocation state from another bitmap.
    ///
    /// Both bitmaps must track the same number of pages.
    pub fn copy_from(
        &mut self,
        source: &Bitmap<'_>,
    ) -> Result<(), BitmapError> {
        if self.page_count != source.page_count {
            return Err(BitmapError::PageCountMismatch);
        }

        let required = self.storage_size();

        self.storage[..required]
            .copy_from_slice(&source.storage[..required]);

        Ok(())
    }

    /// Mark a page as free.
    pub fn mark_free(
        &mut self,
        page_index: usize,
    ) -> Result<(), BitmapError> {
        if page_index >= self.page_count {
            return Err(BitmapError::PageIndexOutOfRange);
        }

        let byte_index = page_index / 8;
        let bit_index = page_index % 8;
        let mask = 1u8 << bit_index;

        self.storage[byte_index] &= !mask;

        Ok(())
    }

    /// Mark a page as reserved or allocated.
    pub fn mark_used(
        &mut self,
        page_index: usize,
    ) -> Result<(), BitmapError> {
        if page_index >= self.page_count {
            return Err(BitmapError::PageIndexOutOfRange);
        }

        let byte_index = page_index / 8;
        let bit_index = page_index % 8;
        let mask = 1u8 << bit_index;

        self.storage[byte_index] |= mask;

        Ok(())
    }

    /// Check whether a page is free.
    pub fn is_free(
        &self,
        page_index: usize,
    ) -> Result<bool, BitmapError> {
        if page_index >= self.page_count {
            return Err(BitmapError::PageIndexOutOfRange);
        }

        let byte_index = page_index / 8;
        let bit_index = page_index % 8;
        let mask = 1u8 << bit_index;

        Ok((self.storage[byte_index] & mask) == 0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bitmap_starts_reserved() {
        let mut storage = [0u8; 2];
        let bitmap = Bitmap::new(&mut storage, 16).unwrap();

        for page in 0..16 {
            assert_eq!(bitmap.is_free(page), Ok(false));
        }
    }

    #[test]
    fn bitmap_can_free_and_reserve_pages() {
        let mut storage = [0u8; 2];
        let mut bitmap = Bitmap::new(&mut storage, 16).unwrap();

        assert_eq!(bitmap.is_free(5), Ok(false));

        bitmap.mark_free(5).unwrap();
        assert_eq!(bitmap.is_free(5), Ok(true));

        bitmap.mark_used(5).unwrap();
        assert_eq!(bitmap.is_free(5), Ok(false));
    }

    #[test]
    fn bitmap_rejects_invalid_page() {
        let mut storage = [0u8; 1];
        let mut bitmap = Bitmap::new(&mut storage, 8).unwrap();

        assert_eq!(
            bitmap.mark_free(8),
            Err(BitmapError::PageIndexOutOfRange)
        );

        assert_eq!(
            bitmap.is_free(8),
            Err(BitmapError::PageIndexOutOfRange)
        );
    }

    #[test]
    fn bitmap_calculates_storage_size() {
        assert_eq!(Bitmap::required_bytes(8), Some(1));
        assert_eq!(Bitmap::required_bytes(9), Some(2));
        assert_eq!(Bitmap::required_bytes(16), Some(2));
        assert_eq!(Bitmap::required_bytes(17), Some(3));
    }

    #[test]
    fn bitmap_can_copy_allocation_state() {
        let mut source_storage = [0u8; 2];
        let mut target_storage = [0u8; 2];

        let mut source = Bitmap::new(&mut source_storage, 16).unwrap();

        source.mark_free(2).unwrap();
        source.mark_free(7).unwrap();
        source.mark_free(12).unwrap();

        let mut target = Bitmap::new(&mut target_storage, 16).unwrap();

        target.copy_from(&source).unwrap();

        for page in 0..16 {
            assert_eq!(
                target.is_free(page),
                source.is_free(page)
            );
        }
    }

    #[test]
    fn bitmap_rejects_copy_with_different_page_count() {
        let mut source_storage = [0u8; 2];
        let mut target_storage = [0u8; 1];

        let source = Bitmap::new(&mut source_storage, 16).unwrap();
        let mut target = Bitmap::new(&mut target_storage, 8).unwrap();

        assert_eq!(
            target.copy_from(&source),
            Err(BitmapError::PageCountMismatch)
        );
    }
}
