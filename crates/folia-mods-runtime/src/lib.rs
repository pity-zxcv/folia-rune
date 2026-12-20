//! QuickJS execution runtime for trusted Folium mods.
//!
//! The crate deliberately consumes only validated manifests and verified load plans from
//! `folia-mods`; trust, signatures and approval are never re-decided or weakened here.

mod error;
mod host;
pub mod cost;
pub mod export_ffmpeg;
pub mod main_entry_host;
pub mod main_host;
pub mod media_rules;
pub mod net_fetch;
pub mod secrets_grants;
mod manager;
pub mod os_sealing;
mod production_host;
pub mod production_main_host;
mod registry;
mod runtime;

pub use error::{HostError, RuntimeError};
pub use host::{HostCall, NullHost, RuntimeHost, SharedHost};
pub use production_host::ProductionHost;
pub use production_main_host::{HiddenWindowOps, ProductionMainEntryHost, SharedMediaRules};
pub use manager::{ManagerReport, ModRuntimeManager};
pub use registry::{REGISTRY_KINDS, RegistryEntry, RuntimeRegistries, SourceRegistration, SourceRuntimeState};
pub use runtime::{ActivationReport, ActivationState, ModRuntime, RuntimeConfig, RuntimeContextKind, RuntimeLimits};
