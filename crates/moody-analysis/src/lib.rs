//! What Moody works out about audio files, and the cache it keeps the results in.

#![forbid(unsafe_code)]

mod analysis;
mod beats;
mod cache;
mod levels;
mod notes;
mod onsets;
mod peaks;
mod pitch;
pub mod tune;

pub use analysis::{Analysis, AnalysisCache};
pub use beats::{Beats, FEWEST_BEATS, TEMPO_RANGE, beats};
pub use cache::{PeakCache, content_hash, default_cache_dir};
pub use levels::Levels;
pub use notes::{Note, SHORTEST, Vibrato, midi_of, notes, sung_share, unpitched};
pub use onsets::{DEFAULT_SENSITIVITY, Onset, WEAKEST, detect, threshold};
pub use peaks::Peaks;
pub use pitch::{Pitch, PitchCache};
pub use tune::{Curve, Shape, Sung, curve, formant_curve, heard_centre, item_notes};
