//! Reduced action between the MIDI velocity sensor, let-off and backcheck.
//! The lever imposes a velocity until escapement. Hammer and key then travel
//! independently. Only the hammer continues to exchange energy with the wires.
const RATIO: f64 = 5.0;
const LET_OFF: f64 = 0.0015;
const GRAVITY: f64 = 9.81;
#[derive(Default)]
pub(crate) struct Action {
    jack: usize,
    bottom: usize,
    key_speed: f64,
    pub y: f64,
    pub speed: f64,
    pub steps: usize,
    pub contacts: usize,
    pub felt: f64,
}
impl Action {
    pub fn strike(&mut self, velocity: u8, dt: f64, contacts: usize, felt: f64, scatter: f64) {
        // MIDI is reported 0.4 mm of key travel before the jack escapes.
        // A real action never throws the hammer at exactly the same speed twice.
        let impact = (0.07 + 5.0 * (f64::from(velocity) / 127.).powf(2.18)) * scatter;
        let key_speed = (impact * impact + 2. * GRAVITY * LET_OFF).sqrt() / RATIO;
        let jack = (0.0004 / (key_speed * dt)).round() as usize;
        *self = Self {
            jack,
            bottom: (0.002 / (key_speed * dt)).round() as usize,
            key_speed,
            speed: key_speed * RATIO,
            y: -LET_OFF - jack as f64 * dt * key_speed * RATIO,
            steps: (0.026 / dt) as usize,
            contacts,
            felt,
        };
    }

    /// Neither the key nor the hammer moves.
    pub fn idle(&self) -> bool {
        self.jack == 0 && self.bottom == 0 && self.steps == 0
    }

    /// The second result excites the key-bed noise when the key bottoms out.
    pub fn advance(&mut self, dt: f64) -> (bool, f64) {
        let mut knock = 0.;
        if self.bottom > 0 {
            self.bottom -= 1;
            if self.bottom == 0 {
                knock = 0.103 * self.key_speed;
            }
        }
        if self.jack > 0 {
            self.y += self.speed * dt;
            self.jack -= 1;
            return (false, knock);
        }
        if self.steps == 0 || self.y < -0.010 {
            self.steps = 0;
            return (false, knock);
        }
        self.steps -= 1;
        (true, knock)
    }

    pub fn impulse(&mut self, dt: f64, impulse: f64, mass: f64) {
        self.speed -= impulse / mass + GRAVITY * dt;
        self.y += self.speed * dt;
    }
}
