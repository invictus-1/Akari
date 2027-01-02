//! The processor's temperature as Windows itself reports it: the thermal zones of the firmware, read
//! as performance counters. It needs no driver and no administrator, and it works on many laptops.
//! It is coarser than the processor's own sensor and nobody vouches for it, so **it never steers
//! fans**: only the Sensors page and the temperature effect use it, and only where there is nothing better.

use std::collections::HashMap;
use std::sync::{LazyLock, Mutex};
use std::time::{Duration, Instant};
use windows_sys::Win32::System::Performance::*;

/// Anything outside is no temperature of a running processor.
const PLAUSIBLE: std::ops::RangeInclusive<f32> = 5.0..=125.0;
/// Zones named after something else.
const OTHERS: &[&str] = &["GFX", "GPU", "VGA", "SKN", "SKIN", "LOC", "PCH", "BAT", "CHG", "CHR", "SSD", "HDD", "DDR", "DIM", "MEM", "AMB", "EXT", "WAN", "WIF", "PCB", "VRM", "SYS"];
/// How long to leave it after Windows had no zone to show.
const AGAIN: Duration = Duration::from_secs(60);

/// Which zone is the processor's. Many firmwares have a zone that says the same number forever,
/// so a zone only counts once it has moved.
#[derive(Default)]
struct Zones {
    first: HashMap<String, f32>,
    moved: Vec<String>,
}

impl Zones {
    /// The one named after the processor, or the only one that isn't named after something else.
    /// With several to choose from: none, rather than a guess.
    fn cpu(&mut self, now: &[(String, f32)]) -> Option<f32> {
        let now: Vec<_> = now.iter().filter(|(_, t)| PLAUSIBLE.contains(t)).collect();
        for (name, t) in &now {
            let first = *self.first.entry(name.clone()).or_insert(*t);
            if (t - first).abs() >= 1.0 && !self.moved.contains(name) {
                self.moved.push(name.clone());
            }
        }
        let short = |n: &str| n.rsplit('.').next().unwrap_or(n).to_ascii_uppercase();
        let moving: Vec<_> = now.into_iter().filter(|(n, _)| self.moved.contains(n)).collect();
        let named: Vec<_> = moving.iter().filter(|(n, _)| short(n).contains("CPU")).collect();
        if !named.is_empty() {
            return named.iter().map(|(_, t)| *t).reduce(f32::max);
        }
        let mut rest = moving.iter().filter(|(n, _)| !OTHERS.iter().any(|o| short(n).contains(o)));
        rest.next().filter(|_| rest.next().is_none()).map(|(_, t)| *t)
    }
}

/// An open question to Windows' performance counters.
struct Counter {
    query: isize,
    counter: isize,
}

impl Counter {
    fn open() -> Option<Self> {
        let path: Vec<u16> = r"\Thermal Zone Information(*)\High Precision Temperature".encode_utf16().chain([0]).collect();
        unsafe {
            let mut c = Self { query: 0, counter: 0 };
            if PdhOpenQueryW(std::ptr::null(), 0, &mut c.query) != 0 {
                std::mem::forget(c);
                return None;
            }
            // From here on, dropping it closes the question.
            (PdhAddEnglishCounterW(c.query, path.as_ptr(), 0, &mut c.counter) == 0).then_some(c)
        }
    }

    /// Every zone with its temperature in °C.
    fn read(&self) -> Option<Vec<(String, f32)>> {
        unsafe {
            if PdhCollectQueryData(self.query) != 0 {
                return None;
            }
            let (mut size, mut count) = (0u32, 0u32);
            if PdhGetRawCounterArrayW(self.counter, &mut size, &mut count, std::ptr::null_mut()) != PDH_MORE_DATA {
                return None;
            }
            // In eights, so that it lies as the items want it.
            let mut buf = vec![0u64; (size as usize).div_ceil(8)];
            let items = buf.as_mut_ptr().cast::<PDH_RAW_COUNTER_ITEM_W>();
            if PdhGetRawCounterArrayW(self.counter, &mut size, &mut count, items) != 0 {
                return None;
            }
            let items = std::slice::from_raw_parts(items, count as usize);
            Some(
                items
                    .iter()
                    .filter(|i| matches!(i.RawValue.CStatus, PDH_CSTATUS_VALID_DATA | PDH_CSTATUS_NEW_DATA) && !i.szName.is_null())
                    .map(|i| {
                        let n = (0..).take_while(|&k| *i.szName.add(k) != 0).count();
                        // Tenths of a Kelvin.
                        (String::from_utf16_lossy(std::slice::from_raw_parts(i.szName, n)), i.RawValue.FirstValue as f32 / 10.0 - 273.15)
                    })
                    .collect(),
            )
        }
    }
}

impl Drop for Counter {
    fn drop(&mut self) {
        unsafe { PdhCloseQuery(self.query) };
    }
}

// The handles are only used behind the lock below.
unsafe impl Send for Counter {}

#[derive(Default)]
struct Watch {
    counter: Option<Counter>,
    tried: Option<Instant>,
    zones: Zones,
}

/// One for the whole program, so that what was seen to move stays known.
static WATCH: LazyLock<Mutex<Watch>> = LazyLock::new(Mutex::default);

/// The processor's temperature in °C, if Windows has one that can be trusted to be it.
pub fn cpu() -> Option<f32> {
    let mut w = WATCH.lock().unwrap_or_else(|e| e.into_inner());
    if w.counter.is_none() {
        if w.tried.is_some_and(|t| t.elapsed() < AGAIN) {
            return None;
        }
        w.tried = Some(Instant::now());
        w.counter = Counter::open();
    }
    let Some(now) = w.counter.as_ref()?.read().filter(|z| !z.is_empty()) else {
        // No zone at all, as on most desktop PCs: closed, and asked again later.
        w.counter = None;
        return None;
    };
    w.zones.cpu(&now)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn z(list: &[(&str, f32)]) -> Vec<(String, f32)> { list.iter().map(|&(n, t)| (n.to_string(), t)).collect() }

    #[test]
    fn a_single_zone_counts_once_it_moves() {
        let mut s = Zones::default();
        assert_eq!(s.cpu(&z(&[(r"\_TZ.THRM", 80.0)])), None);
        assert_eq!(s.cpu(&z(&[(r"\_TZ.THRM", 80.4)])), None);
        assert_eq!(s.cpu(&z(&[(r"\_TZ.THRM", 92.0)])), Some(92.0));
        assert_eq!(s.cpu(&z(&[(r"\_TZ.THRM", 80.0)])), Some(80.0), "what has moved stays known");
    }

    #[test]
    fn a_number_that_never_changes_is_no_temperature() {
        let mut s = Zones::default();
        for _ in 0..1000 {
            assert_eq!(s.cpu(&z(&[(r"\_TZ.TZ00", 27.8), (r"\_TZ.TZ01", 29.8)])), None);
        }
    }

    #[test]
    fn the_processors_name_wins() {
        let mut s = Zones::default();
        s.cpu(&z(&[(r"\_TZ.CPUZ", 50.0), (r"\_TZ.GFXZ", 50.0), (r"\_TZ.TZ01", 30.0)]));
        assert_eq!(s.cpu(&z(&[(r"\_TZ.CPUZ", 61.0), (r"\_TZ.GFXZ", 75.0), (r"\_TZ.TZ01", 33.0)])), Some(61.0));
    }

    #[test]
    fn other_parts_are_never_taken_for_it() {
        for other in ["GFXZ", "SKNZ", "LOCZ", "PCHZ", "BATZ", "CHGZ"] {
            let mut s = Zones::default();
            let name = format!(r"\_TZ.{other}");
            s.cpu(&z(&[(&name, 40.0)]));
            assert_eq!(s.cpu(&z(&[(&name, 60.0)])), None, "{other}");
        }
    }

    #[test]
    fn no_guess_between_two() {
        let mut s = Zones::default();
        s.cpu(&z(&[(r"\_TZ.TZ00", 40.0), (r"\_TZ.TZ01", 40.0)]));
        assert_eq!(s.cpu(&z(&[(r"\_TZ.TZ00", 60.0), (r"\_TZ.TZ01", 50.0)])), None);
    }

    #[test]
    fn nonsense_is_left_out() {
        let mut s = Zones::default();
        for t in [-273.15, 0.0, 300.0, f32::NAN] {
            assert_eq!(s.cpu(&z(&[("THRM", t)])), None);
        }
        s.cpu(&z(&[("THRM", 50.0)]));
        assert_eq!(s.cpu(&z(&[("THRM", 55.0)])), Some(55.0));
        assert_eq!(s.cpu(&z(&[("THRM", 400.0)])), None);
    }

    /// Whatever this PC has: no crash, and nothing but a plausible temperature.
    #[test]
    fn windows_can_be_asked() {
        for _ in 0..3 {
            assert!(cpu().is_none_or(|t| PLAUSIBLE.contains(&t)));
        }
    }
}
