use std::ffi::OsString;
use std::os::windows::ffi::OsStringExt;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, mpsc};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use windows::Win32::Devices::Properties::{DEVPKEY_Device_DeviceDesc, DEVPKEY_Device_FriendlyName};
use windows::Win32::Foundation::{CloseHandle, HANDLE, PROPERTYKEY, WAIT_FAILED, WAIT_OBJECT_0, WAIT_TIMEOUT};
use windows::Win32::Media::Audio::{
    AUDCLNT_E_BUFFER_SIZE_NOT_ALIGNED, AUDCLNT_E_DEVICE_IN_USE, AUDCLNT_E_DEVICE_INVALIDATED,
    AUDCLNT_E_EXCLUSIVE_MODE_NOT_ALLOWED, AUDCLNT_E_RESOURCES_INVALIDATED, AUDCLNT_E_UNSUPPORTED_FORMAT,
    AUDCLNT_SHAREMODE_EXCLUSIVE, AUDCLNT_STREAMFLAGS_EVENTCALLBACK, AUDCLNT_STREAMFLAGS_NOPERSIST, DEVICE_STATE_ACTIVE,
    IAudioClient, IAudioRenderClient, IMMDevice, IMMDeviceEnumerator, MMDeviceEnumerator, WAVEFORMATEX,
    WAVEFORMATEXTENSIBLE, WAVEFORMATEXTENSIBLE_0, eConsole, eRender,
};
use windows::Win32::Media::KernelStreaming::{
    KSDATAFORMAT_SUBTYPE_PCM, SPEAKER_FRONT_CENTER, SPEAKER_FRONT_LEFT, SPEAKER_FRONT_RIGHT, WAVE_FORMAT_EXTENSIBLE,
};
use windows::Win32::Media::Multimedia::{KSDATAFORMAT_SUBTYPE_IEEE_FLOAT, WAVE_FORMAT_IEEE_FLOAT};
use windows::Win32::System::Com::StructuredStorage::PropVariantClear;
use windows::Win32::System::Com::{
    CLSCTX_ALL, COINIT_MULTITHREADED, CoCreateInstance, CoInitializeEx, CoTaskMemFree, CoUninitialize, STGM_READ,
};
use windows::Win32::System::Threading::{
    AvRevertMmThreadCharacteristics, AvSetMmThreadCharacteristicsW, CreateEventW, WaitForSingleObject,
};
use windows::Win32::System::Variant::VT_LPWSTR;
use windows::Win32::UI::Shell::PropertiesSystem::IPropertyStore;
use windows::core::{HRESULT, w};

use crate::{FormatCandidate, SampleFormat, WasapiError, aligned_period_near, negotiate_format};

type RenderCallback = Box<dyn FnMut(&mut [u8], usize, u64) + Send>;
type ErrorCallback = Box<dyn FnMut(WasapiError) + Send>;
type ControlResult = Result<(), WasapiError>;

const DEVICE_BUSY_RETRIES: u32 = 20;
const DEVICE_BUSY_RETRY_DELAY: Duration = Duration::from_millis(10);

enum Command {
    Play(mpsc::Sender<ControlResult>),
    Pause(mpsc::Sender<ControlResult>),
    Shutdown,
}

struct InitSuccess {
    format: FormatCandidate,
    device_name: String,
    buffer_frames: u32,
    period_hns: i64,
}

/// A running exclusive-mode stream. The COM objects and the render callback live on its worker
/// thread; the control side only sends inexpensive start/stop commands.
pub struct ExclusiveStream {
    commands: mpsc::Sender<Command>,
    join: Option<JoinHandle<()>>,
    created: Instant,
    timeouts: Arc<AtomicU64>,
}

pub struct ExclusiveOpen {
    pub stream: ExclusiveStream,
    pub format: FormatCandidate,
    pub device_name: String,
    pub buffer_frames: u32,
    pub period_hns: i64,
}

impl ExclusiveStream {
    pub fn play(&self) -> Result<(), WasapiError> {
        self.control(|sender| Command::Play(sender))
    }

    pub fn pause(&self) -> Result<(), WasapiError> {
        self.control(|sender| Command::Pause(sender))
    }

    fn control(&self, make: impl FnOnce(mpsc::Sender<ControlResult>) -> Command) -> Result<(), WasapiError> {
        let (answer, wait) = mpsc::channel();
        self.commands
            .send(make(answer))
            .map_err(|_| WasapiError::Thread("exclusive audio thread is not running".to_owned()))?;
        wait.recv_timeout(Duration::from_secs(2))
            .map_err(|_| WasapiError::Thread("exclusive audio thread did not answer a control command".to_owned()))?
    }

    /// Nanoseconds on the same monotonic stream clock passed to the render callback.
    pub fn now_nanos(&self) -> u64 {
        u64::try_from(self.created.elapsed().as_nanos()).unwrap_or(u64::MAX)
    }

    /// Event waits that timed out while running. Repeated increments usually mean audible glitches.
    pub fn event_timeouts(&self) -> u64 {
        self.timeouts.load(Ordering::Acquire)
    }
}

impl Drop for ExclusiveStream {
    fn drop(&mut self) {
        let _ = self.commands.send(Command::Shutdown);
        if let Some(join) = self.join.take() {
            let _ = join.join();
        }
    }
}

/// Opens an event-driven exclusive render stream. Initialization happens on the worker thread so
/// every COM object is created, used and released in the same apartment.
pub fn open_exclusive<F, E>(
    device_name: Option<&str>,
    preferred_rate: Option<u32>,
    render: F,
    error: E,
) -> Result<ExclusiveOpen, WasapiError>
where
    F: FnMut(&mut [u8], usize, u64) + Send + 'static,
    E: FnMut(WasapiError) + Send + 'static,
{
    let (commands, command_rx) = mpsc::channel();
    let (init_tx, init_rx) = mpsc::channel();
    let timeouts = Arc::new(AtomicU64::new(0));
    let thread_timeouts = timeouts.clone();
    let created = Instant::now();
    let requested = device_name.map(str::to_owned);
    let join = std::thread::Builder::new()
        .name("folia-wasapi-exclusive".to_owned())
        .spawn(move || {
            let _mmcss = MmcssGuard::new();
            let render: RenderCallback = Box::new(render);
            let mut error: ErrorCallback = Box::new(error);
            match open_session_after_release(requested.as_deref(), preferred_rate) {
                Ok(mut session) => {
                    let success = InitSuccess {
                        format: session.format,
                        device_name: session.device_name.clone(),
                        buffer_frames: session.buffer_frames,
                        period_hns: session.period_hns,
                    };
                    if init_tx.send(Ok(success)).is_err() {
                        return;
                    }
                    if let Err(err) = session.run(command_rx, render, created, thread_timeouts) {
                        error(err);
                    }
                }
                Err(err) => {
                    let _ = init_tx.send(Err(err));
                }
            }
        })
        .map_err(|err| WasapiError::Thread(format!("cannot start exclusive audio thread: {err}")))?;
    let success = match init_rx.recv() {
        Ok(Ok(success)) => success,
        Ok(Err(error)) => {
            let _ = join.join();
            return Err(error);
        }
        Err(_) => {
            let _ = join.join();
            return Err(WasapiError::Thread("exclusive audio thread stopped during initialization".to_owned()));
        }
    };
    Ok(ExclusiveOpen {
        stream: ExclusiveStream { commands, join: Some(join), created, timeouts },
        format: success.format,
        device_name: success.device_name,
        buffer_frames: success.buffer_frames,
        period_hns: success.period_hns,
    })
}

fn open_session_after_release(
    requested_device: Option<&str>,
    preferred_rate: Option<u32>,
) -> Result<Session, WasapiError> {
    let mut attempt = 0;
    loop {
        match Session::new(requested_device, preferred_rate) {
            Err(WasapiError::DeviceBusy) if attempt < DEVICE_BUSY_RETRIES => {
                attempt += 1;
                std::thread::sleep(DEVICE_BUSY_RETRY_DELAY);
            }
            result => return result,
        }
    }
}

struct MmcssGuard(HANDLE);

impl MmcssGuard {
    fn new() -> Option<Self> {
        let mut task_index = 0;
        unsafe { AvSetMmThreadCharacteristicsW(w!("Pro Audio"), &mut task_index) }.ok().map(Self)
    }
}

impl Drop for MmcssGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = AvRevertMmThreadCharacteristics(self.0);
        }
    }
}

struct ComGuard;

impl ComGuard {
    fn new() -> Result<Self, WasapiError> {
        let result = unsafe { CoInitializeEx(None, COINIT_MULTITHREADED) };
        if result.is_err() {
            return Err(map_hresult("cannot initialize COM", result));
        }
        Ok(Self)
    }
}

impl Drop for ComGuard {
    fn drop(&mut self) {
        unsafe { CoUninitialize() }
    }
}

struct EventGuard(HANDLE);

impl Drop for EventGuard {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

struct MixFormat(*mut WAVEFORMATEX);

impl Drop for MixFormat {
    fn drop(&mut self) {
        unsafe {
            CoTaskMemFree(Some(self.0.cast()));
        }
    }
}

struct Session {
    client: IAudioClient,
    render: IAudioRenderClient,
    event: EventGuard,
    format: FormatCandidate,
    device_name: String,
    buffer_frames: u32,
    period_hns: i64,
    running: bool,
    _com: ComGuard,
}

impl Drop for Session {
    fn drop(&mut self) {
        let _ = self.stop();
    }
}

impl Session {
    fn new(requested_device: Option<&str>, preferred_rate: Option<u32>) -> Result<Self, WasapiError> {
        let com = ComGuard::new()?;
        let enumerator: IMMDeviceEnumerator = unsafe { CoCreateInstance(&MMDeviceEnumerator, None, CLSCTX_ALL) }
            .map_err(|err| map_error("cannot create the WASAPI device enumerator", &err))?;
        let (device, device_name) = select_device(&enumerator, requested_device)?;
        let mut client = activate_client(&device)?;
        let mix = unsafe { client.GetMixFormat() }
            .map(MixFormat)
            .map_err(|err| map_error("cannot read the device mix format", &err))?;
        let (mix_rate, mix_channels) = unsafe { ((*mix.0).nSamplesPerSec, (*mix.0).nChannels) };
        drop(mix);

        let mut accepted = None;
        let mut probe_busy = false;
        let negotiated = negotiate_format(preferred_rate, mix_rate, mix_channels, |candidate| {
            wave_specs(candidate).into_iter().any(|spec| match format_supported(&client, &spec) {
                Ok(Some(accepted_spec)) => {
                    accepted = Some(accepted_spec);
                    true
                }
                Ok(None) => false,
                Err(WasapiError::DeviceBusy) => {
                    probe_busy = true;
                    true
                }
                Err(_) => false,
            })
        });
        if probe_busy {
            return Err(WasapiError::DeviceBusy);
        }
        let format = negotiated.ok_or(WasapiError::UnsupportedFormat)?;
        let wave_format = accepted.ok_or(WasapiError::UnsupportedFormat)?;

        let mut default_period = 0;
        let mut minimum_period = 0;
        unsafe { client.GetDevicePeriod(Some(&mut default_period), Some(&mut minimum_period)) }
            .map_err(|err| map_error("cannot read the exclusive device period", &err))?;
        let _ = default_period;
        let frame_bytes = u32::try_from(format.frame_bytes()).unwrap_or(u32::MAX);
        // 4x the hardware period, floored at 12 ms. Music playback has no use for the 4.5 ms
        // latency of the WASAPI minimal-latency examples, and a buffer that small underruns
        // (audible crackling) whenever the render thread is delayed by decode or DSP work.
        // 12+ ms still pauses imperceptibly fast while absorbing several missed periods.
        let desired = minimum_period.saturating_mul(4).max(120_000);
        let mut period = aligned_period_near(desired, minimum_period, format.rate, frame_bytes, Some(128));
        if let Err(err) = initialize_client(&client, &wave_format, period) {
            if err.code() != AUDCLNT_E_BUFFER_SIZE_NOT_ALIGNED {
                return Err(map_error("cannot initialize the exclusive stream", &err));
            }
            let aligned_frames = unsafe { client.GetBufferSize() }
                .map_err(|size_err| map_error("cannot read the aligned exclusive buffer", &size_err))?;
            period = ((f64::from(aligned_frames) * 10_000_000.0 / f64::from(format.rate)) + 0.5) as i64;
            client = activate_client(&device)?;
            initialize_client(&client, &wave_format, period)
                .map_err(|init_err| map_error("cannot initialize the aligned exclusive stream", &init_err))?;
        }

        let event = unsafe { CreateEventW(None, false, false, None) }
            .map_err(|err| map_error("cannot create the exclusive buffer event", &err))?;
        let event = EventGuard(event);
        unsafe { client.SetEventHandle(event.0) }
            .map_err(|err| map_error("cannot register the exclusive buffer event", &err))?;
        let render = unsafe { client.GetService::<IAudioRenderClient>() }
            .map_err(|err| map_error("cannot open the exclusive render service", &err))?;
        let buffer_frames = unsafe { client.GetBufferSize() }
            .map_err(|err| map_error("cannot read the exclusive buffer size", &err))?;
        Ok(Self {
            client,
            render,
            event,
            format,
            device_name,
            buffer_frames,
            period_hns: period,
            running: false,
            _com: com,
        })
    }

    fn run(
        &mut self,
        commands: mpsc::Receiver<Command>,
        mut render: RenderCallback,
        created: Instant,
        timeouts: Arc<AtomicU64>,
    ) -> Result<(), WasapiError> {
        let mut missed_events = 0u32;
        loop {
            loop {
                match commands.try_recv() {
                    Ok(command) => {
                        if let CommandOutcome::Shutdown = self.command(command, &mut render, created)? {
                            return Ok(());
                        }
                    }
                    Err(mpsc::TryRecvError::Empty) => break,
                    Err(mpsc::TryRecvError::Disconnected) => return Ok(()),
                }
            }
            if !self.running {
                match commands.recv_timeout(Duration::from_millis(10)) {
                    Ok(command) => {
                        if let CommandOutcome::Shutdown = self.command(command, &mut render, created)? {
                            return Ok(());
                        }
                    }
                    Err(mpsc::RecvTimeoutError::Timeout) => {}
                    Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(()),
                }
                continue;
            }

            let period_ms = (self.period_hns / 10_000).clamp(1, 20) as u32;
            let wait = unsafe { WaitForSingleObject(self.event.0, period_ms.saturating_mul(3).min(30)) };
            if wait == WAIT_OBJECT_0 {
                missed_events = 0;
                self.write_period(&mut render, created)?;
            } else if wait == WAIT_TIMEOUT {
                timeouts.fetch_add(1, Ordering::AcqRel);
                missed_events += 1;
                if missed_events >= 10 {
                    return Err(WasapiError::Thread("exclusive output events stopped arriving".to_owned()));
                }
            } else if wait == WAIT_FAILED {
                return Err(WasapiError::Thread("waiting for the exclusive buffer event failed".to_owned()));
            }
        }
    }

    fn command(
        &mut self,
        command: Command,
        render: &mut RenderCallback,
        created: Instant,
    ) -> Result<CommandOutcome, WasapiError> {
        match command {
            Command::Shutdown => {
                let _ = self.stop();
                Ok(CommandOutcome::Shutdown)
            }
            Command::Play(answer) => {
                let result = self.start(render, created);
                let error = result.as_ref().err().cloned();
                let _ = answer.send(result);
                match error {
                    Some(error) => Err(error),
                    None => Ok(CommandOutcome::Continue),
                }
            }
            Command::Pause(answer) => {
                let result = self.stop();
                let error = result.as_ref().err().cloned();
                let _ = answer.send(result);
                match error {
                    Some(error) => Err(error),
                    None => Ok(CommandOutcome::Continue),
                }
            }
        }
    }

    fn start(&mut self, render: &mut RenderCallback, created: Instant) -> Result<(), WasapiError> {
        if self.running {
            return Ok(());
        }
        self.write_period(render, created)?;
        unsafe { self.client.Start() }.map_err(|err| map_error("cannot start the exclusive stream", &err))?;
        self.running = true;
        Ok(())
    }

    fn stop(&mut self) -> Result<(), WasapiError> {
        if !self.running {
            return Ok(());
        }
        unsafe { self.client.Stop() }.map_err(|err| map_error("cannot stop the exclusive stream", &err))?;
        self.running = false;
        Ok(())
    }

    fn write_period(&mut self, render: &mut RenderCallback, created: Instant) -> Result<(), WasapiError> {
        let frames = self.buffer_frames;
        if frames == 0 {
            return Ok(());
        }
        let bytes = frames as usize * self.format.frame_bytes();
        let data = unsafe { self.render.GetBuffer(frames) }
            .map_err(|err| map_error("cannot acquire the exclusive output buffer", &err))?;
        let buffer = unsafe { std::slice::from_raw_parts_mut(data, bytes) };
        let playback_ns = u64::try_from(created.elapsed().as_nanos()).unwrap_or(u64::MAX);
        render(buffer, frames as usize, playback_ns);
        unsafe { self.render.ReleaseBuffer(frames, 0) }
            .map_err(|err| map_error("cannot release the exclusive output buffer", &err))?;
        Ok(())
    }
}

enum CommandOutcome {
    Continue,
    Shutdown,
}

fn activate_client(device: &IMMDevice) -> Result<IAudioClient, WasapiError> {
    unsafe { device.Activate::<IAudioClient>(CLSCTX_ALL, None) }
        .map_err(|err| map_error("cannot activate the output device", &err))
}

fn initialize_client(
    client: &IAudioClient,
    wave_format: &WAVEFORMATEXTENSIBLE,
    period_hns: i64,
) -> windows::core::Result<()> {
    unsafe {
        client.Initialize(
            AUDCLNT_SHAREMODE_EXCLUSIVE,
            AUDCLNT_STREAMFLAGS_EVENTCALLBACK | AUDCLNT_STREAMFLAGS_NOPERSIST,
            period_hns,
            period_hns,
            &wave_format.Format,
            None,
        )
    }
}

fn select_device(
    enumerator: &IMMDeviceEnumerator,
    requested: Option<&str>,
) -> Result<(IMMDevice, String), WasapiError> {
    match requested {
        None => {
            let device = unsafe { enumerator.GetDefaultAudioEndpoint(eRender, eConsole) }
                .map_err(|err| map_error("cannot open the default WASAPI output", &err))?;
            let name = device_name(&device).unwrap_or_else(|| "Default output".to_owned());
            Ok((device, name))
        }
        Some(requested) => {
            let collection = unsafe { enumerator.EnumAudioEndpoints(eRender, DEVICE_STATE_ACTIVE) }
                .map_err(|err| map_error("cannot enumerate WASAPI outputs", &err))?;
            let count =
                unsafe { collection.GetCount() }.map_err(|err| map_error("cannot count WASAPI outputs", &err))?;
            for index in 0..count {
                let device = unsafe { collection.Item(index) }
                    .map_err(|err| map_error("cannot inspect a WASAPI output", &err))?;
                let Some(name) = device_name(&device) else { continue };
                if name == requested {
                    return Ok((device, name));
                }
            }
            Err(WasapiError::NoDevice)
        }
    }
}

fn device_name(device: &IMMDevice) -> Option<String> {
    let store = unsafe { device.OpenPropertyStore(STGM_READ) }.ok()?;
    get_property_string(&store, &DEVPKEY_Device_FriendlyName as *const _ as *const _)
        .or_else(|| get_property_string(&store, &DEVPKEY_Device_DeviceDesc as *const _ as *const _))
}

fn get_property_string(store: &IPropertyStore, key: *const PROPERTYKEY) -> Option<String> {
    let mut value = unsafe { store.GetValue(key) }.ok()?;
    let variant = unsafe { &value.Anonymous.Anonymous };
    if variant.vt != VT_LPWSTR {
        return None;
    }
    let ptr = unsafe { *(&variant.Anonymous as *const _ as *const *const u16) };
    if ptr.is_null() {
        return None;
    }
    let mut len = 0usize;
    while len < 32_768 && unsafe { *ptr.add(len) } != 0 {
        len += 1;
    }
    if len >= 32_768 {
        return None;
    }
    let wide = unsafe { std::slice::from_raw_parts(ptr, len) };
    let string = OsString::from_wide(wide).to_string_lossy().into_owned();
    let _ = unsafe { PropVariantClear(&mut value) };
    Some(string)
}

fn channel_mask(channels: u16) -> u32 {
    match channels {
        1 => SPEAKER_FRONT_CENTER,
        2 => SPEAKER_FRONT_LEFT | SPEAKER_FRONT_RIGHT,
        count if count <= 18 => (1u32 << count) - 1,
        _ => 0,
    }
}

fn wave_specs(candidate: FormatCandidate) -> Vec<WAVEFORMATEXTENSIBLE> {
    let default_mask = channel_mask(candidate.channels);
    let mut masks = vec![default_mask];
    let simple = if candidate.channels <= 18 { (1u32 << candidate.channels) - 1 } else { 0 };
    if !masks.contains(&simple) {
        masks.push(simple);
    }
    if !masks.contains(&0) {
        masks.push(0);
    }
    masks.into_iter().map(|mask| wave_spec(candidate, mask)).collect()
}

fn wave_spec(candidate: FormatCandidate, mask: u32) -> WAVEFORMATEXTENSIBLE {
    let store_bits = u16::try_from(candidate.sample_format.bytes() * 8).unwrap_or(0);
    let valid_bits = candidate.sample_format.valid_bits();
    let block_align = u16::try_from(candidate.frame_bytes()).unwrap_or(0);
    let average = candidate.rate.saturating_mul(u32::from(block_align));
    let subformat = match candidate.sample_format {
        SampleFormat::F32 => KSDATAFORMAT_SUBTYPE_IEEE_FLOAT,
        _ => KSDATAFORMAT_SUBTYPE_PCM,
    };
    WAVEFORMATEXTENSIBLE {
        Format: WAVEFORMATEX {
            wFormatTag: WAVE_FORMAT_EXTENSIBLE as u16,
            nChannels: candidate.channels,
            nSamplesPerSec: candidate.rate,
            nAvgBytesPerSec: average,
            nBlockAlign: block_align,
            wBitsPerSample: store_bits,
            cbSize: 22,
        },
        Samples: WAVEFORMATEXTENSIBLE_0 { wValidBitsPerSample: valid_bits },
        dwChannelMask: mask,
        SubFormat: subformat,
    }
}

fn simple_spec(spec: &WAVEFORMATEXTENSIBLE) -> Option<WAVEFORMATEXTENSIBLE> {
    let mut copy = *spec;
    let store_bits = copy.Format.wBitsPerSample;
    let valid_bits = unsafe { copy.Samples.wValidBitsPerSample };
    if copy.Format.nChannels > 2 || valid_bits != store_bits || !matches!(store_bits, 16 | 32) {
        return None;
    }
    let subformat = copy.SubFormat;
    copy.Format.wFormatTag = if subformat == KSDATAFORMAT_SUBTYPE_IEEE_FLOAT {
        WAVE_FORMAT_IEEE_FLOAT as u16
    } else {
        1 // WAVE_FORMAT_PCM
    };
    copy.Format.cbSize = 0;
    Some(copy)
}

fn format_supported(
    client: &IAudioClient,
    spec: &WAVEFORMATEXTENSIBLE,
) -> Result<Option<WAVEFORMATEXTENSIBLE>, WasapiError> {
    let result = unsafe { client.IsFormatSupported(AUDCLNT_SHAREMODE_EXCLUSIVE, &spec.Format, None) };
    if result == HRESULT(0) {
        return Ok(Some(*spec));
    }
    if result == AUDCLNT_E_DEVICE_IN_USE {
        return Err(WasapiError::DeviceBusy);
    }
    if let Some(simple) = simple_spec(spec) {
        let simple_result = unsafe { client.IsFormatSupported(AUDCLNT_SHAREMODE_EXCLUSIVE, &simple.Format, None) };
        if simple_result == HRESULT(0) {
            return Ok(Some(simple));
        }
        if simple_result == AUDCLNT_E_DEVICE_IN_USE {
            return Err(WasapiError::DeviceBusy);
        }
    }
    Ok(None)
}

fn map_error(context: &str, error: &windows::core::Error) -> WasapiError {
    map_hresult(context, error.code())
}

fn map_hresult(context: &str, code: HRESULT) -> WasapiError {
    match code {
        AUDCLNT_E_DEVICE_IN_USE => WasapiError::DeviceBusy,
        AUDCLNT_E_UNSUPPORTED_FORMAT => WasapiError::UnsupportedFormat,
        AUDCLNT_E_EXCLUSIVE_MODE_NOT_ALLOWED => WasapiError::ExclusiveModeNotAllowed,
        AUDCLNT_E_DEVICE_INVALIDATED | AUDCLNT_E_RESOURCES_INVALIDATED => WasapiError::DeviceInvalidated,
        _ => WasapiError::backend(code.0, context.to_owned()),
    }
}
