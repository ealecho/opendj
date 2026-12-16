//! Finds MIDI controllers, picks the Mixxx mapping for each by name, and runs
//! each one on its own thread. Plugging a controller in or out is picked up
//! within about a second, and [`Controllers::refresh`] reconnects them all.
//! USB HID controllers (see [`crate::hid`]) are found the same way, by the
//! vendor and product IDs their mappings name, and listed with the MIDI ones.

use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use midir::{Ignore, MidiInput, MidiOutput};
use opendj_control::ControlRegistry;

use crate::controller::Controller;
use crate::format::OpenDjMapping;
use crate::hid;
use crate::mapping::Mapping;

const CLIENT: &str = "openDJ";
const RESCAN: Duration = Duration::from_secs(1);
/// LEDs and connection callbacks are refreshed at least this often.
const POLL: Duration = Duration::from_millis(10);

/// A controller that is connected and running its mapping.
#[derive(Clone, Debug, PartialEq)]
pub struct ConnectedController {
    pub port: String,
    pub mapping: String,
    /// The Mixxx mapping's file name: the one it runs, or the one the own
    /// mapping it runs is based on.
    pub file: String,
}

/// Which mapping a device uses.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum MappingChoice {
    /// The mapping whose name matches the device's (see [`match_mapping`]).
    Auto,
    /// Not used as a controller.
    Off,
    /// This mapping file, by file name in the mappings folder.
    File(String),
    /// One of the DJ's own mappings, by its file: one made with Quick map,
    /// standing alone (or put over the Mixxx mapping it names).
    Own(PathBuf),
    /// No mapping: it plays instruments, even if a mapping matches its name
    /// or it is a DAW port.
    Instrument,
}

/// A MIDI device that is plugged in, whether or not it has a mapping.
#[derive(Clone, Debug, PartialEq)]
pub struct Port {
    pub name: String,
    /// The file name of the mapping it would use, or uses.
    pub mapping_file: Option<String>,
    /// That mapping's name, while it runs.
    pub running: Option<String>,
    /// A USB HID controller rather than a MIDI port: it runs an HID mapping,
    /// which can't be edited or mapped by hand.
    pub hid: bool,
    /// Why it isn't running, when openDJ knows: an HID device the system
    /// wouldn't open, say.
    pub problem: Option<String>,
    /// It plays instruments: it has no mapping (see [`Controllers::keyboards`]).
    pub keys: bool,
    /// What kind of controller it is: the running mapping's (or the one
    /// picked for it), Keys for a keyboard with no mapping, else the one
    /// picked for its mapping file, else Assignable.
    pub category: crate::browse::Category,
}

/// Running controller support. Dropping it stops every controller, which
/// runs the mappings' `shutdown` functions so LEDs go dark.
pub struct Controllers {
    connected: Arc<Mutex<Vec<ConnectedController>>>,
    shared: Arc<Shared>,
    /// Where the bundled mappings are.
    dir: PathBuf,
    stop: Arc<AtomicBool>,
    /// The device thread, until [`Controllers::shut_down`].
    thread: Mutex<Option<JoinHandle<()>>>,
}

/// Where notes from MIDI keyboards go: an instrument. Called on the
/// device's MIDI thread with the instrument (0 for `[Instrument1]`) and each
/// channel message (status, two data bytes).
pub type NoteSink = Arc<dyn Fn(usize, [u8; 3]) + Send + Sync>;

/// What the device thread and the app share besides `connected`.
#[derive(Default)]
struct Shared {
    /// Where devices with no mapping send their notes: MIDI keyboards play
    /// the instrument.
    notes: Mutex<Option<NoteSink>>,
    /// The devices playing the instrument now.
    keyboards: Mutex<Vec<String>>,
    /// Every MIDI input seen at the last scan, with the mapping file picked.
    ports: Mutex<Vec<(String, Option<PathBuf>)>>,
    /// Choices by [`device_key`]; devices not listed are Auto.
    choices: Mutex<HashMap<String, MappingChoice>>,
    /// The DJ's own mapping run in place of a Mixxx mapping, by the Mixxx
    /// mapping's file name: the own mapping's file.
    versions: Mutex<HashMap<String, PathBuf>>,
    /// Mixxx mappings (by file name) whose controllers restart at the next
    /// scan, because the own mapping they run changed.
    stale: Mutex<HashSet<String>>,
    /// Set when a choice changes, so the next scan comes at once.
    rescan: AtomicBool,
    /// Set by [`Controllers::refresh`]: every device is closed and the
    /// system's MIDI device list is read again from scratch.
    reconnect: AtomicBool,
    /// Every MIDI mapping there is: the bundled ones, then the ones the DJ
    /// added from a file (see [`Controllers::added_dir`]).
    mappings: Mutex<Vec<(String, PathBuf)>>,
    /// Where mappings added from a file live, if anywhere.
    added_dir: Mutex<Option<PathBuf>>,
    /// The HID controllers plugged in, by port name: the name of the
    /// mapping Automatic picks for each.
    hid_ports: Mutex<HashMap<String, String>>,
    /// The MIDI ports of keyboards whose knobs and buttons run over HID
    /// (`keys="midi"`), with their HID side's port: only their keys, strips
    /// and pedals play the instrument. Their other controllers (the knobs,
    /// in the keyboard's own MIDI mode) go to the HID mapping's script
    /// instead, through `twin_midi`.
    keys_only: Mutex<Vec<(String, String)>>,
    /// Controllers from a keys-only MIDI port waiting for its HID mapping,
    /// by HID port.
    twin_midi: Arc<Mutex<HashMap<String, Vec<[u8; 3]>>>>,
    /// Why a device couldn't be opened, by port name.
    problems: Mutex<HashMap<String, String>>,
}

/// A device's name without the parts that change between systems or
/// plug-ins (client and port numbers, "MIDI 1"): what choices are kept by.
pub fn device_key(port: &str) -> String {
    tokens(port).join(" ")
}

impl Controllers {
    /// Starts watching for devices. `choices` are the mappings picked
    /// before, by [`device_key`]; `versions` the DJ's own mappings used in
    /// place of Mixxx mappings (see [`Controllers::set_version`]).
    pub fn start(
        registry: Arc<ControlRegistry>,
        mappings_dir: PathBuf,
        choices: HashMap<String, MappingChoice>,
        versions: HashMap<String, PathBuf>,
    ) -> Self {
        Self::start_with_added(registry, mappings_dir, None, choices, versions)
    }

    /// As [`Controllers::start`], also reading the mappings the DJ added
    /// from a file in `added_dir` (see [`all_mappings`]).
    pub fn start_with_added(
        registry: Arc<ControlRegistry>,
        mappings_dir: PathBuf,
        added_dir: Option<PathBuf>,
        choices: HashMap<String, MappingChoice>,
        versions: HashMap<String, PathBuf>,
    ) -> Self {
        let connected = Arc::new(Mutex::new(Vec::new()));
        let shared = Arc::new(Shared {
            choices: Mutex::new(choices),
            versions: Mutex::new(versions),
            mappings: Mutex::new(all_mappings(&mappings_dir, added_dir.as_deref())),
            added_dir: Mutex::new(added_dir),
            ..Default::default()
        });
        let stop = Arc::new(AtomicBool::new(false));
        let thread = {
            let (connected, shared, stop) = (connected.clone(), shared.clone(), stop.clone());
            let dir = mappings_dir.clone();
            std::thread::Builder::new()
                .name("midi-devices".into())
                .spawn(move || watch_devices(registry, dir, connected, shared, stop))
                .expect("spawn MIDI device thread")
        };
        Self {
            connected,
            shared,
            dir: mappings_dir,
            stop,
            thread: Mutex::new(Some(thread)),
        }
    }

    /// Where mappings added from a file live, if anywhere.
    pub fn added_dir(&self) -> Option<PathBuf> {
        self.shared.added_dir.lock().unwrap().clone()
    }

    /// Reads the mappings again (after one was added from a file) and finds
    /// controllers again, so a plugged-in controller picks it up.
    pub fn reload_mappings(&self) {
        let added = self.added_dir();
        *self.shared.mappings.lock().unwrap() = all_mappings(&self.dir, added.as_deref());
        self.refresh();
    }

    pub fn connected(&self) -> Vec<ConnectedController> {
        self.connected.lock().unwrap().clone()
    }

    /// The MIDI devices plugged in now, and what each one runs.
    pub fn ports(&self) -> Vec<Port> {
        let connected = self.connected();
        let hid_ports = self.shared.hid_ports.lock().unwrap().clone();
        let problems = self.shared.problems.lock().unwrap().clone();
        let keyboards = self.keyboards();
        let ports: Vec<Port> = self
            .shared
            .ports
            .lock()
            .unwrap()
            .iter()
            .map(|(name, path)| Port {
                name: name.clone(),
                mapping_file: path
                    .as_ref()
                    .and_then(|p| p.file_name())
                    .map(|f| f.to_string_lossy().into_owned()),
                running: connected
                    .iter()
                    .find(|c| &c.port == name)
                    .map(|c| c.mapping.clone()),
                hid: hid_ports.contains_key(name),
                problem: problems.get(name).cloned(),
                keys: keyboards.contains(name),
                category: crate::browse::running_category(name)
                    .or_else(|| {
                        keyboards
                            .contains(name)
                            .then_some(crate::browse::Category::Keys)
                    })
                    .or_else(|| {
                        let f = path.as_ref()?.file_name()?;
                        crate::browse::chosen_category(&f.to_string_lossy())
                    })
                    .unwrap_or(crate::browse::Category::Assignable),
            })
            .collect();
        ports
    }

    /// Sends the notes of MIDI devices that have no mapping (keyboards) to
    /// `sink`, or nowhere.
    pub fn set_note_sink(&self, sink: Option<NoteSink>) {
        *self.shared.notes.lock().unwrap() = sink;
    }

    /// The MIDI devices with no mapping, whose notes play the instrument.
    pub fn keyboards(&self) -> Vec<String> {
        self.shared.keyboards.lock().unwrap().clone()
    }

    /// Every mapping there is: its name and file name.
    pub fn mappings(&self) -> Vec<(String, String)> {
        self.shared
            .mappings
            .lock()
            .unwrap()
            .iter()
            .filter_map(|(name, path)| {
                Some((
                    name.clone(),
                    path.file_name()?.to_string_lossy().into_owned(),
                ))
            })
            .collect()
    }

    /// The name of the mapping Automatic picks for `port`.
    pub fn auto_mapping(&self, port: &str) -> Option<String> {
        if let Some(name) = self.shared.hid_ports.lock().unwrap().get(port) {
            return Some(name.clone());
        }
        let mappings = self.shared.mappings.lock().unwrap();
        let path = match_mapping(port, &mappings)?;
        mappings
            .iter()
            .find(|(_, p)| p == path)
            .map(|(n, _)| n.clone())
    }

    pub fn choice(&self, port: &str) -> MappingChoice {
        self.shared
            .choices
            .lock()
            .unwrap()
            .get(&device_key(port))
            .cloned()
            .unwrap_or(MappingChoice::Auto)
    }

    /// Changes the mapping `port` uses; a running controller restarts with it.
    pub fn set_choice(&self, port: &str, choice: MappingChoice) {
        let mut choices = self.shared.choices.lock().unwrap();
        if choice == MappingChoice::Auto {
            choices.remove(&device_key(port));
        } else {
            choices.insert(device_key(port), choice);
        }
        self.shared.rescan.store(true, Ordering::Relaxed);
    }

    /// Runs the DJ's own mapping in the file `own` (see [`crate::own`]) in
    /// place of the Mixxx mapping `based_on` (a file name), or the Mixxx
    /// mapping itself again for `None`. Its controllers restart with it.
    pub fn set_version(&self, based_on: &str, own: Option<PathBuf>) {
        let mut versions = self.shared.versions.lock().unwrap();
        match own {
            Some(p) => versions.insert(based_on.to_string(), p),
            None => versions.remove(based_on),
        };
        self.reload(based_on);
    }

    /// Restarts the controllers running the Mixxx mapping `based_on`, or an
    /// own mapping based on it: after that own mapping was changed.
    pub fn reload(&self, based_on: &str) {
        self.shared
            .stale
            .lock()
            .unwrap()
            .insert(based_on.to_string());
        self.shared.rescan.store(true, Ordering::Relaxed);
    }

    /// Looks for devices now, closing and reopening every controller: for a
    /// controller that was plugged in but is not showing, or stopped
    /// answering.
    pub fn refresh(&self) {
        self.shared.reconnect.store(true, Ordering::Relaxed);
    }

    pub fn choices(&self) -> HashMap<String, MappingChoice> {
        self.shared.choices.lock().unwrap().clone()
    }

    /// Starts or stops keeping a copy of every message the controllers
    /// send, for the Controller Editor's "press a control to find it".
    pub fn set_monitor(&self, on: bool) {
        *MONITOR.lock().unwrap() = on.then(Vec::new);
    }

    /// While on, messages from the controllers are only watched (see
    /// [`Controllers::set_monitor`]), not acted on: for Map mode, where moving
    /// a control teaches it rather than playing a deck.
    pub fn set_learning(&self, on: bool) {
        LEARNING.store(on, Ordering::Relaxed);
    }

    /// The messages received since the last call, with the port each came
    /// from, while the monitor is on.
    pub fn take_monitored(&self) -> Vec<Monitored> {
        MONITOR
            .lock()
            .unwrap()
            .as_mut()
            .map(std::mem::take)
            .unwrap_or_default()
    }
}

/// A message from a controller, with the port it came from.
type Monitored = (String, Vec<u8>);

/// Messages kept for [`Controllers::take_monitored`]; `None` while off.
static MONITOR: Mutex<Option<Vec<Monitored>>> = Mutex::new(None);

/// See [`Controllers::set_learning`].
static LEARNING: AtomicBool = AtomicBool::new(false);

fn monitor(port: &str, msg: &[u8]) {
    if let Some(seen) = MONITOR.lock().unwrap().as_mut() {
        // Nobody is reading: don't grow without end.
        if seen.len() < 4096 {
            seen.push((port.to_string(), msg.to_vec()));
        }
    }
}

impl Controllers {
    /// Disconnects every device and waits for their threads: each mapping
    /// runs its shutdown (lights off) and its MIDI ports close while the
    /// threads are alive. For quitting, when the app may still hold the
    /// controllers; dropping them does the same.
    pub fn shut_down(&self) {
        self.stop.store(true, Ordering::Relaxed);
        let thread = self.thread.lock().unwrap().take();
        if let Some(t) = thread {
            let _ = t.join();
        }
    }

    /// As [`Controllers::shut_down`], waiting at most `limit`; whether the
    /// threads finished. The device thread asks the system for its MIDI
    /// ports every second, and a MIDI service that stops answering (seen
    /// with Windows MIDI Services) holds it inside that call for good: it
    /// is then left behind rather than waited for.
    pub fn shut_down_within(&self, limit: Duration) -> bool {
        self.stop.store(true, Ordering::Relaxed);
        let Some(thread) = self.thread.lock().unwrap().take() else {
            return true;
        };
        let until = Instant::now() + limit;
        while !thread.is_finished() && Instant::now() < until {
            std::thread::sleep(Duration::from_millis(10));
        }
        if thread.is_finished() {
            let _ = thread.join();
            true
        } else {
            false
        }
    }
}

impl Drop for Controllers {
    fn drop(&mut self) {
        self.shut_down();
    }
}

/// Words of a device or mapping name, minus ones that say nothing about
/// which device it is ("MIDI", port numbers). A model number joined to its
/// letters by a hyphen stays one word ("DDJ-800" → "ddj800"), so it isn't
/// dropped as a port number.
fn tokens(name: &str) -> Vec<String> {
    let lower = name.to_lowercase().replace("&amp;", " ");
    let chars: Vec<char> = lower.chars().collect();
    let joined: String = chars
        .iter()
        .enumerate()
        .filter(|&(i, &c)| {
            !(c == '-'
                && i > 0
                && chars[i - 1].is_alphabetic()
                && chars.get(i + 1).is_some_and(|n| n.is_ascii_digit()))
        })
        .map(|(_, &c)| c)
        .collect();
    joined
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty())
        .filter(|t| {
            !matches!(
                *t,
                "midi" | "port" | "in" | "out" | "usb" | "bluetooth" | "and"
            )
        })
        .filter(|t| !t.chars().all(|c| c.is_ascii_digit()))
        .map(str::to_string)
        .collect()
}

/// Model numbers standing on their own in a name ("DJControl Inpulse 300" →
/// "300"). [`tokens`] drops bare numbers as port numbers, so these only
/// break ties: three digits or more, which port numbers on macOS and Windows
/// never are.
fn model_numbers(name: &str) -> Vec<String> {
    name.split(|c: char| !c.is_alphanumeric())
        .filter(|t| t.len() >= 3 && t.chars().all(|c| c.is_ascii_digit()))
        .map(str::to_string)
        .collect()
}

/// Every number standing on its own in a name ("Beatmix 2/4" → "2", "4").
fn bare_numbers(name: &str) -> Vec<String> {
    name.split(|c: char| !c.is_alphanumeric())
        .filter(|t| !t.is_empty() && t.chars().all(|c| c.is_ascii_digit()))
        .map(str::to_string)
        .collect()
}

/// The mapping for a MIDI port: every word of the port's name must appear in
/// the mapping's name ("DDJ-FLX4" → "Pioneer DDJ-FLX4", "XONE:K2" →
/// "Allen&Heath Xone K1/K2/K3"); among those, one whose model numbers are
/// all in the port's name comes first ("DJControl Inpulse 300" → "Hercules
/// DJControl Inpulse 300", not "… 200"), then the most specific name.
///
/// A mapping that lists its ports (`<info><ports>`, or a version 2
/// mapping's device file's `match.midi_ports`; for a controller with two
/// ports that look alike, one of them for keys) matches only those: a port
/// whose words are the same as one listed, whatever their order or the
/// numbers the system adds, or whose name starts with one.
pub fn match_mapping<'a>(port: &str, mappings: &'a [(String, PathBuf)]) -> Option<&'a Path> {
    let port_tokens = tokens(port);
    if port_tokens.is_empty() {
        return None;
    }
    let same_words = |a: &[String], b: &[String]| {
        a.iter().all(|t| b.contains(t)) && b.iter().all(|t| a.contains(t))
    };
    let listed: Vec<(&Path, Vec<String>)> = mappings
        .iter()
        .map(|(_, path)| (path.as_path(), Mapping::read_ports(path)))
        .collect();
    // The same words, or (as device files' `match.midi_ports` say) the
    // start of the port's name: "XONE:K2" for "XONE:K2:XONE:K2 MIDI 1 28:0".
    let fits = |p: &str| same_words(&tokens(p), &port_tokens) || port.starts_with(p);
    if let Some((path, _)) = listed
        .iter()
        .find(|(_, ports)| ports.iter().any(|p| fits(p)))
    {
        return Some(path);
    }
    let port_numbers = model_numbers(port);
    mappings
        .iter()
        .zip(&listed)
        .filter(|(_, (_, ports))| ports.is_empty())
        .map(|(m, _)| m)
        .filter_map(|(name, path)| {
            let m = tokens(name);
            let missing = model_numbers(name)
                .iter()
                .filter(|n| !port_numbers.contains(n))
                .count();
            // A bare number in both names ("Beatmix 2" → "Beatmix 2/4")
            // only breaks ties between names that fit otherwise.
            let shared = bare_numbers(port)
                .iter()
                .filter(|n| bare_numbers(name).contains(n))
                .count();
            port_tokens
                .iter()
                .all(|t| m.contains(t))
                .then_some(((missing, usize::MAX - shared, m.len()), path))
        })
        .min_by_key(|(rank, _)| *rank)
        .map(|(_, p)| p.as_path())
}

/// The bundled MIDI mappings in `dir`, then the ones the DJ added from a
/// file in `added`: an added mapping takes the place of a bundled one of
/// the same name.
pub fn all_mappings(dir: &Path, added: Option<&Path>) -> Vec<(String, PathBuf)> {
    let added = added.map(list_mappings).unwrap_or_default();
    let mut out: Vec<_> = list_mappings(dir)
        .into_iter()
        .filter(|(name, _)| !added.iter().any(|(n, _)| n == name))
        .collect();
    out.extend(added);
    out
}

/// Names of all MIDI mappings in `dir`.
pub fn list_mappings(dir: &Path) -> Vec<(String, PathBuf)> {
    let Ok(entries) = std::fs::read_dir(dir) else {
        return Vec::new();
    };
    let mut v: Vec<_> = entries
        .flatten()
        .map(|e| e.path())
        .filter(|p| p.to_string_lossy().ends_with(".midi.xml") || crate::mapping::is_opendj_file(p))
        .filter(|p| !crate::mapping::is_hid_file(p))
        .filter_map(|p| Mapping::read_name(&p).map(|n| (n, p)))
        .collect();
    v.sort();
    v
}

/// The HID controllers plugged in, each with a port name of its own and the
/// mapping Automatic picks: the device's name for itself, or the mapping's,
/// numbered if two are alike. A device that is also a MIDI port running a
/// MIDI mapping (the DDJ-FLX10, whose jog screens are HID) takes the HID
/// mapping's name, so the two are told apart and each can be turned off.
fn hid_ports<'a>(
    devices: Vec<hid::DeviceInfo>,
    mappings: &'a [hid::HidMapping],
    midi_ports: &[String],
) -> Vec<(String, hid::DeviceInfo, &'a hid::HidMapping)> {
    let mut out: Vec<(String, hid::DeviceInfo, &hid::HidMapping)> = Vec::new();
    for d in devices {
        let Some(m) = hid::match_mapping(&d, mappings) else {
            continue;
        };
        let midi_twin = midi_ports
            .iter()
            .any(|p| *p == d.product || device_key(p) == device_key(&d.product));
        // A keyboard whose keys play over its own MIDI port (`keys="midi"`)
        // names its HID side after the mapping, so the two never share a
        // name and the MIDI port stays free to play instruments.
        let keys = m.2.iter().any(|p| p.keys);
        let base = if d.product.is_empty() || midi_twin || keys {
            m.0.clone()
        } else {
            d.product.clone()
        };
        let mut name = base.clone();
        let mut n = 1;
        while out.iter().any(|(p, _, _)| *p == name) || midi_ports.contains(&name) {
            n += 1;
            name = format!("{base} #{n}");
        }
        out.push((name, d, m));
    }
    out
}

/// The MIDI ports of `found` keyboards whose mapping says their keys play
/// over MIDI (`keys="midi"`), each with its HID side's port.
fn keys_only(
    midi_ports: &[String],
    found: &[(String, hid::DeviceInfo, &hid::HidMapping)],
) -> Vec<(String, String)> {
    midi_ports
        .iter()
        .filter_map(|p| {
            found
                .iter()
                .find(|(_, d, m)| {
                    m.2.iter().any(|product| product.keys)
                        && !d.product.is_empty()
                        && (*p == d.product || device_key(p) == device_key(&d.product))
                })
                .map(|(hid_port, _, _)| (p.clone(), hid_port.clone()))
        })
        .collect()
}

/// Controllers a keyboard's keys side still plays when its knobs run over
/// HID: mod wheel, breath, expression, sustain, sostenuto and soft pedals.
const KEYS_ONLY_CONTROLLERS: [u8; 6] = [1, 2, 11, 64, 66, 67];

/// Whether `data` from a keys-only port (see [`Shared::keys_only`]) plays.
fn keys_only_plays(data: [u8; 3]) -> bool {
    data[0] & 0xF0 != 0xB0 || KEYS_ONLY_CONTROLLERS.contains(&data[1])
}

/// The HID mapping file `port` should run, given the choices: the one
/// matched, or another HID mapping picked by file name; none when off.
fn pick_hid_mapping(
    port: &str,
    matched: &Path,
    dir: &Path,
    choices: &HashMap<String, MappingChoice>,
) -> Option<PathBuf> {
    match choices.get(&device_key(port)) {
        Some(MappingChoice::Off) => None,
        Some(MappingChoice::File(f))
            if crate::mapping::is_hid_file(&dir.join(f))
                && (dir.join(f).is_file()
                    || crate::mapping::moved_to_v2(&dir.join(f)).is_some()) =>
        {
            let path = dir.join(f);
            Some(crate::mapping::moved_to_v2(&path).unwrap_or(path))
        }
        _ => Some(matched.to_path_buf()),
    }
}

struct Device {
    stop: Arc<AtomicBool>,
    thread: JoinHandle<()>,
    mapping: PathBuf,
    own: Option<PathBuf>,
}

/// The own mapping run in place of the Mixxx mapping at `path`, if any.
fn own_for(path: &Path, versions: &HashMap<String, PathBuf>) -> Option<PathBuf> {
    let file = path.file_name()?.to_string_lossy();
    let old = crate::mapping::old_name(&file);
    std::iter::once(file.as_ref())
        .chain(old.as_deref())
        .find_map(|f| versions.get(f).filter(|p| p.is_file()).cloned())
}

/// Whether `file` is one of the DJ's own mappings rather than a Mixxx one.
pub fn is_own_file(file: &str) -> bool {
    file.ends_with(".json")
}

/// The mapping a controller runs: the Mixxx mapping at `path`, or the own
/// mapping `own` put over it; or the own mapping at `path`, put over the
/// Mixxx mapping it names, if any.
pub(crate) fn load_mapping(path: &Path, own: Option<&Path>) -> Result<Mapping, String> {
    if is_own_file(&path.to_string_lossy()) {
        let mine = OpenDjMapping::read(path)?;
        let dir = crate::default_mappings_dir().unwrap_or_default();
        let base = match &mine.based_on {
            Some(b) => Some(Mapping::load(&dir.join(b))?),
            None => None,
        };
        return Ok(mine.build(base.as_ref(), &dir));
    }
    let base = Mapping::load(path)?;
    let Some(own) = own else {
        return Ok(base);
    };
    let mine = OpenDjMapping::read(own)?;
    let dir = path.parent().unwrap_or(Path::new("."));
    Ok(mine.build(Some(&base), dir))
}

/// The mapping file `port` should run, given the choices.
fn pick_mapping(
    port: &str,
    dir: &Path,
    mappings: &[(String, PathBuf)],
    choices: &HashMap<String, MappingChoice>,
) -> Option<PathBuf> {
    // A file picked by name: an added mapping's, else a bundled one's.
    let named = |f: &str| {
        mappings
            .iter()
            .map(|(_, p)| p)
            .find(|p| p.file_name().is_some_and(|n| n == f) && !p.starts_with(dir))
            .cloned()
            .or_else(|| {
                let p = dir.join(f);
                match p.is_file() {
                    true => Some(p),
                    false => crate::mapping::moved_to_v2(&p),
                }
            })
    };
    match choices.get(&device_key(port)) {
        Some(MappingChoice::Off | MappingChoice::Instrument) => None,
        Some(MappingChoice::File(f)) if named(f).is_some() => named(f),
        Some(MappingChoice::Own(p)) if p.is_file() => Some(p.clone()),
        _ => match_mapping(port, mappings).map(Path::to_path_buf),
    }
}

fn watch_devices(
    registry: Arc<ControlRegistry>,
    dir: PathBuf,
    connected: Arc<Mutex<Vec<ConnectedController>>>,
    shared: Arc<Shared>,
    stop: Arc<AtomicBool>,
) {
    let stand_ins = stand_in_devices();
    let mut input = MidiInput::new(CLIENT).ok();
    let hid_mappings = hid::list_mappings(&dir);
    let mut hid_vendors: Vec<u16> = hid_mappings
        .iter()
        .flat_map(|(_, _, products)| products.iter().map(|p| p.vendor_id))
        .collect();
    hid_vendors.sort_unstable();
    hid_vendors.dedup();
    let mut hid_api = if hid_mappings.is_empty() {
        None
    } else {
        match hid::Hid::new() {
            Ok(h) => Some(h),
            Err(e) => {
                eprintln!("USB HID is unavailable ({e}); HID controllers are disabled");
                None
            }
        }
    };
    if input.is_none() && stand_ins.is_empty() && hid_api.is_none() {
        eprintln!("MIDI is unavailable; controllers are disabled");
        return;
    }

    let mut devices: HashMap<String, Device> = HashMap::new();
    let mut keyboards: HashMap<String, Keyboard> = HashMap::new();
    let mut last_scan: Option<Instant> = None;
    while !stop.load(Ordering::Relaxed) {
        let mut rescan = shared.rescan.swap(false, Ordering::Relaxed);
        if shared.reconnect.swap(false, Ordering::Relaxed) {
            rescan = true;
            for (port, d) in devices.drain() {
                d.stop.store(true, Ordering::Relaxed);
                let _ = d.thread.join();
                connected.lock().unwrap().retain(|c| c.port != port);
            }
            for (_, k) in keyboards.drain() {
                k.stop.store(true, Ordering::Relaxed);
                let _ = k.thread.join();
            }
            if let Ok(fresh) = MidiInput::new(CLIENT) {
                input = Some(fresh);
            }
            shared.problems.lock().unwrap().clear();
        }
        if rescan || last_scan.is_none_or(|t| t.elapsed() >= RESCAN) {
            last_scan = Some(Instant::now());
            let mut ports: Vec<String> = input
                .iter()
                .flat_map(|input| {
                    input
                        .ports()
                        .iter()
                        .filter_map(|p| input.port_name(p).ok())
                        .collect::<Vec<_>>()
                })
                .filter(|n| !n.contains(CLIENT) && !n.contains("Midi Through"))
                .collect();
            ports.extend(stand_ins.iter().map(|s| s.name.clone()));
            let mut picked: Vec<(String, Option<PathBuf>)> = {
                let choices = shared.choices.lock().unwrap();
                let mappings = shared.mappings.lock().unwrap();
                ports
                    .iter()
                    .map(|p| (p.clone(), pick_mapping(p, &dir, &mappings, &choices)))
                    .collect()
            };
            let mapped: Vec<String> = picked
                .iter()
                .filter(|(_, m)| m.is_some())
                .map(|(p, _)| p.clone())
                .collect();
            let found = match hid_api.as_mut() {
                Some(h) => hid_ports(h.scan(&hid_vendors), &hid_mappings, &mapped),
                None => Vec::new(),
            };
            {
                let choices = shared.choices.lock().unwrap();
                picked.extend(
                    found
                        .iter()
                        .map(|(p, _, m)| (p.clone(), pick_hid_mapping(p, &m.1, &dir, &choices))),
                );
            }
            // Only while the HID mapping runs (as of the last scan): if it
            // can't open, the knobs' own controllers are all there is.
            let running: Vec<_> = found
                .iter()
                .filter(|(p, _, _)| devices.get(p).is_some_and(|d| !d.thread.is_finished()))
                .cloned()
                .collect();
            *shared.keys_only.lock().unwrap() = keys_only(&ports, &running);
            *shared.hid_ports.lock().unwrap() = found
                .iter()
                .map(|(p, _, m)| (p.clone(), m.0.clone()))
                .collect();
            // A device unplugged may open next time it's plugged in.
            shared
                .problems
                .lock()
                .unwrap()
                .retain(|p, _| found.iter().any(|(f, _, _)| f == p));
            // HID devices found, by port name.
            let hid_found: HashMap<String, hid::DeviceInfo> =
                found.into_iter().map(|(p, d, _)| (p, d)).collect();
            let versions = shared.versions.lock().unwrap().clone();
            let stale = std::mem::take(&mut *shared.stale.lock().unwrap());
            // Unplugged, its thread ended (e.g. the mapping failed to load),
            // given another mapping, or its own mapping changed.
            let gone: Vec<String> = devices
                .iter()
                .filter(|(port, d)| {
                    let file = d.mapping.file_name().map(|f| f.to_string_lossy());
                    d.thread.is_finished()
                        || file.is_some_and(|f| stale.contains(f.as_ref()))
                        || d.own != own_for(&d.mapping, &versions)
                        || !picked
                            .iter()
                            .any(|(p, m)| p == *port && m.as_ref() == Some(&d.mapping))
                })
                .map(|(port, _)| port.clone())
                .collect();
            for port in gone {
                let d = devices.remove(&port).unwrap();
                d.stop.store(true, Ordering::Relaxed);
                let _ = d.thread.join();
                connected.lock().unwrap().retain(|c| c.port != port);
            }
            *shared.ports.lock().unwrap() = picked.clone();
            follow_keyboards(&mut keyboards, &picked, &stand_ins, &shared, &registry);
            for (port, path) in picked {
                if devices.contains_key(&port)
                    || connected.lock().unwrap().iter().any(|c| c.port == port)
                {
                    continue;
                }
                let Some(path) = path else {
                    continue;
                };
                if let Some(info) = hid_found.get(&port) {
                    // Not again and again: once it failed, only after it's
                    // plugged in again, or on Refresh.
                    if shared.problems.lock().unwrap().contains_key(&port) {
                        continue;
                    }
                    let opened = hid_api
                        .as_ref()
                        .map(|h| h.open(info))
                        .unwrap_or_else(|| Err("USB HID is unavailable".into()));
                    let device = match opened {
                        Ok(d) => d,
                        Err(e) => {
                            let problem = hid_open_problem(&e);
                            eprintln!("{port}: cannot open the HID device: {e}");
                            shared
                                .problems
                                .lock()
                                .unwrap()
                                .insert(port.clone(), problem);
                            continue;
                        }
                    };
                    let d_stop = Arc::new(AtomicBool::new(false));
                    let agent = crate::ni_agent::needs_agent(info.vendor_id, info.product_id)
                        .then(|| (info.product_id, info.serial.clone()));
                    let thread = {
                        let (registry, path, port, d_stop, connected, twin) = (
                            registry.clone(),
                            path.clone(),
                            port.clone(),
                            d_stop.clone(),
                            connected.clone(),
                            shared.clone(),
                        );
                        std::thread::Builder::new()
                            .name(format!("hid {port}"))
                            .spawn(move || {
                                // Held while the mapping runs.
                                let _agent = agent.map(|(product, serial)| {
                                    crate::ni_agent::Registration::start(
                                        product,
                                        serial,
                                        port.clone(),
                                    )
                                });
                                run_hid(&port, &path, device, registry, &d_stop, &connected, &twin)
                            })
                            .expect("spawn controller thread")
                    };
                    devices.insert(
                        port,
                        Device {
                            stop: d_stop,
                            thread,
                            mapping: path,
                            own: None,
                        },
                    );
                    continue;
                }
                let own = own_for(&path, &versions);
                let d_stop = Arc::new(AtomicBool::new(false));
                let stand_in = stand_ins.iter().find(|s| s.name == port).map(|s| {
                    let (tx, rx) = mpsc::channel();
                    *s.sender.lock().unwrap() = Some(tx);
                    rx
                });
                let thread = {
                    let (registry, path, own, port, d_stop, connected) = (
                        registry.clone(),
                        path.clone(),
                        own.clone(),
                        port.clone(),
                        d_stop.clone(),
                        connected.clone(),
                    );
                    std::thread::Builder::new()
                        .name(format!("midi {port}"))
                        .spawn(move || match stand_in {
                            Some(rx) => {
                                let name = port.clone();
                                run_controller(
                                    &port,
                                    None,
                                    &path,
                                    own.as_deref(),
                                    registry,
                                    &d_stop,
                                    &connected,
                                    rx,
                                    |m| eprintln!("{name} <- {m:02X?}"),
                                )
                            }
                            None => run_device(
                                &port,
                                &path,
                                own.as_deref(),
                                registry,
                                &d_stop,
                                &connected,
                            ),
                        })
                        .expect("spawn controller thread")
                };
                devices.insert(
                    port,
                    Device {
                        stop: d_stop,
                        thread,
                        mapping: path,
                        own,
                    },
                );
            }
        }
        wait_for_system(Duration::from_millis(100));
    }
    for (_, d) in devices.drain() {
        d.stop.store(true, Ordering::Relaxed);
        let _ = d.thread.join();
    }
    for (_, k) in keyboards.drain() {
        k.stop.store(true, Ordering::Relaxed);
        let _ = k.thread.join();
    }
}

/// A device with no mapping, open to play the instrument.
struct Keyboard {
    stop: Arc<AtomicBool>,
    thread: JoinHandle<()>,
}

/// Opens the devices that have no mapping (and aren't the computer's own
/// ports or turned off) as keyboards, and closes those that went away or
/// got a mapping.
fn follow_keyboards(
    keyboards: &mut HashMap<String, Keyboard>,
    picked: &[(String, Option<PathBuf>)],
    stand_ins: &[StandIn],
    shared: &Arc<Shared>,
    registry: &Arc<ControlRegistry>,
) {
    let choices = shared.choices.lock().unwrap().clone();
    let hid_ports = shared.hid_ports.lock().unwrap().clone();
    let wanted: Vec<&String> = picked
        .iter()
        .filter(|(port, path)| {
            plays_instruments(
                port,
                path.is_some(),
                choices.get(&device_key(port)),
                hid_ports.contains_key(port.as_str()),
            ) && !stand_ins.iter().any(|s| &s.name == port)
        })
        .map(|(port, _)| port)
        .collect();
    keyboards.retain(|port, k| {
        let keep = wanted.contains(&port) && !k.thread.is_finished();
        if !keep {
            k.stop.store(true, Ordering::Relaxed);
        }
        keep
    });
    for port in wanted {
        if keyboards.contains_key(port) {
            continue;
        }
        let stop = Arc::new(AtomicBool::new(false));
        let thread = {
            let (port, stop, shared) = (port.clone(), stop.clone(), shared.clone());
            let watch = crate::routing::DeckWatch::new(registry);
            eprintln!("{port}: plays instruments");
            std::thread::Builder::new()
                .name(format!("midi keys {port}"))
                .spawn(move || run_keyboard(&port, &stop, &shared, watch))
                .expect("spawn MIDI keyboard thread")
        };
        keyboards.insert(port.clone(), Keyboard { stop, thread });
    }
    let mut names: Vec<String> = keyboards.keys().cloned().collect();
    names.sort();
    *shared.keyboards.lock().unwrap() = names;
}

/// Whether a device plays instruments: one with no mapping running, unless
/// it is off, one of the computer's own ports, a keyboard's DAW port, or the
/// MIDI side of an HID controller that runs its HID mapping (the Maschine
/// Mikro MK3's). Picking "Play instruments" for it always does.
fn plays_instruments(
    port: &str,
    mapped: bool,
    choice: Option<&MappingChoice>,
    hid_twin: bool,
) -> bool {
    match choice {
        Some(MappingChoice::Instrument) => true,
        Some(MappingChoice::Off) => false,
        _ => {
            !mapped
                && !hid_twin
                && !crate::is_system_port(port)
                && !crate::routing::is_daw_port(port)
        }
    }
}

/// Channel messages (notes, controllers, pitch bend) from `port` go to the
/// note sink until `stop`, while the deck it is set to holds the instrument
/// and it is the keyboard and channel chosen to play it (see
/// [`crate::routing`]).
fn run_keyboard(
    port: &str,
    stop: &AtomicBool,
    shared: &Arc<Shared>,
    watch: crate::routing::DeckWatch,
) {
    let Ok(mut input) = MidiInput::new(CLIENT) else {
        return;
    };
    input.ignore(Ignore::All);
    let Some(in_port) = input
        .ports()
        .into_iter()
        .find(|p| input.port_name(p).as_deref() == Ok(port))
    else {
        return;
    };
    let (name, shared_in) = (port.to_string(), shared.clone());
    let route = crate::routing::route(port);
    let device = crate::routing::device_hash(port);
    // The instrument each held note (channel * 128 + note) went to.
    const NOT_HELD: u8 = u8::MAX;
    let mut held = vec![NOT_HELD; 16 * 128];
    // Notes the Session took: their note offs go to it too, even once it
    // stops taking notes (the Session hidden, another track picked).
    let mut session_held = vec![false; 16 * 128];
    let conn = input.connect(
        &in_port,
        "openDJ keys",
        move |_, msg, _| {
            monitor(&name, msg);
            if LEARNING.load(Ordering::Relaxed) {
                return;
            }
            let Some(data) = channel_message(msg) else {
                return;
            };
            if data[0] & 0xF0 == 0xB0 && !keys_only_plays(data) {
                let hid = shared_in
                    .keys_only
                    .lock()
                    .unwrap()
                    .iter()
                    .find(|(midi, _)| *midi == name)
                    .map(|(_, hid)| hid.clone());
                if let Some(hid) = hid {
                    let mut waiting = shared_in.twin_midi.lock().unwrap();
                    let queue = waiting.entry(hid).or_default();
                    // Nobody reading: don't grow without end.
                    if queue.len() < 1024 {
                        queue.push(data);
                    }
                    return;
                }
            }
            let note_on = data[0] & 0xF0 == 0x90 && data[2] > 0;
            let note_off = data[0] & 0xF0 == 0x80 || data[0] & 0xF0 == 0x90 && data[2] == 0;
            let key = (data[0] & 15) as usize * 128 + (data[1] & 127) as usize;
            // The Session takes every note while it shows (a note off for
            // a note an instrument started still goes to that instrument).
            if note_off && session_held[key] {
                session_held[key] = false;
                if let Some(sink) = shared_in.notes.lock().unwrap().as_ref() {
                    sink(0, data);
                }
                return;
            }
            if crate::routing::session_keys() && !(note_off && held[key] != NOT_HELD) {
                if let Some(sink) = shared_in.notes.lock().unwrap().as_ref() {
                    if note_on {
                        crate::routing::heard(&name);
                        session_held[key] = true;
                    }
                    sink(0, data);
                }
                return;
            }
            let target = if note_off {
                // A note off goes where its note on went, so no note is
                // left hanging when the instrument moves meanwhile.
                match held[key] {
                    NOT_HELD => None,
                    n => Some(n as usize),
                }
            } else {
                // An instrument set to take this keyboard or channel plays
                // it; else the one its deck choice reaches. Pinned to a
                // deck without an instrument: nothing reaches it.
                let choice = crate::routing::DeckChoice::from_u8(route.load(Ordering::Relaxed));
                crate::routing::instrument_for(device, data[0], watch.target(choice))
            };
            let Some(n) = target else {
                return;
            };
            if let Some(sink) = shared_in.notes.lock().unwrap().as_ref() {
                if note_on {
                    crate::routing::heard(&name);
                    held[key] = n as u8;
                } else if note_off {
                    held[key] = NOT_HELD;
                }
                sink(n, data);
            }
        },
        (),
    );
    let Ok(_conn) = conn else {
        return;
    };
    while !stop.load(Ordering::Relaxed) {
        std::thread::sleep(Duration::from_millis(50));
    }
}

/// A channel voice message as three bytes, the unused one 0; anything else
/// (system messages, running status cut short) is none.
fn channel_message(msg: &[u8]) -> Option<[u8; 3]> {
    let status = *msg.first()?;
    let len = match status & 0xF0 {
        0x80 | 0x90 | 0xA0 | 0xB0 | 0xE0 => 3,
        0xC0 | 0xD0 => 2,
        _ => return None,
    };
    if msg.len() < len {
        return None;
    }
    Some([status, msg[1], if len == 3 { msg[2] } else { 0 }])
}

/// Waits `time` on the device thread. On macOS and iPadOS the thread's run loop runs
/// meanwhile: CoreMIDI tells this process about devices plugged in or out
/// through the run loop of the thread that opened MIDI first, and without it
/// the device list stays as it was at start.
#[cfg(any(target_os = "macos", target_os = "ios"))]
fn wait_for_system(time: Duration) {
    use std::ffi::c_void;
    #[link(name = "CoreFoundation", kind = "framework")]
    unsafe extern "C" {
        static kCFRunLoopDefaultMode: *const c_void;
        fn CFRunLoopRunInMode(mode: *const c_void, seconds: f64, return_after: u8) -> i32;
    }
    const FINISHED: i32 = 1;
    let start = Instant::now();
    // SAFETY: runs this thread's own run loop in the default mode.
    let result = unsafe { CFRunLoopRunInMode(kCFRunLoopDefaultMode, time.as_secs_f64(), 0) };
    // With nothing to wait on, the run loop returns at once.
    if result == FINISHED {
        std::thread::sleep(time.saturating_sub(start.elapsed()));
    }
}

#[cfg(not(any(target_os = "macos", target_os = "ios")))]
fn wait_for_system(time: Duration) {
    std::thread::sleep(time);
}

fn run_device(
    port: &str,
    mapping_path: &Path,
    own: Option<&Path>,
    registry: Arc<ControlRegistry>,
    stop: &AtomicBool,
    connected: &Mutex<Vec<ConnectedController>>,
) {
    let (tx, rx) = mpsc::channel::<Vec<u8>>();
    let Ok(mut input) = MidiInput::new(CLIENT) else {
        return;
    };
    input.ignore(Ignore::TimeAndActiveSense);
    let Some(in_port) = input
        .ports()
        .into_iter()
        .find(|p| input.port_name(p).as_deref() == Ok(port))
    else {
        return;
    };
    let _in_conn = match input.connect(
        &in_port,
        "openDJ in",
        move |_, msg, _| {
            let _ = tx.send(msg.to_vec());
        },
        (),
    ) {
        Ok(c) => c,
        Err(e) => {
            // Windows lets only one app at a time open a MIDI device.
            let hint = if cfg!(windows) {
                " (is another DJ app using it?)"
            } else {
                ""
            };
            eprintln!("{port}: cannot open MIDI input: {e}{hint}");
            return;
        }
    };
    let mut out_conn = open_midi_output(port);
    let out_name = midi_output_name(port);
    let send = move |m: &[u8]| {
        if let Some(out) = out_conn.as_mut() {
            let _ = out.send(m);
        }
    };
    run_controller(
        port,
        out_name.as_deref(),
        mapping_path,
        own,
        registry,
        stop,
        connected,
        rx,
        send,
    );
}

/// The MIDI output with the same name as input `port`, or failing that the
/// closest one: some systems name the two directions slightly differently.
fn open_midi_output(port: &str) -> Option<midir::MidiOutputConnection> {
    let output = MidiOutput::new(CLIENT).ok()?;
    let name = midi_output_name(port)?;
    let p = output
        .ports()
        .into_iter()
        .find(|p| output.port_name(p).as_deref() == Ok(name.as_str()))?;
    output.connect(&p, "openDJ out").ok()
}

/// The name of the MIDI output [`open_midi_output`] opens for `port`.
fn midi_output_name(port: &str) -> Option<String> {
    let output = MidiOutput::new(CLIENT).ok()?;
    let ports = output.ports();
    let want = tokens(port);
    let p = ports
        .iter()
        .find(|p| output.port_name(p).as_deref() == Ok(port))
        .or_else(|| {
            ports
                .iter()
                .find(|p| output.port_name(p).is_ok_and(|n| tokens(&n) == want))
        })?;
    output.port_name(p).ok()
}

/// Runs a mapping until `stop` is set or the input ends.
#[allow(clippy::too_many_arguments)]
fn run_controller(
    port: &str,
    out_name: Option<&str>,
    mapping_path: &Path,
    own: Option<&Path>,
    registry: Arc<ControlRegistry>,
    stop: &AtomicBool,
    connected: &Mutex<Vec<ConnectedController>>,
    rx: mpsc::Receiver<Vec<u8>>,
    mut send: impl FnMut(&[u8]),
) {
    let mapping = match load_mapping(mapping_path, own) {
        Ok(m) => m,
        Err(e) => {
            let file = own.unwrap_or(mapping_path);
            eprintln!("{port}: cannot read {}: {e}", file.display());
            return;
        }
    };
    let mapping_name = mapping.name.clone();
    let mut controller = match Controller::new(port, mapping, registry) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{port}: mapping {mapping_name} failed to load: {e}");
            return;
        }
    };
    controller.publish_positions();
    controller.follow_deck_choice(port);
    if let Some(f) = mapping_path.file_name() {
        controller.kind_from(&f.to_string_lossy());
    }
    eprintln!("{port}: using mapping {mapping_name}");
    // 2.1 `clock`: the app's MIDI clock goes to its output too.
    let clock_port = out_name
        .filter(|_| controller.mapping().clock)
        .map(str::to_string);
    if let Some(p) = &clock_port {
        crate::clock::want(p);
    }
    connected.lock().unwrap().push(ConnectedController {
        port: port.to_string(),
        mapping: mapping_name,
        file: mapping_path
            .file_name()
            .map(|f| f.to_string_lossy().into_owned())
            .unwrap_or_default(),
    });
    let mut flush = |c: &mut Controller| {
        for m in c.take_output() {
            send(&m);
        }
    };
    flush(&mut controller);
    while !stop.load(Ordering::Relaxed) {
        let now = Instant::now();
        let deadline = controller
            .next_deadline()
            .map_or(now + POLL, |d| d.min(now + POLL));
        match rx.recv_timeout(deadline.saturating_duration_since(now)) {
            Ok(msg) => {
                let learning = LEARNING.load(Ordering::Relaxed);
                monitor(port, &msg);
                if !learning {
                    controller.receive(&msg);
                }
                while let Ok(msg) = rx.try_recv() {
                    monitor(port, &msg);
                    if !learning {
                        controller.receive(&msg);
                    }
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
        controller.poll(Instant::now());
        flush(&mut controller);
    }
    controller.shutdown();
    controller.poll(Instant::now());
    flush(&mut controller);
    if let Some(p) = &clock_port {
        crate::clock::forget(p);
    }
    connected.lock().unwrap().retain(|c| c.port != port);
}

/// What to tell the DJ when an HID device won't open.
fn hid_open_problem(error: &str) -> String {
    if cfg!(target_os = "linux") {
        "Linux didn't let openDJ open it. Add the udev rule from the controllers guide, \
         then plug it in again."
            .into()
    } else if cfg!(windows) {
        format!("Windows didn't let openDJ open it ({error}). Is another DJ app using it?")
    } else {
        format!("The system didn't let openDJ open it ({error}). Quit Traktor and try again.")
    }
}

/// Runs an HID mapping until `stop` is set or the device goes away.
fn run_hid(
    port: &str,
    mapping_path: &Path,
    device: hid::Device,
    registry: Arc<ControlRegistry>,
    stop: &AtomicBool,
    connected: &Mutex<Vec<ConnectedController>>,
    shared: &Shared,
) {
    use hid::Io;
    let mapping = match Mapping::load(mapping_path) {
        Ok(m) => m,
        Err(e) => {
            eprintln!("{port}: cannot read {}: {e}", mapping_path.display());
            return;
        }
    };
    let mapping_name = mapping.name.clone();
    let device = std::rc::Rc::new(device);
    let mut controller = match Controller::new_hid(port, mapping, registry, device.clone()) {
        Ok(c) => c,
        Err(e) => {
            eprintln!("{port}: mapping {mapping_name} failed to load: {e}");
            return;
        }
    };
    controller.follow_deck_choice(port);
    if let Some(f) = mapping_path.file_name() {
        controller.kind_from(&f.to_string_lossy());
    }
    eprintln!("{port}: using HID mapping {mapping_name}");
    connected.lock().unwrap().push(ConnectedController {
        port: port.to_string(),
        mapping: mapping_name,
        file: mapping_path
            .file_name()
            .map(|f| f.to_string_lossy().into_owned())
            .unwrap_or_default(),
    });
    let flush = |c: &mut Controller| {
        for report in c.take_reports() {
            if let Err(e) = device.write(&report) {
                eprintln!("{port}: HID write failed: {e}");
                c.report_failed(report[0]);
            }
        }
    };
    flush(&mut controller);
    let mut buf = [0u8; hid::BUFFER];
    let mut midi_out = None;
    'run: while !stop.load(Ordering::Relaxed) {
        let now = Instant::now();
        let deadline = controller
            .next_deadline()
            .map_or(now + POLL, |d| d.min(now + POLL));
        let mut wait = deadline.saturating_duration_since(now).as_millis() as i32;
        // Everything waiting, then on to timers and lights.
        loop {
            match device.read(&mut buf, wait) {
                Ok(0) => break,
                Ok(n) => controller.receive_report(&buf[..n]),
                Err(e) => {
                    // Unplugged: the next scan notices it's gone.
                    eprintln!("{port}: HID read failed: {e}");
                    break 'run;
                }
            }
            wait = 0;
        }
        // The knobs a keyboard sends over its MIDI port (`keys="midi"`).
        let twin = shared
            .twin_midi
            .lock()
            .unwrap()
            .remove(port)
            .unwrap_or_default();
        for msg in twin {
            controller.receive_twin(msg);
        }
        controller.poll(Instant::now());
        flush(&mut controller);
        // And what the mapping sends back to that MIDI port.
        let out = controller.take_output();
        if !out.is_empty() {
            if midi_out.is_none() {
                let midi_port = shared
                    .keys_only
                    .lock()
                    .unwrap()
                    .iter()
                    .find(|(_, hid)| hid == port)
                    .map(|(midi, _)| midi.clone());
                midi_out = midi_port.and_then(|p| open_midi_output(&p));
            }
            if let Some(conn) = midi_out.as_mut() {
                for m in out {
                    let _ = conn.send(&m);
                }
            }
        }
    }
    controller.shutdown();
    controller.poll(Instant::now());
    flush(&mut controller);
    connected.lock().unwrap().retain(|c| c.port != port);
}

/// A stand-in device for trying mappings without hardware:
/// `OPENDJ_VIRTUAL_MIDI="Midi Fighter Twister=/tmp/twister"` reads MIDI
/// messages as hex lines ("B0 11 40") from that file or FIFO, as if they came
/// from a device with that name. It's listed with the devices plugged in,
/// so it gets a mapping the same way. Messages to the device are printed.
struct StandIn {
    name: String,
    /// Where the lines read go: the controller running for it now.
    sender: Arc<Mutex<Option<mpsc::Sender<Vec<u8>>>>>,
}

fn stand_in_devices() -> Vec<StandIn> {
    let Ok(spec) = std::env::var("OPENDJ_VIRTUAL_MIDI") else {
        return Vec::new();
    };
    let mut out = Vec::new();
    for entry in spec.split(';').filter(|e| !e.is_empty()) {
        let Some((port, file)) = entry.split_once('=') else {
            continue;
        };
        let sender: Arc<Mutex<Option<mpsc::Sender<Vec<u8>>>>> = Arc::default();
        let (to, file) = (sender.clone(), PathBuf::from(file));
        std::thread::spawn(move || {
            use std::io::BufRead;
            let Ok(f) = std::fs::File::open(&file) else {
                return;
            };
            for line in std::io::BufReader::new(f).lines().map_while(Result::ok) {
                let bytes: Vec<u8> = line
                    .split_whitespace()
                    .filter_map(|b| u8::from_str_radix(b, 16).ok())
                    .collect();
                if let (false, Some(tx)) = (bytes.is_empty(), to.lock().unwrap().as_ref()) {
                    let _ = tx.send(bytes);
                }
            }
        });
        out.push(StandIn {
            name: port.to_string(),
            sender,
        });
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Mappings added from a file come after the bundled ones, take the
    /// place of a bundled one with the same name, and can be picked by
    /// file name.
    #[test]
    fn added_mappings_join_the_bundled_ones() {
        let root = std::env::temp_dir().join(format!("opendj-added-maps-{}", std::process::id()));
        let (bundled, added) = (root.join("bundled"), root.join("added"));
        std::fs::create_dir_all(&bundled).unwrap();
        std::fs::create_dir_all(&added).unwrap();
        let xml = |name: &str| {
            format!(
                "<MixxxControllerPreset><info><name>{name}</name></info></MixxxControllerPreset>"
            )
        };
        std::fs::write(
            bundled.join("Pioneer-DDJ-FLX4.midi.xml"),
            xml("Pioneer DDJ-FLX4"),
        )
        .unwrap();
        std::fs::write(bundled.join("Numark NS6.midi.xml"), xml("Numark NS6")).unwrap();
        std::fs::write(
            added.join("Pioneer DDJ-FLX4 Mixxx.midi.xml"),
            xml("Pioneer DDJ-FLX4"),
        )
        .unwrap();
        std::fs::write(
            added.join("Numark Mixtrack Platinum FX.midi.xml"),
            xml("Numark Mixtrack Platinum FX"),
        )
        .unwrap();
        let all = all_mappings(&bundled, Some(&added));
        let names: Vec<&str> = all.iter().map(|(n, _)| n.as_str()).collect();
        assert_eq!(
            names,
            [
                "Numark NS6",
                "Numark Mixtrack Platinum FX",
                "Pioneer DDJ-FLX4"
            ]
        );
        let flx4 = match_mapping("DDJ-FLX4", &all).unwrap();
        assert!(flx4.starts_with(&added), "{flx4:?}");
        let platinum = match_mapping("Mixtrack Platinum FX", &all).unwrap();
        assert!(platinum.starts_with(&added));
        let mut choices = HashMap::new();
        choices.insert(
            device_key("Some Pad"),
            MappingChoice::File("Numark Mixtrack Platinum FX.midi.xml".into()),
        );
        assert_eq!(
            pick_mapping("Some Pad", &bundled, &all, &choices),
            Some(added.join("Numark Mixtrack Platinum FX.midi.xml"))
        );
        assert_eq!(all_mappings(&bundled, None).len(), 2);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn only_devices_with_nothing_else_to_do_play_instruments() {
        let off = MappingChoice::Off;
        let keys = MappingChoice::Instrument;
        assert!(plays_instruments("Arturia MicroFreak", false, None, false));
        // A DJ controller running its mapping never does.
        assert!(!plays_instruments("XONE:K2", true, None, false));
        assert!(!plays_instruments(
            "Arturia MicroFreak",
            false,
            Some(&off),
            false
        ));
        // DAW ports, the computer's own ports and an HID controller's MIDI
        // side don't, unless picked.
        assert!(!plays_instruments(
            "Komplete Kontrol M DAW",
            false,
            None,
            false
        ));
        assert!(!plays_instruments("Network Session 1", false, None, false));
        assert!(!plays_instruments("Maschine Mikro MK3", false, None, true));
        assert!(plays_instruments(
            "Komplete Kontrol M DAW",
            false,
            Some(&keys),
            false
        ));
    }

    #[test]
    fn keyboards_send_channel_messages_only() {
        assert_eq!(channel_message(&[0x90, 60, 100]), Some([0x90, 60, 100]));
        assert_eq!(channel_message(&[0xE1, 0, 64]), Some([0xE1, 0, 64]));
        assert_eq!(channel_message(&[0xC0, 5]), Some([0xC0, 5, 0]));
        assert_eq!(channel_message(&[0x90, 60]), None, "cut short");
        assert_eq!(channel_message(&[0xF8]), None, "clock");
        assert_eq!(channel_message(&[]), None);
    }

    #[test]
    fn matches_ports_to_mappings() {
        let dir = crate::default_mappings_dir().unwrap();
        let mappings = list_mappings(&dir);
        assert!(mappings.len() > 100);
        let name = |port: &str| {
            match_mapping(port, &mappings)
                .map(|p| p.file_name().unwrap().to_string_lossy().into_owned())
        };
        for (port, file) in [
            ("DDJ-FLX4", "Pioneer-DDJ-FLX4.opendj-mapping"),
            (
                "DDJ-FLX4:DDJ-FLX4 MIDI 1 24:0",
                "Pioneer-DDJ-FLX4.opendj-mapping",
            ),
            // openDJ's own K2 mapping comes before Mixxx's.
            (
                "XONE:K2",
                "Allen and Heath Xone K2 - 2 Decks.opendj-mapping",
            ),
            (
                "XONE:K2:XONE:K2 MIDI 1 28:0",
                "Allen and Heath Xone K2 - 2 Decks.opendj-mapping",
            ),
            ("PIONEER DDJ-SX", "Pioneer DDJ-SX.opendj-mapping"),
            ("PIONEER DDJ-SX2", "Pioneer DDJ-SX2.opendj-mapping"),
            ("PIONEER DDJ-RX", "Pioneer DDJ-RX.opendj-mapping"),
            ("DDJ-RB", "Pioneer-DDJ-RB.opendj-mapping"),
            ("DDJ-RR", "Pioneer DDJ-RR.opendj-mapping"),
            ("DDJ-RZ", "Pioneer DDJ-RZ.opendj-mapping"),
            ("DDJ-RZX", "Pioneer DDJ-RZX.opendj-mapping"),
            ("PIONEER DDJ-SZ", "Pioneer DDJ-SZ.opendj-mapping"),
            ("PIONEER DDJ-ERGO", "Pioneer-DDJ-ERGO.opendj-mapping"),
            ("PIONEER DDJ-WeGO", "Pioneer-DDJ-WeGO.opendj-mapping"),
            ("PIONEER DDJ-WeGO2", "Pioneer-DDJ-WeGO2.opendj-mapping"),
            ("DDJ-WeGO3", "Pioneer-DDJ-WeGO3.opendj-mapping"),
            ("DDJ-WeGO4", "Pioneer-DDJ-WeGO4.opendj-mapping"),
            ("PIONEER DDJ-800", "Pioneer-DDJ-800.opendj-mapping"),
            ("DDJ-1000", "Pioneer-DDJ-1000.opendj-mapping"),
            ("XDJ-AZ", "Pioneer-XDJ-AZ.opendj-mapping"),
            ("OPUS-QUAD", "Pioneer-OPUS-QUAD.opendj-mapping"),
            ("PIONEER XDJ-RX", "Pioneer-XDJ-RX.opendj-mapping"),
            ("XDJ-RX", "Pioneer-XDJ-RX.opendj-mapping"),
            ("Pioneer DJ XDJ-RX2", "Pioneer-XDJ-RX2.opendj-mapping"),
            ("XDJ-RX2", "Pioneer-XDJ-RX2.opendj-mapping"),
            ("Pioneer DJ XDJ-RR", "Pioneer-XDJ-RR.opendj-mapping"),
            ("XDJ-XZ", "Pioneer-XDJ-XZ.opendj-mapping"),
            ("PIONEER XDJ-AERO", "Pioneer-XDJ-AERO.opendj-mapping"),
            ("PIONEER XDJ-R1", "Pioneer-XDJ-R1.opendj-mapping"),
            ("XDJ-AN", "Pioneer-XDJ-AN.opendj-mapping"),
            ("OMNIS-DUO", "AlphaTheta-OMNIS-DUO.opendj-mapping"),
            ("DDJ-FLX10", "Pioneer-DDJ-FLX10.opendj-mapping"),
            ("DDJ-FLX6", "Pioneer-DDJ-FLX6.opendj-mapping"),
            ("DDJ-GRV6", "Pioneer-DDJ-GRV6.opendj-mapping"),
            (
                "DDJ-GRV6:DDJ-GRV6 MIDI 1 24:0",
                "Pioneer-DDJ-GRV6.opendj-mapping",
            ),
            ("XDJ-RX3", "Pioneer-XDJ-RX3.opendj-mapping"),
            ("DDJ-400", "Pioneer-DDJ-400.opendj-mapping"),
            ("DDJ-200", "Pioneer DDJ-200.opendj-mapping"),
            ("DJM-900NXS2", "Pioneer-DJM-900NXS2.opendj-mapping"),
            ("DJM-250MK2", "Pioneer-DJM-250MK2.opendj-mapping"),
            ("DJM-V10", "Pioneer-DJM-V10.opendj-mapping"),
            ("DJM-TOUR1", "Pioneer-DJM-TOUR1.opendj-mapping"),
            ("Pioneer DJ DJM-S9", "Pioneer-DJM-S9.opendj-mapping"),
            ("DJM-S11", "Pioneer-DJM-S11.opendj-mapping"),
            ("PIONEER DJM-T1", "Pioneer-DJM-T1.opendj-mapping"),
            ("EUPHONIA", "AlphaTheta-euphonia.opendj-mapping"),
            ("PLX-CRSS12", "Pioneer-PLX-CRSS12.opendj-mapping"),
            ("DDJ-FLX2", "Pioneer-DDJ-FLX2.opendj-mapping"),
            ("DDJ-REV5", "Pioneer-DDJ-REV5.opendj-mapping"),
            ("PIONEER DDJ-SR", "Pioneer DDJ-SR.opendj-mapping"),
            ("PIONEER DDJ-SP1", "Pioneer DDJ-SP1.opendj-mapping"),
            ("DDJ-XP1", "Pioneer-DDJ-XP1.opendj-mapping"),
            ("DDJ-XP2", "Pioneer-DDJ-XP2.opendj-mapping"),
            ("PIONEER DDJ-SB", "Pioneer-DDJ-SB.opendj-mapping"),
            ("PIONEER DDJ-SB2", "Pioneer-DDJ-SB2.opendj-mapping"),
            (
                "Midi Fighter Twister",
                "DJ TechTools MIDI Fighter Twister.opendj-mapping",
            ),
            (
                "Midi Fighter Twister:Midi Fighter Twister MIDI 1 32:0",
                "DJ TechTools MIDI Fighter Twister.opendj-mapping",
            ),
            // Hercules names its ports by model number alone.
            (
                "DJControl Inpulse 200",
                "Hercules_DJControl_Inpulse_200.opendj-mapping",
            ),
            (
                "DJControl Inpulse 300",
                "Hercules_DJControl_Inpulse_300.opendj-mapping",
            ),
            (
                "DJControl Inpulse 300:DJControl Inpulse 300 MIDI 1 20:0",
                "Hercules_DJControl_Inpulse_300.opendj-mapping",
            ),
            (
                "DJControl Inpulse 500",
                "Hercules_DJControl_Inpulse_500.opendj-mapping",
            ),
            ("DJCONTROL MIX", "Hercules DJControl MIX.opendj-mapping"),
            (
                "DJControl Mix Ultra",
                "Hercules DJControl Mix Ultra.opendj-mapping",
            ),
            // Its Bluetooth MIDI port.
            (
                "DJControl Mix Ultra Bluetooth",
                "Hercules DJControl Mix Ultra.opendj-mapping",
            ),
            (
                "DJControl Inpulse 200 Mk2",
                "Hercules_DJControl_Inpulse_200_MK2.opendj-mapping",
            ),
            // Port names from djay Pro's built-in Reloop mappings.
            ("MIXTOUR", "Reloop Mixtour.opendj-mapping"),
            ("Reloop Mixtour Pro", "Reloop Mixtour Pro.opendj-mapping"),
            ("Reloop Ready", "Reloop Ready.opendj-mapping"),
            ("Reloop Buddy", "Reloop Buddy.opendj-mapping"),
            ("Mixon 4", "Reloop Mixon 4.opendj-mapping"),
            ("Reloop Mixon 8 Pro", "Reloop Mixon 8 Pro.opendj-mapping"),
            ("Reloop Beatpad2", "Reloop Beatpad 2.opendj-mapping"),
            ("Reloop BeatMix", "Reloop Beatmix.opendj-mapping"),
            ("Reloop ELITE", "Reloop Elite.opendj-mapping"),
            ("RP8000", "Reloop RP-8000.opendj-mapping"),
            ("RP8000mk2", "Reloop RP-8000 MK2.opendj-mapping"),
            ("Beatmix 2", "Reloop-Beatmix-2-4-MK2.opendj-mapping"),
            ("Beatmix 4", "Reloop-Beatmix-2-4-MK2.opendj-mapping"),
            ("Reloop Beatpad", "Reloop Beatpad.opendj-mapping"),
            ("Terminal Mix 2", "Reloop Terminal Mix 2-4.opendj-mapping"),
            ("Terminal Mix 4", "Reloop Terminal Mix 2-4.opendj-mapping"),
            // The APCs' Control ports on macOS, Linux and Windows.
            (
                "APC Key 25 mk2 Control",
                "Akai APC Key 25 mk2.opendj-mapping",
            ),
            (
                "APC Key 25 mk2:APC Key 25 mk2 APC Key 25 mk2 C 24:1",
                "Akai APC Key 25 mk2.opendj-mapping",
            ),
            (
                "MIDIIN2 (APC Key 25 mk2)",
                "Akai APC Key 25 mk2.opendj-mapping",
            ),
            ("APC mini mk2 Control", "Akai APC mini mk2.opendj-mapping"),
            (
                "APC mini mk2:APC mini mk2 APC mini mk2 Contr 24:0",
                "Akai APC mini mk2.opendj-mapping",
            ),
            ("MIDIIN2 (APC mini mk2)", "Akai APC mini mk2.opendj-mapping"),
            (
                "EP-136",
                "Teenage Engineering EP-136 K.O. Sidekick.opendj-mapping",
            ),
            (
                "Teenage Engineering EP-136 – Port (#0)",
                "Teenage Engineering EP-136 K.O. Sidekick.opendj-mapping",
            ),
            (
                "K.O. Sidekick",
                "Teenage Engineering EP-136 K.O. Sidekick.opendj-mapping",
            ),
        ] {
            assert_eq!(name(port).as_deref(), Some(file), "{port}");
        }
        assert_eq!(name("Generic USB MIDI 1"), None);
        // Their Keys / Notes ports take no mapping: they play instruments.
        // The APCs list their ports, so on Windows the first port (keys),
        // named like the device, isn't taken by the name either.
        for port in [
            "APC Key 25 mk2 Keys",
            "APC Key 25 mk2:APC Key 25 mk2 APC Key 25 mk2 K 24:0",
            "APC Key 25 mk2",
            "APC mini mk2",
            "APC mini mk2 Notes",
            "APC mini mk2:APC mini mk2 APC mini mk2 Notes 24:1",
        ] {
            assert_eq!(name(port), None, "{port}");
        }
    }

    #[test]
    fn a_keyboards_hid_side_leaves_its_midi_port_to_play() {
        let mappings = vec![(
            "Native Instruments Komplete Kontrol M32".to_string(),
            PathBuf::from("Native Instruments Komplete Kontrol M32.opendj-mapping"),
            vec![hid::Product {
                vendor_id: 0x17cc,
                product_id: 0x1860,
                keys: true,
                ..Default::default()
            }],
        )];
        let device = hid::DeviceInfo {
            vendor_id: 0x17cc,
            product_id: 0x1860,
            interface: 3,
            product: "KOMPLETE KONTROL M32".into(),
            ..Default::default()
        };
        // The MIDI port has no mapping, so it isn't among the mapped ports;
        // the HID side still takes the mapping's name.
        let found = hid_ports(vec![device], &mappings, &[]);
        assert_eq!(found[0].0, "Native Instruments Komplete Kontrol M32");
        assert!(plays_instruments(
            "KOMPLETE KONTROL M32",
            false,
            None,
            false
        ));
        // Its knobs also send controllers over MIDI: only the keys, strips
        // and pedals play from there.
        let ports = vec!["KOMPLETE KONTROL M32".to_string(), "Other Keys".to_string()];
        assert_eq!(
            keys_only(&ports, &found),
            vec![(
                "KOMPLETE KONTROL M32".to_string(),
                "Native Instruments Komplete Kontrol M32".to_string()
            )]
        );
        assert!(keys_only_plays([0x90, 60, 100]));
        assert!(keys_only_plays([0xE0, 0, 64]));
        assert!(keys_only_plays([0xB0, 1, 64]));
        assert!(keys_only_plays([0xB0, 64, 127]));
        assert!(!keys_only_plays([0xB0, 14, 64]));
    }

    #[test]
    fn hid_twins_of_mapped_midi_ports_take_the_mapping_name() {
        let mappings = vec![(
            "Pioneer DDJ-FLX10 jog screens".to_string(),
            PathBuf::from("Pioneer-DDJ-FLX10-screens.opendj-mapping"),
            vec![hid::Product {
                vendor_id: 0x2b73,
                product_id: 0x0041,
                interface: Some(5),
                ..Default::default()
            }],
        )];
        let device = hid::DeviceInfo {
            vendor_id: 0x2b73,
            product_id: 0x0041,
            interface: 5,
            product: "DDJ-FLX10".into(),
            ..Default::default()
        };
        let named = |midi: &[&str]| {
            let midi: Vec<String> = midi.iter().map(|s| s.to_string()).collect();
            hid_ports(vec![device.clone()], &mappings, &midi)
                .into_iter()
                .map(|(p, _, _)| p)
                .collect::<Vec<_>>()
        };
        // macOS and Windows name the MIDI port as the device names itself.
        assert_eq!(named(&["DDJ-FLX10"]), ["Pioneer DDJ-FLX10 jog screens"]);
        // Linux adds the port's own name and numbers.
        assert_eq!(named(&["DDJ-FLX10:DDJ-FLX10 MIDI 1 24:0"]), ["DDJ-FLX10"]);
        assert_eq!(named(&[]), ["DDJ-FLX10"]);
    }
}
