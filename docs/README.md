# About these documents

`specs/` holds the rules the crate follows. `notes/` holds records of the work: what was measured, what was decided and why. The notes are kept as they were written, and are not all kept up to date.

They were written while grap-svg, eqn-svg, the SICM corpus and the project's plans shared one repository. Paths in them are relative to that repository's root. Where a path is not in this repository, it is now here:

| Path in a note | Where it is now |
| --- | --- |
| `figure-base/`, `eqn-svg/`, `tools/fonts/`, `tools/figure/`, `tools/fontcmp/`, `corpus/figure/`, `corpus/eqn/`, `docs/specs/figure-base.md`, `docs/notes/hardening.md` | The `eqn-svg` repository |
| `corpus/sicm/`, `tools/sicm/` | The `sicm-eqn-corpus` repository |
| `docs/superpowers/` (designs and plans), `docs/notes/*-rulings.md`, `spikes/` | The `eqn-grap-dev` repository |

Stage names such as B2 to B5, and task numbers, are those of the plans in `eqn-grap-dev`. D67 is a decision of the BCCB document format: what a tool writes to a terminal has its control characters shown as pictures.
