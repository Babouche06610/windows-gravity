//! Prints the windows and the mouse frame by frame, used to draw the README animation.
use gravity::physics::*;

type Point = (f32, f32);

fn main() {
    let area = Area { left: 0.0, top: 0.0, right: 960.0, bottom: 508.0 };
    let start = [(60.0, 50.0), (250.0, 110.0), (520.0, 40.0), (610.0, 210.0), (150.0, 250.0)];
    let size = [(230.0, 140.0), (210.0, 130.0), (200.0, 150.0), (220.0, 125.0), (180.0, 115.0)];
    let mut w = World::new(1700.0);
    for (p, s) in start.iter().zip(size) {
        w.bodies.push(Body::new(p.0, p.1, s.0, s.1, area));
    }
    let print = |w: &World, title: &str| {
        let list: Vec<_> = w.bodies.iter().map(|b| format!("{:.1},{:.1},{},{}", b.x, b.y, b.w, b.h)).collect();
        println!("{title}|{:.0},{:.0}|{}|{}", w.pointer.0, w.pointer.1, w.corners, list.join(";"));
    };
    let play = |w: &mut World, title: &str, frames: usize, mouse: &dyn Fn(f32) -> Point| {
        for i in 0..frames {
            w.pointer = mouse(i as f32 / 20.0);
            for _ in 0..6 {
                w.step();
            }
            print(w, title);
        }
    };
    let mut n = 3u32;
    let mut random = move || {
        n = n.wrapping_mul(1664525).wrapping_add(1013904223);
        n as f32 / u32::MAX as f32
    };
    let rest = |_: f32| (480.0, 250.0);

    w.pointer = rest(0.0);
    for _ in 0..14 {
        print(&w, "your windows");
    }
    play(&mut w, "Gravity", 40, &rest);
    w.kick(&mut random);
    for b in &mut w.bodies {
        (b.vx, b.vy) = (b.vx * 0.6, b.vy * 0.62);
    }
    play(&mut w, "Gravity", 34, &rest);

    w.set_mode(Mode::Corner);
    play(&mut w, "Corner", 78, &rest);

    w.set_mode(Mode::Shy);
    play(&mut w, "Shy", 74, &|t| (480.0 + 330.0 * (t * 1.9).sin(), 250.0 + 180.0 * (t * 2.7).sin()));

    w.set_mode(Mode::Ducklings);
    play(&mut w, "Ducklings", 90, &|t| (480.0 + 390.0 * (0.4 + t * 1.25).cos(), 250.0 + 190.0 * (0.4 + t * 1.25).sin()));

    w.set_mode(Mode::Hole);
    play(&mut w, "Black hole", 64, &rest);
    w.kick(&mut random);
    play(&mut w, "Black hole", 16, &rest);

    let from: Vec<_> = w.bodies.iter().map(|b| (b.x, b.y)).collect();
    for i in 1..=8 {
        let e = 1.0 - (1.0 - i as f32 / 8.0).powi(3);
        for ((b, f), s) in w.bodies.iter_mut().zip(&from).zip(&start) {
            (b.x, b.y) = (f.0 + (s.0 - f.0) * e, f.1 + (s.1 - f.1) * e);
        }
        print(&w, "and everything goes back");
    }
    for _ in 0..22 {
        print(&w, "and everything goes back");
    }
}
