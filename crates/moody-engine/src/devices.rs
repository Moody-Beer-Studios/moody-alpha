//! Choosing audio devices: what the system lists, what the user chose, and the thread that
//! does everything with real devices, so that the window never waits on one. Listing
//! devices, building a stream and closing one can each take a while (and longer when a
//! device hangs); the engine asks and takes the answer in a later `tick`.
//!
//! The simulated devices (`sim`) list themselves through the same types, so the choice can
//! be tried and tested without hardware.

use crate::device::{Input, Output, Stats};
use crate::monitor::MonitorIn;
use crate::plan::Plan;
use crate::processor::Processor;
use crate::recorder::Feed;
use crate::{Error, Workgroup};
use cpal::traits::{DeviceTrait, HostTrait};
use std::sync::Arc;
use std::sync::atomic::AtomicBool;
use std::sync::mpsc;

/// The rates a device is offered at, of those it supports.
pub const RATES: [u32; 6] = [44_100, 48_000, 88_200, 96_000, 176_400, 192_000];
/// The buffer sizes offered, in frames, of those a device allows.
pub const BUFFERS: [u32; 7] = [32, 64, 128, 256, 512, 1024, 2048];

/// A device as listed for one direction, output or input.
#[derive(Clone, Debug, PartialEq)]
pub struct DeviceInfo {
    pub name: String,
    /// Its channels in that direction.
    pub channels: u16,
    /// Of `RATES`, those it offers, and the rate it is set to now.
    pub rates: Vec<u32>,
    pub rate: u32,
    /// The buffer sizes it allows, in frames, when it says.
    pub buffers: Option<(u32, u32)>,
    /// The system's default for the direction.
    pub default: bool,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct DeviceList {
    pub outputs: Vec<DeviceInfo>,
    pub inputs: Vec<DeviceInfo>,
}

/// What the user chose, by name; `None` follows the system (its default device, the
/// device's own rate and buffer). Machine settings, never the document.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Choice {
    pub output: Option<String>,
    pub input: Option<String>,
    pub rate: Option<u32>,
    pub buffer: Option<u32>,
}

/// The device of `list` to open for `wanted`, unless it is `avoid` (it failed to open):
/// the one of that name, or else the system's default (the first, when none says it is).
/// With why it is not the one wanted, when it is not.
pub fn pick<'a>(list: &'a [DeviceInfo], wanted: Option<&str>, avoid: Option<&str>) -> Option<(&'a DeviceInfo, Option<String>)> {
    let fallback = || list.iter().find(|d| d.default && Some(d.name.as_str()) != avoid).or(list.first());
    let Some(wanted) = wanted else { return fallback().map(|d| (d, None)) };
    if let Some(d) = list.iter().find(|d| d.name == wanted && Some(wanted) != avoid) {
        return Some((d, None));
    }
    let d = list.iter().find(|d| d.default && d.name != wanted).or_else(|| list.iter().find(|d| d.name != wanted))?;
    let why = match avoid == Some(wanted) {
        true => format!("{wanted} could not be opened; using {}", d.name),
        false => format!("{wanted} is not connected; using {}", d.name),
    };
    Some((d, Some(why)))
}

/// What the device thread is asked to do, in order. Few and far between, so their size
/// does not matter.
#[allow(clippy::large_enum_variant)]
pub(crate) enum Job {
    List,
    /// Stops whatever runs and starts the output `name` at `rate`, with `buffer` frames
    /// when given, playing `plan`. The processor comes along the first time and stays on
    /// the thread from then on.
    Start {
        name: String,
        rate: u32,
        buffer: Option<u32>,
        plan: Arc<Plan>,
        processor: Option<Processor>,
        stats: Arc<Stats>,
        /// Which start this is: answers carry it, so that stale ones are known.
        start: u64,
    },
    /// Stops the output; with `halt`, the transport too (the device went away).
    Stop {
        halt: bool,
    },
    /// While no output runs: the plan to hold, for when one does.
    Reconfigure(Arc<Plan>),
    /// Opens the input `name`; `make` makes its feed for its rate and channel count.
    OpenInput {
        name: String,
        make: MakeFeed,
        start: u64,
    },
    CloseInput,
}

pub(crate) type MakeFeed = Box<dyn FnOnce(u32, u16) -> (Feed, Box<MonitorIn>) + Send>;

/// What the device thread answers.
pub(crate) enum Done {
    List(DeviceList),
    /// An output runs: its name, rate and channels, and the workgroup its IO thread is in.
    Started(u64, Result<(String, u32, u16, Option<Workgroup>), Error>),
    Input(u64, Result<InputOpened, Error>),
    /// A plan the processor let go of, to be dropped on the main thread with the plug-ins
    /// it may hold the last of.
    Garbage(#[allow(dead_code)] Arc<Plan>),
}

pub(crate) struct InputOpened {
    pub name: String,
    pub rate: u32,
    pub channels: u16,
    pub monitor: Box<MonitorIn>,
    pub lost: Arc<AtomicBool>,
}

/// The engine's end of the device thread.
pub(crate) struct DeviceThread {
    /// None only while it is dropped.
    jobs: Option<mpsc::Sender<Job>>,
    done: mpsc::Receiver<Done>,
    thread: Option<std::thread::JoinHandle<()>>,
}

/// The thread closes the streams and drops the processor, plug-ins and all, when the engine
/// is gone, and the engine waits for that: quitting once ran the process's exit handlers
/// under it, and a plug-in being dropped crashed on what its library had already torn down.
impl Drop for DeviceThread {
    fn drop(&mut self) {
        self.jobs = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

impl DeviceThread {
    pub fn spawn() -> Result<Self, Error> {
        let (jobs, inbox) = mpsc::channel();
        let (outbox, done) = mpsc::channel();
        let thread = std::thread::Builder::new()
            .name("moody-devices".into())
            .spawn(move || run(inbox, outbox))
            .map_err(|e| Error(format!("the device thread did not start: {e}")))?;
        Ok(Self { jobs: Some(jobs), done, thread: Some(thread) })
    }

    /// A thread that is not there: the test takes the jobs and answers for the devices.
    #[cfg(test)]
    pub fn fake() -> (Self, mpsc::Receiver<Job>, mpsc::Sender<Done>) {
        let (jobs, inbox) = mpsc::channel();
        let (outbox, done) = mpsc::channel();
        (Self { jobs: Some(jobs), done, thread: None }, inbox, outbox)
    }

    pub fn send(&self, job: Job) {
        if let Some(jobs) = &self.jobs {
            let _ = jobs.send(job);
        }
    }

    pub fn take(&self) -> Option<Done> {
        self.done.try_recv().ok()
    }
}

fn run(inbox: mpsc::Receiver<Job>, outbox: mpsc::Sender<Done>) {
    let host = cpal::default_host();
    let mut parked: Option<Processor> = None;
    let mut output: Option<Output> = None;
    let mut input: Option<Input> = None;
    while let Ok(job) = inbox.recv() {
        match job {
            Job::List => {
                let _ = outbox.send(Done::List(list(&host)));
            }
            Job::Start { name, rate, buffer, plan, processor, stats, start } => {
                if let Some(running) = output.take() {
                    parked = running.close().or(parked);
                }
                parked = processor.or(parked);
                let started = match (find(&host, &name, true), parked.take()) {
                    (_, None) => Err(Error("the processor did not come back from the audio thread".into())),
                    (None, processor) => {
                        parked = processor;
                        Err(Error(format!("{name} is not connected")))
                    }
                    (Some(device), Some(mut processor)) => match config(&device, rate, buffer) {
                        Err(e) => {
                            parked = Some(processor);
                            Err(e)
                        }
                        Ok(config) => {
                            let _ = outbox.send(Done::Garbage(processor.replace_plan(plan)));
                            processor.prime();
                            stats.reset();
                            match Output::start(&device, config, processor, stats) {
                                Ok(running) => {
                                    // Read here, where a device may take its time.
                                    let workgroup = io_workgroup(&device);
                                    // As listed: the device's own name may be another's too.
                                    let opened = (name.clone(), running.rate, running.channels, workgroup);
                                    output = Some(running);
                                    Ok(opened)
                                }
                                Err((processor, e)) => {
                                    parked = processor;
                                    Err(e)
                                }
                            }
                        }
                    },
                };
                let _ = outbox.send(Done::Started(start, started));
            }
            Job::Stop { halt } => {
                if let Some(running) = output.take() {
                    parked = running.close().or(parked);
                }
                if let Some(processor) = parked.as_mut().filter(|_| halt) {
                    processor.halt();
                }
            }
            Job::Reconfigure(plan) => match parked.as_mut().filter(|_| output.is_none()) {
                Some(processor) => {
                    let _ = outbox.send(Done::Garbage(processor.replace_plan(plan)));
                }
                None => {
                    let _ = outbox.send(Done::Garbage(plan));
                }
            },
            Job::OpenInput { name, make, start } => {
                input = None;
                let opened = match find(&host, &name, false) {
                    None => Err(Error(format!("{name} is not connected"))),
                    Some(device) => Input::start(&device, make).map(|(opened, monitor)| {
                        let done = InputOpened {
                            name: name.clone(),
                            rate: opened.rate,
                            channels: opened.channels,
                            monitor,
                            lost: opened.lost.clone(),
                        };
                        input = Some(opened);
                        done
                    }),
                };
                let _ = outbox.send(Done::Input(start, opened));
            }
            Job::CloseInput => input = None,
        }
    }
    // The engine is gone: streams first, then what they played.
    drop(input);
    if let Some(running) = output.take() {
        parked = running.close().or(parked);
    }
    drop(parked);
}

/// The workgroup the device's IO thread is in (macOS): cpal keeps the device's CoreAudio id
/// to itself but gives its UID, which CoreAudio translates back.
fn io_workgroup(device: &cpal::Device) -> Option<Workgroup> {
    #[cfg(target_os = "macos")]
    return Workgroup::of_device(device.id().ok()?.id());
    #[cfg(not(target_os = "macos"))]
    {
        let _ = device;
        None
    }
}

fn name_of(device: &cpal::Device) -> String {
    device.description().map(|d| d.name().to_string()).unwrap_or_else(|_| "?".into())
}

/// The devices with outputs (or inputs), by the names they are listed and chosen by.
fn named(host: &cpal::Host, outputs: bool) -> Vec<(String, cpal::Device)> {
    let devices = match outputs {
        true => host.output_devices().map(|d| d.collect::<Vec<_>>()),
        false => host.input_devices().map(|d| d.collect::<Vec<_>>()),
    };
    // ALSA's "null" takes everything and plays nothing: never a device to be on.
    let mut devices: Vec<_> = devices.unwrap_or_default().into_iter().filter(|d| id_of(d).as_deref() != Some("null")).collect();
    // ALSA's "default" is listed only where the system's configuration names it.
    let default = match outputs {
        true => host.default_output_device(),
        false => host.default_input_device(),
    };
    if let Some(default) = default.filter(|d| id_of(d).is_some_and(|id| devices.iter().all(|e| id_of(e).as_ref() != Some(&id)))) {
        devices.insert(0, default);
    }
    let names: Vec<_> = devices.iter().map(|d| (name_of(d), id_of(d))).collect();
    unique(&names).into_iter().zip(devices).collect()
}

/// The device's own name, or the name and its id where another device has the same name
/// (ALSA's `hw:` and `plughw:` of one card do).
fn unique(names: &[(String, Option<String>)]) -> Vec<String> {
    let shared = |name: &String| names.iter().filter(|(n, _)| n == name).count() > 1;
    names
        .iter()
        .map(|(name, id)| match id {
            Some(id) if shared(name) => format!("{name} ({id})"),
            _ => name.clone(),
        })
        .collect()
}

fn id_of(device: &cpal::Device) -> Option<String> {
    device.id().ok().map(|id| id.id().to_string())
}

/// The device called `name` that has outputs (or inputs).
fn find(host: &cpal::Host, name: &str, outputs: bool) -> Option<cpal::Device> {
    named(host, outputs).into_iter().find(|(n, _)| n == name).map(|(_, d)| d)
}

/// The stream config for an output at `rate`, with `buffer` frames when given.
fn config(device: &cpal::Device, rate: u32, buffer: Option<u32>) -> Result<cpal::StreamConfig, Error> {
    let default = device.default_output_config().map_err(Error::from_display)?;
    if default.sample_format() != cpal::SampleFormat::F32 {
        return Err(Error(format!("only 32-bit float devices are supported so far; this one is {}", default.sample_format())));
    }
    let mut config = default.config();
    if let Some(frames) = buffer {
        config.buffer_size = cpal::BufferSize::Fixed(frames);
    }
    if rate != config.sample_rate {
        let supported = device
            .supported_output_configs()
            .map_err(Error::from_display)?
            .any(|r| r.channels() == config.channels && r.sample_format() == cpal::SampleFormat::F32 && r.contains_rate(rate));
        if !supported {
            return Err(Error(format!("{} does not offer {rate} Hz", name_of(device))));
        }
        config.sample_rate = rate;
    }
    Ok(config)
}

/// Every device with outputs, and every one with inputs, as the system has them now.
fn list(host: &cpal::Host) -> DeviceList {
    // By id: ALSA's default is "default" under another name than it is listed by.
    let default_out = host.default_output_device().map(|d| (id_of(&d), name_of(&d)));
    let default_in = host.default_input_device().map(|d| (id_of(&d), name_of(&d)));
    let info = |name: String, device: &cpal::Device, outputs: bool| -> Option<DeviceInfo> {
        let (default, ranges) = match outputs {
            true => (device.default_output_config().ok()?, device.supported_output_configs().ok()?.collect::<Vec<_>>()),
            false => (device.default_input_config().ok()?, device.supported_input_configs().ok()?.collect::<Vec<_>>()),
        };
        let channels = default.channels();
        let fitting = ranges.iter().filter(|r| r.channels() == channels && r.sample_format() == default.sample_format());
        let fitting: Vec<_> = fitting.collect();
        let rates = RATES.iter().copied().filter(|rate| fitting.iter().any(|r| r.contains_rate(*rate))).collect();
        let buffers = match default.buffer_size() {
            cpal::SupportedBufferSize::Range { min, max } => Some((*min, *max)),
            cpal::SupportedBufferSize::Unknown => None,
        };
        let default_one = if outputs { &default_out } else { &default_in };
        let is_default = default_one.as_ref().is_some_and(|(id, own)| match (id, id_of(device)) {
            (Some(id), Some(this)) => *id == this,
            _ => *own == name_of(device),
        });
        Some(DeviceInfo { name, channels, rates, rate: default.sample_rate(), buffers, default: is_default })
    };
    let outputs = named(host, true).into_iter().filter_map(|(name, d)| info(name, &d, true)).collect();
    let inputs = named(host, false).into_iter().filter_map(|(name, d)| info(name, &d, false)).collect();
    DeviceList { outputs, inputs }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn device(name: &str, default: bool) -> DeviceInfo {
        DeviceInfo { name: name.into(), channels: 2, rates: vec![48_000], rate: 48_000, buffers: None, default }
    }

    #[test]
    fn the_chosen_device_is_picked_or_else_the_default_with_why() {
        let list = [device("Speakers", false), device("Helix", false), device("Headphones", true)];
        let picked = |wanted, avoid| pick(&list, wanted, avoid).map(|(d, why)| (d.name.clone(), why));
        assert_eq!(picked(None, None), Some(("Headphones".into(), None)));
        assert_eq!(picked(Some("Helix"), None), Some(("Helix".into(), None)));
        assert_eq!(
            picked(Some("Scarlett"), None),
            Some(("Headphones".into(), Some("Scarlett is not connected; using Headphones".into())))
        );
        assert_eq!(
            picked(Some("Helix"), Some("Helix")),
            Some(("Headphones".into(), Some("Helix could not be opened; using Headphones".into())))
        );
        // The default that failed is passed over too.
        assert_eq!(picked(Some("Headphones"), Some("Headphones")).unwrap().0, "Speakers");
        assert_eq!(pick(&[], Some("Helix"), None), None);
        assert_eq!(pick(&[device("Helix", true)], Some("Helix"), Some("Helix")), None);
    }

    #[test]
    fn devices_that_share_a_name_are_told_apart_by_their_id() {
        let names = [
            ("PipeWire Sound Server".to_string(), Some("pipewire".to_string())),
            ("HDA Intel PCH, ALC892 Analog".to_string(), Some("hw:CARD=PCH,DEV=0".to_string())),
            ("HDA Intel PCH, ALC892 Analog".to_string(), Some("plughw:CARD=PCH,DEV=0".to_string())),
            ("Speakers".to_string(), None),
        ];
        assert_eq!(
            unique(&names),
            [
                "PipeWire Sound Server",
                "HDA Intel PCH, ALC892 Analog (hw:CARD=PCH,DEV=0)",
                "HDA Intel PCH, ALC892 Analog (plughw:CARD=PCH,DEV=0)",
                "Speakers",
            ]
        );
    }
}
