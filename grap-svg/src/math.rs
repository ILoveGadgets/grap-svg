//! The eqn-backed [`LabelMath`]: `math "…"` strings typeset by eqn-svg (the `math`
//! feature).

use crate::{LabelMath, MathBox};
use alloc::string::String;
use alloc::vec::Vec;
use eqn_svg::{
    BuiltinMetrics, Defs, Diagnostic, LayoutOptions, Limits, Metrics, Origin, Outcome, Output,
    Style, parse,
};
use figure_base::{Item, PathOp, Point, Scene};

/// The eqn definitions, the limits to typeset under and the metrics text is measured
/// with.
pub struct EqnLabels<'m> {
    defs: Defs,
    limits: Limits,
    metrics: &'m dyn Metrics,
}

impl<'m> EqnLabels<'m> {
    /// Labels over compiled definitions, typeset under `limits` and measured with
    /// `metrics`.
    pub fn new(defs: Defs, limits: Limits, metrics: &'m dyn Metrics) -> EqnLabels<'m> {
        EqnLabels {
            defs,
            limits,
            metrics,
        }
    }
}

impl EqnLabels<'static> {
    /// Compiles the files (name, text), origin 1 first, as `eqnsvg --defs` does. The
    /// warnings are returned with the labels; the errors are all of them.
    pub fn compile(
        files: &[(String, String)],
        limits: &Limits,
    ) -> Result<(EqnLabels<'static>, Vec<Diagnostic>), Vec<Diagnostic>> {
        let document: Vec<(Origin, &str)> = files
            .iter()
            .enumerate()
            .map(|(i, (_, t))| (Origin(i as u32 + 1), t.as_str()))
            .collect();
        let o = Defs::compile(&[], &document, limits)?;
        Ok((
            EqnLabels::new(o.value, limits.clone(), &BuiltinMetrics),
            o.warnings,
        ))
    }
}

/// Moves `item`, and every member of a group, by `(dx, dy)`.
fn translate(item: &mut Item, dx: f64, dy: f64) {
    let mv = |p: &mut Point| {
        p.x += dx;
        p.y += dy;
    };
    match item {
        Item::Line { a, b, .. } => {
            mv(a);
            mv(b);
        }
        Item::Path { ops, .. } => {
            for op in ops {
                match op {
                    PathOp::Move(p) | PathOp::Line(p) => mv(p),
                    PathOp::Quad(a, b) => {
                        mv(a);
                        mv(b);
                    }
                    PathOp::Cubic(a, b, c) => {
                        mv(a);
                        mv(b);
                        mv(c);
                    }
                    PathOp::Close => {}
                }
            }
        }
        Item::Circle { c, .. } => mv(c),
        Item::Text { at, .. } => mv(at),
        Item::Group { items, .. } => {
            for i in items {
                translate(i, dx, dy);
            }
        }
    }
}

impl LabelMath for EqnLabels<'_> {
    fn layout(&self, source: &str, size: f64) -> Outcome<MathBox> {
        let expr = parse(&self.defs, source, Style::Inline, &self.limits)?;
        let opts = LayoutOptions {
            style: Style::Inline,
            font_size: size * 96.0 / 72.0,
            metrics: self.metrics,
            limits: self.limits.clone(),
        };
        let laid = expr.value.layout(&opts)?;
        let mut warnings = expr.warnings;
        warnings.extend(laid.warnings);
        let f = laid.value;
        // eqn's scene has its baseline at y = ascent; the box's origin is the baseline.
        let mut scene: Scene = f.scene;
        for item in &mut scene.items {
            translate(item, 0.0, -f.ascent);
        }
        Ok(Output {
            value: MathBox {
                scene,
                width: f.width,
                ascent: f.ascent,
                descent: f.descent,
            },
            warnings,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use eqn_svg::{FontMetrics, FontRole};

    /// Every advance twice the built-in one.
    struct Wide;

    impl Metrics for Wide {
        fn advance(&self, role: FontRole, text: &str) -> f64 {
            2.0 * BuiltinMetrics.advance(role, text)
        }
        fn font(&self, role: FontRole) -> FontMetrics {
            BuiltinMetrics.font(role)
        }
    }

    #[test]
    fn new_lays_out_with_the_metrics_it_is_given() {
        let wide = EqnLabels::new(Defs::empty(), Limits::default(), &Wide);
        let w = wide.layout("x", 10.0).ok().unwrap().value.width;
        let plain = labels().layout("x", 10.0).ok().unwrap().value.width;
        assert!(plain > 0.0);
        assert!((w / plain - 2.0).abs() < 1e-9, "{w} {plain}");
    }

    fn paths(items: &[Item]) -> usize {
        items
            .iter()
            .map(|i| match i {
                Item::Path { .. } => 1,
                Item::Group { items, .. } => paths(items),
                _ => 0,
            })
            .sum()
    }

    #[test]
    fn cases_and_a_one_sided_bracket_lay_out_in_a_label() {
        let b = labels()
            .layout("left { cases((a, b), (c, d))", 12.0)
            .ok()
            .unwrap()
            .value;
        assert!(b.width > 0.0, "{b:?}");
        assert_eq!(paths(&b.scene.items), 1, "{:?}", b.scene.items);
    }

    fn roles(items: &[Item], out: &mut Vec<(FontRole, String)>) {
        for i in items {
            match i {
                Item::Text { text, role, .. } => out.push((*role, text.clone())),
                Item::Group { items, .. } => roles(items, out),
                _ => {}
            }
        }
    }

    #[test]
    fn a_factorial_and_a_frac_lay_out_in_a_label() {
        let b = labels()
            .layout("n! approx sin frac(x/3)", 12.0)
            .ok()
            .unwrap()
            .value;
        assert!(b.width > 0.0, "{b:?}");
        let mut found = Vec::new();
        roles(&b.scene.items, &mut found);
        assert!(
            found.contains(&(FontRole::MathUpright, "!".to_string())),
            "{found:?}"
        );
    }

    fn labels() -> EqnLabels<'static> {
        EqnLabels::compile(&[], &Limits::default()).ok().unwrap().0
    }

    fn texts(items: &[Item], out: &mut Vec<Point>) {
        for i in items {
            match i {
                Item::Text { at, .. } => out.push(*at),
                Item::Group { items, .. } => texts(items, out),
                _ => {}
            }
        }
    }

    /// The box's origin is the left end of its baseline: the letter `x` is drawn on y = 0,
    /// and the box covers y from -ascent to descent.
    #[test]
    fn box_origin_is_the_baseline() {
        let b = labels().layout("x", 12.0).ok().unwrap().value;
        let mut at = Vec::new();
        texts(&b.scene.items, &mut at);
        assert_eq!(at.len(), 1, "{:?}", b.scene.items);
        assert!(at[0].y.abs() < 1e-9, "baseline at {}", at[0].y);
        assert!(b.ascent > 0.0 && b.width > 0.0, "{b:?}");
        // 12 points are 16 units: the box scales with the size.
        let big = labels().layout("x", 24.0).ok().unwrap().value;
        assert!(
            (big.width / b.width - 2.0).abs() < 1e-6,
            "{} {}",
            big.width,
            b.width
        );
    }
}
