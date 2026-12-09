use std::collections::HashMap;
use std::net::IpAddr;
use std::sync::Mutex;
use std::time::{Duration, Instant};

const WINDOW: Duration = Duration::from_secs(60);
const MAX_PER_WINDOW: u32 = 60;
const MAX_TRACKED: usize = 100_000;

#[derive(Default)]
pub struct Limiter {
    windows: Mutex<HashMap<IpAddr, (Instant, u32)>>,
}

fn bucket(ip: IpAddr) -> IpAddr {
    match ip {
        IpAddr::V6(v6) => IpAddr::V6((u128::from(v6) & !0u128 << 64).into()),
        v4 => v4,
    }
}

impl Limiter {
    pub fn allow(&self, ip: IpAddr) -> bool {
        self.allow_at(ip, Instant::now())
    }

    fn allow_at(&self, ip: IpAddr, now: Instant) -> bool {
        let mut windows = self.windows.lock().unwrap();
        if windows.len() >= MAX_TRACKED
            && !windows.contains_key(&bucket(ip))
            && let Some(evicted) = windows.keys().next().copied()
        {
            windows.remove(&evicted);
        }
        let (started, count) = windows.entry(bucket(ip)).or_insert((now, 0));
        if now.duration_since(*started) >= WINDOW {
            (*started, *count) = (now, 0);
        }
        *count += 1;
        *count <= MAX_PER_WINDOW
    }

    pub fn prune(&self) {
        let now = Instant::now();
        self.windows
            .lock()
            .unwrap()
            .retain(|_, (started, _)| now.duration_since(*started) < WINDOW);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_caller_has_its_own_budget_that_renews() {
        let limiter = Limiter::default();
        let (first, second): (IpAddr, IpAddr) = (
            "203.0.113.1".parse().unwrap(),
            "203.0.113.2".parse().unwrap(),
        );
        let now = Instant::now();
        assert!((0..MAX_PER_WINDOW).all(|_| limiter.allow_at(first, now)));
        assert!(!limiter.allow_at(first, now));
        assert!(limiter.allow_at(second, now));
        assert!(limiter.allow_at(first, now + WINDOW));
    }

    #[test]
    fn an_ipv6_network_shares_one_budget() {
        let limiter = Limiter::default();
        let now = Instant::now();
        let host =
            |last: u16| IpAddr::V6(std::net::Ipv6Addr::new(0x2001, 0xdb8, 0, 1, 0, 0, 0, last));
        assert!((0..MAX_PER_WINDOW).all(|n| limiter.allow_at(host(n as u16), now)));
        assert!(!limiter.allow_at(host(999), now));
    }

    #[test]
    fn a_full_table_forgets_someone_instead_of_refusing_newcomers() {
        let limiter = Limiter::default();
        let now = Instant::now();
        for n in 0..MAX_TRACKED as u32 {
            limiter.allow_at(IpAddr::from(n.to_be_bytes()), now);
        }
        let newcomer: IpAddr = "203.0.113.250".parse().unwrap();
        assert!(limiter.allow_at(newcomer, now));
        assert_eq!(limiter.windows.lock().unwrap().len(), MAX_TRACKED);
    }
}
