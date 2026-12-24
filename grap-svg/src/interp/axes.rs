//! Ticks and grids: the `ticks` and `grid` statements and the tick values they list.

use super::{Interp, Res};
use crate::ast::{Expr, LineDesc, Shift, Side, TickSpec};
use crate::model::{AutoGrid, GridLine, LineStyle, TICK_LEN, TextSpec, TickMark};
use alloc::vec::Vec;

impl Interp<'_> {
    pub(super) fn ticks(
        &mut self,
        side: Option<Side>,
        dir: Option<&(bool, Option<Expr>)>,
        shift: Option<&Shift>,
        spec: Option<&TickSpec>,
        off: bool,
    ) -> Res<()> {
        let len = match dir {
            None => None,
            Some((out, e)) => {
                let len = e.as_ref().map_or(Ok(TICK_LEN), |e| self.num(e))?;
                Some(if *out { len } else { -len })
            }
        };
        let shift = shift.map(|s| self.shift(Some(s))).transpose()?;
        // With no side, `in`, `out`, `shift` and `off` apply to every side, a list goes
        // on the bottom, and `on` on the bottom and left. With no list and no `off`, the
        // ticks of the side are automatic: of every side for `in` or `out` with no side,
        // and otherwise as for `on`.
        let one = side.map(|s| [s]);
        let every: &[Side] = match &one {
            Some(s) => s,
            None => &crate::model::SIDES,
        };
        let sides: &[Side] = match (&one, spec) {
            (Some(s), _) => s,
            (None, Some(TickSpec::At { .. } | TickSpec::Range { .. })) => &[Side::Bottom],
            (None, None) if off => &[],
            (None, None) if dir.is_some() => &crate::model::SIDES,
            (None, Some(TickSpec::Auto { .. }) | None) => &[Side::Left, Side::Bottom],
        };
        // A list's values are the same for every side, so they are computed once.
        let marks = match spec {
            Some(TickSpec::At { .. } | TickSpec::Range { .. }) => {
                Some(self.tick_values(spec, true)?)
            }
            _ => None,
        };
        let auto = match spec {
            Some(TickSpec::Auto { coord }) => Some(self.coord_index(coord.as_deref())?),
            _ => None,
        };
        for &s in every {
            let t = &mut self.model.ticks[s as usize];
            if let Some(len) = len {
                t.len = len;
            }
            if let Some(shift) = shift {
                t.shift = shift;
            }
            if off {
                t.auto = None;
                t.explicit.clear();
            }
        }
        for &s in sides {
            let t = &mut self.model.ticks[s as usize];
            if auto.is_some() {
                t.auto = auto;
            } else if spec.is_none() && !off && t.auto.is_none() {
                t.auto = Some(0);
            }
            if let Some(marks) = &marks {
                t.auto = None;
                let (len, shift) = (t.len, t.shift);
                t.explicit
                    .extend(marks.iter().map(|(coord, value, label)| TickMark {
                        coord: *coord,
                        value: *value,
                        label: label.clone(),
                        len,
                        shift,
                    }));
            }
        }
        Ok(())
    }

    /// The values and labels of an `at` list or a `from` range. Each counts one item.
    /// With `labelled` false, there are no labels.
    fn tick_values(
        &mut self,
        spec: Option<&TickSpec>,
        labelled: bool,
    ) -> Res<Vec<(usize, f64, Option<TextSpec>)>> {
        let mut out = Vec::new();
        match spec {
            Some(TickSpec::At { coord, list }) => {
                let coord = self.coord_index(coord.as_deref())?;
                for (e, label) in list {
                    let v = self.num(e)?;
                    self.item()?;
                    let label = match (labelled, label) {
                        (false, _) => None,
                        (true, label) => self.tick_label(label.as_ref(), v)?,
                    };
                    out.push((coord, v, label));
                }
            }
            Some(TickSpec::Range {
                coord,
                from,
                to,
                by,
                format,
            }) => {
                let coord = self.coord_index(coord.as_deref())?;
                for v in self.stepper(from, to, by.as_ref())? {
                    self.item()?;
                    let label = if labelled {
                        self.tick_label(format.as_ref(), v)?
                    } else {
                        None
                    };
                    out.push((coord, v, label));
                }
            }
            _ => {}
        }
        Ok(out)
    }

    pub(super) fn grid(
        &mut self,
        side: Side,
        ticks_off: bool,
        desc: Option<&LineDesc>,
        shift: Option<&Shift>,
        spec: Option<&TickSpec>,
    ) -> Res<()> {
        let style = self.style_or(desc, LineStyle::DOTTED)?;
        let shift = self.shift(shift)?;
        let grid_auto = match spec {
            None => Some(0),
            Some(TickSpec::Auto { coord }) => Some(self.coord_index(coord.as_deref())?),
            _ => None,
        };
        if let Some(c) = grid_auto {
            self.model.grids[side as usize].auto = Some(AutoGrid {
                coord: c,
                style,
                labels: !ticks_off,
                shift,
            });
            return Ok(());
        }
        let values = self.tick_values(spec, !ticks_off)?;
        let g = &mut self.model.grids[side as usize];
        g.auto = None;
        g.lines
            .extend(values.into_iter().map(|(coord, value, label)| GridLine {
                coord,
                value,
                style,
                label,
                shift,
            }));
        Ok(())
    }
}
