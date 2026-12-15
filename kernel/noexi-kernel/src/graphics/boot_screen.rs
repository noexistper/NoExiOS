use super::font::Font;
use super::framebuffer::FramebufferWriter;

pub struct BootScreen;

impl BootScreen {
    // ======================================
    // MAIN BOOT MANAGER
    // ======================================

    pub fn draw(display: &mut FramebufferWriter, selected: usize) {
        let navy = (3, 12, 29);
        let white = (240, 248, 255);
        let cyan = (65, 190, 255);
        let muted = (145, 180, 210);
        let red = (235, 55, 55);
        let green = (45, 220, 100);

        display.clear_screen(navy.0, navy.1, navy.2);

        Self::outline(display, 22, 22, 1236, 756, cyan, 2);

        Self::text(display, 455, 90, "NOEXIOS", 6, white);

        Self::text(display, 430, 180, "KERNEL BOOT MANAGER", 2, white);

        display.draw_rect(340, 200, 65, 2, cyan.0, cyan.1, cyan.2);
        display.draw_rect(875, 200, 65, 2, cyan.0, cyan.1, cyan.2);

        // Main menu options.
        Self::menu_button(
            display,
            135,
            275,
            700,
            76,
            "BOOT NOEXIOS DEFAULT",
            white,
            selected == 0,
        );

        Self::menu_button(
            display,
            135,
            365,
            700,
            76,
            "ADVANCED OPTIONS",
            cyan,
            selected == 1,
        );

        Self::menu_button(
            display,
            135,
            455,
            700,
            76,
            "SYSTEM RECOVERY",
            red,
            selected == 2,
        );

        Self::menu_button(
            display,
            135,
            545,
            700,
            76,
            "KERNEL DEBUG VERBOSE",
            green,
            selected == 3,
        );

        // System information panel.
        display.draw_rect(870, 285, 2, 340, cyan.0, cyan.1, cyan.2);

        Self::text(display, 915, 290, "SYSTEM INFORMATION", 2, cyan);

        display.draw_rect(915, 322, 260, 2, cyan.0, cyan.1, cyan.2);

        Self::text(display, 915, 350, "KERNEL", 2, white);
        Self::text(display, 915, 385, "NOEXI KERNEL", 2, muted);

        Self::text(display, 915, 430, "VERSION", 2, white);
        Self::text(display, 915, 465, "0.1", 2, muted);

        Self::text(display, 915, 510, "ARCH", 2, white);
        Self::text(display, 915, 545, "X86_64", 2, muted);

        Self::text(display, 915, 590, "BUILD ALPHA", 2, muted);

        display.draw_rect(915, 630, 260, 2, cyan.0, cyan.1, cyan.2);

        Self::text(display, 940, 655, "NOEXIOS", 3, white);
        Self::text(display, 950, 695, "RESEARCH OS", 1, muted);

        Self::draw_wave(display, cyan);

        Self::text(display, 205, 730, "UP DOWN SELECT", 2, white);
        Self::text(display, 480, 730, "ENTER BOOT", 2, white);
        Self::text(display, 710, 730, "E EDIT", 2, white);
        Self::text(display, 865, 730, "R RECOVERY", 2, white);
        Self::text(display, 1080, 730, "ESC EXIT", 2, white);
    }

    // ======================================
    // ADVANCED OPTIONS SCREEN
    // ======================================

    pub fn draw_advanced(display: &mut FramebufferWriter, selected: usize) {
        let navy = (3, 12, 29);
        let white = (240, 248, 255);
        let cyan = (65, 190, 255);
        let muted = (145, 180, 210);
        let red = (235, 55, 55);
        let green = (45, 220, 100);

        display.clear_screen(navy.0, navy.1, navy.2);

        Self::outline(display, 22, 22, 1236, 756, cyan, 2);

        Self::text(display, 455, 90, "NOEXIOS", 6, white);

        Self::text(display, 440, 180, "ADVANCED OPTIONS", 2, white);

        display.draw_rect(340, 200, 65, 2, cyan.0, cyan.1, cyan.2);
        display.draw_rect(875, 200, 65, 2, cyan.0, cyan.1, cyan.2);

        Self::menu_button(
            display,
            135,
            275,
            700,
            76,
            "NORMAL BOOT",
            white,
            selected == 0,
        );

        Self::menu_button(display, 135, 365, 700, 76, "SAFE MODE", cyan, selected == 1);

        Self::menu_button(
            display,
            135,
            455,
            700,
            76,
            "VERBOSE BOOT",
            green,
            selected == 2,
        );

        Self::menu_button(
            display,
            135,
            545,
            700,
            76,
            "RETURN TO MAIN MENU",
            red,
            selected == 3,
        );

        // Information panel.
        display.draw_rect(870, 285, 2, 340, cyan.0, cyan.1, cyan.2);

        Self::text(display, 915, 290, "BOOT CONFIGURATION", 2, cyan);

        display.draw_rect(915, 322, 260, 2, cyan.0, cyan.1, cyan.2);

        Self::text(display, 915, 355, "NORMAL BOOT", 2, white);
        Self::text(display, 915, 390, "Standard startup", 1, muted);

        Self::text(display, 915, 435, "SAFE MODE", 2, white);
        Self::text(display, 915, 470, "Minimal startup", 1, muted);

        Self::text(display, 915, 515, "VERBOSE BOOT", 2, white);
        Self::text(display, 915, 550, "Detailed logging", 1, muted);

        display.draw_rect(915, 630, 260, 2, cyan.0, cyan.1, cyan.2);

        Self::text(display, 940, 655, "NOEXIOS", 3, white);
        Self::text(display, 950, 695, "RESEARCH OS", 1, muted);

        Self::draw_wave(display, cyan);

        Self::text(display, 205, 730, "UP DOWN SELECT", 2, white);
        Self::text(display, 480, 730, "ENTER SELECT", 2, white);
        Self::text(display, 1080, 730, "ESC BACK", 2, white);
    }

    // ======================================
    // TEXT RENDERING
    // ======================================

    fn text(
        display: &mut FramebufferWriter,
        x: u64,
        y: u64,
        value: &str,
        scale: u64,
        colour: (u8, u8, u8),
    ) {
        Font::draw_text(display, x, y, value, scale, colour.0, colour.1, colour.2);
    }

    // ======================================
    // OUTLINE
    // ======================================

    fn outline(
        display: &mut FramebufferWriter,
        x: u64,
        y: u64,
        width: u64,
        height: u64,
        colour: (u8, u8, u8),
        thickness: u64,
    ) {
        display.draw_rect(x, y, width, thickness, colour.0, colour.1, colour.2);

        display.draw_rect(
            x,
            y + height - thickness,
            width,
            thickness,
            colour.0,
            colour.1,
            colour.2,
        );

        display.draw_rect(x, y, thickness, height, colour.0, colour.1, colour.2);

        display.draw_rect(
            x + width - thickness,
            y,
            thickness,
            height,
            colour.0,
            colour.1,
            colour.2,
        );
    }

    // ======================================
    // MENU BUTTON
    // ======================================

    fn menu_button(
        display: &mut FramebufferWriter,
        x: u64,
        y: u64,
        width: u64,
        height: u64,
        label: &str,
        colour: (u8, u8, u8),
        selected: bool,
    ) {
        let background = if selected { (12, 42, 68) } else { (5, 18, 38) };

        // Button background.
        display.draw_rect(
            x,
            y,
            width,
            height,
            background.0,
            background.1,
            background.2,
        );

        // Highlight border.
        Self::outline(
            display,
            x,
            y,
            width,
            height,
            if selected { (65, 210, 255) } else { colour },
            if selected { 3 } else { 2 },
        );

        // Left colour indicator.
        display.draw_rect(x + 2, y + 2, 75, height - 4, colour.0, colour.1, colour.2);

        // Main label.
        Self::text(
            display,
            x + 105,
            y + 18,
            label,
            2,
            if selected {
                (255, 255, 255)
            } else {
                (230, 240, 255)
            },
        );

        // Selected indicator.
        if selected {
            Self::text(
                display,
                x + 105,
                y + 46,
                "CURRENT SELECTION",
                1,
                (65, 210, 255),
            );

            // Right-side arrow.
            Self::text(display, x + width - 55, y + 27, ">", 3, (65, 210, 255));
        }
    }

    // ======================================
    // DECORATIVE WAVE
    // ======================================

    fn draw_wave(display: &mut FramebufferWriter, colour: (u8, u8, u8)) {
        for x in 25..1255 {
            let phase = (x % 400) as i64;

            let distance = if phase < 200 { phase } else { 400 - phase };

            let y = 675 + distance / 12;

            display.draw_rect(x, y as u64, 2, 2, colour.0, colour.1, colour.2);
        }
    }
}
