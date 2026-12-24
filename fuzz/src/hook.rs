//! `grap_hook`'s fake `LabelMath` hook, built from bytes by `arbitrary`, and the fixed
//! program it typesets for.

use crate::scene::Gen;
use arbitrary::{Result, Unstructured};
use grap_svg::{
    Code, Diagnostic, Item, LabelMath, Location, MathBox, Origin, Outcome, Output, Scene, Severity,
    Span,
};

/// The program: `math` strings in a side label (one with a plain line beside it), in a
/// left one with characters of two and three bytes, in tick labels (one with escapes)
/// and a tick format, in a macro's body, at a point and plotted.
pub const HOOK_PROGRAM: &str = "frame ht 1.5 wid 2
coord x 0, 1 y 0, 1
label bot math \"x sup 2\" \"time\"
label left math \"\u{3b8}\u{e9}\u{2211}\"
ticks left at 0.5 math \"a\\\"b\\\\\", 1 math \"c\"
ticks bot from 0 to 1 by 0.5 math \"%g\"
define m { math \"mm\" at 0.75, 0.25 }
m
math \"alpha\" at 0.5, 0.5
plot math \"beta\" size 14 at 0.25, 0.75
next at 0, 0
next at 1, 1
";

/// The deepest the fake's groups nest: past `Limits::DEPTH_CEILING` (256), so that
/// grap's refusal of a deep box is exercised.
pub const HOOK_DEPTH: u32 = 300;

/// The classes of the fake's groups: grap's own, and hostile ones.
const CLASSES: &[&str] = &[
    "",
    "math",
    "labels",
    "series",
    "tick-labels",
    "a<b",
    "x\"y",
    "&amp",
    "\u{1}z",
];

/// The codes of the fake's diagnostics: eqn's, grap's, limits and hostile ones.
const CODES: &[&str] = &[
    "eqn.syntax",
    "eqn.unclosed-group",
    "limit.depth",
    "limit.items",
    "grap.bad-math-box",
    "",
    "x\"<&>",
];

/// A hook that answers each string with one of a few outcomes, chosen by a hash of the
/// string and its size, so that it is deterministic, as a hook must be for `render` to
/// be: any `MathBox` (any items, nested up to [`HOOK_DEPTH`], any `f64`s, any warnings)
/// or an `Err` of any diagnostics (any origin, span, code and severity).
pub struct FakeMath {
    /// What it may answer.
    pub outcomes: Vec<Outcome<MathBox>>,
}

impl LabelMath for FakeMath {
    fn layout(&self, source: &str, size: f64) -> Outcome<MathBox> {
        // FNV-1a.
        let mut h: u64 = 0xcbf2_9ce4_8422_2325;
        for b in source.bytes().chain(size.to_bits().to_le_bytes()) {
            h = (h ^ u64::from(b)).wrapping_mul(0x0100_0000_01b3);
        }
        let n = self.outcomes.len() as u64;
        self.outcomes[(h % n) as usize].clone()
    }
}

/// An `f64`: on a `true`, a small whole number, so that a box can pass grap's checks;
/// else any.
fn number(u: &mut Unstructured) -> Result<f64> {
    Ok(if u.arbitrary()? {
        f64::from(u.int_in_range(0u8..=60)?)
    } else {
        u.arbitrary()?
    })
}

/// A `u32` for a span's end or an origin: mostly small, sometimes any.
fn small(u: &mut Unstructured, max: u32) -> Result<u32> {
    Ok(if u.ratio(7, 8)? {
        u.int_in_range(0..=max)?
    } else {
        u.arbitrary()?
    })
}

fn diagnostic(u: &mut Unstructured, severities: &[Severity]) -> Result<Diagnostic> {
    let code = Code(u.choose(CODES)?);
    let severity = *u.choose(severities)?;
    let location = if u.ratio(5, 6)? {
        Location::Source {
            origin: Origin(small(u, 2)?),
            span: Span {
                start: small(u, 12)?,
                end: small(u, 12)?,
            },
        }
    } else {
        Location::Data {
            name: u.arbitrary()?,
            row: u.arbitrary()?,
            field: u.arbitrary()?,
        }
    };
    // Any text, control characters too: grap must clean a hook's message, which
    // `check_render` then finds free of them.
    let message: String = u.arbitrary()?;
    Ok(Diagnostic {
        code,
        severity,
        location,
        message,
    })
}

fn diagnostics(u: &mut Unstructured, severities: &[Severity]) -> Result<Vec<Diagnostic>> {
    let n = u.int_in_range(0..=4)?;
    (0..n).map(|_| diagnostic(u, severities)).collect()
}

fn math_box(u: &mut Unstructured) -> Result<MathBox> {
    // On half the boxes, a chain of groups around the rest, so that a box nested past
    // the ceiling is often tried; the whole nests at most HOOK_DEPTH deep.
    let chain = if u.arbitrary()? {
        u.int_in_range(0..=HOOK_DEPTH)?
    } else {
        0
    };
    let g = Gen {
        classes: CLASSES,
        max_depth: HOOK_DEPTH - chain,
    };
    let mut items = g.items(u, 0)?;
    for _ in 0..chain {
        items = vec![Item::Group {
            class: u.choose(CLASSES)?,
            items,
        }];
    }
    Ok(MathBox {
        scene: Scene {
            width: u.arbitrary()?,
            height: u.arbitrary()?,
            baseline: u.arbitrary()?,
            items,
        },
        width: number(u)?,
        ascent: number(u)?,
        descent: number(u)?,
    })
}

impl FakeMath {
    /// One to six outcomes from `u`.
    pub fn arbitrary(u: &mut Unstructured) -> Result<FakeMath> {
        let n = u.int_in_range(1..=6)?;
        let mut outcomes = Vec::with_capacity(n);
        for _ in 0..n {
            outcomes.push(if u.arbitrary()? {
                Ok(Output {
                    value: math_box(u)?,
                    warnings: diagnostics(u, &[Severity::Warning, Severity::Note])?,
                })
            } else {
                Err(diagnostics(
                    u,
                    &[Severity::Error, Severity::Warning, Severity::Note],
                )?)
            });
        }
        Ok(FakeMath { outcomes })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::invariants::{check_located, check_render, check_render_no_data};
    use grap_svg::{NoData, Options, render};

    fn plain_box(items: Vec<Item>) -> Outcome<MathBox> {
        Ok(Output {
            value: MathBox {
                scene: Scene {
                    width: 0.0,
                    height: 0.0,
                    baseline: 0.0,
                    items,
                },
                width: 10.0,
                ascent: 6.0,
                descent: 2.0,
            },
            warnings: vec![],
        })
    }

    fn opts(hook: &FakeMath) -> Options<'_> {
        Options {
            label_math: Some(hook),
            ..Options::default()
        }
    }

    #[test]
    fn the_program_renders_with_a_good_hook() {
        let dot = Item::Circle {
            c: grap_svg::Point { x: 1.0, y: -1.0 },
            r: 1.0,
            stroke: None,
            fill: Some(grap_svg::Paint::Role(grap_svg::ColourRole::Foreground)),
        };
        let hook = FakeMath {
            outcomes: vec![plain_box(vec![dot])],
        };
        let out = render(HOOK_PROGRAM, &NoData, &opts(&hook)).unwrap();
        let mut groups = 0;
        let mut stack: Vec<&Item> = out.value.scene.items.iter().collect();
        while let Some(i) = stack.pop() {
            if let Item::Group { class, items } = i {
                groups += usize::from(*class == "math");
                stack.extend(items);
            }
        }
        // x sup 2, θé∑, a"b\, c, 0, 0.5, 1, mm, alpha, beta.
        assert_eq!(groups, 10, "{:?}", out.value.scene);
        assert!(check_render(HOOK_PROGRAM, "", &opts(&hook)).is_ok());
    }

    #[test]
    fn a_deep_box_and_stray_spans_are_located_in_the_program() {
        let stray = |origin, start, end| Diagnostic {
            code: Code("eqn.syntax"),
            severity: Severity::Error,
            location: Location::Source {
                origin: Origin(origin),
                span: Span { start, end },
            },
            message: "no".to_string(),
        };
        for outcome in [
            plain_box(deep_chain()),
            Err(vec![stray(0, 1, 2), stray(3, 0, 1)]),
            Err(vec![stray(0, 9, 4000)]),
            Err(vec![Diagnostic {
                message: "a\u{1b}[31mb\u{7}".to_string(),
                ..stray(0, 0, 1)
            }]),
            Err(vec![]),
        ] {
            let hook = FakeMath {
                outcomes: vec![outcome],
            };
            let errs = render(HOOK_PROGRAM, &NoData, &opts(&hook)).unwrap_err();
            for d in &errs {
                check_located(d, HOOK_PROGRAM).unwrap();
            }
            assert!(check_render(HOOK_PROGRAM, "", &opts(&hook)).is_ok());
            assert!(check_render_no_data(HOOK_PROGRAM, &opts(&hook)).is_ok());
        }
        let hook = FakeMath {
            outcomes: vec![plain_box(deep_chain())],
        };
        let errs = render(HOOK_PROGRAM, &NoData, &opts(&hook)).unwrap_err();
        assert!(errs.iter().any(|d| d.code.0 == "limit.depth"), "{errs:?}");
    }

    fn deep_chain() -> Vec<Item> {
        let mut items = vec![];
        for _ in 0..HOOK_DEPTH {
            items = vec![Item::Group {
                class: "math",
                items,
            }];
        }
        items
    }
}
