//! A made-up twin of a device for the tests of the makers' files: it keeps what it was told and
//! answers what the test says.

use super::{AnyWire, Wire};
use std::collections::VecDeque;
use std::sync::{Arc, Mutex};
use std::time::Duration;

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Way {
    Write,
    Feature,
    /// The same on the second line of a device that has two.
    OtherWrite,
    OtherFeature,
}

#[derive(Default)]
pub struct Twin {
    /// Every message, as it was sent, with its number in front.
    pub log: Vec<(Way, Vec<u8>)>,
    /// What the next `read`s and `get_feature`s give.
    pub answers: VecDeque<Vec<u8>>,
    /// Pulled out: everything fails.
    pub gone: bool,
    /// All pauses together.
    pub paused: Duration,
}

impl Twin {
    /// The messages that went out one way.
    pub fn sent(&self, way: Way) -> Vec<&[u8]> {
        self.log.iter().filter(|(w, _)| *w == way).map(|(_, m)| m.as_slice()).collect()
    }
}

pub type Shared = Arc<Mutex<Twin>>;
/// Gets each message and gives the answers to it.
pub type Answer = Box<dyn FnMut(Way, &[u8]) -> Vec<Vec<u8>> + Send>;

/// The flag: whether it is the second one.
struct Line(Shared, Arc<Mutex<Answer>>, bool);

impl Line {
    fn take(&mut self, way: Way, m: &[u8]) -> Result<(), String> {
        let way = match way {
            Way::Write if self.2 => Way::OtherWrite,
            Way::Feature if self.2 => Way::OtherFeature,
            w => w,
        };
        let mut t = self.0.lock().unwrap();
        if t.gone {
            return Err("unplugged".into());
        }
        t.log.push((way, m.to_vec()));
        t.answers.extend((self.1.lock().unwrap())(way, m));
        Ok(())
    }
}

impl Wire for Line {
    fn get_feature(&mut self, _id: u8, len: usize) -> Result<Vec<u8>, String> {
        let mut t = self.0.lock().unwrap();
        if t.gone {
            return Err("unplugged".into());
        }
        let mut a = t.answers.pop_front().ok_or("no answer")?;
        a.truncate(len);
        Ok(a)
    }
    fn set_feature(&mut self, m: &[u8]) -> Result<(), String> {
        self.take(Way::Feature, m)
    }
    fn write(&mut self, m: &[u8]) -> Result<(), String> {
        self.take(Way::Write, m)
    }
    fn read(&mut self, _: Duration) -> Result<Option<Vec<u8>>, String> {
        let mut t = self.0.lock().unwrap();
        if t.gone {
            return Err("unplugged".into());
        }
        Ok(t.answers.pop_front())
    }
    /// Both lines share one list of answers.
    fn other(&mut self, _: Option<i32>, _: Option<u16>, _: Option<u16>) -> Result<AnyWire, String> {
        Ok(Box::new(Line(self.0.clone(), self.1.clone(), true)))
    }
    fn pause(&mut self, time: Duration) {
        self.0.lock().unwrap().paused += time;
    }
}

pub fn twin(answer: impl FnMut(Way, &[u8]) -> Vec<Vec<u8>> + Send + 'static) -> (Shared, AnyWire) {
    let t = Shared::default();
    (t.clone(), Box::new(Line(t, Arc::new(Mutex::new(Box::new(answer))), false)))
}
