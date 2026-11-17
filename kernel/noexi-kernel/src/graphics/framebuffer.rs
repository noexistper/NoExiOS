
use limine::framebuffer::Framebuffer;

pub struct DisplayInfo {
    pub width: u64,
    pub height: u64,
    pub pitch: u64,
    pub bpp: u16,
    pub red_mask_shift: u8,
    pub green_mask_shift: u8,
    pub blue_mask_shift: u8,
}

pub struct FramebufferWriter {
    address: *mut u8,
    memory_size: usize,
    info: DisplayInfo,
}

impl FramebufferWriter {
    /// Create a framebuffer writer from Limine's framebuffer.
    pub fn new(framebuffer: &'static Framebuffer) -> Option<Self> {
        // Initially support 32-bit RGB only.
        if framebuffer.bpp != 32 {
            return None;
        }

        if framebuffer.memory_model != 1 {
            return None;
        }

        if framebuffer.width == 0 || framebuffer.height == 0 {
            return None;
        }

        // Validate the colour channel layout.
        if framebuffer.red_mask_size != 8
            || framebuffer.green_mask_size != 8
            || framebuffer.blue_mask_size != 8
        {
            return None;
        }

        if framebuffer.red_mask_shift > 24
            || framebuffer.green_mask_shift > 24
            || framebuffer.blue_mask_shift > 24
        {
            return None;
        }

        // Ensure the framebuffer pitch can hold every pixel.
        let minimum_pitch = framebuffer.width.checked_mul(4)?;

        if framebuffer.pitch < minimum_pitch {
            return None;
        }

        // Calculate framebuffer memory size safely.
        let memory_size_u64 =
            framebuffer.height.checked_mul(framebuffer.pitch)?;

        let memory_size = usize::try_from(memory_size_u64).ok()?;

        // Obtain framebuffer memory address.
        let address = framebuffer.address() as *mut u8;

        if address.is_null() {
            return None;
        }

        Some(Self {
            address,
            memory_size,
            info: DisplayInfo {
                width: framebuffer.width,
                height: framebuffer.height,
                pitch: framebuffer.pitch,
                bpp: framebuffer.bpp,
                red_mask_shift: framebuffer.red_mask_shift,
                green_mask_shift: framebuffer.green_mask_shift,
                blue_mask_shift: framebuffer.blue_mask_shift,
            },
        })
    }

    /// Return display information.
    pub fn info(&self) -> &DisplayInfo {
        &self.info
    }

    /// Draw one pixel.
    pub fn draw_pixel(
        &mut self,
        x: u64,
        y: u64,
        red: u8,
        green: u8,
        blue: u8,
    ) {
        if x >= self.info.width || y >= self.info.height {
            return;
        }

        let offset = match y
            .checked_mul(self.info.pitch)
            .and_then(|value| x.checked_mul(4)
                .and_then(|x_offset| value.checked_add(x_offset)))
        {
            Some(offset) => match usize::try_from(offset) {
                Ok(offset) => offset,
                Err(_) => return,
            },
            None => return,
        };

        // Ensure the complete pixel fits in framebuffer memory.
        if offset.checked_add(4).is_none_or(|end| end > self.memory_size) {
            return;
        }

        let pixel_value =
            ((red as u32) << self.info.red_mask_shift)
            | ((green as u32) << self.info.green_mask_shift)
            | ((blue as u32) << self.info.blue_mask_shift);

        let bytes = pixel_value.to_ne_bytes();

        unsafe {
            let pixel = self.address.add(offset);

            for (index, byte) in bytes.iter().enumerate() {
                pixel.add(index).write_volatile(*byte);
            }
        }
    }


    /// Draw a filled rectangle.
    pub fn draw_rect(
        &mut self,
        x: u64,
        y: u64,
        width: u64,
        height: u64,
        red: u8,
        green: u8,
        blue: u8,
    ) {
        let end_x = x.saturating_add(width).min(self.info.width);
        let end_y = y.saturating_add(height).min(self.info.height);

        if x >= self.info.width || y >= self.info.height {
            return;
        }

        for pixel_y in y..end_y {
            for pixel_x in x..end_x {
                self.draw_pixel(pixel_x, pixel_y, red, green, blue);
            }
        }
    }

    /// Fill the entire display with one colour.
    pub fn clear_screen(
        &mut self,
        red: u8,
        green: u8,
        blue: u8,
    ) {
        for y in 0..self.info.height {
            for x in 0..self.info.width {
                self.draw_pixel(x, y, red, green, blue);
            }
        }
    }
}
