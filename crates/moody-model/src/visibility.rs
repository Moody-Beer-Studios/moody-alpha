//! Visibility sets (T-8): named "which tracks are shown" states, kept with the project
//! so that a band shares them ("Show rig"). Which tracks are hidden right now is the
//! window's (moody-core's `View`); a set is what it is recalled from.

use crate::{Error, SetId, TrackId};
use serde::{Deserialize, Serialize};

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct VisibilitySet {
    pub id: SetId,
    pub name: String,
    /// The tracks it shows, by id so that a rename keeps them. A track not named here is
    /// hidden when the set is recalled, also one made after the set; the folders above a
    /// track named here are shown with it.
    pub shown: Vec<TrackId>,
}

impl VisibilitySet {
    pub fn new(name: impl Into<String>, shown: Vec<TrackId>) -> Self {
        Self { id: SetId::new(), name: name.into(), shown }
    }
}

/// Says why the sets cannot be kept: a name that is empty or used twice, an id used twice.
pub(crate) fn check(sets: &[VisibilitySet]) -> Result<(), Error> {
    for (n, set) in sets.iter().enumerate() {
        if set.name.trim().is_empty() {
            return Err(Error::Invalid("a visibility set needs a name".into()));
        }
        let earlier = &sets[..n];
        if earlier.iter().any(|s| s.name.eq_ignore_ascii_case(&set.name)) {
            return Err(Error::Invalid(format!("there is already a visibility set named \"{}\"", set.name)));
        }
        if earlier.iter().any(|s| s.id == set.id) {
            return Err(Error::Invalid(format!("visibility set {} is there twice", set.id)));
        }
    }
    Ok(())
}
