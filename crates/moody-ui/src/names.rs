//! Names suggested for an idea given its place, as worktrees get them: an adjective and
//! the name of someone who made sound or signals what they are ("affectionate-shannon").

use std::hash::{BuildHasher, RandomState};
use std::path::Path;

const ADJECTIVES: &[&str] = &[
    "affectionate",
    "amazing",
    "brave",
    "bright",
    "busy",
    "calm",
    "charming",
    "cheerful",
    "clever",
    "cosmic",
    "curious",
    "dazzling",
    "dreamy",
    "eager",
    "electric",
    "elegant",
    "festive",
    "fervent",
    "focused",
    "friendly",
    "gentle",
    "gifted",
    "golden",
    "happy",
    "hopeful",
    "humble",
    "jolly",
    "keen",
    "kind",
    "lively",
    "loving",
    "lucid",
    "lucky",
    "mellow",
    "merry",
    "modest",
    "nifty",
    "noble",
    "patient",
    "peaceful",
    "playful",
    "quiet",
    "radiant",
    "restless",
    "romantic",
    "serene",
    "sharp",
    "shy",
    "silly",
    "sleepy",
    "smooth",
    "sparkling",
    "stoic",
    "sunny",
    "sweet",
    "tender",
    "upbeat",
    "vibrant",
    "wandering",
    "warm",
    "wild",
    "wistful",
    "witty",
    "zealous",
];

/// People behind sound, signals and the instruments that make them; plain ASCII, so a
/// name is a folder name anywhere.
const NAMES: &[&str] = &[
    "bell",
    "bessel",
    "blackman",
    "blumlein",
    "bode",
    "buchla",
    "butterworth",
    "cage",
    "chebyshev",
    "chladni",
    "chowning",
    "derbyshire",
    "dolby",
    "doppler",
    "edison",
    "eno",
    "faraday",
    "fender",
    "fletcher",
    "fourier",
    "gabor",
    "hamming",
    "hammond",
    "hann",
    "helmholtz",
    "hertz",
    "hilbert",
    "kaiser",
    "kakehashi",
    "laplace",
    "leslie",
    "mathews",
    "maxwell",
    "mersenne",
    "moog",
    "munson",
    "nyquist",
    "ohm",
    "oram",
    "paul",
    "pfleumer",
    "pythagoras",
    "rayleigh",
    "reich",
    "riley",
    "sabine",
    "schaeffer",
    "shannon",
    "stockhausen",
    "tartini",
    "tesla",
    "theremin",
    "volta",
    "wiener",
    "xenakis",
    "zarlino",
];

/// A name not taken in `place`: one of the pairs drawn at random, or, should the draws all
/// be taken, the last with a number after it.
pub(crate) fn suggest(place: &Path) -> String {
    let random = RandomState::new();
    let mut name = String::new();
    for n in 0u64..32 {
        let draw = random.hash_one(n);
        let adjective = ADJECTIVES[(draw % ADJECTIVES.len() as u64) as usize];
        let who = NAMES[((draw >> 32) % NAMES.len() as u64) as usize];
        name = format!("{adjective}-{who}");
        if !place.join(&name).exists() {
            return name;
        }
    }
    (2..).map(|n| format!("{name}-{n}")).find(|numbered| !place.join(numbered).exists()).unwrap_or(name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_suggestion_is_an_adjective_and_a_name_and_never_a_folder_that_is_there() {
        let place = std::env::temp_dir().join(format!("moody-names-{}", std::process::id()));
        std::fs::create_dir_all(&place).unwrap();
        let name = suggest(&place);
        let (adjective, who) = name.split_once('-').unwrap();
        assert!(ADJECTIVES.contains(&adjective) && NAMES.contains(&who), "{name}");
        // Every pair taken: a number tells them apart.
        for adjective in ADJECTIVES {
            for who in NAMES {
                std::fs::create_dir(place.join(format!("{adjective}-{who}"))).unwrap();
            }
        }
        let numbered = suggest(&place);
        assert!(numbered.ends_with("-2") && !place.join(&numbered).exists(), "{numbered}");
        let _ = std::fs::remove_dir_all(&place);
    }
}
