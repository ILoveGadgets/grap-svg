//! The XML well-formedness checker, on its own so that figure-base's property tests can
//! include it by `#[path]` without eqn-svg. `invariants.rs` re-exports it, and the fuzz
//! targets reach it through that. It uses only `std`'s strings and vectors, and never
//! panics.

use std::string::{String, ToString};
use std::vec::Vec;

/// Whether XML 1.0 allows `c` anywhere in a document.
pub fn is_xml_char(c: char) -> bool {
    matches!(c, '\t' | '\n' | '\r' | '\u{20}'..='\u{d7ff}' | '\u{e000}'..='\u{fffd}' | '\u{10000}'..)
}

fn is_name_start(b: u8) -> bool {
    b.is_ascii_alphabetic() || b == b'_' || b == b':'
}

fn is_name_byte(b: u8) -> bool {
    is_name_start(b) || b.is_ascii_digit() || b == b'-' || b == b'.'
}

fn is_space(b: u8) -> bool {
    matches!(b, b' ' | b'\t' | b'\n' | b'\r')
}

/// The length of the reference that starts with the `&` at `i`: one of the five
/// predefined entities, or a character reference to a character XML allows.
fn reference_len(doc: &str, i: usize) -> Result<usize, String> {
    let rest = &doc[i..];
    let semi = rest
        .find(';')
        .ok_or_else(|| format!("a bare & at byte {i}"))?;
    let body = &rest[1..semi];
    let known = match body.strip_prefix('#') {
        None => matches!(body, "lt" | "gt" | "amp" | "quot" | "apos"),
        Some(num) => {
            let value = match num.strip_prefix('x') {
                Some(hex) if !hex.is_empty() && hex.bytes().all(|b| b.is_ascii_hexdigit()) => {
                    u32::from_str_radix(hex, 16).ok()
                }
                None if !num.is_empty() && num.bytes().all(|b| b.is_ascii_digit()) => {
                    num.parse::<u32>().ok()
                }
                _ => None,
            };
            value.and_then(char::from_u32).is_some_and(is_xml_char)
        }
    };
    if known {
        Ok(semi + 1)
    } else {
        Err(format!("an unknown reference &{body}; at byte {i}"))
    }
}

/// The name that starts at `i`, and the index past it.
fn name_at(doc: &str, i: usize) -> Result<(&str, usize), String> {
    let b = doc.as_bytes();
    if !b.get(i).copied().is_some_and(is_name_start) {
        return Err(format!("no name at byte {i}"));
    }
    let mut j = i + 1;
    while b.get(j).copied().is_some_and(is_name_byte) {
        j += 1;
    }
    Ok((&doc[i..j], j))
}

fn skip_space(b: &[u8], mut i: usize) -> usize {
    while b.get(i).copied().is_some_and(is_space) {
        i += 1;
    }
    i
}

/// Checks that `doc` is one well-formed XML element: tags nest and match, attributes
/// are quoted and not repeated, every `&` starts a predefined entity or a character
/// reference, and no character is one XML forbids. Text outside the root is refused,
/// as are comments, processing instructions, CDATA and doctypes, which no writer here
/// emits.
pub fn check_xml_balanced(doc: &str) -> Result<(), String> {
    if let Some((i, c)) = doc.char_indices().find(|&(_, c)| !is_xml_char(c)) {
        return Err(format!(
            "the character {c:?} at byte {i} is not allowed in XML"
        ));
    }
    let b = doc.as_bytes();
    let mut stack: Vec<&str> = Vec::new();
    let mut roots = 0;
    let mut i = 0;
    while i < b.len() {
        match b[i] {
            b'<' if b.get(i + 1) == Some(&b'/') => {
                let (name, j) = name_at(doc, i + 2)?;
                let j = skip_space(b, j);
                if b.get(j) != Some(&b'>') {
                    return Err(format!("an unclosed end tag </{name} at byte {i}"));
                }
                match stack.pop() {
                    Some(open) if open == name => {}
                    Some(open) => {
                        return Err(format!("</{name}> at byte {i} closes <{open}>"));
                    }
                    None => return Err(format!("a lone </{name}> at byte {i}")),
                }
                i = j + 1;
            }
            b'<' => {
                let (name, mut j) = name_at(doc, i + 1)?;
                if stack.is_empty() {
                    roots += 1;
                    if roots > 1 {
                        return Err(format!("a second root <{name}> at byte {i}"));
                    }
                }
                let mut attrs: Vec<&str> = Vec::new();
                loop {
                    let k = skip_space(b, j);
                    match b.get(k) {
                        Some(b'>') => {
                            stack.push(name);
                            i = k + 1;
                            break;
                        }
                        Some(b'/') if b.get(k + 1) == Some(&b'>') => {
                            i = k + 2;
                            break;
                        }
                        Some(_) if k > j => {
                            let (attr, after) = name_at(doc, k)?;
                            if attrs.contains(&attr) {
                                return Err(format!("{attr} twice in <{name}> at byte {i}"));
                            }
                            attrs.push(attr);
                            let eq = skip_space(b, after);
                            if b.get(eq) != Some(&b'=') {
                                return Err(format!("{attr} without a value at byte {k}"));
                            }
                            let q = skip_space(b, eq + 1);
                            let quote = match b.get(q) {
                                Some(&c @ (b'"' | b'\'')) => c,
                                _ => return Err(format!("{attr} is not quoted at byte {q}")),
                            };
                            let mut v = q + 1;
                            loop {
                                match b.get(v) {
                                    None => return Err(format!("{attr} is never closed")),
                                    Some(&c) if c == quote => break,
                                    Some(b'<') => {
                                        return Err(format!("a < in {attr} at byte {v}"));
                                    }
                                    Some(b'&') => v += reference_len(doc, v)?,
                                    Some(_) => v += 1,
                                }
                            }
                            j = v + 1;
                        }
                        Some(_) => return Err(format!("a bad tag <{name} at byte {i}")),
                        None => return Err(format!("an unclosed tag <{name} at byte {i}")),
                    }
                }
            }
            b'&' if stack.is_empty() => {
                return Err(format!("a reference outside the root at byte {i}"));
            }
            b'&' => i += reference_len(doc, i)?,
            c if stack.is_empty() && !is_space(c) => {
                return Err(format!("text outside the root at byte {i}"));
            }
            b']' if doc[i..].starts_with("]]>") => {
                return Err(format!("]]> in text at byte {i}"));
            }
            _ => i += 1,
        }
    }
    if let Some(open) = stack.last() {
        return Err(format!("<{open}> is never closed"));
    }
    if roots == 0 {
        return Err("no root element".to_string());
    }
    Ok(())
}
