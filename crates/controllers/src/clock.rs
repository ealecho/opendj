//! Controllers whose mappings ask for MIDI clock (spec 2.1 `clock`): the
//! MIDI outputs the app's clock should also go to while they run.

use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Mutex;

static PORTS: Mutex<Vec<String>> = Mutex::new(Vec::new());
static GENERATION: AtomicU64 = AtomicU64::new(0);

/// The output ports of running controllers that want clock, and a number
/// that changes whenever the list does.
pub fn clock_ports() -> (u64, Vec<String>) {
    let ports = PORTS.lock().unwrap().clone();
    (GENERATION.load(Ordering::Acquire), ports)
}

/// A controller's output `port` wants clock from now on.
pub(crate) fn want(port: &str) {
    let mut p = PORTS.lock().unwrap();
    if !p.iter().any(|q| q == port) {
        p.push(port.to_string());
        GENERATION.fetch_add(1, Ordering::Release);
    }
}

/// The controller on `port` stopped.
pub(crate) fn forget(port: &str) {
    let mut p = PORTS.lock().unwrap();
    let before = p.len();
    p.retain(|q| q != port);
    if p.len() != before {
        GENERATION.fetch_add(1, Ordering::Release);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ports_come_and_go_with_their_controllers() {
        let (g0, _) = clock_ports();
        want("Test Clock Port 1");
        want("Test Clock Port 1");
        let (g1, ports) = clock_ports();
        assert_eq!(
            ports.iter().filter(|p| *p == "Test Clock Port 1").count(),
            1
        );
        assert_eq!(g1, g0 + 1);
        forget("Test Clock Port 1");
        let (g2, ports) = clock_ports();
        assert!(!ports.iter().any(|p| p == "Test Clock Port 1"));
        assert_eq!(g2, g1 + 1);
    }
}
