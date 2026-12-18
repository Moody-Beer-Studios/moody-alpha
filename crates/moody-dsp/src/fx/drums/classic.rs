//! Kits after the classic analog drum machines, made the way those circuits make their
//! sounds (ringing filters struck by a pulse, six square waves for metal, noise through
//! envelopes), so that nothing is sampled and nothing ships. Their names are Moody's own:
//! *Boom* after the deep, long-ringing machine of the early eighties, *Punch* after its
//! harder successor with the driven, swept kick, *Tick* after the small, bright one.

use super::{Hit, Voice, white};
use std::f64::consts::TAU;

/// Advances `h.phases[n]` by `hz` and gives its sine.
fn sine(h: &mut Hit, n: usize, hz: f64, rate: f64) -> f32 {
    h.phases[n] = (h.phases[n] + hz / rate).fract();
    (h.phases[n] * TAU).sin() as f32
}

/// Advances `h.phases[n]` by `hz` and gives its triangle.
fn triangle(h: &mut Hit, n: usize, hz: f64, rate: f64) -> f32 {
    h.phases[n] = (h.phases[n] + hz / rate).fract();
    (4.0 * (h.phases[n] - 0.5).abs() - 1.0) as f32
}

/// Six square waves at metal's ratios from `hz`, summed.
fn metal(h: &mut Hit, hz: f64, rate: f64) -> f32 {
    super::metal(h, hz, rate)
}

fn fall(t: f64, secs: f64) -> f32 {
    (-t / secs.max(1e-5)).exp() as f32
}

/// The pitch a classic voice starts from, before the pad's tune; `key` places a tom or a
/// conga in its set.
pub(super) fn hz(v: Voice, key: u8) -> f64 {
    let step = |from: f64, per: f64| from * 2f64.powf((key as f64 - 45.0) / 12.0 * per);
    match v {
        Voice::BoomKick => 49.0,
        Voice::BoomSnare => 238.0,
        Voice::BoomTom => step(88.0, 2.2),
        Voice::BoomConga => match key {
            64 => 165.0,
            63 => 250.0,
            _ => 370.0,
        },
        Voice::BoomRim => 455.0,
        Voice::BoomClave => 2500.0,
        Voice::BoomHat | Voice::BoomOpenHat | Voice::BoomCymbal => 205.3,
        Voice::BoomCowbell => 540.0,
        Voice::PunchKick => 52.0,
        Voice::PunchSnare => 185.0,
        Voice::PunchTom => step(85.0, 2.0),
        Voice::PunchRim => 500.0,
        Voice::PunchHat | Voice::PunchOpenHat => 400.0,
        Voice::PunchCrash => 460.0,
        Voice::PunchRide => 520.0,
        Voice::TickKick => 62.0,
        Voice::TickSnare => 220.0,
        Voice::TickTom => step(120.0, 1.8),
        Voice::TickHat | Voice::TickOpenHat | Voice::TickCymbal => 290.0,
        _ => 1.0,
    }
}

/// One sample of a classic voice, before its loudness in the kit (`super::voice`).
pub(super) fn sound(v: Voice, h: &mut Hit, rate: f64) -> f32 {
    let t = h.t;
    let dec = h.decay.max(1e-4);
    let (tone, ch) = (h.tone as f32, h.character);
    match v {
        // A ringing filter struck once: a sine a few hertz sharp at the strike, settling,
        // with a long ring; the strike's pulse is the click.
        Voice::BoomKick => {
            let bend = 1.0 + 0.25 * ch * (-t / 0.05).exp();
            let body = sine(h, 0, h.hz * bend, rate) * fall(t, dec);
            let (pulse, ..) = h.filters[0].tick(if t < 0.0015 { 1.0 } else { 0.0 }, 1800.0, 1.0, rate);
            let x = body + pulse * tone * 0.9;
            (x * 1.3).tanh() / 1.3f32.tanh()
        }
        // Two ringing filters, the lower held longer, and noise high passed: the snares.
        Voice::BoomSnare => {
            let low = sine(h, 0, h.hz, rate) * fall(t, dec * 0.9);
            let high = sine(h, 1, h.hz * 2.0, rate) * fall(t, dec * 0.5);
            let body = low * (1.1 - tone) + high * (0.3 + tone);
            let (.., hiss) = h.filters[0].tick(white(&mut h.noise), 1800.0, 0.9, rate);
            let snares = hiss * fall(t, dec * 1.5) * 1.6;
            0.7 * body * (1.2 - ch as f32 * 0.6) + snares * ch as f32
        }
        // Three quick bursts of noise through a band, then the tail as a short room.
        Voice::BoomClap => clap(h, 0.010 + 0.006 * (ch - 0.5), 1000.0 * 2f64.powf(h.tone - 0.5), dec, rate),
        Voice::BoomTom | Voice::BoomConga => {
            let bend = 1.0 + 0.08 * (-t / 0.08).exp();
            let body = sine(h, 0, h.hz * bend, rate) * fall(t, dec);
            if v == Voice::BoomConga {
                return body * (1.0 + 0.4 * tone) * 0.9;
            }
            let (skin, ..) = h.filters[0].tick(white(&mut h.noise), 1200.0 + 3000.0 * h.tone, 1.0, rate);
            body + skin * fall(t, dec * 0.25) * ch as f32 * 0.5
        }
        // Two short rings, high passed to a crack.
        Voice::BoomRim => {
            let x = sine(h, 0, h.hz, rate) + sine(h, 1, h.hz * 3.66, rate) * (0.4 + 0.6 * tone);
            let (.., crack) = h.filters[0].tick(x, 600.0, 1.0, rate);
            (crack * fall(t, dec) * (1.0 + ch as f32) * 1.4).tanh()
        }
        Voice::BoomClave => sine(h, 0, h.hz * (0.8 + 0.4 * h.tone), rate) * fall(t, dec) * (0.6 + 0.4 * ch as f32),
        Voice::BoomHat | Voice::BoomOpenHat | Voice::BoomCymbal => {
            // Metal, with some noise for the open sounds' wash.
            let mix = (0.6 + 0.4 * ch) as f32;
            let x = metal(h, h.hz, rate) * mix + white(&mut h.noise) * (1.0 - mix);
            let scale = 2f64.powf(h.tone - 0.5);
            let (_, band, _) = h.filters[0].tick(x, 7100.0 * scale, 0.8, rate);
            let (.., high) = h.filters[1].tick(band, 6000.0 * scale, 1.2, rate);
            if v == Voice::BoomCymbal {
                // Its lower band rings shorter than its sizzle.
                let (_, low_band, _) = h.filters[0].tick(x, 3440.0 * scale, 0.9, rate);
                return high * fall(t, dec) * 2.2 + low_band * fall(t, dec * 0.3) * 0.5;
            }
            high * fall(t, dec) * 2.4
        }
        // Two square waves a fifth-and-a-bit apart through a band: the Moody kit's is made
        // the same way.
        Voice::BoomCowbell => super::sound(Voice::Cowbell, h, rate),
        Voice::BoomMaracas => {
            let (.., high) = h.filters[0].tick(white(&mut h.noise), 5000.0 * 2f64.powf(h.tone - 0.5), 1.0, rate);
            high * fall(t, dec) * ((t / 0.002).min(1.0) as f32)
        }
        // A sine pushed toward a triangle, swept down from well above its pitch; the
        // attack's click is noise and a pulse.
        Voice::PunchKick => {
            let bend = 1.0 + (1.6 + 4.0 * ch) * (-t / 0.022).exp();
            let body = sine(h, 0, h.hz * bend, rate) * fall(t, dec);
            let (click, ..) = h.filters[0].tick(white(&mut h.noise), 6000.0, 1.0, rate);
            let strike = click * fall(t, 0.002) + if t < 0.0008 { 0.8 } else { 0.0 };
            let x = (body * 2.0).tanh() / 2f32.tanh() + strike * tone * 0.7;
            0.95 * x
        }
        // Two triangles bent down at the strike, and a bright, long noise: the snappy.
        Voice::PunchSnare => {
            let bend = 1.0 + 0.3 * (-t / 0.012).exp();
            let body = (triangle(h, 0, h.hz * bend, rate) + 0.6 * triangle(h, 1, h.hz * 1.78 * bend, rate)) * fall(t, dec * 0.7);
            let noise = white(&mut h.noise);
            let (.., high) = h.filters[0].tick(noise, 1200.0, 1.0, rate);
            let (bright, ..) = h.filters[1].tick(high, 4000.0 * 3f64.powf(h.tone * 2.0 - 1.0), 0.9, rate);
            0.55 * body * (1.2 - ch as f32 * 0.5) + bright * fall(t, dec * 1.8) * ch as f32 * 1.9
        }
        Voice::PunchClap => {
            let x = clap(h, 0.008 + 0.006 * (ch - 0.5), 1300.0 * 2f64.powf(h.tone - 0.5), dec, rate);
            (x * 1.4).tanh()
        }
        Voice::PunchTom => {
            let bend = 1.0 + 0.5 * (-t / 0.06).exp();
            let body = sine(h, 0, h.hz * bend, rate) * fall(t, dec);
            let (skin, ..) = h.filters[0].tick(white(&mut h.noise), 2000.0 + 4000.0 * h.tone, 1.0, rate);
            (body * 1.4).tanh() * 0.85 + skin * fall(t, 0.05) * ch as f32 * 0.6
        }
        Voice::PunchRim => {
            let x = sine(h, 0, h.hz, rate) + 0.7 * sine(h, 1, h.hz * 3.3, rate);
            let (.., crack) = h.filters[0].tick(x + white(&mut h.noise) * 0.4 * tone, 700.0, 1.0, rate);
            (crack * fall(t, dec) * (1.2 + ch as f32) * 1.3).tanh()
        }
        // Brighter, thinner metal with more noise in it, and a harder edge.
        Voice::PunchHat | Voice::PunchOpenHat | Voice::PunchCrash | Voice::PunchRide => {
            let share = match v {
                Voice::PunchRide => 0.75,
                Voice::PunchCrash => 0.35,
                _ => 0.3,
            } * (0.5 + ch) as f32;
            let x = metal(h, h.hz, rate) * share + white(&mut h.noise) * (1.0 - share.min(1.0));
            let centre = match v {
                Voice::PunchCrash => 6000.0,
                Voice::PunchRide => 5200.0,
                _ => 9000.0,
            } * 2f64.powf(h.tone - 0.5);
            let (_, band, _) = h.filters[0].tick(x, centre, 0.9, rate);
            let (.., high) = h.filters[1].tick(band, centre * 0.8, 1.1, rate);
            let swell = if v == Voice::PunchCrash { (t / 0.004).min(1.0) as f32 } else { 1.0 };
            // A little hardness on the attack only: the tail falls as it should.
            let x = high * 2.6 * fall(t, dec) * swell;
            (x * 1.2).tanh() / 1.2
        }
        Voice::TickKick => {
            let bend = 1.0 + 1.2 * (0.5 + ch) * (-t / 0.012).exp();
            let body = sine(h, 0, h.hz * bend, rate) * fall(t, dec);
            let (pulse, ..) = h.filters[0].tick(if t < 0.001 { 1.0 } else { 0.0 }, 3000.0, 1.0, rate);
            body + pulse * tone * 0.6
        }
        Voice::TickSnare => {
            let body = (sine(h, 0, h.hz, rate) + 0.6 * sine(h, 1, h.hz * 1.55, rate)) * fall(t, dec * 0.4);
            let (_, band, _) = h.filters[0].tick(white(&mut h.noise), 6000.0 * 2f64.powf(h.tone - 0.5), 0.7, rate);
            0.5 * body * (1.2 - ch as f32 * 0.5) + band * fall(t, dec) * ch as f32 * 2.0
        }
        Voice::TickTom => {
            let bend = 1.0 + 0.15 * (-t / 0.05).exp();
            sine(h, 0, h.hz * bend, rate) * fall(t, dec) * (0.8 + 0.3 * tone)
        }
        // Metal through a narrow, high band: small and bright.
        Voice::TickHat | Voice::TickOpenHat | Voice::TickCymbal => {
            let mix = (0.7 + 0.3 * ch) as f32;
            let x = metal(h, h.hz, rate) * mix + white(&mut h.noise) * (1.0 - mix);
            let centre = if v == Voice::TickCymbal { 6500.0 } else { 8500.0 } * 2f64.powf(h.tone - 0.5);
            let (_, band, _) = h.filters[0].tick(x, centre, 0.6, rate);
            let (.., high) = h.filters[1].tick(band, centre * 0.9, 1.3, rate);
            high * fall(t, dec) * 2.0
        }
        _ => 0.0,
    }
}

/// A clap: three bursts of noise `gap` apart through a band at `centre`, then a tail
/// as long as `dec`.
fn clap(h: &mut Hit, gap: f64, centre: f64, dec: f64, rate: f64) -> f32 {
    let t = h.t;
    let gap = gap.max(0.003);
    let mut e = 0.0f32;
    for k in 0..3 {
        let at = t - k as f64 * gap;
        if at >= 0.0 {
            e += fall(at, 0.0045);
        }
    }
    let last = t - 3.0 * gap;
    if last >= 0.0 {
        e += 0.8 * fall(last, dec);
    }
    let (_, band, _) = h.filters[0].tick(white(&mut h.noise), centre, 0.55, rate);
    band * e.min(1.2) * 1.7
}
