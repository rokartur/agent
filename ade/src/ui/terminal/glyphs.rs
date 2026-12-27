//! Boxes, blocks and Powerline's arrows, drawn to the edges of their cells so that they join those beside them. A font
//! leaves gaps between the rows; xterm.js drew these itself too.

use gpui_kit::{Background, Bounds, Hsla, PathBuilder, Pixels, Window, fill, point, px, size};

/// The arms of U+2500 to U+257F to the left, up, right and down: 0 none, 1 light, 2 heavy, 3 double. The dashed,
/// rounded and diagonal ones are not in it.
const ARMS: &[(u32, &str)] = &[
    (0x2500, "1010 2020 0101 0202"),
    (0x250c, "0011 0021 0012 0022 1001 2001 1002 2002 0110 0120 0210 0220 1100 2100 1200 2200"),
    (0x251c, "0111 0121 0211 0112 0212 0221 0122 0222 1101 2101 1201 1102 1202 2201 2102 2202"),
    (0x252c, "1011 2011 1021 2021 1012 2012 1022 2022 1110 2110 1120 2120 1210 2210 1220 2220"),
    (0x253c, "1111 2111 1121 2121 1211 1112 1212 2211 1221 2112 1122 2221 2122 2212 1222 2222"),
    (0x2550, "3030 0303 0031 0013 0033 3001 1003 3003 0130 0310 0330 3100 1300 3300 0131 0313 0333 3101 1303 3303 3031 1013 3033 3130 1310 3330 3131 1313 3333"),
    (0x2574, "1000 0100 0010 0001 2000 0200 0020 0002 1020 0102 2010 0201"),
];

fn arms(c: char) -> Option<[u8; 4]> {
    let code = c as u32;
    let (first, list) = ARMS.iter().rev().find(|(first, _)| *first <= code)?;
    let arms = list.as_bytes().get((code - first) as usize * 5..)?.get(..4)?;
    Some([0, 1, 2, 3].map(|at| arms[at] - b'0'))
}

/// The dashes of a line: how many, whether it is heavy and whether it stands.
fn dashes(c: char) -> Option<(u32, bool, bool)> {
    let code = c as u32;
    let count = match code {
        0x2504..=0x2507 => 3,
        0x2508..=0x250b => 4,
        0x254c..=0x254f => 2,
        _ => return None,
    };
    Some((count, code & 1 == 1, code & 2 == 2))
}

/// The eighths of a cell that a block fills: left, top, width, height.
fn blocks(c: char) -> Option<Vec<[u8; 4]>> {
    let code = c as u32;
    let quadrants = |list: &[[u8; 2]]| Some(list.iter().map(|[x, y]| [x * 4, y * 4, 4, 4]).collect());
    match code {
        0x2580 => Some(vec![[0, 0, 8, 4]]),
        0x2581..=0x2588 => Some(vec![[0, (0x2588 - code) as u8, 8, (code - 0x2580) as u8]]),
        0x2589..=0x258f => Some(vec![[0, 0, (0x2590 - code) as u8, 8]]),
        0x2590 => Some(vec![[4, 0, 4, 8]]),
        0x2594 => Some(vec![[0, 0, 8, 1]]),
        0x2595 => Some(vec![[7, 0, 1, 8]]),
        0x2596 => quadrants(&[[0, 1]]),
        0x2597 => quadrants(&[[1, 1]]),
        0x2598 => quadrants(&[[0, 0]]),
        0x2599 => quadrants(&[[0, 0], [0, 1], [1, 1]]),
        0x259a => quadrants(&[[0, 0], [1, 1]]),
        0x259b => quadrants(&[[0, 0], [1, 0], [0, 1]]),
        0x259c => quadrants(&[[0, 0], [1, 0], [1, 1]]),
        0x259d => quadrants(&[[1, 0]]),
        0x259e => quadrants(&[[1, 0], [0, 1]]),
        0x259f => quadrants(&[[1, 0], [0, 1], [1, 1]]),
        _ => None,
    }
}

/// The shade of ░▒▓.
fn shade(c: char) -> Option<f32> {
    matches!(c, '░'..='▓').then(|| (c as u32 - 0x2590) as f32 * 0.25)
}

pub fn is_drawn(c: char) -> bool {
    matches!(c, '\u{2500}'..='\u{259f}' | '\u{e0b0}'..='\u{e0b3}')
}

/// Draws `c` into its cell.
pub fn paint(c: char, cell: Bounds<Pixels>, color: Hsla, font_size: Pixels, window: &mut Window) {
    let scale = window.scale_factor();
    let snap = |length: f32| px((length * scale).round() / scale);
    let (width, height) = (f32::from(cell.size.width), f32::from(cell.size.height));
    let mut rect = |left: f32, top: f32, right: f32, bottom: f32| {
        let (left, top, right, bottom) = (snap(left), snap(top), snap(right), snap(bottom));
        window.paint_quad(fill(Bounds::new(cell.origin + point(left, top), size(right - left, bottom - top)), color));
    };
    if let Some(blocks) = blocks(c) {
        for [x, y, w, h] in blocks.into_iter().map(|block| block.map(|part| f32::from(part) / 8.)) {
            rect(x * width, y * height, (x + w) * width, (y + h) * height);
        }
        return;
    }
    if let Some(shade) = shade(c) {
        return window.paint_quad(fill(cell, Hsla { a: color.a * shade, ..color }));
    }
    // A light line is as thick as a pixel of the page, a heavy one three.
    let light = (1f32 * scale).round().max(1.) / scale;
    let heavy = light * 3.;
    let (middle_x, middle_y) = (((width - light) / 2. * scale).round() / scale + light / 2., ((height - light) / 2. * scale).round() / scale + light / 2.);
    if let Some((count, bold, stands)) = dashes(c) {
        let half = if bold { heavy } else { light } / 2.;
        let step = if stands { height } else { width } / count as f32;
        for at in 0..count {
            let (from, to) = ((at as f32 + 0.15) * step, (at as f32 + 0.85) * step);
            if stands { rect(middle_x - half, from, middle_x + half, to) } else { rect(from, middle_y - half, to, middle_y + half) }
        }
        return;
    }
    if let Some(arms) = arms(c) {
        let gap = light * 1.5;
        for (at, arm) in arms.into_iter().enumerate().filter(|(_, arm)| *arm != 0) {
            let lies = at % 2 == 0;
            let (length, middle, across) = if lies { (width, middle_x, middle_y) } else { (height, middle_y, middle_x) };
            // The arms across, the one before the middle (up, or left) first.
            let sides = if lies { [arms[1], arms[3]] } else { [arms[0], arms[2]] };
            let forward = at >= 2;
            // From how far off the middle an arm starts, toward its own end.
            let mut line = |offset: f32, thickness: f32, from: f32| {
                let half = thickness / 2.;
                let (start, end) = if forward { (middle + from, length) } else { (0., middle - from) };
                if lies { rect(start, across + offset - half, end, across + offset + half) } else { rect(across + offset - half, start, across + offset + half, end) }
            };
            if arm == 3 {
                for (side, offset) in [(0, -gap), (1, gap)] {
                    let from = match (sides[side], sides[1 - side]) {
                        (3, _) => gap - light / 2.,
                        (0, 3) => -gap - light / 2.,
                        _ => -light / 2.,
                    };
                    line(offset, light, from);
                }
            } else {
                let thickness = if arm == 2 { heavy } else { light };
                let from = match sides {
                    [3, 3] if arms[(at + 2) % 4] == 0 => gap - light / 2.,
                    [3, _] | [_, 3] if arms[(at + 2) % 4] == 0 => -gap - light / 2.,
                    // Far enough to fill the corner that two arms make.
                    [2, _] | [_, 2] => -heavy / 2.,
                    _ => -light / 2.,
                };
                line(0., thickness, from);
            }
        }
        return;
    }
    let at = |x: f32, y: f32| cell.origin + point(px(x), px(y));
    let mut stroke = PathBuilder::stroke(px(light));
    match c {
        '╭' | '╮' | '╯' | '╰' => {
            let (right, below) = (matches!(c, '╭' | '╰'), matches!(c, '╭' | '╮'));
            let (end_x, end_y) = (if right { width } else { 0. }, if below { height } else { 0. });
            let radius = middle_x.min(width - middle_x);
            let turn = middle_y + if below { radius } else { -radius };
            stroke.move_to(at(middle_x, end_y));
            stroke.line_to(at(middle_x, turn));
            stroke.curve_to(at(end_x, middle_y), at(middle_x, middle_y));
        }
        '╱' | '╲' | '╳' => {
            if c != '╲' {
                stroke.move_to(at(width, 0.));
                stroke.line_to(at(0., height));
            }
            if c != '╱' {
                stroke.move_to(at(0., 0.));
                stroke.line_to(at(width, height));
            }
        }
        '\u{e0b0}' | '\u{e0b2}' => {
            let (back, tip) = if c == '\u{e0b0}' { (0., width) } else { (width, 0.) };
            stroke = PathBuilder::fill();
            stroke.move_to(at(back, 0.));
            stroke.line_to(at(tip, height / 2.));
            stroke.line_to(at(back, height));
            stroke.close();
        }
        '\u{e0b1}' | '\u{e0b3}' => {
            let (back, tip) = if c == '\u{e0b1}' { (0., width) } else { (width, 0.) };
            stroke = PathBuilder::stroke(px((f32::from(font_size) / 12.).max(light)));
            stroke.move_to(at(back, 0.));
            stroke.line_to(at(tip, height / 2.));
            stroke.line_to(at(back, height));
        }
        _ => return,
    }
    if let Ok(path) = stroke.build() {
        window.paint_path(path, Background::from(color));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_box_and_block_has_a_drawing() {
        assert_eq!((arms('─'), arms('┘'), arms('╋'), arms('╬'), arms('╿')), (Some([1, 0, 1, 0]), Some([1, 1, 0, 0]), Some([2, 2, 2, 2]), Some([3, 3, 3, 3]), Some([0, 2, 0, 1])));
        assert_eq!((dashes('┄'), dashes('┋'), dashes('╎')), (Some((3, false, false)), Some((4, true, true)), Some((2, false, true))));
        assert_eq!((blocks('▄'), blocks('▏'), blocks('█')), (Some(vec![[0, 4, 8, 4]]), Some(vec![[0, 0, 1, 8]]), Some(vec![[0, 0, 8, 8]])));
        for c in '\u{2500}'..='\u{259f}' {
            let known = arms(c).is_some() || dashes(c).is_some() || blocks(c).is_some() || shade(c).is_some() || matches!(c, '╭'..='╳');
            assert!(known, "{c}");
        }
    }
}
