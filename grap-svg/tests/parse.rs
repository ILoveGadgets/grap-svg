//! The parser: statements, expressions, the coordinate-name rule and strings.

use grap_svg::ast::{
    BarForm, Expr, ExprKind, Fill, LineDesc, Point, PrintArg, Shift, Stmt, StmtKind, StrExpr,
    StrKind, StrMod, TickSpec,
};
use grap_svg::expand::expand;
use grap_svg::lex::{TokKind, TokLoc, Token};
use grap_svg::parse::{parse, parse_with};
use grap_svg::{Limits, Location, Span};

/// The statements of `source`, expanded and parsed under the default limits.
fn stmts(source: &str) -> Vec<Stmt> {
    let limits = Limits::default();
    let tokens = expand(source, &limits).unwrap_or_else(|d| panic!("{source:?}: {d:?}"));
    parse(tokens, &limits)
        .unwrap_or_else(|d| panic!("{source:?}: {d:?}"))
        .stmts
}

/// The last statement of `source`, printed compactly.
fn last(source: &str) -> String {
    let all = stmts(source);
    show(all.last().expect("a statement"))
}

fn e(x: &Expr) -> String {
    match &x.kind {
        ExprKind::Num(v) => format!("{v}"),
        ExprKind::Var(n) => n.clone(),
        ExprKind::Str(s) => s_(s),
        ExprKind::Neg(a) => format!("Neg({})", e(a)),
        ExprKind::Not(a) => format!("Not({})", e(a)),
        ExprKind::Bin(op, _, a, b) => format!("{op:?}({}, {})", e(a), e(b)),
        ExprKind::Call(f, args) => format!("{f:?}({})", list(args)),
        ExprKind::Sprintf(f, args) => format!("sprintf({}; {})", e(f), list(args)),
    }
}

fn list(args: &[Expr]) -> String {
    args.iter().map(e).collect::<Vec<_>>().join(", ")
}

fn opt(x: &Option<Expr>) -> String {
    x.as_ref().map_or("None".into(), e)
}

fn d(x: &LineDesc) -> String {
    let mut out = match (&x.kind, &x.spacing) {
        (Some(k), Some(s)) => format!("{k:?}({})", e(s)),
        (Some(k), None) => format!("{k:?}"),
        (None, _) => "-".into(),
    };
    if let Some(c) = x.colour {
        out += &format!(" color {c:?}");
    }
    if let Some(t) = &x.thickness {
        out += &format!(" thickness {}", e(t));
    }
    match &x.fill {
        Some(Fill::Paint(p)) => out += &format!(" fill {p:?}"),
        Some(Fill::Shade(v)) => out += &format!(" fill shade {}", e(v)),
        None => {}
    }
    out
}

fn od(x: &Option<LineDesc>) -> String {
    x.as_ref().map_or("None".into(), d)
}

fn mods(m: &StrMod) -> String {
    let mut out = String::new();
    if let Some(j) = m.just {
        out += &format!(" {j:?}");
    }
    if let Some((rel, size)) = &m.size {
        out += &format!(" size {rel:?} {}", e(size));
    }
    if let Some(c) = m.clipped {
        out += &format!(" clipped={c}");
    }
    if let Some(c) = m.colour {
        out += &format!(" color {c:?}");
    }
    out
}

fn s_(x: &StrExpr) -> String {
    let body = match &x.kind {
        StrKind::Lit(s) => format!("{s:?}"),
        StrKind::Math(s, _) => format!("math {s:?}"),
        StrKind::Sprintf(f, args) => format!("sprintf({}; {})", e(f), list(args)),
    };
    format!("{body}{}", mods(&x.mods))
}

fn strs(x: &[StrExpr]) -> String {
    x.iter().map(s_).collect::<Vec<_>>().join(", ")
}

fn p(x: &Point) -> String {
    match &x.coord {
        Some(c) => format!("{{coord: {c}, x: {}, y: {}}}", e(&x.x), e(&x.y)),
        None => format!("{{x: {}, y: {}}}", e(&x.x), e(&x.y)),
    }
}

fn sh(x: &Option<Shift>) -> String {
    x.as_ref()
        .map_or("None".into(), |s| format!("{:?} {}", s.dir, e(&s.amount)))
}

fn spec(x: &Option<TickSpec>) -> String {
    match x {
        None => "None".into(),
        Some(TickSpec::Auto { coord }) => format!("Auto({coord:?})"),
        Some(TickSpec::At { coord, list }) => {
            let items: Vec<_> = list
                .iter()
                .map(|(v, l)| match l {
                    Some(l) => format!("{} {}", e(v), s_(l)),
                    None => e(v),
                })
                .collect();
            format!("At({coord:?}, [{}])", items.join(", "))
        }
        Some(TickSpec::Range {
            coord,
            from,
            to,
            by,
            format,
        }) => {
            let by = by
                .as_ref()
                .map_or("None".into(), |(op, v)| format!("{op:?} {}", e(v)));
            let format = format.as_ref().map_or("None".into(), s_);
            format!(
                "Range({coord:?}, {} to {} by {by}, {format})",
                e(from),
                e(to)
            )
        }
    }
}

fn block(x: &[Stmt]) -> String {
    x.iter().map(show).collect::<Vec<_>>().join("; ")
}

fn show(x: &Stmt) -> String {
    match &x.kind {
        StmtKind::Frame {
            desc,
            ht,
            wid,
            sides,
        } => {
            let sides: Vec<_> = sides
                .iter()
                .map(|(s, l)| format!("({s:?},{})", d(l)))
                .collect();
            format!(
                "Frame{{desc:{}, ht:{}, wid:{}, sides:[{}]}}",
                od(desc),
                opt(ht),
                opt(wid),
                sides.join(", ")
            )
        }
        StmtKind::Coord {
            name,
            x,
            y,
            log_x,
            log_y,
        } => {
            let r = |r: &Option<(Expr, Expr)>| {
                r.as_ref()
                    .map_or("None".into(), |(a, b)| format!("{}..{}", e(a), e(b)))
            };
            format!("Coord {name:?} x {} y {} log {log_x} {log_y}", r(x), r(y))
        }
        StmtKind::Draw { name, desc, marker } => format!(
            "Draw {name:?} {} {}",
            od(desc),
            marker.as_ref().map_or("None".into(), s_)
        ),
        StmtKind::Next { name, at, desc } => format!("Next {name:?} at {} {}", p(at), od(desc)),
        StmtKind::PlotStrings { strings, at } => {
            format!("Strings [{}] at {}", strs(strings), p(at))
        }
        StmtKind::PlotValue { value, format, at } => format!(
            "Plot {} {} at {}",
            e(value),
            format.as_ref().map_or("None".into(), s_),
            p(at)
        ),
        StmtKind::Label {
            side,
            strings,
            shift,
        } => format!("Label {side:?} [{}] {}", strs(strings), sh(shift)),
        StmtKind::Ticks {
            side,
            dir,
            shift,
            spec: s,
            off,
        } => {
            let dir = match dir {
                None => "None".into(),
                Some((out, len)) => format!("{} {}", if *out { "out" } else { "in" }, opt(len)),
            };
            format!(
                "Ticks side:{side:?} dir:{dir} shift:{} spec:{} off:{off}",
                sh(shift),
                spec(s)
            )
        }
        StmtKind::Grid {
            side,
            ticks_off,
            desc,
            shift,
            spec: s,
        } => format!(
            "Grid {side:?} ticks_off:{ticks_off} {} {} {}",
            od(desc),
            sh(shift),
            spec(s)
        ),
        StmtKind::Line {
            arrow,
            from,
            to,
            desc,
        } => format!("Line {arrow} {} {} {}", p(from), p(to), od(desc)),
        StmtKind::Circle { at, radius, desc } => {
            format!("Circle {} {} {}", p(at), opt(radius), od(desc))
        }
        StmtKind::Bar { form, desc } => match form {
            BarForm::Offset {
                right,
                coord,
                offset,
                ht,
                wid,
                base,
            } => format!(
                "Bar right={right} {coord:?} {} ht {} wid {} base {} {}",
                e(offset),
                e(ht),
                opt(wid),
                opt(base),
                od(desc)
            ),
            BarForm::Corners(a, b) => format!("Bar {} {} {}", p(a), p(b), od(desc)),
        },
        StmtKind::Copy {
            name,
            until,
            thru,
            rows,
        } => format!(
            "Copy {:?} until {until:?} thru {:?} rows {:?}",
            name.as_ref().map(|n| &n.0),
            thru.as_ref().map(Vec::len),
            rows.as_ref().map(|r| r.len())
        ),
        StmtKind::Data { name, rows } => format!("Data {name:?} {}", rows.len()),
        StmtKind::For {
            var,
            from,
            to,
            by,
            body,
        } => {
            let by = by
                .as_ref()
                .map_or("None".into(), |(op, v)| format!("{op:?} {}", e(v)));
            format!("For {var} {} {} {by} {{{}}}", e(from), e(to), block(body))
        }
        StmtKind::If { cond, then, els } => format!(
            "If {} {{{}}} else {}",
            e(cond),
            block(then),
            els.as_ref()
                .map_or("None".into(), |b| format!("{{{}}}", block(b)))
        ),
        StmtKind::Assign { names, value } => format!("Assign {} = {}", names.join(" = "), e(value)),
        StmtKind::Print(PrintArg::Expr(x)) => format!("Print {}", e(x)),
        StmtKind::Print(PrintArg::Str(x)) => format!("Print {}", s_(x)),
        StmtKind::Srand(x) => format!("Srand {}", e(x)),
        StmtKind::Numbers(v) => {
            let v: Vec<_> = v.iter().map(|n| format!("{}", n.0)).collect();
            format!("Numbers [{}]", v.join(", "))
        }
    }
}

#[test]
fn frame_any_order() {
    assert_eq!(
        last("frame wid 3 ht 2 dashed left invis"),
        "Frame{desc:Dashed, ht:2, wid:3, sides:[(Left,Invis)]}"
    );
    assert_eq!(
        last("frame"),
        "Frame{desc:None, ht:None, wid:None, sides:[]}"
    );
    assert_eq!(
        last("frame dotted 0.1 bot solid bottom dashed"),
        "Frame{desc:Dotted(0.1), ht:None, wid:None, sides:[(Bottom,Solid), (Bottom,Dashed)]}"
    );
}

#[test]
fn precedence() {
    assert_eq!(
        last("x = -2^2 + 3*4 > 1 && !0"),
        "Assign x = And(Gt(Add(Neg(Pow(2, 2)), Mul(3, 4)), 1), Not(0))"
    );
    assert_eq!(
        last("a = b = 1 - 2 - 3"),
        "Assign a = b = Sub(Sub(1, 2), 3)"
    );
    assert_eq!(
        last("x = 1 || 2 && !3 == 4"),
        "Assign x = Or(1, And(2, Not(Eq(3, 4))))"
    );
    assert_eq!(last("x = 2^-1"), "Assign x = Pow(2, Neg(1))");
    assert_eq!(
        last("x = (1 + 2) * 3 / 4"),
        "Assign x = Div(Mul(Add(1, 2), 3), 4)"
    );
}

#[test]
fn pow_right_assoc() {
    assert_eq!(last("x = 2^3^2"), "Assign x = Pow(2, Pow(3, 2))");
}

#[test]
fn coord_rule() {
    let src = "coord c x 0,1\n";
    assert_eq!(
        last(&format!("{src}next at c 1, 2")),
        "Next None at {coord: c, x: 1, y: 2} None"
    );
    assert_eq!(
        last(&format!("{src}next at c - 1, 2")),
        "Next None at {coord: c, x: Neg(1), y: 2} None"
    );
    assert_eq!(
        last(&format!("{src}next at d - 1, 2")),
        "Next None at {x: Sub(d, 1), y: 2} None"
    );
    // Before the `coord`, `c` is a variable.
    let all = stmts(&format!("next at c - 1, 2\n{src}"));
    assert_eq!(show(&all[0]), "Next None at {x: Sub(c, 1), y: 2} None");
    assert_eq!(
        last("coord c x 0, 1 y 2, 3 log log"),
        "Coord Some(\"c\") x 0..1 y 2..3 log true true"
    );
    assert_eq!(
        last("coord x 0, 1 log y"),
        "Coord None x 0..1 y None log false true"
    );
    assert_eq!(
        last("coord c\nnext at c (1, 2) dashed"),
        "Next None at {coord: c, x: 1, y: 2} Dashed"
    );
}

#[test]
fn ticks_forms() {
    assert_eq!(
        last("ticks left out 0.1 from 0 to 10 by *2 \"%g\""),
        "Ticks side:Some(Left) dir:out 0.1 shift:None spec:Range(None, 0 to 10 by Mul 2, \"%g\") off:false"
    );
    assert_eq!(
        last("ticks bot at 1 \"a\", 2 \"\""),
        "Ticks side:Some(Bottom) dir:None shift:None spec:At(None, [1 \"a\", 2 \"\"]) off:false"
    );
    assert_eq!(
        last("ticks off"),
        "Ticks side:None dir:None shift:None spec:None off:true"
    );
    assert_eq!(
        last("ticks top on"),
        "Ticks side:Some(Top) dir:None shift:None spec:Auto(None) off:false"
    );
    assert_eq!(
        last("coord q\ntick right in left 0.2 auto q"),
        "Ticks side:Some(Right) dir:in None shift:Left 0.2 spec:Auto(Some(\"q\")) off:false"
    );
    assert_eq!(
        last("coord q\ngrid left ticks off dotted up 0.1 from q 1 to 2"),
        "Grid Left ticks_off:true Dotted Up 0.1 Range(Some(\"q\"), 1 to 2 by None, None)"
    );
}

#[test]
fn numbers_line() {
    assert_eq!(last("1 -2, 3e1"), "Numbers [1, -2, 30]");
    assert_eq!(last("-1 ,2"), "Numbers [-1, 2]");
}

#[test]
fn copy_forms() {
    let all = stmts("copy \"d\" thru { next at $1, $2 }");
    let StmtKind::Copy { thru, .. } = &all[0].kind else {
        panic!("{:?}", all[0]);
    };
    let kinds: Vec<_> = thru.as_ref().unwrap().iter().map(|t| &t.kind).collect();
    assert_eq!(
        kinds,
        [
            &TokKind::Word("next".into()),
            &TokKind::Word("at".into()),
            &TokKind::Dollar(1),
            &TokKind::Op(","),
            &TokKind::Dollar(2),
        ]
    );
    assert_eq!(
        last("copy until \"E\"\n1 2\nE\n"),
        "Copy None until Some(\"E\") thru None rows Some(1)"
    );
    assert_eq!(last("copy"), "Copy None until None thru None rows None");
    assert_eq!(
        last("copy until \"E\" thru { a = $1\n{ } }\n1\n2\nE"),
        "Copy None until Some(\"E\") thru Some(6) rows Some(2)"
    );
    assert_eq!(last("data \"r\"\n1 2\n3 4\nend \"r\""), "Data \"r\" 2");
    // A data statement spans its rows.
    let all = stmts("data \"r\"\n1 2\nend \"r\"\nframe");
    assert_eq!((all[0].span.start, all[0].span.end), (0, 20));
    assert_eq!((all[1].span.start, all[1].span.end), (21, 26));
}

#[test]
fn strings() {
    assert_eq!(
        last("label left \"a\" ljust, math \"p_theta\" size +2 up 0.1"),
        "Label Left [\"a\" Ljust, math \"p_theta\" size Plus 2] Up 0.1"
    );
    assert_eq!(
        last("label bot \"a\" \"b\" aligned unclipped below size 3"),
        "Label Bottom [\"a\", \"b\" Below size Abs 3 clipped=false] None"
    );
    assert_eq!(
        last("\"a\" rjust, sprintf(\"%g\", 1) at 1, 2"),
        "Strings [\"a\" Rjust, sprintf(\"%g\"; 1)] at {x: 1, y: 2}"
    );
    assert_eq!(
        last("plot x + 1 \"%.1f\" at 1, 2"),
        "Plot Add(x, 1) \"%.1f\" at {x: 1, y: 2}"
    );
    // `plot` before strings places them, as `str at point` does (spec §3.5).
    assert_eq!(
        last("plot math \"omega_0\" at 2.5, 0.8"),
        "Strings [math \"omega_0\"] at {x: 2.5, y: 0.8}"
    );
    assert_eq!(
        last("plot \"a\", \"b\" at 1, 2"),
        "Strings [\"a\", \"b\"] at {x: 1, y: 2}"
    );
    assert_eq!(
        last("draw s dotted \"x\" size -1"),
        "Draw Some(\"s\") Dotted \"x\" size Minus 1"
    );
    assert_eq!(last("new"), "Draw None None None");
    assert_eq!(last("print sprintf(\"%g\", 2)"), "Print sprintf(\"%g\"; 2)");
    assert_eq!(last("print \"hi\""), "Print \"hi\"");
    assert_eq!(
        last("print strlen(\"ab\") == 2"),
        "Print Eq(Strlen(\"ab\"), 2)"
    );
    assert_eq!(last("x = \"a\" != \"b\""), "Assign x = Ne(\"a\", \"b\")");
}

#[test]
fn drawing_statements() {
    assert_eq!(
        last("line dashed from 1, 2 to (3, 4) dotted"),
        "Line false {x: 1, y: 2} {x: 3, y: 4} Dotted"
    );
    assert_eq!(
        last("arrow from 1, 2 to 3, 4"),
        "Line true {x: 1, y: 2} {x: 3, y: 4} None"
    );
    assert_eq!(
        last("circle at 1, 2 radius .1 invis"),
        "Circle {x: 1, y: 2} 0.1 Invis"
    );
    assert_eq!(
        last("next s at (1 + 1) * 2, 3 solid"),
        "Next Some(\"s\") at {x: Mul(Add(1, 1), 2), y: 3} Solid"
    );
    assert_eq!(last("srand(3)"), "Srand 3");
    assert_eq!(
        last("x = atan2(1, max(2, min(3, rand())))"),
        "Assign x = Atan2(1, Max(2, Min(3, Rand())))"
    );
}

#[test]
fn colour_grammar() {
    // A description holds a style, color (or colour), thickness and, on a circle, fill,
    // in any order; the later of a repeated part wins.
    assert_eq!(
        last("line from 1, 2 to 3, 4 thickness 2 colour series1 dashed 0.1 color \"Red\""),
        "Line false {x: 1, y: 2} {x: 3, y: 4} Dashed(0.1) color Rgb(255, 0, 0) thickness 2"
    );
    assert_eq!(
        last("line dotted color grid from 1, 2 to 3, 4 thickness 1"),
        "Line false {x: 1, y: 2} {x: 3, y: 4} Dotted color Role(Grid) thickness 1"
    );
    assert_eq!(
        last("circle at 1, 2 fill 0.25 radius .1 fillcolor muted"),
        "Circle {x: 1, y: 2} 0.1 - fill Role(Muted)"
    );
    assert_eq!(
        last("circle at 1, 2 fillcolor -0.5"),
        "Circle {x: 1, y: 2} None - fill shade Neg(0.5)"
    );
    assert_eq!(
        last("draw s color fg \"x\" color \"#0a0\""),
        "Draw Some(\"s\") - color Role(Foreground) \"x\" color Rgb(0, 170, 0)"
    );
    // A second style word ends a side's description, as before.
    assert_eq!(
        last("frame left dashed solid color series8"),
        "Frame{desc:Solid color Role(Series(7)), ht:None, wid:None, sides:[(Left,Dashed)]}"
    );
    // `grid` is a role after color, and still a statement elsewhere.
    assert_eq!(
        last("grid left color grid"),
        "Grid Left ticks_off:false - color Role(Grid) None None"
    );
}

#[test]
fn for_if() {
    assert_eq!(
        last("for i = 1 to 3 do { if i == 2 then { print i } else { x = 1 } }"),
        "For i 1 3 None {If Eq(i, 2) {Print i} else {Assign x = 1}}"
    );
    assert_eq!(last("for i from 1 to 3 { }"), "For i 1 3 None {}");
    assert_eq!(
        last("for i from 9 to 1 by - 2 do\n{\nprint i\n}\n"),
        "For i 9 1 Sub 2 {Print i}"
    );
    assert_eq!(
        last("if 1 then {\n}\nelse {\nx = 2\n}"),
        "If 1 {} else {Assign x = 2}"
    );
}

/// The code and the span of the error that `parse` gives for `source`.
fn error(source: &str) -> (&'static str, u32, u32) {
    let limits = Limits::default();
    let tokens = expand(source, &limits).unwrap();
    let d = parse(tokens, &limits).expect_err(source);
    let Location::Source { span, .. } = d.location else {
        panic!("not a source location: {d:?}");
    };
    (d.code.0, span.start, span.end)
}

#[test]
fn errors() {
    assert_eq!(error("frame ht\n"), ("grap.syntax", 8, 9));
    assert_eq!(error("x = \"a\" + 1"), ("grap.syntax", 4, 7));
    assert_eq!(error("x = \"a\""), ("grap.syntax", 4, 7));
    assert_eq!(error("x = 1 < 2 < 3"), ("grap.syntax", 10, 11));
    assert_eq!(error("x = sprintf()"), ("grap.bad-call", 4, 13));
    assert_eq!(error("x = rand(1)"), ("grap.bad-call", 4, 11));
    assert_eq!(error("draw solid fill \"red\""), ("grap.syntax", 11, 15));
    assert_eq!(error("bar up 3"), ("grap.syntax", 8, 8));
    assert_eq!(
        error("line from 0,0 to 1,1 color series9"),
        ("grap.bad-colour", 27, 34)
    );
    assert_eq!(
        error("line from 0,0 to 1,1 color \"fg\""),
        ("grap.bad-colour", 27, 31)
    );
    assert_eq!(error("draw color"), ("grap.syntax", 10, 10));
    assert_eq!(error("svg { }"), ("grap.removed", 0, 3));
    assert_eq!(error("for i = 1 to 2 { "), ("grap.syntax", 16, 16));
    assert_eq!(error("}"), ("grap.syntax", 0, 1));
    assert_eq!(error("ticks at zz 1, 2"), ("grap.undefined-coord", 9, 11));
    assert_eq!(error("grid left auto zz"), ("grap.undefined-coord", 15, 17));
    assert_eq!(error("next at $1, 2"), ("grap.syntax", 8, 10));
    // A long chain is a tall tree.
    let chain = format!("x = 1{}", "+1".repeat(300));
    assert_eq!(error(&chain).0, "limit.depth");
    let chain = format!("x = {}1", "-".repeat(300));
    assert_eq!(error(&chain), ("limit.depth", 260, 261));
    let blocks = format!("{}{}", "if 1 then {".repeat(300), "}".repeat(300));
    assert_eq!(error(&blocks).0, "limit.depth");
}

/// A token of a data field: row 0, field `field`, in place of the `$n` at `at`.
fn data(kind: TokKind, field: u32, at: u32) -> Token {
    Token {
        kind,
        loc: TokLoc::Data {
            name: Some("d".into()),
            row: 0,
            field,
            at: Span {
                start: at,
                end: at + 2,
            },
        },
    }
}

fn source(kind: TokKind, start: u32, end: u32) -> Token {
    Token {
        kind,
        loc: TokLoc::Source(Span { start, end }),
    }
}

#[test]
fn data_tokens() {
    // `next at $1, $2` with fields `sin` and `2`, and no final separator.
    let tokens = vec![
        source(TokKind::Word("next".into()), 0, 4),
        source(TokKind::Word("at".into()), 5, 7),
        data(TokKind::Word("sin".into()), 0, 8),
        source(TokKind::Op(","), 10, 11),
        data(TokKind::Number(2.0), 1, 12),
    ];
    let program = parse(tokens, &Limits::default()).unwrap();
    let stmt = &program.stmts[0];
    assert_eq!(show(stmt), "Next None at {x: sin, y: 2} None");
    assert_eq!((stmt.span.start, stmt.span.end), (0, 14));
    let StmtKind::Next { at, .. } = &stmt.kind else {
        unreachable!()
    };
    let cell = |field| {
        Some(Location::Data {
            name: Some("d".into()),
            row: 0,
            field,
        })
    };
    assert_eq!(at.x.data, cell(0));
    assert_eq!(at.y.data, cell(1));
    assert_eq!((at.x.span.start, at.x.span.end), (8, 10));

    // A data word that spells a keyword or a function is still a name.
    let tokens = vec![
        data(TokKind::Word("frame".into()), 0, 0),
        source(TokKind::Op("="), 3, 4),
        data(TokKind::Word("sin".into()), 1, 5),
        source(TokKind::Op("("), 7, 8),
    ];
    let d = parse(tokens, &Limits::default()).unwrap_err();
    assert_eq!(d.code.0, "grap.syntax");
    assert!(
        matches!(&d.location, Location::Source { span, .. } if span.start == 7),
        "{d:?}"
    );

    // An error at a data token is located at its field.
    let tokens = vec![
        source(TokKind::Word("label".into()), 0, 5),
        source(TokKind::Word("left".into()), 6, 10),
        data(TokKind::Number(3.0), 2, 11),
    ];
    let d = parse(tokens, &Limits::default()).unwrap_err();
    assert_eq!(d.code.0, "grap.syntax");
    assert_eq!(d.location, cell(2).unwrap());

    // A data string in a numeric place is left for the interpreter, which locates it.
    let tokens = vec![
        source(TokKind::Word("x".into()), 0, 1),
        source(TokKind::Op("="), 2, 3),
        data(TokKind::Str("abc".into()), 0, 4),
    ];
    let program = parse(tokens, &Limits::default()).unwrap();
    let StmtKind::Assign { value, .. } = &program.stmts[0].kind else {
        unreachable!()
    };
    assert_eq!(value.data, cell(0));
}

/// Whether `source` parses, or else gives `limit.depth`, on a 2 MiB thread, as a debug
/// build's test threads have. Anything else, or a stack overflow, fails the test.
fn parses_or_too_deep(source: String) -> bool {
    std::thread::Builder::new()
        .stack_size(2 << 20)
        .spawn(move || {
            let limits = Limits::default();
            let tokens = expand(&source, &limits).unwrap();
            match parse(tokens, &limits) {
                Ok(_) => true,
                Err(d) if d.code.0 == "limit.depth" => false,
                Err(d) => panic!("{d:?}"),
            }
        })
        .unwrap()
        .join()
        .unwrap()
}

#[test]
fn deep_nesting_never_overflows_a_small_stack() {
    let nest = |open: &str, close: &str, n| format!("x = {}1{}", open.repeat(n), close.repeat(n));
    for n in [255, 256, 1000] {
        let within = n <= 256;
        assert_eq!(parses_or_too_deep(nest("(", ")", n)), within, "parens {n}");
        assert_eq!(
            parses_or_too_deep(nest("max(1,", ")", n)),
            within,
            "calls {n}"
        );
        assert_eq!(
            parses_or_too_deep(nest("-", "", n)),
            within,
            "negations {n}"
        );
        assert_eq!(parses_or_too_deep(nest("!", "", n)), within, "nots {n}");
        assert_eq!(parses_or_too_deep(nest("2^", "", n)), within, "powers {n}");
        // Each level is six operators deep, so this is too tall from 43 levels on.
        let mixed = nest("1||2&&3==4+5*6^(", ")", n);
        assert!(!parses_or_too_deep(mixed), "mixed {n}");
        let blocks = format!("{}{}", "if 1 then {".repeat(n), "}".repeat(n));
        assert_eq!(parses_or_too_deep(blocks), within, "blocks {n}");
    }
    assert!(parses_or_too_deep(nest("1||2&&3==4+5*6^(", ")", 42)));
}

#[test]
fn not_as_an_operand() {
    assert_eq!(last("x = 1 + !0"), "Assign x = Add(1, Not(0))");
    assert_eq!(last("x = a == !b"), "Assign x = Eq(a, Not(b))");
    assert_eq!(last("x = a && !b || c"), "Assign x = Or(And(a, Not(b)), c)");
    // `!` takes a comparison as its operand, wherever it is.
    assert_eq!(last("x = 1 + !0 == 2"), "Assign x = Add(1, Not(Eq(0, 2)))");
    assert_eq!(last("x = -!a"), "Assign x = Neg(Not(a))");
}

#[test]
fn parse_with_knows_earlier_coords() {
    // A `copy … thru { next at c $1, $2 }` row, parsed after `coord c`.
    let row = || {
        vec![
            source(TokKind::Word("next".into()), 0, 4),
            source(TokKind::Word("at".into()), 5, 7),
            source(TokKind::Word("c".into()), 8, 9),
            data(TokKind::Number(1.0), 0, 10),
            source(TokKind::Op(","), 12, 13),
            data(TokKind::Number(2.0), 1, 14),
        ]
    };
    let program = parse_with(row(), &Limits::default(), &["c"]).unwrap();
    assert_eq!(
        show(&program.stmts[0]),
        "Next None at {coord: c, x: 1, y: 2} None"
    );
    // Without it, `c` is a variable, and the row does not parse.
    assert!(parse(row(), &Limits::default()).is_err());
}

#[test]
fn operator_span() {
    let all = stmts("x = 1/0");
    let StmtKind::Assign { value, .. } = &all[0].kind else {
        panic!("{:?}", all[0]);
    };
    let ExprKind::Bin(_, at, _, _) = &value.kind else {
        panic!("{value:?}");
    };
    assert_eq!((at.start, at.end), (5, 6));
}

#[test]
fn copy_name_span() {
    let all = stmts("copy \"zz\"");
    let StmtKind::Copy { name, .. } = &all[0].kind else {
        panic!("{:?}", all[0]);
    };
    let (text, at) = name.as_ref().expect("a name");
    assert_eq!((text.as_str(), at.start, at.end), ("zz", 5, 9));
}

/// A `2^2^…` chain never reduces until its end, so its operators pile up on the
/// stack. Parsing it must not search that stack per operator: at 400,000 operators,
/// a quadratic parse takes minutes even in release, and a linear one well under a
/// second in debug. The bound is generous, so that a loaded machine cannot fail it.
#[test]
fn long_power_chain_parses_in_linear_time() {
    let ops = 400_000;
    let source = format!("x = 2{}", "^2".repeat(ops));
    let limits = Limits {
        max_input_bytes: source.len() as u32,
        max_tokens: 2 * ops as u32 + 8 + 26, // and the library's 26
        ..Limits::default()
    };
    let start = std::time::Instant::now();
    let tokens = expand(&source, &limits).unwrap();
    let d = parse(tokens, &limits).expect_err("too tall");
    let took = start.elapsed();
    assert_eq!(d.code.0, "limit.depth");
    assert!(took.as_secs() < 20, "took {took:?}");
}

#[test]
fn through_is_thru() {
    let a = stmts("copy \"d\" thru { next at $1, $2 }");
    let b = stmts("copy \"d\" through { next at $1, $2 }");
    assert_eq!(a.len(), b.len());
    let toks = |all: &[Stmt]| match &all[0].kind {
        StmtKind::Copy { thru, .. } => thru
            .as_ref()
            .unwrap()
            .iter()
            .map(|t| t.kind.clone())
            .collect::<Vec<_>>(),
        k => panic!("{k:?}"),
    };
    assert_eq!(toks(&a), toks(&b));
}

#[test]
fn bar_forms() {
    let up = last("bar up 3 ht 2 wid 0.5 base 1 dashed");
    assert!(up.starts_with("Bar right=false None"), "{up}");
    assert!(up.contains("wid") && up.contains("base"), "{up}");
    assert!(last("bar right 3 ht 2").starts_with("Bar right=true"));
    let boxed = last("bar 1, 2, 3, 4 fill 0.5");
    assert!(
        boxed.starts_with("Bar {x: 1, y: 2} {x: 3, y: 4}"),
        "{boxed}"
    );
    assert!(boxed.contains("fill"), "{boxed}");
    assert!(last("bar up 3 base 1 ht 2").contains("base 1"));
}
