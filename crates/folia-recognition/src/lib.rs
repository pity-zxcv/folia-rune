// Song recognition: local Shazam-format fingerprints, capture and catalog matching.
//
// The privacy boundary is deliberate: capture buffers and samples never leave this crate's local
// worker. `shazam::identify` receives only a generated signature body, the timestamp and fresh
// random request ids; the geolocation object is empty and the timezone is fixed like ShadeTube's.

pub mod capture;
pub mod history;
pub mod matching;
pub mod session;
pub mod shazam;
pub mod signature;

pub use capture::{Capture, CaptureError, Source};
pub use history::{History, HistoryEntry};
pub use matching::{Match, fallback_track, first_artist, folded, search_query, select_match};
pub use session::{Event, Phase, Session, SessionError, SessionOutcome};
pub use shazam::{Answer, ServiceError, Song};
pub use signature::{Peak, Signature, SignatureGenerator};
