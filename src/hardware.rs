//! What only an administrator may touch: the processor's temperature, the mainboard's sensors and its
//! pump header. A small Windows service (`service.rs`) does that, and everything else of Akari runs
//! as the person and asks it here. It understands three questions and nothing else.

use crate::sensors::{BoardSensors, Reading};
use crate::{board, fan, ipc, pawnio};
use serde_json::{Value, json};
use std::sync::mpsc;
use std::time::{Duration, Instant};

pub const PIPE: &str = r"\\.\pipe\Akari.Hardware";
/// Nobody has said for this long what the pump should do: the mainboard gets it back.
const FORGOTTEN: Duration = Duration::from_secs(5);
/// How long a question may take before the service counts as gone.
const PATIENCE: Duration = Duration::from_secs(2);
/// How long between two tries to open something that isn't there.
const AGAIN: Duration = Duration::from_secs(30);

pub trait Machine: Send {
    /// The processor in °C.
    fn cpu(&mut self) -> Option<f32>;
    /// Processor and mainboard.
    fn readings(&mut self) -> Vec<Reading>;
    /// The pump header at this speed.
    fn pump(&mut self, percent: f32) -> Result<(), String>;
    /// The pump header back to the mainboard. False: it is still at a speed of ours.
    fn pump_release(&mut self) -> bool;
}

/// Whoever can answer: the service, or this program itself when an administrator started it.
pub fn connect() -> Result<Box<dyn Machine>, String> {
    let mut far = Remote::default();
    if far.ask(json!({ "ask": "cpu" })).is_ok() {
        return Ok(Box::new(far));
    }
    let mut near = Direct::default();
    if near.cpu().is_some() {
        return Ok(Box::new(near));
    }
    Err(match (pawnio::installed(), near.why) {
        (false, _) => "PawnIO is not installed".into(),
        (true, Some(why)) => why,
        (true, None) => "no answer from the processor".into(),
    })
}

// ---- the chips themselves, as administrator ----

#[derive(Default)]
pub struct Direct {
    cpu: Option<pawnio::CpuTemp>,
    cpu_tried: Option<Instant>,
    why: Option<String>,
    sensors: Option<BoardSensors>,
    pump: Option<board::HeaderControl>,
    pump_tried: Option<(Instant, String)>,
    duty: Option<u8>,
}

impl Machine for Direct {
    fn cpu(&mut self) -> Option<f32> {
        if self.cpu.is_none() && self.cpu_tried.is_none_or(|t| t.elapsed() >= AGAIN) {
            self.cpu_tried = Some(Instant::now());
            match pawnio::CpuTemp::open() {
                Ok(c) => self.cpu = Some(c),
                Err(e) => self.why = Some(e),
            }
        }
        self.cpu.as_ref()?.read()
    }

    fn readings(&mut self) -> Vec<Reading> {
        if !pawnio::installed() {
            return vec![];
        }
        self.sensors.get_or_insert_with(BoardSensors::new).read()
    }

    fn pump(&mut self, percent: f32) -> Result<(), String> {
        if self.pump.is_none() {
            if let Some((t, why)) = &self.pump_tried
                && t.elapsed() < AGAIN
            {
                return Err(why.clone());
            }
            // Opening can fail for a moment: another tool on the chip, or the chip locked after a cold start.
            match board::HeaderControl::open(board::AIO_PUMP_CHANNEL) {
                Ok(p) => (self.pump, self.pump_tried) = (Some(p), None),
                Err(e) => {
                    self.pump_tried = Some((Instant::now(), e.clone()));
                    return Err(e);
                }
            }
        }
        let p = self.pump.as_ref().ok_or("gone")?;
        let duty = (percent.clamp(fan::PUMP_MIN_PCT, 100.0) * 2.55).round() as u8;
        // Written when it changes, and again when the firmware has taken the header back, as it does
        // when the PC wakes up.
        if self.duty != Some(duty) || !p.holding(duty).is_some_and(|(held, _)| held) {
            self.duty = p.set(duty).then_some(duty);
        }
        self.duty.map(|_| ()).ok_or_else(|| "the mainboard didn't take the speed".into())
    }

    fn pump_release(&mut self) -> bool {
        self.duty = None;
        let done = match &self.pump {
            Some(p) => p.restore(),
            // Left over from a run that ended badly.
            None => board::release_header_if_held(board::AIO_PUMP_CHANNEL),
        };
        if done {
            self.pump = None;
        }
        done
    }
}

// ---- the service's side ----

/// Answers the questions and looks after the pump between them, whatever the one who asked does.
pub struct Keeper<M> {
    machine: M,
    /// What the pump was last told, and when.
    told: Option<(f32, Instant)>,
    blind: u32,
    /// The mainboard didn't take the pump back; when that was tried last.
    owed: Option<Instant>,
}

/// Another program can sit on the chip for a moment, so a hand-back that failed is tried again.
const OWED: Duration = Duration::from_secs(5);

impl<M: Machine> Keeper<M> {
    pub fn new(machine: M) -> Self {
        let mut me = Self { machine, told: None, blind: 0, owed: None };
        me.hand_back();
        me
    }

    fn hand_back(&mut self) {
        self.owed = (!self.machine.pump_release()).then(Instant::now);
    }

    pub fn answer(&mut self, req: &Value) -> Value {
        match req["ask"].as_str() {
            Some("cpu") => json!({ "cpu": self.machine.cpu() }),
            Some("readings") => json!({ "readings": self.machine.readings() }),
            Some("pump") => match req["percent"].as_f64().filter(|p| p.is_finite()) {
                Some(p) => {
                    let p = (p as f32).clamp(fan::PUMP_MIN_PCT, 100.0);
                    match self.machine.pump(self.safe(p)) {
                        Ok(()) => {
                            (self.told, self.owed) = (Some((p, Instant::now())), None);
                            json!({ "ok": true })
                        }
                        Err(e) => json!({ "error": e }),
                    }
                }
                None => {
                    self.release();
                    json!({ "ok": true })
                }
            },
            _ => json!({ "error": "unknown question" }),
        }
    }

    /// Too hot, or the processor can't be read: full speed, whatever was asked for.
    fn safe(&self, percent: f32) -> f32 {
        if self.blind > 0 { 100.0 } else { percent }
    }

    /// Once a second.
    pub fn watch(&mut self) {
        if self.owed.is_some_and(|t| t.elapsed() >= OWED) {
            self.hand_back();
        }
        let Some((percent, at)) = self.told else { return };
        if at.elapsed() >= FORGOTTEN {
            return self.release();
        }
        let hot = self.machine.cpu().is_none_or(|c| !(c < fan::PUMP_FULL_SPEED_C));
        // For a few seconds longer than it lasts, so it doesn't go up and down all the time.
        self.blind = if hot { 10 } else { self.blind.saturating_sub(1) };
        if self.machine.pump(self.safe(percent)).is_err() {
            self.release();
        }
    }

    pub fn release(&mut self) {
        if self.told.take().is_some() {
            self.hand_back();
        }
        self.blind = 0;
    }

    /// For good: a few tries, because nobody comes after this.
    pub fn end(&mut self) {
        self.release();
        for _ in 0..3 {
            if self.owed.is_none() {
                return;
            }
            std::thread::sleep(Duration::from_millis(300));
            self.hand_back();
        }
    }
}

// ---- the other side ----

/// Asks the service, from a thread of its own: a service that hangs must not hang the fans too.
#[derive(Default)]
pub struct Remote {
    line: Option<(mpsc::Sender<Value>, mpsc::Receiver<std::io::Result<Value>>)>,
    not_before: Option<Instant>,
}

impl Remote {
    fn ask(&mut self, req: Value) -> Result<Value, String> {
        if self.not_before.is_some_and(|t| Instant::now() < t) {
            return Err("Akari's temperature service doesn't answer".into());
        }
        if self.line.is_none() {
            let mut client = ipc::Client::to(PIPE).map_err(|_| "Akari's temperature service isn't running".to_string())?;
            let (tx, questions) = mpsc::channel::<Value>();
            let (answers, rx) = mpsc::channel();
            std::thread::Builder::new()
                .name("ask the service".into())
                .spawn(move || {
                    while let Ok(q) = questions.recv() {
                        let a = client.request(&q);
                        let over = a.is_err();
                        if answers.send(a).is_err() || over {
                            break;
                        }
                    }
                })
                .map_err(|e| e.to_string())?;
            self.line = Some((tx, rx));
        }
        let (tx, rx) = self.line.as_ref().ok_or("gone")?;
        let _ = tx.send(req);
        match rx.recv_timeout(PATIENCE) {
            Ok(Ok(v)) => v["error"].as_str().map_or(Ok(v.clone()), |e| Err(e.into())),
            Ok(Err(e)) => {
                self.line = None;
                Err(e.to_string())
            }
            Err(_) => {
                (self.line, self.not_before) = (None, Some(Instant::now() + AGAIN / 3));
                Err("Akari's temperature service doesn't answer".into())
            }
        }
    }
}

impl Machine for Remote {
    fn cpu(&mut self) -> Option<f32> {
        self.ask(json!({ "ask": "cpu" })).ok()?["cpu"].as_f64().map(|c| c as f32)
    }
    fn readings(&mut self) -> Vec<Reading> {
        let Ok(v) = self.ask(json!({ "ask": "readings" })) else { return vec![] };
        v["readings"].as_array().into_iter().flatten().filter_map(Reading::from_json).collect()
    }
    fn pump(&mut self, percent: f32) -> Result<(), String> {
        self.ask(json!({ "ask": "pump", "percent": percent })).map(|_| ())
    }
    fn pump_release(&mut self) -> bool {
        self.ask(json!({ "ask": "pump" })).is_ok()
    }
}

#[cfg(test)]
#[path = "hardware_test.rs"]
mod tests;
