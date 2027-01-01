//! Speech to text on this device: which models there are, getting them,
//! running them one dictation at a time. The desktop app and the phone app
//! both use it. No window, no cursor, no Android.

pub mod catalog;
pub mod download;
pub mod engine;
pub mod repetition;
pub mod worker;

pub use yappr_link::{audio, files, hex, languages};

#[cfg(test)]
mod testing {
    use std::{
        path::PathBuf,
        sync::atomic::{AtomicU32, Ordering},
    };

    /// A folder that disappears with the test.
    pub struct Temp(pub PathBuf);

    impl Temp {
        pub fn new() -> Self {
            static NEXT: AtomicU32 = AtomicU32::new(0);
            let n = NEXT.fetch_add(1, Ordering::Relaxed);
            let name = format!("yappr-engine-test-{}-{n}", std::process::id());
            let dir = std::env::temp_dir().join(name);
            crate::files::private_dir(&dir).unwrap();
            Self(dir)
        }
    }

    impl Drop for Temp {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }
}
