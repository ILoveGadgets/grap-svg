//! The values of `grapsvg`'s options that the library corpus test
//! (`tests/corpus_library.rs`) reads too, included there by `#[path]`, so that both read
//! `-D NAME=VAL` the same way.

use grap_svg::lex::KEYWORDS;

/// Whether `name` can be a variable: a word, not a keyword.
pub fn variable_name(name: &str) -> bool {
    let mut bytes = name.bytes();
    bytes
        .next()
        .is_some_and(|b| b.is_ascii_alphabetic() || b == b'_')
        && bytes.all(|b| b.is_ascii_alphanumeric() || b == b'_')
        && !KEYWORDS.contains(&name)
}

/// `NAME=VAL` as a variable and a finite number.
pub fn definition(arg: &str) -> Result<(String, f64), String> {
    let (name, val) = arg
        .split_once('=')
        .ok_or_else(|| format!("-D needs NAME=VAL, not {arg}"))?;
    if !variable_name(name) {
        return Err(format!("not a variable name: {name}"));
    }
    match val.parse::<f64>() {
        Ok(v) if v.is_finite() => Ok((name.to_string(), v)),
        _ => Err(format!("not a finite number: {val}")),
    }
}
