//! Shared graphics backend selection and device initialization — the
//! wgpu-pure half of `folia-render::backend`. Window/native-frame policy
//! stays iced-side.

use parking_lot::Mutex;
use wgpu::Backends;
pub use wgpu::PowerPreference;

/// An explicit environment value is authoritative, including an empty/invalid selection.
pub fn candidates(windows: bool, requested: Option<&str>) -> Vec<Backends> {
    match requested {
        Some(value) => vec![Backends::from_comma_list(value)],
        None if windows => vec![Backends::DX12, Backends::VULKAN],
        None => vec![Backends::PRIMARY],
    }
}

pub fn configured() -> Vec<Backends> {
    candidates(cfg!(windows), std::env::var("WGPU_BACKEND").ok().as_deref())
}

/// Prefer an eight-bit alpha surface for transparent windows. RGB10A2 offers only four
/// alpha levels, which cannot preserve premultiplied text edges, fades or glass shadows.
pub fn surface_format(formats: &[wgpu::TextureFormat], gamma_correction: bool) -> Option<wgpu::TextureFormat> {
    use wgpu::TextureFormat;
    let preferred = if gamma_correction {
        [TextureFormat::Bgra8UnormSrgb, TextureFormat::Rgba8UnormSrgb]
    } else {
        [TextureFormat::Bgra8Unorm, TextureFormat::Rgba8Unorm]
    };
    preferred
        .into_iter()
        .find(|format| formats.contains(format))
        .or_else(|| {
            formats
                .iter()
                .copied()
                .find(|format| format.required_features().is_empty() && format.is_srgb() == gamma_correction)
        })
        .or_else(|| formats.first().copied())
}

static POWER: Mutex<wgpu::PowerPreference> = Mutex::new(wgpu::PowerPreference::HighPerformance);

/// Sets the saved preference before the first compositor is created. Environment overrides remain authoritative.
pub fn configure_power_preference(preference: wgpu::PowerPreference) {
    *POWER.lock() = preference;
}

pub fn power_preference() -> wgpu::PowerPreference {
    wgpu::PowerPreference::from_env().unwrap_or(*POWER.lock())
}

pub fn power_preference_overridden() -> bool {
    wgpu::PowerPreference::from_env().is_some()
}

/// Uses the same ordered attempts as the window compositor without creating a window.
pub async fn device() -> Result<(wgpu::Adapter, wgpu::Device, wgpu::Queue), String> {
    device_with_options(wgpu::BackendOptions::default()).await
}

/// Initializes an independent device with caller-owned backend options and the saved adapter preference.
pub async fn device_with_options(
    backend_options: wgpu::BackendOptions,
) -> Result<(wgpu::Adapter, wgpu::Device, wgpu::Queue), String> {
    let mut errors = Vec::new();
    for backends in configured() {
        let instance = wgpu::Instance::new(wgpu::InstanceDescriptor {
            backends,
            backend_options: backend_options.clone(),
            ..wgpu::InstanceDescriptor::new_without_display_handle()
        });
        let adapter = match instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: power_preference(),
                ..Default::default()
            })
            .await
        {
            Ok(adapter) => adapter,
            Err(err) => {
                errors.push(format!("{backends:?}: {err}"));
                continue;
            }
        };
        match adapter.request_device(&wgpu::DeviceDescriptor::default()).await {
            Ok((device, queue)) => return Ok((adapter, device, queue)),
            Err(err) => errors.push(format!("{backends:?}: {err}")),
        }
    }
    Err(errors.join("; "))
}
