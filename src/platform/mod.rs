//! Platform layer. Windows is the real target. Other systems get a small
//! fallback with RAM and CPU so the app can still be checked and previewed.

use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::Duration;

use crate::model::SystemMetrics;

#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::*;

#[cfg(not(windows))]
mod fallback;
#[cfg(not(windows))]
pub use fallback::*;

/// Starts one background thread that samples metrics about once a second.
/// It stops when the receiver is dropped.
pub fn spawn_metrics() -> Receiver<SystemMetrics> {
    let (sender, receiver) = mpsc::channel();
    thread::spawn(move || {
        let mut sampler = Sampler::new();
        loop {
            let snapshot = sampler.sample();
            if sender.send(snapshot).is_err() {
                break;
            }
            thread::sleep(Duration::from_secs(1));
        }
    });
    receiver
}
