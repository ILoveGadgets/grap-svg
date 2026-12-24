//! The arguments a corpus case may pass to `grapsvg`, shared by `corpus.rs`, which
//! checks each case's arguments against it, and `corpus_library.rs`, which reads them
//! into the library's options. Each test asserts it handles every flag here, so a flag
//! added for one cannot be missed by the other.

/// Each flag a case may use, with a well-formed value for it (`None` for a switch).
pub const CASE_FLAGS: &[(&str, Option<&str>)] = &[
    ("--csv", None),
    ("--defs", Some("labels.defs")),
    ("-d", Some("data.d")),
    ("--header", Some("1")),
    ("-D", Some("x=1")),
];

/// Each flag with its sample value, as a case's argument list.
pub fn flag_args(flag: &str, value: Option<&str>) -> Vec<String> {
    std::iter::once(flag)
        .chain(value)
        .map(String::from)
        .collect()
}
