//! Reads the font back with a parser that is not ours.

use ttf_parser::{Face, GlyphId, OutlineBuilder, Permissions, Tag};

const CHARACTERS: &str = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789\
    .,:;!?'\"‘’“”-–—_+=/\\|()[]<>*#%&@$ÁÀÂÄÃÅČÉÈÊËĚÍÌÎÏÑÓÒÔÖÕŘŠÚÙÛÜÝŽáàâäãåčéèêëěíìîïñóòôöõřšúùûüýž";

fn with_font(check: impl FnOnce(&[u8], Face)) {
    let data = std::fs::read(std::env::var("FONT").unwrap()).unwrap();
    check(&data, Face::parse(&data, 0).unwrap());
}

#[derive(Default, PartialEq)]
struct Steps(Vec<[f32; 4]>);

impl OutlineBuilder for Steps {
    fn move_to(&mut self, x: f32, y: f32) {
        self.0.push([x, y, 0., 0.]);
    }
    fn line_to(&mut self, x: f32, y: f32) {
        self.0.push([x, y, 0., 0.]);
    }
    fn quad_to(&mut self, a: f32, b: f32, x: f32, y: f32) {
        self.0.push([a, b, x, y]);
    }
    fn curve_to(&mut self, _: f32, _: f32, _: f32, _: f32, _: f32, _: f32) {
        panic!("TrueType has no cubic curves");
    }
    fn close(&mut self) {}
}

fn steps(face: &Face, glyph: u16) -> Steps {
    let mut steps = Steps::default();
    face.outline_glyph(GlyphId(glyph), &mut steps).expect("no outline");
    steps
}

#[test]
fn every_character_has_four_drawings() {
    with_font(|_, face| {
        for c in CHARACTERS.chars() {
            let first = face.glyph_index(c).unwrap_or_else(|| panic!("no {c}")).0;
            let drawings: Vec<Steps> = (first..first + 4).map(|g| steps(&face, g)).collect();
            for (i, a) in drawings.iter().enumerate() {
                assert!(a.0.len() > 8, "{c} has next to no outline");
                assert!(drawings[..i].iter().all(|b| a != b), "two drawings of {c} are the same");
            }
            let size = face.glyph_bounding_box(GlyphId(first)).unwrap();
            let advance = face.glyph_hor_advance(GlyphId(first)).unwrap() as i16;
            assert!(size.x_min >= 0 && size.x_max <= advance, "{c} is wider than its space");
        }
        assert!(face.glyph_index(' ').is_some() && face.glyph_index('Ж').is_none());
    });
}

#[test]
fn capitals_are_taller() {
    with_font(|_, face| {
        let top = |c| face.glyph_bounding_box(face.glyph_index(c).unwrap()).unwrap().y_max;
        for c in 'A'..='Z' {
            assert!(top(c) > top(c.to_ascii_lowercase()) + 60, "{c}");
        }
    });
}

#[test]
fn has_its_features() {
    with_font(|_, face| {
        let substitutions = face.tables().gsub.unwrap();
        for tag in [b"calt", b"ss01"] {
            assert!(substitutions.features.find(Tag::from_bytes(tag)).is_some());
        }
        assert_eq!(substitutions.lookups.len(), 4);
        for lookup in substitutions.lookups {
            for i in 0..lookup.subtables.len() {
                assert!(lookup.subtables.get::<ttf_parser::gsub::SubstitutionSubtable>(i).is_some());
            }
        }
    });
}

#[test]
fn kerns() {
    use ttf_parser::gpos::{PairAdjustment, PositioningSubtable};
    with_font(|_, face| {
        let lookup = face.tables().gpos.unwrap().lookups.get(0).unwrap();
        let Some(PositioningSubtable::Pair(PairAdjustment::Format2 { classes, matrix, .. })) = lookup.subtables.get(0)
        else {
            panic!("no pairs");
        };
        let kern = |a, b, drawing| {
            let glyph = |c| GlyphId(face.glyph_index(c).unwrap().0 + drawing);
            matrix.get((classes.0.get(glyph(a)), classes.1.get(glyph(b)))).unwrap().0.x_advance
        };
        assert!(kern('A', 'V', 0) < -20, "{}", kern('A', 'V', 0));
        assert!(kern('A', 'V', 0) < kern('H', 'H', 0));
        assert_eq!(kern('A', 'V', 0), kern('A', 'V', 2));
    });
}

#[test]
fn is_free() {
    with_font(|_, face| {
        assert_eq!(face.permissions(), Some(Permissions::Installable));
        let name = |id| face.names().into_iter().find(|n| n.name_id == id).unwrap().to_string().unwrap();
        assert_eq!(name(1), "Clanker");
        assert!(name(13).contains("SIL Open Font License, Version 1.1"));
        let license = std::fs::read_to_string(std::env::var("LICENSE").unwrap()).unwrap();
        assert_eq!(license.lines().next().unwrap(), name(0));
    });
}

#[test]
fn checksum_is_right() {
    with_font(|data, _| {
        assert_eq!(data.len() % 4, 0);
        let sum = data.chunks(4).fold(0u32, |s, w| s.wrapping_add(u32::from_be_bytes(w.try_into().unwrap())));
        assert_eq!(sum, 0xb1b0_afba);
    });
}
