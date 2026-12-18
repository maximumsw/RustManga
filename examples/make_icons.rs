//! Makes assets/icons.bin from MaterialIcons-Regular.ttf and the names of
//! its icons in material-design-icons-iconfont's _variables.scss:
//! cargo run --example make_icons -- <font> <_variables.scss> assets/icons.bin
use ab_glyph::{Font, FontRef, OutlineCurve, Point};
use rustmanga::icon::{NAMES, UNITS};

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let font_bytes = std::fs::read(&args[0]).expect("font");
    let font = FontRef::try_from_slice(&font_bytes).expect("font");
    let names = std::fs::read_to_string(&args[1]).expect("names");
    let em = font.units_per_em().unwrap();
    let ascent = font.ascent_unscaled();
    let scale = UNITS / em;
    let mut out = Vec::new();
    for name in NAMES {
        let line = names.lines().find(|l| l.trim().starts_with(&format!("\"{name}\":"))).expect(name);
        let code = line.split(':').nth(1).unwrap().trim().trim_end_matches(',');
        let c = char::from_u32(u32::from_str_radix(code, 16).unwrap()).unwrap();
        let outline = font.outline(font.glyph_id(c)).expect(name);
        out.extend((outline.curves.len() as u16).to_le_bytes());
        for curve in &outline.curves {
            let points: Vec<Point> = match *curve {
                OutlineCurve::Line(a, b) => vec![a, b],
                OutlineCurve::Quad(a, b, c) => vec![a, b, c],
                OutlineCurve::Cubic(a, b, c, d) => vec![a, b, c, d],
            };
            out.push(points.len() as u8 - 1);
            for p in points {
                out.extend(((p.x * scale).round() as i16).to_le_bytes());
                out.extend((((ascent - p.y) * scale).round() as i16).to_le_bytes());
            }
        }
    }
    println!("{} icons, {} bytes, em {em}, ascent {ascent}", NAMES.len(), out.len());
    std::fs::write(&args[2], out).unwrap();
}
