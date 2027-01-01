// SPDX-License-Identifier: GPL-2.0-or-later
//! The 64 pictures two people compare when they connect (docs/protocol.md 4.5): the order and
//! the names of Matrix's SAS table, drawn from outlines, because a reader has no emoji font.
//! A soft hyphen in a German name says where it may be broken on a narrow screen.

use crate::pictures_data::{BOX, OUTLINES};

pub const COUNT: usize = 64;

/// The name in the device's language.
pub fn name(i: u8) -> &'static str {
    match i {
        0 => tr!("Dog"),
        1 => tr!("Cat"),
        2 => tr!("Lion"),
        3 => tr!("Horse"),
        4 => tr!("Unicorn"),
        5 => tr!("Pig"),
        6 => tr!("Elephant"),
        7 => tr!("Rabbit"),
        8 => tr!("Panda"),
        9 => tr!("Rooster"),
        10 => tr!("Penguin"),
        11 => tr!("Turtle"),
        12 => tr!("Fish"),
        13 => tr!("Octopus"),
        14 => tr!("Butterfly"),
        15 => tr!("Flower"),
        16 => tr!("Tree"),
        17 => tr!("Cactus"),
        18 => tr!("Mushroom"),
        19 => tr!("Globe"),
        20 => tr!("Moon"),
        21 => tr!("Cloud"),
        22 => tr!("Fire"),
        23 => tr!("Banana"),
        24 => tr!("Apple"),
        25 => tr!("Strawberry"),
        26 => tr!("Corn"),
        27 => tr!("Pizza"),
        28 => tr!("Cake"),
        29 => tr!("Heart"),
        30 => tr!("Smiley"),
        31 => tr!("Robot"),
        32 => tr!("Hat"),
        33 => tr!("Glasses"),
        34 => tr!("Spanner"),
        35 => tr!("Santa"),
        36 => tr!("Thumbs up"),
        37 => tr!("Umbrella"),
        38 => tr!("Hourglass"),
        39 => tr!("Clock"),
        40 => tr!("Gift"),
        41 => tr!("Light bulb"),
        42 => tr!("Book"),
        43 => tr!("Pencil"),
        44 => tr!("Paperclip"),
        45 => tr!("Scissors"),
        46 => tr!("Lock"),
        47 => tr!("Key"),
        48 => tr!("Hammer"),
        49 => tr!("Telephone"),
        50 => tr!("Flag"),
        51 => tr!("Train"),
        52 => tr!("Bicycle"),
        53 => tr!("Aeroplane"),
        54 => tr!("Rocket"),
        55 => tr!("Trophy"),
        56 => tr!("Ball"),
        57 => tr!("Guitar"),
        58 => tr!("Trumpet"),
        59 => tr!("Bell"),
        60 => tr!("Anchor"),
        61 => tr!("Headphones"),
        62 => tr!("Folder"),
        63 => tr!("Pin"),
        _ => "",
    }
}

/// Fills picture `i` into the square at `x`, `y` with side `side`, in the source colour.
pub fn draw(cr: &cairo::Context, i: u8, x: f64, y: f64, side: f64) {
    let Some(d) = OUTLINES.get(i as usize) else { return };
    let k = side / BOX;
    let at = |a: i16, b: i16| (x + a as f64 * k, y + b as f64 * k);
    let mut last = (x, y);
    let mut it = d.iter().copied();
    cr.new_path();
    while let Some(op) = it.next() {
        let mut point = || at(it.next().unwrap_or(0), it.next().unwrap_or(0));
        match op {
            0 => {
                last = point();
                cr.move_to(last.0, last.1);
            }
            1 => {
                last = point();
                cr.line_to(last.0, last.1);
            }
            2 => {
                let (c, e) = (point(), point());
                // cairo has cubic curves only
                cr.curve_to(
                    last.0 + 2.0 / 3.0 * (c.0 - last.0),
                    last.1 + 2.0 / 3.0 * (c.1 - last.1),
                    e.0 + 2.0 / 3.0 * (c.0 - e.0),
                    e.1 + 2.0 / 3.0 * (c.1 - e.1),
                    e.0,
                    e.1,
                );
                last = e;
            }
            _ => cr.close_path(),
        }
    }
    cr.set_fill_rule(cairo::FillRule::Winding);
    let _ = cr.fill();
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_picture_has_an_outline_and_a_name_of_its_own() {
        let mut names = std::collections::HashSet::new();
        for i in 0..COUNT as u8 {
            let d = OUTLINES[i as usize];
            assert!(d.len() > 10 && d[0] == 0 && d.last() == Some(&3), "outline {i}");
            assert!(!name(i).is_empty() && names.insert(name(i)), "name {i}");
        }
        assert!((1..COUNT).all(|i| (0..i).all(|j| OUTLINES[i] != OUTLINES[j])));
    }
}
