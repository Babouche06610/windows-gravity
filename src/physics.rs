//! A tiny rigid-body engine for boxes that never rotate (windows can't).

mod modes;
pub use modes::{Mode, MODES};

/// Fraction of speed kept after a bounce.
const BOUNCE: f32 = 0.45;
/// Below this speed (px/s) an impact stops dead instead of bouncing.
const REST_SPEED: f32 = 90.0;
/// Fraction of sideways speed lost per second while touching something.
const FRICTION: f32 = 3.5;
/// Overlaps are pushed apart at most this many px per step, so windows that
/// start on top of each other slide out instead of exploding.
const MAX_PUSH: f32 = 7.0;
const MAX_SPEED: f32 = 4500.0;
/// Two windows stuck inside each other for this long (seconds) have no room
/// side by side, so the lighter one squeezes out to a free spot.
const PATIENCE: f32 = 0.4;
/// How fast it squeezes out (px/s).
const ESCAPE_SPEED: f32 = 1100.0;
/// After this long without finding a spot (seconds) it gives up and rests in
/// front of the others.
const GIVE_UP: f32 = 5.0;
/// Overlaps smaller than this (px) don't count as stuck.
const DEEP: f32 = 12.0;
const SOLVER_PASSES: usize = 6;
/// Fixed simulation step, in seconds.
pub const STEP: f32 = 1.0 / 120.0;

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Area {
    pub left: f32,
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
}

#[derive(Clone, Debug)]
pub struct Body {
    pub x: f32,
    pub y: f32,
    pub w: f32,
    pub h: f32,
    pub vx: f32,
    pub vy: f32,
    /// The user is dragging it: it pushes others but physics doesn't move it.
    pub held: bool,
    /// The part of the screen it is trapped in.
    pub area: Area,
    /// How long it has been stuck inside another window, in seconds.
    squeezed: f32,
    /// Not zero while it slips past the others to a free spot. The sign is the
    /// direction it slides in once it reached the far edge.
    escaping: f32,
    /// Total time spent looking for a free spot, in seconds.
    searched: f32,
    // The rest is for the other modes, in physics/modes.rs.
    /// How much it can still run, from 1 to 0.
    energy: f32,
    tired: bool,
    /// Where it is dashing to.
    goal: Option<(f32, f32)>,
    /// How high it is in its little jump (px).
    hop: f32,
    /// Seconds of free flight left after a kick.
    free: f32,
}

impl Body {
    pub fn new(x: f32, y: f32, w: f32, h: f32, area: Area) -> Self {
        Self { x, y, w, h, vx: 0.0, vy: 0.0, held: false, area, squeezed: 0.0, escaping: 0.0, searched: 0.0, energy: 1.0, tired: false, goal: None, hop: 0.0, free: 0.0 }
    }

    /// No room for it: it ignores the other windows until something moves.
    fn gave_up(&self) -> bool {
        self.searched > GIVE_UP
    }

    fn inv_mass(&self) -> f32 {
        if self.held { 0.0 } else { 1.0 / (self.w * self.h).max(1.0) }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Pull {
    Down,
    Up,
    Left,
    Right,
}

impl Pull {
    fn vector(self) -> (f32, f32) {
        match self {
            Pull::Down => (0.0, 1.0),
            Pull::Up => (0.0, -1.0),
            Pull::Left => (-1.0, 0.0),
            Pull::Right => (1.0, 0.0),
        }
    }
}

/// Largest share of the screen's width and height a window may keep while
/// falling. The more windows there are, the smaller they get, so that there is
/// always room left to bounce.
pub fn max_share(windows: usize) -> f32 {
    (0.42 / windows.max(1) as f32).sqrt().clamp(0.22, 0.42)
}

pub struct World {
    pub bodies: Vec<Body>,
    pub pull: Pull,
    /// px/s²
    pub strength: f32,
    pub mode: Mode,
    /// Where the mouse is.
    pub pointer: (f32, f32),
    /// Perfect corners so far.
    pub corners: u32,
    time: f32,
    leftover: f32,
}

impl World {
    pub fn new(strength: f32) -> Self {
        Self { bodies: Vec::new(), pull: Pull::Down, strength, mode: Mode::Gravity, pointer: (0.0, 0.0), corners: 0, time: 0.0, leftover: 0.0 }
    }

    pub fn set_pull(&mut self, pull: Pull) {
        self.pull = pull;
        for b in &mut self.bodies {
            b.searched = 0.0;
        }
    }

    /// Advances by real time, in fixed steps. Long pauses are not caught up.
    pub fn advance(&mut self, seconds: f32) {
        self.leftover = (self.leftover + seconds).min(0.1);
        while self.leftover >= STEP {
            self.leftover -= STEP;
            self.step();
        }
    }

    pub fn step(&mut self) {
        if self.mode != Mode::Gravity {
            return self.play();
        }
        let (px, py) = self.pull.vector();
        for b in self.bodies.iter_mut().filter(|b| !b.held && b.escaping == 0.0) {
            b.vx = (b.vx + px * self.strength * STEP).clamp(-MAX_SPEED, MAX_SPEED);
            b.vy = (b.vy + py * self.strength * STEP).clamp(-MAX_SPEED, MAX_SPEED);
            b.x += b.vx * STEP;
            b.y += b.vy * STEP;
        }
        for pass in 0..SOLVER_PASSES {
            for i in 0..self.bodies.len() {
                for j in i + 1..self.bodies.len() {
                    let (a, b) = self.bodies.split_at_mut(j);
                    collide(&mut a[i], &mut b[0], pass == 0);
                }
            }
            for b in self.bodies.iter_mut().filter(|b| !b.held) {
                walls(b);
            }
        }
        self.untangle();
    }

    /// Frees windows that are stuck inside each other.
    fn untangle(&mut self) {
        let (px, py) = self.pull.vector();
        for i in 0..self.bodies.len() {
            let touching = |j: usize| {
                let (x, y) = overlap(&self.bodies[i], &self.bodies[j]);
                i != j && x > DEEP && y > DEEP && !self.bodies[j].gave_up()
            };
            let (stuck, lightest) = (0..self.bodies.len()).filter(|&j| touching(j)).fold(
                (false, true),
                |(_, lightest), j| {
                    let (a, b) = (&self.bodies[i], &self.bodies[j]);
                    let lighter = a.w * a.h < b.w * b.h || (a.w * a.h == b.w * b.h && i < j);
                    (true, lightest && lighter && b.escaping == 0.0)
                },
            );
            let b = &mut self.bodies[i];
            if b.held {
                b.searched = 0.0;
            }
            if b.held || !stuck || b.gave_up() {
                b.squeezed = 0.0;
                b.escaping = 0.0;
                continue;
            }
            b.squeezed += STEP;
            if b.escaping == 0.0 && lightest && b.squeezed > PATIENCE {
                let middle = (b.area.left + b.area.right + b.area.top + b.area.bottom) / 2.0;
                let here = b.x + b.w / 2.0 + b.y + b.h / 2.0;
                b.escaping = if here < middle { 1.0 } else { -1.0 };
            }
            if b.escaping == 0.0 {
                continue;
            }
            b.searched += STEP;
            // Go against gravity to the edge, then along it, turning at corners.
            let before = (b.x, b.y);
            b.x -= px * ESCAPE_SPEED * STEP;
            b.y -= py * ESCAPE_SPEED * STEP;
            (b.vx, b.vy) = (0.0, 0.0);
            walls(b);
            if (b.x - before.0).abs() + (b.y - before.1).abs() < 0.5 {
                let slide = b.escaping * ESCAPE_SPEED * STEP;
                b.x += py.abs() * slide;
                b.y += px.abs() * slide;
                let wanted = (b.x, b.y);
                walls(b);
                if wanted != (b.x, b.y) {
                    b.escaping = -b.escaping;
                }
            }
        }
    }

    /// Throws everything around. `random` must return values in 0..1.
    pub fn kick(&mut self, mut random: impl FnMut() -> f32) {
        if self.mode != Mode::Gravity {
            return self.kick_mode(random);
        }
        for b in self.bodies.iter_mut().filter(|b| !b.held) {
            b.vx += (random() - 0.5) * 3600.0;
            b.vy -= 900.0 + random() * 1400.0;
            b.searched = 0.0;
        }
    }
}

/// Speed after hitting something, or zero when the hit was too soft.
fn rebound(v: f32) -> f32 {
    if v.abs() < REST_SPEED { 0.0 } else { -v * BOUNCE }
}

fn drag(v: f32) -> f32 {
    let v = v * (1.0 - FRICTION * STEP);
    if v.abs() < 4.0 { 0.0 } else { v }
}

fn walls(b: &mut Body) {
    let max_x = (b.area.right - b.w).max(b.area.left);
    let max_y = (b.area.bottom - b.h).max(b.area.top);
    if b.x < b.area.left || b.x > max_x {
        let outward = if b.x < b.area.left { b.vx < 0.0 } else { b.vx > 0.0 };
        b.x = b.x.clamp(b.area.left, max_x);
        if outward {
            b.vx = rebound(b.vx);
        }
        b.vy = drag(b.vy);
    }
    if b.y < b.area.top || b.y > max_y {
        let outward = if b.y < b.area.top { b.vy < 0.0 } else { b.vy > 0.0 };
        b.y = b.y.clamp(b.area.top, max_y);
        if outward {
            b.vy = rebound(b.vy);
        }
        b.vx = drag(b.vx);
    }
}

/// Shared width and height. Negative or zero: they don't touch.
fn overlap(a: &Body, b: &Body) -> (f32, f32) {
    if a.area != b.area {
        return (0.0, 0.0); // different monitors
    }
    ((a.x + a.w).min(b.x + b.w) - a.x.max(b.x), (a.y + a.h).min(b.y + b.h) - a.y.max(b.y))
}

fn collide(a: &mut Body, b: &mut Body, first_pass: bool) {
    if a.escaping != 0.0 || b.escaping != 0.0 || a.gave_up() || b.gave_up() {
        return;
    }
    let (overlap_x, overlap_y) = overlap(a, b);
    if overlap_x <= 0.0 || overlap_y <= 0.0 {
        return;
    }
    let (ia, ib) = (a.inv_mass(), b.inv_mass());
    let total = ia + ib;
    if total == 0.0 {
        return;
    }
    let (ra, rb) = (ia / total, ib / total);

    // Push along the axis that needs the least movement.
    if overlap_x < overlap_y {
        let side = if a.x + a.w / 2.0 <= b.x + b.w / 2.0 { 1.0 } else { -1.0 };
        let push = overlap_x.min(MAX_PUSH);
        a.x -= side * push * ra;
        b.x += side * push * rb;
        bounce(&mut a.vx, &mut b.vx, side, ra, rb);
        if first_pass {
            rub(&mut a.vy, &mut b.vy, ra, rb);
        }
    } else {
        let side = if a.y + a.h / 2.0 <= b.y + b.h / 2.0 { 1.0 } else { -1.0 };
        let push = overlap_y.min(MAX_PUSH);
        a.y -= side * push * ra;
        b.y += side * push * rb;
        bounce(&mut a.vy, &mut b.vy, side, ra, rb);
        if first_pass {
            rub(&mut a.vx, &mut b.vx, ra, rb);
        }
    }
}

/// Exchanges speed along the axis of the hit. `side` is +1 when b is after a.
fn bounce(va: &mut f32, vb: &mut f32, side: f32, ra: f32, rb: f32) {
    let closing = (*va - *vb) * side;
    if closing <= 0.0 {
        return; // already moving apart
    }
    let keep = if closing < REST_SPEED { 0.0 } else { BOUNCE };
    let change = closing * (1.0 + keep) * side;
    *va -= change * ra;
    *vb += change * rb;
}

/// Touching windows slow each other down.
fn rub(va: &mut f32, vb: &mut f32, ra: f32, rb: f32) {
    let slip = (*va - *vb) * FRICTION * STEP;
    *va -= slip * ra;
    *vb += slip * rb;
}

#[cfg(test)]
mod tests {
    use super::*;

    pub const SCREEN: Area = Area { left: 0.0, top: 0.0, right: 1920.0, bottom: 1040.0 };

    fn run(w: &mut World, seconds: f32) {
        for _ in 0..(seconds / STEP) as usize {
            w.step();
        }
    }

    fn inside(b: &Body) -> bool {
        b.x >= -0.5 && b.y >= -0.5 && b.x + b.w <= 1920.5 && b.y + b.h <= 1040.5
    }

    #[test]
    fn a_window_falls_bounces_and_rests_on_the_floor() {
        let mut w = World::new(2600.0);
        w.bodies.push(Body::new(300.0, 100.0, 600.0, 400.0, SCREEN));
        let mut bounced = false;
        for _ in 0..1200 {
            w.step();
            bounced |= w.bodies[0].vy < -100.0;
        }
        assert!(bounced);
        assert!((w.bodies[0].y - 640.0).abs() < 1.0);
        assert_eq!(w.bodies[0].vy, 0.0);
    }

    #[test]
    fn windows_stack() {
        let mut w = World::new(2600.0);
        w.bodies.push(Body::new(300.0, 600.0, 600.0, 300.0, SCREEN));
        w.bodies.push(Body::new(320.0, 100.0, 600.0, 300.0, SCREEN));
        run(&mut w, 8.0);
        let gap = w.bodies[0].y - (w.bodies[1].y + 300.0);
        assert!(gap.abs() < 2.0, "gap {gap}");
    }

    #[test]
    fn overlapping_windows_never_leave_the_screen_and_calm_down() {
        let mut w = World::new(2600.0);
        for i in 0..7 {
            let o = i as f32 * 25.0;
            w.bodies.push(Body::new(500.0 + o, 200.0 + o, 640.0, 380.0, SCREEN));
        }
        for _ in 0..7200 {
            w.step();
            assert!(w.bodies.iter().all(inside));
        }
        let before: Vec<_> = w.bodies.iter().map(|b| (b.x, b.y)).collect();
        run(&mut w, 1.0);
        for (b, (x, y)) in w.bodies.iter().zip(before) {
            assert!((b.x - x).abs() < 3.0 && (b.y - y).abs() < 3.0, "still moving");
        }
    }

    #[test]
    fn a_messy_desktop_ends_up_as_a_clean_pile() {
        let mut n = 7u32;
        let mut random = move || {
            n = n.wrapping_mul(1664525).wrapping_add(1013904223);
            n as f32 / u32::MAX as f32
        };
        let mut messy = 0;
        for round in 0..200 {
            let count = 2 + round % 7;
            let share = max_share(count);
            let mut w = World::new(2600.0);
            for _ in 0..count {
                let (bw, bh) = ((400.0 + random() * 1500.0).min(1920.0 * share), (260.0 + random() * 780.0).min(1040.0 * share));
                w.bodies.push(Body::new(random() * (1920.0 - bw), random() * (1040.0 - bh), bw, bh, SCREEN));
            }
            run(&mut w, 14.0);
            messy += (0..count).any(|i| (0..i).any(|j| {
                let (x, y) = overlap(&w.bodies[i], &w.bodies[j]);
                x.min(y) > DEEP
            })) as u32;
        }
        assert!(messy <= 10, "{messy} desktops out of 200 still overlap");
    }

    #[test]
    fn a_held_window_is_not_moved() {
        let mut w = World::new(2600.0);
        let mut held = Body::new(300.0, 300.0, 400.0, 200.0, SCREEN);
        held.held = true;
        w.bodies.push(held);
        w.bodies.push(Body::new(310.0, 50.0, 400.0, 200.0, SCREEN));
        run(&mut w, 4.0);
        assert_eq!((w.bodies[0].x, w.bodies[0].y), (300.0, 300.0));
        assert!(w.bodies[1].y + 200.0 < 303.0, "the other one rests on it");
    }

    #[test]
    fn gravity_can_point_anywhere() {
        for (pull, x, y) in [(Pull::Up, 700.0, 0.0), (Pull::Left, 0.0, 300.0), (Pull::Right, 1520.0, 300.0)] {
            let mut w = World::new(2600.0);
            w.pull = pull;
            w.bodies.push(Body::new(700.0, 300.0, 400.0, 200.0, SCREEN));
            run(&mut w, 10.0);
            let b = &w.bodies[0];
            assert!((b.x - x).abs() < 1.0 && (b.y - y).abs() < 1.0, "{pull:?} {b:?}");
        }
    }

    #[test]
    fn a_hard_kick_keeps_everything_on_screen() {
        let mut w = World::new(2600.0);
        for i in 0..5 {
            w.bodies.push(Body::new(i as f32 * 350.0, 600.0, 330.0, 260.0, SCREEN));
        }
        let mut n = 0u32;
        w.kick(|| { n = n.wrapping_mul(1664525).wrapping_add(1013904223); n as f32 / u32::MAX as f32 });
        for _ in 0..2400 {
            w.step();
            assert!(w.bodies.iter().all(inside));
        }
    }

    #[test]
    fn a_window_bigger_than_the_screen_does_not_panic() {
        let mut w = World::new(2600.0);
        w.bodies.push(Body::new(-50.0, -50.0, 2500.0, 1400.0, SCREEN));
        run(&mut w, 1.0);
        assert_eq!((w.bodies[0].x, w.bodies[0].y), (0.0, 0.0));
    }
}
