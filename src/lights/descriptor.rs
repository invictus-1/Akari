//! Reads a HID report descriptor: where in which report each value stands.
//! The bytes come from the device, so nothing in them is taken for granted.

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Kind {
    Input,
    Output,
    Feature,
}

/// One value in a report.
#[derive(Debug, Clone, PartialEq)]
pub struct Field {
    pub kind: Kind,
    /// 0 when the device doesn't number its reports.
    pub report: u8,
    /// Usage page and usage: 0x0059_0021 is usage 0x21 on page 0x59.
    pub usage: u32,
    /// The usage of the collection it stands in, and of the outermost one.
    pub group: u32,
    pub app: u32,
    /// Position after the report's number, in bits.
    pub at: usize,
    pub bits: usize,
}

/// More than any real device has; a made-up or broken one can't make us run on or fill the memory.
const MOST_FIELDS: usize = 8192;
/// The largest report HID allows, in bits.
const LONGEST: usize = 65535 * 8;

#[derive(Clone, Default)]
struct Globals {
    page: u32,
    size: usize,
    count: usize,
    report: u8,
}

/// Every value of every report. What can't be understood ends the reading; what came before counts.
pub fn parse(bytes: &[u8]) -> Vec<Field> {
    let (mut out, mut g, mut stack) = (Vec::new(), Globals::default(), Vec::new());
    let (mut usages, mut range): (Vec<u32>, (Option<u32>, Option<u32>)) = (vec![], (None, None));
    let mut groups: Vec<u32> = vec![];
    // How far each report has been filled, by kind and number.
    let mut filled = std::collections::HashMap::<(u8, u8), usize>::new();
    let mut i = 0;
    while let Some(&head) = bytes.get(i) {
        if head == 0xFE {
            // A long item: nothing uses them, but they say how long they are.
            i += 3 + bytes.get(i + 1).copied().unwrap_or(0) as usize;
            continue;
        }
        let len = [0, 1, 2, 4][(head & 3) as usize];
        let Some(data) = bytes.get(i + 1..i + 1 + len) else { break };
        let value = data.iter().rev().fold(0u32, |v, &b| v << 8 | b as u32);
        i += 1 + len;
        // A usage of four bytes brings its page along.
        let usage = |page: u32| if len == 4 { value } else { page << 16 | (value & 0xFFFF) };
        match head & 0xFC {
            0x04 => g.page = value & 0xFFFF,
            0x74 => g.size = value as usize,
            0x94 => g.count = value as usize,
            0x84 => g.report = value as u8,
            0xA4 if stack.len() < 16 => stack.push(g.clone()),
            0xB4 => g = stack.pop().unwrap_or(g),
            0x08 if usages.len() < MOST_FIELDS => usages.push(usage(g.page)),
            0x18 => range.0 = Some(usage(g.page)),
            0x28 => range.1 = Some(usage(g.page)),
            main @ (0x80 | 0x90 | 0xB0) => {
                let kind = match main {
                    0x80 => Kind::Input,
                    0x90 => Kind::Output,
                    _ => Kind::Feature,
                };
                if let (Some(a), Some(b)) = range {
                    usages.extend((a..=b).take(MOST_FIELDS));
                }
                let at = filled.entry((main, g.report)).or_default();
                if g.size > 32 && value & 1 == 0 || g.size.saturating_mul(g.count) > LONGEST - *at {
                    break;
                }
                // Bit 0: only filling. Otherwise each value has the next usage, and the last one
                // counts for all that are left.
                if value & 1 == 0 && g.size > 0 {
                    for n in 0..g.count {
                        let Some(&usage) = usages.get(n).or(usages.last()) else { break };
                        if out.len() >= MOST_FIELDS {
                            return out;
                        }
                        out.push(Field {
                            kind,
                            report: g.report,
                            usage,
                            group: groups.last().copied().unwrap_or(0),
                            app: groups.first().copied().unwrap_or(0),
                            at: *at + n * g.size,
                            bits: g.size,
                        });
                    }
                }
                *at += g.size * g.count;
                (usages, range) = (vec![], (None, None));
            }
            0xA0 => {
                if groups.len() >= 64 {
                    break;
                }
                groups.push(usages.last().copied().unwrap_or(0));
                (usages, range) = (vec![], (None, None));
            }
            0xC0 => {
                groups.pop();
                (usages, range) = (vec![], (None, None));
            }
            _ => {}
        }
    }
    out
}

/// How long a feature report is, with its number in front.
pub fn feature_len(bytes: &[Field], report: u8) -> usize {
    1 + bytes.iter().filter(|f| f.kind == Kind::Feature && f.report == report).map(|f| f.at + f.bits).max().unwrap_or(0).div_ceil(8)
}

impl Field {
    /// The value in a report that starts with its number. None when the report is too short.
    pub fn read(&self, report: &[u8]) -> Option<u32> {
        (0..self.bits).try_fold(0u32, |v, n| {
            let bit = 8 + self.at + n;
            Some(v | ((*report.get(bit / 8)? as u32 >> (bit % 8)) & 1) << n)
        })
    }

    pub fn write(&self, report: &mut [u8], value: u32) {
        for n in 0..self.bits {
            let bit = 8 + self.at + n;
            if let Some(b) = report.get_mut(bit / 8) {
                *b = *b & !(1 << (bit % 8)) | (((value >> n) & 1) as u8) << (bit % 8);
            }
        }
    }
}
