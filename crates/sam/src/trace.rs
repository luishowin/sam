//! `SAM_TRACE=1`: timings on stderr (the journal, under systemd).

use std::sync::OnceLock;


pub fn on() -> bool {
    static ON: OnceLock<bool> = OnceLock::new();
    *ON.get_or_init(|| std::env::var_os("SAM_TRACE").is_some_and(|v| !v.is_empty() && v != "0"))
}

/// `SAM_PIN=1`: losing focus does not hide the panel (for screenshots and
/// the GTK inspector; Esc and Super+Space still do).
pub fn pinned() -> bool {
    static PINNED: OnceLock<bool> = OnceLock::new();
    *PINNED.get_or_init(|| std::env::var_os("SAM_PIN").is_some_and(|v| !v.is_empty() && v != "0"))
}

/// Milliseconds between two `glib::monotonic_time()` readings.
pub fn ms(from_us: i64, to_us: i64) -> f64 {
    (to_us - from_us) as f64 / 1000.0
}

macro_rules! trace {
    ($($arg:tt)*) => {
        if $crate::trace::on() {
            eprintln!("sam[{}] {}", glib::monotonic_time() / 1000, format_args!($($arg)*));
        }
    };
}
pub(crate) use trace;
