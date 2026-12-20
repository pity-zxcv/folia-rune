//! Chromecast output for Folia.
//!
//! Protocol choice: classic AirPlay/RAOP needs RTSP, RTP timing, retransmission,
//! uncompressed ALAC and NTP sync; AirPlay 2 adds pairing, encryption, events and
//! clock recovery. Available Rust AirPlay crates are overwhelmingly receivers or a
//! low-level protocol core, not a maintained client. Chromecast still needs TLS and
//! protobuf control, but the audio itself is pulled from a plain HTTP WAV stream.
//! `oxicast` supplies the maintained tokio-native CASTv2 control channel; this crate
//! implements mDNS discovery, PCM serving and player-tap control. AirPlay is out of
//! scope for this first implementation.

use std::collections::HashSet;
use std::fmt;
use std::io;
use std::net::{IpAddr, SocketAddr, UdpSocket};
use std::sync::{Arc, Mutex, MutexGuard, RwLock, RwLockReadGuard, RwLockWriteGuard, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use folia_player::OutputTap;
use oxicast::{CastApp, CastClient, CastEvent as OxEvent, MediaInfo, MediaMetadata, StreamType};
use rubato::audioadapter_buffers::direct::InterleavedSlice;
use rubato::{Fft, FixedSync, Resampler};
use tokio::io::{AsyncReadExt, AsyncWriteExt};
use tokio::net::{TcpListener, TcpStream};
use tokio::sync::mpsc::UnboundedSender;

const CAST_SERVICE: &str = "_googlecast._tcp.local.";
const CAST_RATE: u32 = 44_100;
const SCAN_TIME: Duration = Duration::from_millis(2800);
const CONNECT_TIMEOUT: Duration = Duration::from_secs(5);
const FETCH_TIMEOUT: Duration = Duration::from_secs(8);
const WRITE_TIMEOUT: Duration = Duration::from_millis(500);
const BACKLOG_BYTES: usize = CAST_RATE as usize * 4 * 2;
const RESAMPLE_CHUNK: usize = 1024;

/// A Chromecast or Cast-enabled speaker found through mDNS.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CastDevice {
    pub id: String,
    pub name: String,
    pub ip: IpAddr,
    pub port: u16,
    pub model: Option<String>,
}

/// Where the output is in its connection lifecycle.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum CastingPhase {
    #[default]
    Idle,
    Connecting,
    Connected,
}

/// The UI-facing snapshot. Devices are kept here because discovery finishes asynchronously.
#[derive(Debug, Clone, Default)]
pub struct CastingStatus {
    pub scanning: bool,
    pub devices: Vec<CastDevice>,
    pub phase: CastingPhase,
    pub device: Option<CastDevice>,
    pub device_volume: Option<f32>,
}

impl CastingStatus {
    pub fn active(&self) -> bool {
        self.phase != CastingPhase::Idle
    }
}

/// One asynchronous outcome the playback controller surfaces as a toast or fallback.
#[derive(Debug, Clone)]
pub enum CastingEvent {
    Connected { device: CastDevice, volume: Option<f32> },
    Disconnected { device: CastDevice },
    Failed { device: CastDevice, reason: String },
}

#[derive(Debug)]
enum Control {
    Reload,
    Pause,
    Resume,
    Volume(f32),
    Shutdown,
}

trait TapControl: Send {
    fn sample_rate(&mut self) -> u32;
    fn set_capture(&mut self, on: bool);
    fn set_remote_output(&mut self, on: bool);
    fn clear(&mut self);
    fn read(&mut self, max: usize) -> Vec<f32>;
}

impl TapControl for OutputTap {
    fn sample_rate(&mut self) -> u32 {
        OutputTap::sample_rate(self)
    }

    fn set_capture(&mut self, on: bool) {
        OutputTap::set_capture(self, on);
    }

    fn set_remote_output(&mut self, on: bool) {
        OutputTap::set_remote_output(self, on);
    }

    fn clear(&mut self) {
        OutputTap::clear(self);
    }

    fn read(&mut self, max: usize) -> Vec<f32> {
        OutputTap::read(self, max)
    }
}

struct Shared<T = OutputTap> {
    status: RwLock<CastingStatus>,
    tap: Mutex<T>,
    generation: Mutex<u64>,
}

/// Owns discovery and the single active Cast session. All methods are non-blocking for the UI.
pub struct CastingManager {
    shared: Arc<Shared>,
    events: mpsc::Receiver<CastingEvent>,
    events_in: mpsc::Sender<CastingEvent>,
    control: Mutex<Option<UnboundedSender<Control>>>,
    sessions: Mutex<Vec<JoinHandle<()>>>,
}

impl fmt::Debug for CastingManager {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CastingManager").field("status", &self.status()).finish()
    }
}

impl CastingManager {
    pub fn new(tap: OutputTap) -> Self {
        let (events_in, events) = mpsc::channel();
        Self {
            shared: Arc::new(Shared {
                status: RwLock::new(CastingStatus::default()),
                tap: Mutex::new(tap),
                generation: Mutex::new(0),
            }),
            events,
            events_in,
            control: Mutex::new(None),
            sessions: Mutex::new(Vec::new()),
        }
    }

    pub fn status(&self) -> CastingStatus {
        read(&self.shared.status).clone()
    }

    pub fn poll_event(&self) -> Option<CastingEvent> {
        self.events.try_recv().ok()
    }

    /// Runs a bounded mDNS scan. Nothing listens while the picker is idle.
    pub fn scan(&self) {
        {
            let mut status = write(&self.shared.status);
            if status.scanning {
                return;
            }
            status.scanning = true;
            status.devices.clear();
        }
        let shared = self.shared.clone();
        let spawned = std::thread::Builder::new().name("folia-cast-mdns".into()).spawn(move || {
            let devices = scan_devices();
            let mut status = write(&shared.status);
            status.devices = devices;
            status.scanning = false;
        });
        if spawned.is_err() {
            write(&self.shared.status).scanning = false;
        }
    }

    /// Selects a speaker. Local output remains audible until the first fetch is serving audio.
    pub fn connect(&self, device: CastDevice) {
        let id = self.shutdown_session(false);
        let _ = owned_update(&self.shared, id, |shared| {
            let mut status = write(&shared.status);
            status.phase = CastingPhase::Connecting;
            status.device = Some(device.clone());
            status.device_volume = None;
        });
        let (sender, receiver) = tokio::sync::mpsc::unbounded_channel();
        *mutex(&self.control) = Some(sender);
        let shared = self.shared.clone();
        let events = self.events_in.clone();
        let spawned = std::thread::Builder::new().name("folia-cast".into()).spawn(move || {
            run_session(id, device, receiver, shared, events);
        });
        match spawned {
            Ok(thread) => mutex(&self.sessions).push(thread),
            Err(error) => {
                tracing::warn!(error = %error, "cannot start casting thread");
                let _ = owned_update(&self.shared, id, |shared| {
                    let mut status = write(&shared.status);
                    status.phase = CastingPhase::Idle;
                    status.device = None;
                });
            }
        }
    }

    /// Returns to the computer's output immediately, without waiting for network teardown.
    pub fn disconnect(&self) {
        self.shutdown_session(true);
    }

    pub fn reload(&self) {
        self.send(Control::Reload);
    }

    pub fn pause(&self) {
        self.send(Control::Pause);
    }

    pub fn resume(&self) {
        self.send(Control::Resume);
    }

    pub fn set_volume(&self, volume: f32) {
        self.send(Control::Volume(volume.clamp(0.0, 1.0)));
    }

    fn send(&self, control: Control) {
        if let Some(sender) = mutex(&self.control).as_ref() {
            let _ = sender.send(control);
        }
    }

    fn shutdown_session(&self, restore_local: bool) -> u64 {
        let mut generation = mutex(&self.shared.generation);
        *generation = (*generation).wrapping_add(1);
        let id = *generation;
        if let Some(sender) = mutex(&self.control).take() {
            let _ = sender.send(Control::Shutdown);
        }
        if restore_local {
            {
                let tap = mutex(&self.shared.tap);
                tap.set_remote_output(false);
                tap.set_capture(false);
            }
            let mut status = write(&self.shared.status);
            status.phase = CastingPhase::Idle;
            status.device = None;
            status.device_volume = None;
        }
        id
    }
}

impl Drop for CastingManager {
    fn drop(&mut self) {
        self.disconnect();
    }
}

fn read<T>(lock: &RwLock<T>) -> RwLockReadGuard<'_, T> {
    lock.read().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn write<T>(lock: &RwLock<T>) -> RwLockWriteGuard<'_, T> {
    lock.write().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn mutex<T>(lock: &Mutex<T>) -> MutexGuard<'_, T> {
    lock.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
}

fn owned_update<T, R>(shared: &Shared<T>, id: u64, update: impl FnOnce(&Shared<T>) -> R) -> Option<R> {
    let generation = mutex(&shared.generation);
    if *generation != id {
        return None;
    }
    Some(update(shared))
}

fn set_owned_device_volume<T>(shared: &Shared<T>, id: u64, volume: f32) -> bool {
    owned_update(shared, id, |shared| {
        write(&shared.status).device_volume = Some(volume);
    })
    .is_some()
}

fn mark_connected<T: TapControl>(
    shared: &Shared<T>,
    id: u64,
    device: &CastDevice,
    initial_volume: Option<f32>,
    events: &mpsc::Sender<CastingEvent>,
) -> bool {
    owned_update(shared, id, |shared| {
        mutex(&shared.tap).set_remote_output(true);
        let mut status = write(&shared.status);
        status.phase = CastingPhase::Connected;
        status.device_volume = initial_volume.or(status.device_volume);
        let volume = status.device_volume;
        let _ = events.send(CastingEvent::Connected { device: device.clone(), volume });
    })
    .is_some()
}

fn finish_session<T: TapControl>(
    id: u64,
    device: CastDevice,
    result: Result<SessionEnd, String>,
    shared: &Shared<T>,
    events: &mpsc::Sender<CastingEvent>,
) {
    let _ = owned_update(shared, id, |shared| {
        {
            let mut tap = mutex(&shared.tap);
            tap.set_remote_output(false);
            tap.set_capture(false);
        }
        {
            let mut status = write(&shared.status);
            status.phase = CastingPhase::Idle;
            status.device = None;
            status.device_volume = None;
        }
        match result {
            Ok(SessionEnd::Stopped) => {
                let _ = events.send(CastingEvent::Disconnected { device });
            }
            Ok(SessionEnd::Lost(reason)) | Err(reason) => {
                let _ = events.send(CastingEvent::Failed { device, reason });
            }
        }
    });
}

fn scan_devices() -> Vec<CastDevice> {
    let daemon = match mdns_sd::ServiceDaemon::new() {
        Ok(daemon) => daemon,
        Err(error) => {
            tracing::warn!(error = %error, "cast discovery unavailable");
            return Vec::new();
        }
    };
    let receiver = match daemon.browse(CAST_SERVICE) {
        Ok(receiver) => receiver,
        Err(error) => {
            tracing::warn!(error = %error, "cast discovery browse failed");
            let _ = daemon.shutdown();
            return Vec::new();
        }
    };
    let mut devices = Vec::new();
    let mut seen = HashSet::new();
    let started = Instant::now();
    while started.elapsed() < SCAN_TIME {
        let event = match receiver.recv_timeout(Duration::from_millis(200)) {
            Ok(event) => event,
            Err(_) => continue,
        };
        if let mdns_sd::ServiceEvent::ServiceResolved(info) = event {
            let Some(ip) = info.get_addresses_v4().into_iter().min().map(IpAddr::V4) else { continue };
            let ca = info.get_property_val_str("ca").and_then(|value| value.parse::<u32>().ok());
            // Bit 2 is audio output. A missing record means a normal Cast device, which can play audio.
            if ca.is_some_and(|bits| bits & (1 << 2) == 0) {
                continue;
            }
            let name = info.get_property_val_str("fn").unwrap_or(info.get_fullname()).to_owned();
            let id = info
                .get_property_val_str("id")
                .map(|id| id.replace('-', "").to_lowercase())
                .filter(|id| !id.is_empty())
                .unwrap_or_else(|| ip.to_string());
            if !seen.insert(id.clone()) {
                continue;
            }
            devices.push(CastDevice {
                id,
                name,
                ip,
                port: info.get_port(),
                model: info.get_property_val_str("md").map(str::to_owned),
            });
        }
    }
    let _ = daemon.shutdown();
    devices.sort_by_key(|device| device.name.to_lowercase());
    devices
}

fn run_session<T: TapControl>(
    id: u64,
    device: CastDevice,
    receiver: tokio::sync::mpsc::UnboundedReceiver<Control>,
    shared: Arc<Shared<T>>,
    events: mpsc::Sender<CastingEvent>,
) {
    let runtime = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
        Ok(runtime) => runtime,
        Err(error) => {
            finish_session(id, device, Err(format!("cannot start casting runtime: {error}")), &shared, &events);
            return;
        }
    };
    let result = runtime.block_on(session(id, device.clone(), receiver, shared.clone(), events.clone()));
    finish_session(id, device, result, &shared, &events);
}

enum SessionEnd {
    Stopped,
    Lost(String),
}

async fn session<T: TapControl>(
    id: u64,
    device: CastDevice,
    mut receiver: tokio::sync::mpsc::UnboundedReceiver<Control>,
    shared: Arc<Shared<T>>,
    events: mpsc::Sender<CastingEvent>,
) -> Result<SessionEnd, String> {
    if owned_update(&shared, id, |shared| {
        let mut tap = mutex(&shared.tap);
        tap.set_capture(true);
        tap.clear();
    })
    .is_none()
    {
        return Ok(SessionEnd::Stopped);
    }
    let local_ip =
        local_ip_for(device.ip).map_err(|error| format!("cannot choose a local network address: {error}"))?;
    let listener = TcpListener::bind(SocketAddr::new(local_ip, 0))
        .await
        .map_err(|error| format!("cannot serve audio locally: {error}"))?;
    let port = listener.local_addr().map_err(|error| error.to_string())?.port();
    let token = random_token().map_err(|error| format!("cannot create a stream token: {error}"))?;

    let client = CastClient::builder(device.ip.to_string(), device.port)
        .connect_timeout(CONNECT_TIMEOUT)
        .request_timeout(CONNECT_TIMEOUT)
        .auto_reconnect(false)
        .connect()
        .await
        .map_err(|error| format!("cannot connect to the speaker: {error}"))?;
    let initial_volume = client.receiver_status().await.ok().map(|status| status.volume.level);
    client
        .launch_app(&CastApp::DefaultMediaReceiver)
        .await
        .map_err(|error| format!("the speaker refused its media player: {error}"))?;

    let url = |generation: u64| format!("http://{local_ip}:{port}/cast/{token}/{generation}.wav");
    let media = MediaInfo::new(url(0), "audio/wav").stream_type(StreamType::Live).metadata(MediaMetadata::Generic {
        title: Some("Folia".to_owned()),
        subtitle: None,
        images: Vec::new(),
    });
    client
        .load_media(&media, true, 0.0, None)
        .await
        .map_err(|error| format!("the speaker refused the audio stream: {error}"))?;

    if let Some(volume) = initial_volume {
        set_owned_device_volume(&shared, id, volume);
    }

    let mut generation = 0u64;
    let mut stream: Option<TcpStream> = None;
    let mut fetch_deadline = Instant::now() + FETCH_TIMEOUT;
    let Some(tap_rate) = owned_update(&shared, id, |shared| mutex(&shared.tap).sample_rate()) else {
        return Ok(SessionEnd::Stopped);
    };
    let mut converter = PcmConverter::new(tap_rate)?;
    let mut backlog = Vec::new();
    let mut ticker = tokio::time::interval(Duration::from_millis(5));
    let mut announced = false;

    loop {
        tokio::select! {
            control = receiver.recv() => {
                let Some(control) = control else { break };
                match control {
                    Control::Shutdown => {
                        let _ = client.disconnect().await;
                        return Ok(SessionEnd::Stopped);
                    }
                    Control::Pause => {
                        if let Err(error) = client.pause().await {
                            return Ok(SessionEnd::Lost(format!("cannot pause the speaker: {error}")));
                        }
                    }
                    Control::Resume => {
                        if let Err(error) = client.play().await {
                            return Ok(SessionEnd::Lost(format!("cannot resume the speaker: {error}")));
                        }
                    }
                    Control::Volume(volume) => {
                        match client.set_volume(volume).await {
                            Ok(volume) => {
                                set_owned_device_volume(&shared, id, volume.level);
                            }
                            Err(error) => return Ok(SessionEnd::Lost(format!("cannot set the speaker volume: {error}"))),
                        }
                    }
                    Control::Reload => {
                        generation = generation.wrapping_add(1);
                        stream = None;
                        backlog.clear();
                        converter.reset();
                        if owned_update(&shared, id, |shared| {
                            let mut tap = mutex(&shared.tap);
                            tap.set_remote_output(false);
                            tap.clear();
                        })
                        .is_none()
                        {
                            return Ok(SessionEnd::Stopped);
                        }
                        let media = MediaInfo::new(url(generation), "audio/wav").stream_type(StreamType::Live).metadata(MediaMetadata::Generic {
                            title: Some("Folia".to_owned()),
                            subtitle: None,
                            images: Vec::new(),
                        });
                        if let Err(error) = client.load_media(&media, true, 0.0, None).await {
                            return Ok(SessionEnd::Lost(format!("cannot restart the audio stream: {error}")));
                        }
                        fetch_deadline = Instant::now() + FETCH_TIMEOUT;
                        announced = false;
                    }
                }
            }
            accepted = listener.accept(), if stream.is_none() => {
                match accepted {
                    Ok((mut socket, peer)) => {
                        if peer.ip() != device.ip {
                            continue;
                        }
                        let path = format!("/cast/{token}/{generation}.wav");
                        match read_request(&mut socket).await {
                            Ok(asked) if asked == path => {
                                let mut head = b"HTTP/1.0 200 OK\r\nContent-Type: audio/wav\r\nCache-Control: no-store\r\n\r\n".to_vec();
                                head.extend_from_slice(&wav_header(CAST_RATE));
                                if write_bytes(&mut socket, &head).await.is_err() {
                                    continue;
                                }
                                stream = Some(socket);
                                if !announced && mark_connected(&shared, id, &device, initial_volume, &events) {
                                    announced = true;
                                }
                            }
                            _ => continue,
                        }
                    }
                    Err(error) => return Ok(SessionEnd::Lost(format!("cannot accept the speaker's audio fetch: {error}"))),
                }
            }
            event = client.next_event() => {
                match event {
                    Some(OxEvent::Disconnected(reason)) => {
                        return Ok(SessionEnd::Lost(format!(
                            "the speaker disconnected{}",
                            reason.map(|text| format!(": {text}")).unwrap_or_default()
                        )));
                    }
                    Some(OxEvent::LoadFailed { detailed_error_code, .. }) => {
                        return Ok(SessionEnd::Lost(match detailed_error_code {
                            Some(code) => format!("the speaker could not play the stream (error {code})"),
                            None => "the speaker could not play the stream".to_owned(),
                        }));
                    }
                    Some(OxEvent::ReceiverStatusChanged(status)) => {
                        set_owned_device_volume(&shared, id, status.volume.level);
                    }
                    Some(OxEvent::MediaSessionEnded { .. }) => {
                        return Ok(SessionEnd::Lost("the speaker stopped the media session".to_owned()));
                    }
                    None => return Ok(SessionEnd::Lost("the Cast control channel closed".to_owned())),
                    _ => {}
                }
            }
            _ = ticker.tick() => {
                let samples = owned_update(&shared, id, |shared| mutex(&shared.tap).read(4096)).unwrap_or_default();
                if !samples.is_empty() {
                    let pcm = converter.push(&samples).map_err(|error| format!("cannot resample audio: {error}"))?;
                    let bytes = pcm_bytes(&pcm);
                    if let Some(socket) = stream.as_mut() {
                        let mut out = Vec::with_capacity(backlog.len() + bytes.len());
                        if !backlog.is_empty() {
                            out.append(&mut backlog);
                        }
                        out.extend_from_slice(&bytes);
                        if write_bytes(socket, &out).await.is_err() {
                            return Ok(SessionEnd::Lost("the speaker stopped reading the audio stream".to_owned()));
                        }
                    } else {
                        backlog.extend_from_slice(&bytes);
                        if backlog.len() > BACKLOG_BYTES {
                            let extra = backlog.len() - BACKLOG_BYTES;
                            backlog.drain(..extra);
                        }
                    }
                }
                if stream.is_none() && Instant::now() > fetch_deadline {
                    return Ok(SessionEnd::Lost(
                        "the speaker never fetched the audio stream; a firewall may be blocking Folia".to_owned(),
                    ));
                }
            }
        }
    }
    Ok(SessionEnd::Stopped)
}

fn local_ip_for(remote: IpAddr) -> io::Result<IpAddr> {
    let bind = if remote.is_ipv4() { SocketAddr::from(([0, 0, 0, 0], 0)) } else { SocketAddr::from(([0u16; 8], 0)) };
    let socket = UdpSocket::bind(bind)?;
    socket.connect(SocketAddr::new(remote, 8009))?;
    Ok(socket.local_addr()?.ip())
}

fn random_token() -> Result<String, ring::error::Unspecified> {
    use ring::rand::SecureRandom;
    let random = ring::rand::SystemRandom::new();
    let mut bytes = [0u8; 12];
    random.fill(&mut bytes)?;
    Ok(bytes.iter().map(|byte| format!("{byte:02x}")).collect())
}

async fn read_request(socket: &mut TcpStream) -> Result<String, ()> {
    let mut head = Vec::with_capacity(512);
    let mut byte = [0u8; 1];
    let read = async {
        while head.len() < 8192 && !head.windows(4).any(|end| end == b"\r\n\r\n") {
            socket.read_exact(&mut byte).await.map_err(|_| ())?;
            head.push(byte[0]);
        }
        Ok::<_, ()>(())
    };
    tokio::time::timeout(Duration::from_secs(2), read).await.map_err(|_| ())??;
    let text = String::from_utf8_lossy(&head);
    text.split_whitespace().nth(1).map(str::to_owned).ok_or(())
}

async fn write_bytes(socket: &mut TcpStream, bytes: &[u8]) -> Result<(), ()> {
    tokio::time::timeout(WRITE_TIMEOUT, socket.write_all(bytes)).await.map_err(|_| ())?.map_err(|_| ())
}

/// A WAV header for stereo 16-bit PCM of no set length.
fn wav_header(rate: u32) -> Vec<u8> {
    let mut head = Vec::with_capacity(44);
    head.extend_from_slice(b"RIFF");
    head.extend_from_slice(&u32::MAX.to_le_bytes());
    head.extend_from_slice(b"WAVEfmt ");
    head.extend_from_slice(&16u32.to_le_bytes());
    head.extend_from_slice(&1u16.to_le_bytes());
    head.extend_from_slice(&2u16.to_le_bytes());
    head.extend_from_slice(&rate.to_le_bytes());
    head.extend_from_slice(&(rate * 4).to_le_bytes());
    head.extend_from_slice(&4u16.to_le_bytes());
    head.extend_from_slice(&16u16.to_le_bytes());
    head.extend_from_slice(b"data");
    head.extend_from_slice(&u32::MAX.to_le_bytes());
    head
}

fn pcm_bytes(samples: &[f32]) -> Vec<u8> {
    let mut out = Vec::with_capacity(samples.len() * 2);
    for sample in samples {
        let value = (sample.clamp(-1.0, 1.0) * i16::MAX as f32).round_ties_even() as i16;
        out.extend_from_slice(&value.to_le_bytes());
    }
    out
}

/// Streaming stereo conversion to Cast's safest PCM rate. Input and output are interleaved stereo.
struct PcmConverter {
    input: Vec<f32>,
    resampled: Vec<f32>,
    resampler: Option<Fft<f32>>,
}

impl PcmConverter {
    fn new(rate: u32) -> Result<Self, String> {
        let resampler = if rate == CAST_RATE {
            None
        } else {
            Some(
                Fft::new(rate as usize, CAST_RATE as usize, RESAMPLE_CHUNK, 2, FixedSync::Input)
                    .map_err(|error| error.to_string())?,
            )
        };
        Ok(Self { input: Vec::new(), resampled: Vec::new(), resampler })
    }

    fn reset(&mut self) {
        self.input.clear();
        if let Some(resampler) = &mut self.resampler {
            resampler.reset();
        }
    }

    fn push(&mut self, samples: &[f32]) -> Result<Vec<f32>, String> {
        if self.resampler.is_none() {
            return Ok(samples.to_vec());
        }
        self.input.extend_from_slice(samples);
        let mut out = Vec::new();
        let mut consumed = 0usize;
        loop {
            let Some(resampler) = self.resampler.as_mut() else { break };
            let frames_in = resampler.input_frames_next();
            if (self.input.len() - consumed) / 2 < frames_in {
                break;
            }
            let frames_out = resampler.output_frames_max();
            self.resampled.resize(frames_out * 2, 0.0);
            let end = consumed + frames_in * 2;
            let input =
                InterleavedSlice::new(&self.input[consumed..end], 2, frames_in).map_err(|error| error.to_string())?;
            let mut output =
                InterleavedSlice::new_mut(&mut self.resampled, 2, frames_out).map_err(|error| error.to_string())?;
            let (used, written) =
                resampler.process_into_buffer(&input, &mut output, None).map_err(|error| error.to_string())?;
            out.extend_from_slice(&self.resampled[..written * 2]);
            consumed += used * 2;
        }
        self.input.drain(..consumed);
        Ok(out)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    struct TestTap {
        capture: bool,
        remote: bool,
    }

    impl TapControl for TestTap {
        fn sample_rate(&mut self) -> u32 {
            CAST_RATE
        }

        fn set_capture(&mut self, on: bool) {
            self.capture = on;
        }

        fn set_remote_output(&mut self, on: bool) {
            self.remote = on;
        }

        fn clear(&mut self) {}

        fn read(&mut self, _max: usize) -> Vec<f32> {
            Vec::new()
        }
    }

    fn test_shared() -> Shared<TestTap> {
        Shared {
            status: RwLock::new(CastingStatus::default()),
            tap: Mutex::new(TestTap { capture: false, remote: false }),
            generation: Mutex::new(0),
        }
    }

    fn advance_generation<T>(shared: &Shared<T>) -> u64 {
        let mut generation = mutex(&shared.generation);
        *generation = (*generation).wrapping_add(1);
        *generation
    }

    fn test_device() -> CastDevice {
        CastDevice {
            id: "same-device".to_owned(),
            name: "Speaker".to_owned(),
            ip: IpAddr::V4(std::net::Ipv4Addr::new(192, 0, 2, 10)),
            port: 8009,
            model: None,
        }
    }

    #[test]
    fn stale_generation_cannot_update_tap_status_or_events_after_same_device_reconnect() {
        let shared = test_shared();
        let (events_in, events) = mpsc::channel();
        let device = test_device();
        let first = advance_generation(&shared);
        assert!(
            owned_update(&shared, first, |shared| {
                mutex(&shared.tap).set_capture(true);
            })
            .is_some()
        );
        assert!(mark_connected(&shared, first, &device, Some(0.5), &events_in));
        assert!(matches!(events.try_recv(), Ok(CastingEvent::Connected { .. })));

        let second = advance_generation(&shared);
        assert!(
            owned_update(&shared, second, |shared| {
                let mut status = write(&shared.status);
                status.phase = CastingPhase::Connecting;
                status.device = Some(device.clone());
                status.device_volume = None;
            })
            .is_some()
        );

        assert!(!mark_connected(&shared, first, &device, Some(0.4), &events_in));
        assert!(!set_owned_device_volume(&shared, first, 0.4));
        assert!(set_owned_device_volume(&shared, second, 0.7));
        finish_session(first, device.clone(), Ok(SessionEnd::Stopped), &shared, &events_in);

        {
            let status = read(&shared.status);
            assert_eq!(status.phase, CastingPhase::Connecting);
            assert_eq!(status.device.as_ref().map(|device| device.id.as_str()), Some("same-device"));
            assert_eq!(status.device_volume, Some(0.7));
        }
        {
            let tap = mutex(&shared.tap);
            assert!(tap.capture);
            assert!(tap.remote);
        }
        assert!(events.try_recv().is_err());

        finish_session(second, device, Ok(SessionEnd::Stopped), &shared, &events_in);
        assert!(matches!(events.try_recv(), Ok(CastingEvent::Disconnected { .. })));
        let status = read(&shared.status);
        assert_eq!(status.phase, CastingPhase::Idle);
        assert!(status.device.is_none());
        let tap = mutex(&shared.tap);
        assert!(!tap.capture);
        assert!(!tap.remote);
    }

    #[test]
    fn wav_header_is_pcm_stereo() {
        let header = wav_header(44_100);
        assert_eq!(header.len(), 44);
        assert_eq!(&header[..4], b"RIFF");
        assert_eq!(&header[8..12], b"WAVE");
        assert_eq!(u16::from_le_bytes([header[22], header[23]]), 2);
        assert_eq!(u32::from_le_bytes([header[24], header[25], header[26], header[27]]), 44_100);
        assert_eq!(u16::from_le_bytes([header[34], header[35]]), 16);
        assert_eq!(&header[36..40], b"data");
    }

    #[test]
    fn pcm_is_little_endian_and_clipped() {
        assert_eq!(pcm_bytes(&[0.0]), vec![0, 0]);
        assert_eq!(pcm_bytes(&[1.5]), i16::MAX.to_le_bytes().to_vec());
        assert_eq!(pcm_bytes(&[-1.5]), (-i16::MAX).to_le_bytes().to_vec());
    }

    #[test]
    fn pass_through_converter_keeps_exact_samples() {
        let mut converter = match PcmConverter::new(CAST_RATE) {
            Ok(converter) => converter,
            Err(error) => panic!("converter: {error}"),
        };
        let input = [0.1, -0.2, 0.3, -0.4];
        assert_eq!(converter.push(&input).unwrap_or_default(), input);
    }

    #[test]
    fn resampling_converter_accepts_a_common_output_rate() {
        assert!(PcmConverter::new(48_000).is_ok());
    }

    #[test]
    fn token_is_hex_and_unique_length() {
        let token = random_token();
        assert!(
            token.as_ref().is_ok_and(|value| value.len() == 24 && value.bytes().all(|byte| byte.is_ascii_hexdigit()))
        );
    }
}
