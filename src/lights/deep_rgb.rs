//! Hubs for strips and fans from DeepRGB (DRGBmods), Airgoo, YICO, NEEDMAX and JPU.
//!
//! How they talk is from the OpenRGB project: DRGBController.cpp, DRGBDevices.cpp and
//! RGBController_DRGB.cpp by Zhi Yan, SPDX-License-Identifier: GPL-2.0-or-later.

use super::known::{Family, Model, Seen};
use super::{AnyWire, Color, Light, Wire, Zone, rows};
use std::time::Duration;

/// `kind` is the generation of the hub and its number of ports.
const fn hub(vendor: u16, product: u16, generation: u16, ports: u16, name: &'static str) -> Model {
    Model { vendor, product, interface: None, page: None, usage: None, name, kind: generation << 8 | ports }
}

const MODELS: &[Model] = &[
    hub(0x2486, 0x3608, 4, 8, "DeepRGB LED V4"),
    hub(0x2486, 0x3616, 4, 16, "DeepRGB Ultra V4F"),
    hub(0x2486, 0x3628, 4, 32, "DeepRGB Core V4F"),
    hub(0x2486, 0x3636, 4, 36, "DeepRGB SIG V4F"),
    hub(0x2486, 0x3204, 4, 4, "Airgoo AG-DRGB04"),
    hub(0x2486, 0x3216, 4, 16, "Airgoo AG-DRGB16"),
    hub(0x2486, 0x3F08, 4, 8, "Airgoo AG-DRGB08"),
    hub(0x2486, 0x3F16, 4, 8, "Airgoo AG-F8-DRGB08"),
    hub(0x2486, 0x3F28, 4, 16, "Airgoo AG-F12-DRGB16"),
    hub(0x2486, 0x3208, 4, 8, "DeepRGB L8 V5"),
    hub(0x2486, 0x3215, 4, 16, "DeepRGB U16 V5"),
    hub(0x2486, 0x3217, 4, 16, "DeepRGB U16 V5F"),
    hub(0x2486, 0x3228, 4, 32, "DeepRGB C16 V5"),
    hub(0x2486, 0x3229, 4, 32, "DeepRGB C16 V5F"),
    hub(0x2486, 0x3232, 4, 32, "DeepRGB S16 V5F"),
    hub(0x2023, 0x1209, 3, 8, "DeepRGB LED V3"),
    hub(0x2023, 0x1221, 3, 16, "DeepRGB Ultra V3"),
    hub(0x2023, 0x1226, 3, 30, "DeepRGB Core V3"),
    hub(0x2023, 0x1408, 1, 8, "DeepRGB E8 F"),
    hub(0x2023, 0x1407, 1, 8, "DeepRGB E8"),
    hub(0x2023, 0x1416, 1, 16, "DeepRGB E16"),
    hub(0x2023, 0x1410, 1, 10, "NEEDMAX 10 Elite"),
    hub(0x2023, 0x1412, 1, 12, "JPU Elite"),
    hub(0x2023, 0x1208, 2, 8, "DeepRGB LED"),
    hub(0x2023, 0x1220, 2, 16, "DeepRGB Ultra"),
    hub(0x2023, 0x1210, 2, 16, "DeepRGB SIG AB"),
    hub(0x2023, 0x1211, 2, 6, "DeepRGB SIG CD"),
    hub(0x2023, 0x1215, 2, 6, "DeepRGB Strimer"),
    hub(0x1368, 0x6077, 3, 8, "YICO 8 Elite"),
    hub(0x1368, 0x6078, 3, 8, "YICO 08 Elite"),
    hub(0x1368, 0x6079, 3, 8, "YICO 08 Elite"),
    hub(0x2023, 0x1614, 1, 14, "YICO 14 LCD"),
    hub(0x2486, 0x1616, 4, 16, "YICO 16 Elite"),
];

pub const FAMILY: Family = Family { models: MODELS, open };

struct Deep {
    wire: AnyWire,
    generation: u16,
    zones: Vec<Zone>,
}

fn open(wire: AnyWire, model: &Model, _: &Seen, _: &[u8]) -> Result<Box<dyn Light>, String> {
    let (generation, ports) = (model.kind >> 8, (model.kind & 0xFF) as usize);
    let port = match (model.product, generation) {
        (0x1412, _) => 60,
        (0x6079, _) | (_, 1) => 132,
        _ => 255,
    };
    // The older ones take a certain number of lights in all: the first generation 1800, the third as
    // many as its message numbers last for.
    let all = match generation {
        1 => 1800,
        3 => 1176,
        _ => 4096,
    };
    let most = port.min(all / ports);
    let zones = (1..=ports).map(|p| Zone { name: format!("Port {p}"), count: 20, most, group: 1 }).collect();
    Ok(Box::new(Deep { wire, generation, zones }))
}

impl Deep {
    fn send(&mut self, size: usize, head: &[u8], rest: &[u8]) -> Result<(), String> {
        let mut m = vec![0];
        m.extend(head);
        m.extend(rest);
        m.resize(size, 0);
        self.wire.write(&m)
    }

    fn paint(&mut self, ports: &[Vec<Color>]) -> Result<(), String> {
        // How many lights are on each port, in two bytes, and the colors of all.
        let counts: Vec<u8> = ports.iter().flat_map(|p| (p.len() as u16).to_be_bytes()).collect();
        let colors: Vec<u8> = ports.iter().flatten().flatten().copied().collect();
        match self.generation {
            4 => {
                let mut all = counts;
                all.resize(72, 0);
                all.extend(colors);
                let parts = all.chunks(1020).count();
                for (i, part) in all.chunks(1020).enumerate() {
                    // The lights in this message; the first has the counts in front.
                    let n = (if i == 0 { part.len() - 72 } else { part.len() }) / 3;
                    self.send(1025, &[100 + i as u8, 99 + parts as u8, (n / 256) as u8, (n % 256) as u8], part)?;
                }
            }
            2 => {
                for (p, port) in ports.iter().enumerate() {
                    let parts = port.chunks(20).count() as u8;
                    for (i, part) in port.chunks(20).enumerate() {
                        self.send(65, &[i as u8 + 1, parts, p as u8, 0xBB], part.as_flattened())?;
                    }
                }
            }
            _ => {
                // The last message has another number, so that the hub shows them all.
                let (start, first, last) = if self.generation == 3 { (0x60, 100, 200) } else { (0x46, 71, 163) };
                self.send(65, &[start, 0xBB], &counts)?;
                let parts = colors.chunks(63).count();
                for (i, part) in colors.chunks(63).enumerate() {
                    self.send(65, &[i as u8 + if i + 1 == parts { last } else { first }], part)?;
                }
            }
        }
        Ok(())
    }
}

impl Light for Deep {
    fn spots(&self) -> Vec<(f32, f32)> {
        rows(&self.zones)
    }

    fn zones(&mut self) -> &mut [Zone] {
        &mut self.zones
    }

    /// The hub goes back to its own colors when it hears nothing for half a second.
    fn again(&self) -> Duration {
        Duration::from_millis(300)
    }

    fn show(&mut self, colors: &[Color]) -> Result<(), String> {
        let mut rest = colors.iter().copied().chain(std::iter::repeat([0; 3]));
        let all: Vec<Vec<Color>> = self.zones.iter().map(|z| rest.by_ref().take(z.count).collect()).collect();
        self.paint(&all)
    }
}

#[cfg(test)]
mod tests {
    use super::super::twin::{Shared, Way, twin};
    use super::*;

    fn plug(product: u16, counts: &[usize]) -> (Shared, Box<dyn Light>) {
        let (t, wire) = twin(|_, _| vec![]);
        let model = MODELS.iter().find(|m| m.product == product).unwrap();
        let mut l = open(wire, model, &Seen::default(), &[]).unwrap();
        l.zones().iter_mut().enumerate().for_each(|(i, z)| z.count = counts.get(i).copied().unwrap_or(0));
        (t, l)
    }

    fn long(size: usize, what: &[u8]) -> Vec<u8> {
        let mut m = what.to_vec();
        m.resize(size, 0);
        m
    }

    #[test]
    fn a_picture_on_the_fourth_generation() {
        let (t, mut l) = plug(0x3608, &[250, 0, 67]);
        let mut picture = vec![[1, 2, 3]; 317];
        picture[316] = [7, 8, 9];
        l.show(&picture).unwrap();
        // 316 lights fit in the first message (1, 60), one is left.
        let mut first = vec![0, 100, 101, 1, 60, 0, 250, 0, 0, 0, 67];
        first.resize(5 + 72, 0);
        first.extend([1, 2, 3].repeat(316));
        assert_eq!(first.len(), 1025);
        assert_eq!(t.lock().unwrap().sent(Way::Write), [first, long(1025, &[0, 101, 101, 0, 1, 7, 8, 9])]);
        t.lock().unwrap().gone = true;
        assert!(l.show(&[[9; 3]; 317]).is_err());
    }

    #[test]
    fn a_picture_on_the_older_ones() {
        let mut picture = vec![[1, 2, 3]; 22];
        picture[21] = [7, 8, 9];
        for (product, start, first, last) in [(0x1209, 0x60, 100, 201), (0x1407, 0x46, 71, 164)] {
            let (t, mut l) = plug(product, &[0, 22]);
            l.show(&picture).unwrap();
            let mut full = vec![0, first];
            full.extend([1, 2, 3].repeat(21));
            assert_eq!(t.lock().unwrap().sent(Way::Write), [long(65, &[0, start, 0xBB, 0, 0, 0, 22]), full, long(65, &[0, last, 7, 8, 9])]);
        }
        let (t, mut l) = plug(0x1208, &[0, 22]);
        l.show(&picture).unwrap();
        let mut full = vec![0, 1, 2, 1, 0xBB];
        full.extend([1, 2, 3].repeat(20));
        assert_eq!(t.lock().unwrap().sent(Way::Write), [full, long(65, &[0, 2, 2, 1, 0xBB, 1, 2, 3, 7, 8, 9])]);
    }

    #[test]
    fn full_hubs_and_steady_pictures() {
        for m in MODELS {
            let (t, mut l) = plug(m.product, &[]);
            l.zones().iter_mut().for_each(|z| z.count = z.most);
            let n = l.spots().len();
            assert!(n <= match m.kind >> 8 { 1 => 1800, 3 => 1176, _ => 4096 });
            l.show(&vec![[1; 3]; n]).unwrap();
            let once = t.lock().unwrap().log.len();
            (0..8).for_each(|_| l.show(&vec![[1; 3]; n]).unwrap());
            assert_eq!(t.lock().unwrap().log.len(), once * 9);
        }
    }
}
