//! Colours: the role words, the CSS named colours, `#rgb` and `#rrggbb`, and the grey
//! of a numeric `fill` (spec §3.3).
//!
//! A role is written as an unquoted word, `fg`, `muted`, `grid` or `series1` to
//! `series8`, and becomes a [`Paint::Role`], which the SVG writes as a class so that a
//! page's theme reaches it. A literal is written as a string: one of the 148 named
//! colours of CSS Color Module Level 4 (`transparent` and `currentcolor` are not
//! colours here), in any ASCII case, or `#` and three or six hex digits. It becomes a
//! fixed [`Paint::Rgb`]. Nothing else is a colour, so no string can put anything but
//! a colour into the SVG.

use figure_base::{ColourRole, Paint};

/// The CSS named colours, sorted by name for a binary search.
static NAMED: [(&str, (u8, u8, u8)); 148] = [
    ("aliceblue", (0xf0, 0xf8, 0xff)),
    ("antiquewhite", (0xfa, 0xeb, 0xd7)),
    ("aqua", (0x00, 0xff, 0xff)),
    ("aquamarine", (0x7f, 0xff, 0xd4)),
    ("azure", (0xf0, 0xff, 0xff)),
    ("beige", (0xf5, 0xf5, 0xdc)),
    ("bisque", (0xff, 0xe4, 0xc4)),
    ("black", (0x00, 0x00, 0x00)),
    ("blanchedalmond", (0xff, 0xeb, 0xcd)),
    ("blue", (0x00, 0x00, 0xff)),
    ("blueviolet", (0x8a, 0x2b, 0xe2)),
    ("brown", (0xa5, 0x2a, 0x2a)),
    ("burlywood", (0xde, 0xb8, 0x87)),
    ("cadetblue", (0x5f, 0x9e, 0xa0)),
    ("chartreuse", (0x7f, 0xff, 0x00)),
    ("chocolate", (0xd2, 0x69, 0x1e)),
    ("coral", (0xff, 0x7f, 0x50)),
    ("cornflowerblue", (0x64, 0x95, 0xed)),
    ("cornsilk", (0xff, 0xf8, 0xdc)),
    ("crimson", (0xdc, 0x14, 0x3c)),
    ("cyan", (0x00, 0xff, 0xff)),
    ("darkblue", (0x00, 0x00, 0x8b)),
    ("darkcyan", (0x00, 0x8b, 0x8b)),
    ("darkgoldenrod", (0xb8, 0x86, 0x0b)),
    ("darkgray", (0xa9, 0xa9, 0xa9)),
    ("darkgreen", (0x00, 0x64, 0x00)),
    ("darkgrey", (0xa9, 0xa9, 0xa9)),
    ("darkkhaki", (0xbd, 0xb7, 0x6b)),
    ("darkmagenta", (0x8b, 0x00, 0x8b)),
    ("darkolivegreen", (0x55, 0x6b, 0x2f)),
    ("darkorange", (0xff, 0x8c, 0x00)),
    ("darkorchid", (0x99, 0x32, 0xcc)),
    ("darkred", (0x8b, 0x00, 0x00)),
    ("darksalmon", (0xe9, 0x96, 0x7a)),
    ("darkseagreen", (0x8f, 0xbc, 0x8f)),
    ("darkslateblue", (0x48, 0x3d, 0x8b)),
    ("darkslategray", (0x2f, 0x4f, 0x4f)),
    ("darkslategrey", (0x2f, 0x4f, 0x4f)),
    ("darkturquoise", (0x00, 0xce, 0xd1)),
    ("darkviolet", (0x94, 0x00, 0xd3)),
    ("deeppink", (0xff, 0x14, 0x93)),
    ("deepskyblue", (0x00, 0xbf, 0xff)),
    ("dimgray", (0x69, 0x69, 0x69)),
    ("dimgrey", (0x69, 0x69, 0x69)),
    ("dodgerblue", (0x1e, 0x90, 0xff)),
    ("firebrick", (0xb2, 0x22, 0x22)),
    ("floralwhite", (0xff, 0xfa, 0xf0)),
    ("forestgreen", (0x22, 0x8b, 0x22)),
    ("fuchsia", (0xff, 0x00, 0xff)),
    ("gainsboro", (0xdc, 0xdc, 0xdc)),
    ("ghostwhite", (0xf8, 0xf8, 0xff)),
    ("gold", (0xff, 0xd7, 0x00)),
    ("goldenrod", (0xda, 0xa5, 0x20)),
    ("gray", (0x80, 0x80, 0x80)),
    ("green", (0x00, 0x80, 0x00)),
    ("greenyellow", (0xad, 0xff, 0x2f)),
    ("grey", (0x80, 0x80, 0x80)),
    ("honeydew", (0xf0, 0xff, 0xf0)),
    ("hotpink", (0xff, 0x69, 0xb4)),
    ("indianred", (0xcd, 0x5c, 0x5c)),
    ("indigo", (0x4b, 0x00, 0x82)),
    ("ivory", (0xff, 0xff, 0xf0)),
    ("khaki", (0xf0, 0xe6, 0x8c)),
    ("lavender", (0xe6, 0xe6, 0xfa)),
    ("lavenderblush", (0xff, 0xf0, 0xf5)),
    ("lawngreen", (0x7c, 0xfc, 0x00)),
    ("lemonchiffon", (0xff, 0xfa, 0xcd)),
    ("lightblue", (0xad, 0xd8, 0xe6)),
    ("lightcoral", (0xf0, 0x80, 0x80)),
    ("lightcyan", (0xe0, 0xff, 0xff)),
    ("lightgoldenrodyellow", (0xfa, 0xfa, 0xd2)),
    ("lightgray", (0xd3, 0xd3, 0xd3)),
    ("lightgreen", (0x90, 0xee, 0x90)),
    ("lightgrey", (0xd3, 0xd3, 0xd3)),
    ("lightpink", (0xff, 0xb6, 0xc1)),
    ("lightsalmon", (0xff, 0xa0, 0x7a)),
    ("lightseagreen", (0x20, 0xb2, 0xaa)),
    ("lightskyblue", (0x87, 0xce, 0xfa)),
    ("lightslategray", (0x77, 0x88, 0x99)),
    ("lightslategrey", (0x77, 0x88, 0x99)),
    ("lightsteelblue", (0xb0, 0xc4, 0xde)),
    ("lightyellow", (0xff, 0xff, 0xe0)),
    ("lime", (0x00, 0xff, 0x00)),
    ("limegreen", (0x32, 0xcd, 0x32)),
    ("linen", (0xfa, 0xf0, 0xe6)),
    ("magenta", (0xff, 0x00, 0xff)),
    ("maroon", (0x80, 0x00, 0x00)),
    ("mediumaquamarine", (0x66, 0xcd, 0xaa)),
    ("mediumblue", (0x00, 0x00, 0xcd)),
    ("mediumorchid", (0xba, 0x55, 0xd3)),
    ("mediumpurple", (0x93, 0x70, 0xdb)),
    ("mediumseagreen", (0x3c, 0xb3, 0x71)),
    ("mediumslateblue", (0x7b, 0x68, 0xee)),
    ("mediumspringgreen", (0x00, 0xfa, 0x9a)),
    ("mediumturquoise", (0x48, 0xd1, 0xcc)),
    ("mediumvioletred", (0xc7, 0x15, 0x85)),
    ("midnightblue", (0x19, 0x19, 0x70)),
    ("mintcream", (0xf5, 0xff, 0xfa)),
    ("mistyrose", (0xff, 0xe4, 0xe1)),
    ("moccasin", (0xff, 0xe4, 0xb5)),
    ("navajowhite", (0xff, 0xde, 0xad)),
    ("navy", (0x00, 0x00, 0x80)),
    ("oldlace", (0xfd, 0xf5, 0xe6)),
    ("olive", (0x80, 0x80, 0x00)),
    ("olivedrab", (0x6b, 0x8e, 0x23)),
    ("orange", (0xff, 0xa5, 0x00)),
    ("orangered", (0xff, 0x45, 0x00)),
    ("orchid", (0xda, 0x70, 0xd6)),
    ("palegoldenrod", (0xee, 0xe8, 0xaa)),
    ("palegreen", (0x98, 0xfb, 0x98)),
    ("paleturquoise", (0xaf, 0xee, 0xee)),
    ("palevioletred", (0xdb, 0x70, 0x93)),
    ("papayawhip", (0xff, 0xef, 0xd5)),
    ("peachpuff", (0xff, 0xda, 0xb9)),
    ("peru", (0xcd, 0x85, 0x3f)),
    ("pink", (0xff, 0xc0, 0xcb)),
    ("plum", (0xdd, 0xa0, 0xdd)),
    ("powderblue", (0xb0, 0xe0, 0xe6)),
    ("purple", (0x80, 0x00, 0x80)),
    ("rebeccapurple", (0x66, 0x33, 0x99)),
    ("red", (0xff, 0x00, 0x00)),
    ("rosybrown", (0xbc, 0x8f, 0x8f)),
    ("royalblue", (0x41, 0x69, 0xe1)),
    ("saddlebrown", (0x8b, 0x45, 0x13)),
    ("salmon", (0xfa, 0x80, 0x72)),
    ("sandybrown", (0xf4, 0xa4, 0x60)),
    ("seagreen", (0x2e, 0x8b, 0x57)),
    ("seashell", (0xff, 0xf5, 0xee)),
    ("sienna", (0xa0, 0x52, 0x2d)),
    ("silver", (0xc0, 0xc0, 0xc0)),
    ("skyblue", (0x87, 0xce, 0xeb)),
    ("slateblue", (0x6a, 0x5a, 0xcd)),
    ("slategray", (0x70, 0x80, 0x90)),
    ("slategrey", (0x70, 0x80, 0x90)),
    ("snow", (0xff, 0xfa, 0xfa)),
    ("springgreen", (0x00, 0xff, 0x7f)),
    ("steelblue", (0x46, 0x82, 0xb4)),
    ("tan", (0xd2, 0xb4, 0x8c)),
    ("teal", (0x00, 0x80, 0x80)),
    ("thistle", (0xd8, 0xbf, 0xd8)),
    ("tomato", (0xff, 0x63, 0x47)),
    ("turquoise", (0x40, 0xe0, 0xd0)),
    ("violet", (0xee, 0x82, 0xee)),
    ("wheat", (0xf5, 0xde, 0xb3)),
    ("white", (0xff, 0xff, 0xff)),
    ("whitesmoke", (0xf5, 0xf5, 0xf5)),
    ("yellow", (0xff, 0xff, 0x00)),
    ("yellowgreen", (0x9a, 0xcd, 0x32)),
];

/// The role an unquoted colour word names: `fg`, `muted`, `grid` or `series1` to
/// `series8`, exactly as written.
pub(crate) fn role_word(w: &str) -> Option<Paint> {
    let role = match w {
        "fg" => ColourRole::Foreground,
        "muted" => ColourRole::Muted,
        "grid" => ColourRole::Grid,
        _ => {
            let n = w.strip_prefix("series")?;
            match n.as_bytes() {
                [d @ b'1'..=b'8'] => ColourRole::Series(d - b'1'),
                _ => return None,
            }
        }
    };
    Some(Paint::Role(role))
}

/// The colour a string names: a CSS named colour in any ASCII case, `#rgb` (each digit
/// doubled) or `#rrggbb`. Nothing is trimmed.
pub(crate) fn literal(s: &str) -> Option<Paint> {
    if let Some(hex) = s.strip_prefix('#') {
        let b = hex.as_bytes();
        let d = |i: usize| hex_digit(b[i]);
        return match b.len() {
            3 => Some(Paint::Rgb(d(0)? * 17, d(1)? * 17, d(2)? * 17)),
            6 => Some(Paint::Rgb(
                d(0)? * 16 + d(1)?,
                d(2)? * 16 + d(3)?,
                d(4)? * 16 + d(5)?,
            )),
            _ => None,
        };
    }
    let i = NAMED
        .binary_search_by(|(name, _)| name.bytes().cmp(s.bytes().map(|b| b.to_ascii_lowercase())))
        .ok()?;
    let (r, g, b) = NAMED[i].1;
    Some(Paint::Rgb(r, g, b))
}

fn hex_digit(b: u8) -> Option<u8> {
    match b {
        b'0'..=b'9' => Some(b - b'0'),
        b'a'..=b'f' => Some(b - b'a' + 10),
        b'A'..=b'F' => Some(b - b'A' + 10),
        _ => None,
    }
}

/// The grey of a numeric fill `v` in [0, 1], as pic shades: 0 is white and 1 black.
/// Each channel is `255 * (1 - v)` rounded half up. `None` outside [0, 1].
pub(crate) fn shade(v: f64) -> Option<Paint> {
    if !(0.0..=1.0).contains(&v) {
        return None;
    }
    let g = figure_base::math::floor(255.0 * (1.0 - v) + 0.5) as u8;
    Some(Paint::Rgb(g, g, g))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn table_is_sorted_lowercase_and_complete() {
        assert!(NAMED.windows(2).all(|w| w[0].0 < w[1].0));
        assert!(
            NAMED
                .iter()
                .all(|(n, _)| n.bytes().all(|b| b.is_ascii_lowercase()))
        );
        for (grey, gray) in [
            ("grey", "gray"),
            ("darkgrey", "darkgray"),
            ("darkslategrey", "darkslategray"),
            ("dimgrey", "dimgray"),
            ("lightgrey", "lightgray"),
            ("lightslategrey", "lightslategray"),
            ("slategrey", "slategray"),
        ] {
            assert_eq!(literal(grey), literal(gray));
            assert!(literal(grey).is_some());
        }
        assert_eq!(literal("rebeccapurple"), Some(Paint::Rgb(0x66, 0x33, 0x99)));
        assert_eq!(literal("transparent"), None);
        assert_eq!(literal("currentcolor"), None);
        assert_eq!(literal("aliceblue"), Some(Paint::Rgb(0xf0, 0xf8, 0xff)));
        assert_eq!(literal("YellowGreen"), Some(Paint::Rgb(0x9a, 0xcd, 0x32)));
    }

    #[test]
    fn roles_and_literals() {
        // The parser takes a role only from an unquoted word and a literal only from
        // a string, so a quoted `"fg"` is not a colour.
        assert_eq!(role_word("fg"), Some(Paint::Role(ColourRole::Foreground)));
        assert_eq!(
            role_word("series8"),
            Some(Paint::Role(ColourRole::Series(7)))
        );
        for bad in [
            "series0",
            "series9",
            "series10",
            "series",
            "Fg",
            " red",
            "red ",
            "#abcd",
            "#ab",
            "#",
            "#ggg",
            "",
            "rgb(1,2,3)",
            "red;x",
            "url(#a)",
            "\u{0130}",
        ] {
            assert_eq!(role_word(bad), None, "{bad:?}");
            assert_eq!(literal(bad), None, "{bad:?}");
        }
        assert_eq!(literal("#ABC"), Some(Paint::Rgb(0xaa, 0xbb, 0xcc)));
        assert_eq!(literal("fg"), None);
    }

    #[test]
    fn shades() {
        assert_eq!(shade(0.0), Some(Paint::Rgb(255, 255, 255)));
        assert_eq!(shade(1.0), Some(Paint::Rgb(0, 0, 0)));
        assert_eq!(shade(0.25), Some(Paint::Rgb(191, 191, 191)));
        assert_eq!(shade(0.5), Some(Paint::Rgb(128, 128, 128)));
        assert_eq!(shade(-0.01), None);
        assert_eq!(shade(1.01), None);
        assert_eq!(shade(f64::NAN), None);
    }
}
