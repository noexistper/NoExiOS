use crate::boot::{BootConfig, BootMode};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LogLevel {
    Info,
    Warn,
    Error,
    Debug,
}

pub fn log(config: &BootConfig, level: LogLevel, message: &str) {
    // Debug messages only appear in Verbose mode.
    if level == LogLevel::Debug && config.mode != BootMode::Verbose {
        return;
    }

    let prefix = match level {
        LogLevel::Info => "[INFO] ",
        LogLevel::Warn => "[WARN] ",
        LogLevel::Error => "[ERROR] ",
        LogLevel::Debug => "[DEBUG] ",
    };

    crate::serial_write(prefix);
    crate::serial_write(message);
    crate::serial_write("\n");
}

pub fn startup(config: &BootConfig) {
    log(
        config,
        LogLevel::Info,
        "NoExiOS startup configuration loaded.",
    );

    match config.mode {
        BootMode::Normal => {
            log(config, LogLevel::Info, "Normal boot mode selected.");
        }

        BootMode::Safe => {
            log(config, LogLevel::Info, "Safe boot mode selected.");
            log(
                config,
                LogLevel::Warn,
                "Safe mode restrictions are not implemented yet.",
            );
        }

        BootMode::Verbose => {
            log(config, LogLevel::Info, "Verbose boot mode selected.");

            log(config, LogLevel::Debug, "Detailed kernel logging enabled.");
            log(config, LogLevel::Debug, "Architecture: x86_64.");
            log(config, LogLevel::Debug, "Bootloader: Limine.");
            log(
                config,
                LogLevel::Debug,
                "Framebuffer initialisation completed.",
            );
            log(
                config,
                LogLevel::Debug,
                "Keyboard polling driver initialised.",
            );
            log(
                config,
                LogLevel::Debug,
                "Boot manager graphics initialised.",
            );
            log(config, LogLevel::Debug, "Kernel event loop ready.");
        }
    }
}
