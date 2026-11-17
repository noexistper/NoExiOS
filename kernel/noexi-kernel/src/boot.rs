
/// Available NoExiOS startup modes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum BootMode {
    Normal,
    Safe,
    Verbose,
}

/// Configuration selected in the boot manager.
#[derive(Debug, Clone, Copy)]
pub struct BootConfig {
    pub mode: BootMode,
}

impl BootConfig {
    /// Create the default boot configuration.
    pub const fn new() -> Self {
        Self {
            mode: BootMode::Normal,
        }
    }

    /// Select normal startup.
    pub fn normal(&mut self) {
        self.mode = BootMode::Normal;
    }

    /// Select safe startup.
    pub fn safe(&mut self) {
        self.mode = BootMode::Safe;
    }

    /// Select verbose startup.
    pub fn verbose(&mut self) {
        self.mode = BootMode::Verbose;
    }

    /// Return a readable name for the selected mode.
    pub fn name(&self) -> &'static str {
        match self.mode {
            BootMode::Normal => "NORMAL",
            BootMode::Safe => "SAFE",
            BootMode::Verbose => "VERBOSE",
        }
    }
}

impl Default for BootConfig {
    fn default() -> Self {
        Self::new()
    }
}
