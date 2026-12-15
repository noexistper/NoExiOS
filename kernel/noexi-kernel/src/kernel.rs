use crate::boot::{BootConfig, BootMode};
use crate::logging::{self, LogLevel};

/// Coordinate the initialisation of the NoExiOS kernel.
pub fn initialise(config: &BootConfig) {
    logging::log(config, LogLevel::Info, "Kernel initialisation started.");

    match config.mode {
        BootMode::Normal => {
            logging::log(config, LogLevel::Info, "Initialising in normal mode.");
        }

        BootMode::Safe => {
            logging::log(config, LogLevel::Warn, "Initialising in safe mode.");
            logging::log(
                config,
                LogLevel::Warn,
                "Optional services are not yet implemented.",
            );
        }

        BootMode::Verbose => {
            logging::log(config, LogLevel::Info, "Initialising in verbose mode.");
            logging::log(config, LogLevel::Debug, "Kernel configuration received.");
            logging::log(
                config,
                LogLevel::Debug,
                "Preparing initialisation sequence.",
            );
        }
    }

    logging::log(
        config,
        LogLevel::Info,
        "Kernel initialisation stage completed.",
    );
}
