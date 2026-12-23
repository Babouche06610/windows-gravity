//! The other silly things windows can do.
use super::{walls, Body, World, MAX_SPEED, STEP};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode {
    /// They fall and pile up.
    Gravity,
    /// They drift and bounce like an old DVD player's logo.
    Corner,
    /// They are afraid of the mouse.
    Shy,
    /// They follow the mouse in a line.
    Ducklings,
    /// They orbit the mouse.
    Hole,
}

pub const MODES: [Mode; 5] = [Mode::Gravity, Mode::Corner, Mode::Shy, Mode::Ducklings, Mode::Hole];

impl Mode {
    /// The next one, or the previous one with -1.
    pub fn next(self, by: isize) -> Mode {
        let here = MODES.iter().position(|&m| m == self).unwrap_or(0) as isize;
        MODES[(here + by).rem_euclid(MODES.len() as isize) as usize]
    }
}

const DRIFT_SPEED: f32 = 240.0;
/// This close to the exact corner (px) counts. Life is short.
const CLOSE_ENOUGH: f32 = 14.0;

/// A shy window runs when the mouse is this close (px).
const FEAR: f32 = 150.0;
const RUN_SPEED: f32 = 1500.0;
const DASH_SPEED: f32 = 4200.0;
/// Seconds of running before it is too tired, so that you can still use it.
const BREATH: f32 = 5.0;
/// Seconds of peace before it is afraid again.
const REST: f32 = 8.0;

impl World {
    pub fn set_mode(&mut self, mode: Mode) {
        self.mode = mode;
        for b in &mut self.bodies {
            b.y += b.hop;
            (b.squeezed, b.escaping, b.searched, b.hop, b.free) = (0.0, 0.0, 0.0, 0.0, 0.0);
            (b.energy, b.tired, b.goal) = (1.0, false, None);
        }
    }

    pub(super) fn play(&mut self) {
        self.time += STEP;
        for i in 0..self.bodies.len() {
            let before = if i > 0 { Some(self.bodies[i - 1].clone()) } else { None };
            let b = &mut self.bodies[i];
            if b.held {
                (b.goal, b.hop) = (None, 0.0);
                continue;
            }
            if b.free > 0.0 {
                b.free -= STEP;
                move_on(b);
                walls(b);
                continue;
            }
            match self.mode {
                Mode::Gravity => {}
                Mode::Corner => self.corners += drift(b, i) as u32,
                Mode::Shy => hide(b, self.pointer),
                Mode::Ducklings => follow(b, before.as_ref(), self.pointer, self.time + i as f32 * 0.13),
                Mode::Hole => orbit(b, i, self.pointer),
            }
        }
    }

    pub(super) fn kick_mode(&mut self, mut random: impl FnMut() -> f32) {
        let (mode, pointer) = (self.mode, self.pointer);
        for b in self.bodies.iter_mut().filter(|b| !b.held) {
            let (dx, dy) = (random() - 0.5, random() - 0.5);
            match mode {
                Mode::Corner => (b.vx, b.vy) = (dx, dy),
                Mode::Hole => {
                    // Everything the hole ate comes out at once.
                    let (cx, cy) = center(b);
                    let (ux, uy, _) = toward(pointer, (cx + dx, cy + dy));
                    (b.vx, b.vy, b.free) = (ux * 2800.0, uy * 2800.0, 1.1);
                }
                _ => (b.vx, b.vy, b.free) = (dx * 4500.0, dy * 4500.0, 0.8),
            }
        }
    }
}

fn center(b: &Body) -> (f32, f32) {
    (b.x + b.w / 2.0, b.y + b.h / 2.0)
}

/// Direction (length 1) and distance.
fn toward(from: (f32, f32), to: (f32, f32)) -> (f32, f32, f32) {
    let (dx, dy) = (to.0 - from.0, to.1 - from.1);
    let d = dx.hypot(dy);
    if d < 0.01 { (0.0, -1.0, 0.0) } else { (dx / d, dy / d, d) }
}

fn move_on(b: &mut Body) {
    b.vx = b.vx.clamp(-MAX_SPEED, MAX_SPEED);
    b.vy = b.vy.clamp(-MAX_SPEED, MAX_SPEED);
    b.x += b.vx * STEP;
    b.y += b.vy * STEP;
}

/// Where the top left corner may go.
fn limits(b: &Body) -> (f32, f32) {
    ((b.area.right - b.w).max(b.area.left), (b.area.bottom - b.h).max(b.area.top))
}

fn keep_inside(b: &mut Body) {
    let (max_x, max_y) = limits(b);
    b.x = b.x.clamp(b.area.left, max_x);
    b.y = b.y.clamp(b.area.top, max_y);
}

/// Goes to a speed little by little. A big `grip` reacts faster.
fn steer(b: &mut Body, vx: f32, vy: f32, grip: f32) {
    b.vx += (vx - b.vx) * grip * STEP;
    b.vy += (vy - b.vy) * grip * STEP;
}

/// Bounces for ever. True when it hits a corner.
fn drift(b: &mut Body, i: usize) -> bool {
    let speed = DRIFT_SPEED + (i % 4) as f32 * 35.0;
    let sign = |v: f32, or: f32| if v == 0.0 { or } else { v.signum() };
    b.vx = speed * sign(b.vx, if i % 2 == 0 { 1.0 } else { -1.0 });
    b.vy = speed * sign(b.vy, if i % 3 == 0 { 1.0 } else { -1.0 });
    move_on(b);
    let (left, top, (right, bottom)) = (b.area.left, b.area.top, limits(b));
    let hit_x = (b.x <= left && b.vx < 0.0) || (b.x >= right && b.vx > 0.0);
    let hit_y = (b.y <= top && b.vy < 0.0) || (b.y >= bottom && b.vy > 0.0);
    // How far it is from the other wall it is going to.
    let near_x = if b.vx < 0.0 { b.x - left } else { right - b.x } < CLOSE_ENOUGH;
    let near_y = if b.vy < 0.0 { b.y - top } else { bottom - b.y } < CLOSE_ENOUGH;
    let corner = (hit_x && near_y) || (hit_y && near_x);
    if corner {
        b.x = if b.vx < 0.0 { left } else { right };
        b.y = if b.vy < 0.0 { top } else { bottom };
    }
    if hit_x || corner {
        b.vx = -b.vx;
    }
    if hit_y || corner {
        b.vy = -b.vy;
    }
    keep_inside(b);
    // A window as wide as the screen would touch a "corner" all the time.
    corner && right - left > 50.0 && bottom - top > 50.0
}

fn hide(b: &mut Body, mouse: (f32, f32)) {
    if let Some(goal) = b.goal {
        let (ux, uy, d) = toward((b.x, b.y), goal);
        let hop = DASH_SPEED * STEP;
        if d <= hop {
            (b.x, b.y) = goal;
            (b.vx, b.vy, b.goal) = (0.0, 0.0, None);
        } else {
            b.x += ux * hop;
            b.y += uy * hop;
        }
        return;
    }
    let nearest = (mouse.0.clamp(b.x, b.x + b.w), mouse.1.clamp(b.y, b.y + b.h));
    let (_, _, d) = toward(mouse, nearest);
    if d > FEAR * 1.6 {
        b.energy = (b.energy + STEP / REST).min(1.0);
        b.tired &= b.energy < 1.0;
    }
    if d >= FEAR || b.tired {
        steer(b, 0.0, 0.0, 7.0);
        move_on(b);
        keep_inside(b);
        return;
    }
    b.energy -= STEP / BREATH;
    if b.energy <= 0.0 {
        b.tired = true; // "fine, use me"
    }
    let (ux, uy, _) = toward(mouse, center(b));
    let speed = RUN_SPEED * (1.0 - 0.6 * d / FEAR);
    steer(b, ux * speed, uy * speed, 14.0);
    let old = (b.x, b.y);
    move_on(b);
    keep_inside(b);
    let moved = (b.x - old.0).abs() + (b.y - old.1).abs();
    if moved < 0.4 && d < FEAR * 0.6 && b.vx.hypot(b.vy) > 200.0 {
        // Trapped against a wall: it runs past you to the farthest corner.
        let (left, top, (right, bottom)) = (b.area.left, b.area.top, limits(b));
        b.goal = [(left, top), (right, top), (left, bottom), (right, bottom)]
            .into_iter()
            .max_by(|p, q| {
                let far = |c: &(f32, f32)| toward(mouse, (c.0 + b.w / 2.0, c.1 + b.h / 2.0)).2;
                far(p).total_cmp(&far(q))
            });
        b.energy -= 0.12;
    }
}

fn follow(b: &mut Body, before: Option<&Body>, mouse: (f32, f32), time: f32) {
    b.y += b.hop; // take the previous little jump away
    let me = center(b);
    let (ux, uy, too_far) = match before {
        // The first one stops before the mouse, so that you can still click.
        None => {
            let nearest = (mouse.0.clamp(b.x, b.x + b.w), mouse.1.clamp(b.y, b.y + b.h));
            let (_, _, d) = toward(mouse, nearest);
            let (ux, uy, _) = toward(me, mouse);
            (ux, uy, d - 70.0)
        }
        Some(p) => {
            let (ux, uy, d) = toward(me, center(p));
            (ux, uy, d - (p.w + p.h + b.w + b.h) * 0.24)
        }
    };
    let speed = (too_far * 5.0).clamp(0.0, 2000.0);
    steer(b, ux * speed, uy * speed, 12.0);
    move_on(b);
    keep_inside(b);
    let walking = (b.vx.hypot(b.vy) / 500.0).min(1.0);
    b.hop = ((time * 11.0).sin().abs() * 16.0 * walking).min(b.y - b.area.top);
    b.y -= b.hop;
}

fn orbit(b: &mut Body, i: usize, mouse: (f32, f32)) {
    let a = b.area;
    let hole = (mouse.0.clamp(a.left, a.right), mouse.1.clamp(a.top, a.bottom));
    let (ux, uy, d) = toward(hole, center(b));
    let radius = 190.0 + i as f32 * 48.0;
    let speed = 760.0 - (i as f32 * 30.0).min(300.0);
    let grip = 6.0;
    // Turning throws it outward: lean in just enough to stay on the circle.
    let lean = speed * speed / radius.max(d) / grip;
    let pull = ((radius - d) * 4.0).clamp(-1700.0, 900.0) - lean;
    steer(b, -uy * speed + ux * pull, ux * speed + uy * pull, grip);
    move_on(b);
    keep_inside(b);
}

#[cfg(test)]
mod tests {
    use super::super::tests::SCREEN;
    use super::*;

    fn world(mode: Mode, count: usize) -> World {
        let mut w = World::new(2600.0);
        for i in 0..count {
            w.bodies.push(Body::new(100.0 + i as f32 * 210.0, 80.0 + i as f32 * 90.0, 420.0, 260.0, SCREEN));
        }
        w.set_mode(mode);
        w
    }

    fn run(w: &mut World, seconds: f32) {
        for _ in 0..(seconds / STEP) as usize {
            w.step();
            for b in &w.bodies {
                assert!(b.x.is_finite() && b.x >= -0.1 && b.x + b.w <= 1920.1 && b.y >= -0.1 && b.y + b.h <= 1040.1, "{:?} {b:?}", w.mode);
            }
        }
    }

    #[test]
    fn nothing_ever_leaves_the_screen() {
        for mode in MODES {
            let mut w = world(mode, 6);
            let mut n = 5u32;
            let mut random = move || {
                n = n.wrapping_mul(1664525).wrapping_add(1013904223);
                n as f32 / u32::MAX as f32
            };
            for round in 0..60 {
                // The mouse goes everywhere, even to another screen.
                w.pointer = (random() * 2600.0 - 340.0, random() * 1500.0 - 230.0);
                if round % 7 == 0 {
                    w.kick(&mut random);
                }
                run(&mut w, 0.5);
            }
        }
    }

    #[test]
    fn a_huge_window_does_not_panic() {
        for mode in MODES {
            let mut w = World::new(2600.0);
            w.bodies.push(Body::new(0.0, 0.0, 2500.0, 1400.0, SCREEN));
            w.set_mode(mode);
            w.pointer = (900.0, 500.0);
            for _ in 0..2000 {
                w.step();
            }
            assert_eq!((w.bodies[0].x, w.bodies[0].y, w.corners), (0.0, 0.0, 0), "{mode:?}");
        }
    }

    #[test]
    fn a_held_window_stays_in_your_hand() {
        for mode in MODES {
            let mut w = world(mode, 2);
            w.bodies[0].held = true;
            w.pointer = (110.0, 90.0);
            run(&mut w, 2.0);
            assert_eq!((w.bodies[0].x, w.bodies[0].y), (100.0, 80.0), "{mode:?}");
        }
    }

    #[test]
    fn a_perfect_corner_counts_once() {
        let mut w = World::new(0.0);
        w.bodies.push(Body::new(1300.0, 580.0, 420.0, 260.0, SCREEN)); // 200 px from both walls
        w.set_mode(Mode::Corner);
        run(&mut w, 1.5);
        assert_eq!(w.corners, 1);
        assert!(w.bodies[0].vx < 0.0 && w.bodies[0].vy < 0.0, "it comes back");
    }

    #[test]
    fn corners_happen_but_stay_rare() {
        let mut w = world(Mode::Corner, 6);
        run(&mut w, 1800.0);
        assert!((3..150).contains(&w.corners), "{} corners in 30 minutes", w.corners);
    }

    #[test]
    fn a_shy_window_runs_then_gives_up() {
        let mut w = world(Mode::Shy, 1);
        let mut caught = 0.0f32;
        for _ in 0..(20.0 / STEP) as usize {
            // Chase it at a human speed.
            let (ux, uy, d) = toward(w.pointer, center(&w.bodies[0]));
            let hand = (1100.0 * STEP).min(d);
            w.pointer = (w.pointer.0 + ux * hand, w.pointer.1 + uy * hand);
            w.step();
            caught = if d < 5.0 { caught + STEP } else { 0.0 };
        }
        assert!(caught > 5.0, "once tired it stays under the mouse ({caught} s)");
        let there = w.bodies[0].x;
        w.pointer = (there + 1000.0, 1000.0);
        run(&mut w, 9.0);
        w.pointer = center(&w.bodies[0]);
        run(&mut w, 0.5);
        assert!(toward(w.pointer, center(&w.bodies[0])).2 > 100.0, "rested, it is afraid again");
    }

    #[test]
    fn ducklings_line_up_and_leave_the_mouse_free() {
        let mut w = world(Mode::Ducklings, 4);
        w.pointer = (1700.0, 900.0);
        run(&mut w, 6.0);
        for p in w.bodies.windows(2) {
            let gap = toward(center(&p[0]), center(&p[1])).2;
            assert!(gap < (p[0].w + p[0].h) * 0.48 + 5.0, "each one is behind the one before ({gap})");
        }
        let b = &w.bodies[0];
        assert!(!(b.x..b.x + b.w).contains(&1700.0) || !(b.y..b.y + b.h).contains(&900.0));
        let before: Vec<_> = w.bodies.iter().map(|b| (b.x, b.y)).collect();
        run(&mut w, 2.0);
        for (b, (x, y)) in w.bodies.iter().zip(before) {
            assert!((b.x - x).abs() < 3.0 && (b.y - y).abs() < 3.0, "they wait");
        }
    }

    #[test]
    fn the_hole_keeps_them_turning_and_the_kick_frees_them() {
        let mut w = world(Mode::Hole, 3);
        w.pointer = (960.0, 520.0);
        run(&mut w, 4.0);
        for (i, b) in w.bodies.iter().enumerate() {
            let d = toward(w.pointer, center(b)).2;
            assert!((d - 190.0 - i as f32 * 48.0).abs() < 70.0, "window {i} at {d}");
            assert!(b.vx.hypot(b.vy) > 400.0);
        }
        w.kick(|| 0.5);
        run(&mut w, 0.12);
        assert!(w.bodies.iter().all(|b| toward(w.pointer, center(b)).2 > 260.0));
    }

    #[test]
    fn changing_mode_never_loses_a_window() {
        let mut w = world(Mode::Gravity, 5);
        w.pointer = (700.0, 400.0);
        for i in 0..40 {
            w.set_mode(w.mode.next(if i % 3 == 0 { -1 } else { 1 }));
            run(&mut w, 0.7);
        }
        assert_eq!(Mode::Gravity.next(-1), Mode::Hole);
        assert_eq!(Mode::Hole.next(1), Mode::Gravity);
    }
}
