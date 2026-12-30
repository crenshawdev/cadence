//! The code of a project, and the places in it that look alike. jscpd does the comparing.

use std::{collections::BTreeMap, fmt, fs, io, path::Path};

use cpd_core::{
    detect::{PathFilters, detect_prepared},
    models::{CpdClone, Fragment},
};
use cpd_finder::orchestrate::{FilePreparer, RunConfig, build_thread_pool};
use cpd_similarity::test_files::is_test_path;
use cpd_tokenizer::{
    embedded::blank_ranges_preserve_newlines,
    formats::{get_format_by_extension, get_format_by_file_name},
    tokenizer::Mode,
};
use serde::{Serialize, Serializer};
use tree_sitter::{Node, Parser};

use crate::{
    repository::{GitError, Lines},
    round::{FIX_IT, Refusal},
};

/// Shorter than this many tokens and two places don't count as alike.
const MIN_TOKENS: usize = 20;
/// They can be on one line.
const MIN_LINES: usize = 1;
/// The most pairs a reviewer gets.
const MOST_PAIRS: usize = 100;

/// Why Cadence couldn't look.
#[derive(Debug)]
pub enum SearchError {
    Git(GitError),
    File { file: String, error: io::Error },
}

impl From<GitError> for SearchError {
    fn from(cause: GitError) -> Self {
        Self::Git(cause)
    }
}

impl fmt::Display for SearchError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Git(error) => error.fmt(f),
            Self::File { file, error } => write!(f, "can't read {file}: {error}"),
        }
    }
}

impl From<SearchError> for Refusal {
    fn from(error: SearchError) -> Self {
        match error {
            SearchError::Git(error) => error.into(),
            SearchError::File { .. } => Self::new("file", error.to_string(), FIX_IT),
        }
    }
}

/// Two places that look alike.
#[derive(Debug)]
pub struct Pair {
    /// The place somebody changed.
    pub changed: Lines,
    pub other: Lines,
    pub tokens: usize,
}

impl Pair {
    /// None unless one of its places meets a stretch in `changed`. When both do, the first by file and
    /// line counts as the changed one.
    fn of(clone: &CpdClone, changed: &[Lines]) -> Option<Self> {
        let place = |fragment: &Fragment| Lines {
            file: fragment.source_id.clone(),
            first: fragment.start.line,
            last: fragment.end.line,
        };
        let mut places = [place(&clone.fragment_a), place(&clone.fragment_b)];
        places.sort();
        let is_changed = |place: &Lines| changed.iter().any(|stretch| place.meets(stretch));
        let [first, second] = places;
        let (changed, other) = if is_changed(&first) {
            (first, second)
        } else if is_changed(&second) {
            (second, first)
        } else {
            return None;
        };
        let [start, end] = clone.fragment_a.range;
        Some(Self {
            changed,
            other,
            tokens: (end - start) as usize + 1,
        })
    }
}

/// An order gets the two places, the changed one first.
impl Serialize for Pair {
    fn serialize<S: Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        [self.changed.to_string(), self.other.to_string()].serialize(serializer)
    }
}

/// What a reviewer gets of the pairs that look alike.
#[derive(Serialize)]
pub struct LookAlikes {
    #[serde(rename = "look_alike")]
    pub pairs: Vec<Pair>,
    /// How many more there were than fit.
    #[serde(rename = "more_look_alike", skip_serializing_if = "is_zero")]
    pub left_out: usize,
}

fn is_zero(number: &usize) -> bool {
    *number == 0
}

impl LookAlikes {
    /// None when there are no pairs. The longest come first.
    pub fn of(mut pairs: Vec<Pair>) -> Option<Self> {
        if pairs.is_empty() {
            return None;
        }
        // by place after length, so the same code always comes in the same order
        pairs.sort_by(|one, two| {
            let by_place = || (&one.changed, &one.other).cmp(&(&two.changed, &two.other));
            two.tokens.cmp(&one.tokens).then_with(by_place)
        });
        let left_out = pairs.len().saturating_sub(MOST_PAIRS);
        pairs.truncate(MOST_PAIRS);
        Some(Self { pairs, left_out })
    }
}

/// How jscpd names a file's format, by its path from the project's folder. None when the file isn't
/// searched, because it's a test or in a language that isn't compared.
fn format_of(file: &str) -> Option<&'static str> {
    let path = Path::new(file);
    if is_test_path(path) {
        return None;
    }
    let name = path.file_name()?.to_str()?;
    let format = get_format_by_file_name(name)
        .or_else(|| get_format_by_extension(path.extension()?.to_str()?))?;
    cpd_similarity::supports(format).then_some(format)
}

/// The bytes of each test in a Rust file, from its first attribute to its end.
fn rust_tests(text: &str) -> Vec<[usize; 2]> {
    let mut parser = Parser::new();
    let grammar = tree_sitter_rust::LANGUAGE.into();
    let set = parser.set_language(&grammar);
    set.expect("the Rust grammar comes with its parser");
    let tree = parser.parse(text, None).expect("no time limit is set");
    let mut tests = Vec::new();
    // a list and not a function that calls itself, so deeply nested code can't run the stack out
    let mut nodes = vec![tree.root_node()];
    while let Some(node) = nodes.pop() {
        // attributes come before their item, side by side with it
        let mut starts_at = None;
        let mut is_test = false;
        for child in node.children(&mut node.walk()) {
            match child.kind() {
                "attribute_item" => {
                    starts_at.get_or_insert(child.start_byte());
                    is_test |= marks_a_test(child, text);
                }
                "line_comment" | "block_comment" => {}
                _ => {
                    match starts_at.take() {
                        Some(start) if is_test => tests.push([start, child.end_byte()]),
                        _ => nodes.push(child),
                    }
                    is_test = false;
                }
            }
        }
    }
    tests
}

/// Whether it's `#[cfg(test)]` or a test attribute, such as `#[test]` or `#[tokio::test]`.
fn marks_a_test(attribute_item: Node, text: &str) -> bool {
    let mut walk = attribute_item.walk();
    let mut parts = attribute_item.named_children(&mut walk);
    let Some(attribute) = parts.find(|part| part.kind() == "attribute") else {
        return false;
    };
    let Some(path) = attribute.named_child(0) else {
        return false;
    };
    let path = &text[path.byte_range()];
    if path.rsplit("::").next().map(str::trim) == Some("test") {
        return true;
    }
    let arguments = attribute.child_by_field_name("arguments");
    path == "cfg"
        && arguments.is_some_and(|arguments| {
            let words = text[arguments.byte_range()].split_whitespace();
            words.collect::<String>() == "(test)"
        })
}

/// One file that's searched.
struct CodeFile {
    /// From the project's folder.
    name: String,
    format: &'static str,
    text: String,
}

impl CodeFile {
    /// Which files it's compared with: the ones of the same language.
    fn language(&self) -> &'static str {
        match self.format {
            "javascript" | "jsx" | "typescript" | "tsx" => "javascript",
            "c" | "c-header" | "cpp" | "cpp-header" => "c",
            format => format,
        }
    }
}

/// The code of all of an item's repositories together.
pub struct ProjectCode {
    files: Vec<CodeFile>,
}

impl ProjectCode {
    pub fn searches(file: &str) -> bool {
        format_of(file).is_some()
    }

    /// Read the ones of these files that are searched. They're named from `folder`.
    pub fn read(folder: &Path, files: &[String]) -> Result<Self, SearchError> {
        let searched = files
            .iter()
            .filter_map(|name| Some((name, format_of(name)?)));
        let read = searched.map(|(name, format)| {
            let bytes = fs::read(folder.join(name)).map_err(|error| SearchError::File {
                file: name.clone(),
                error,
            })?;
            // one that isn't all UTF-8 is searched too
            let mut text = String::from_utf8_lossy(&bytes).into_owned();
            // spaces where the tests were, so every line keeps its number
            if format == "rust" {
                text = blank_ranges_preserve_newlines(&text, &rust_tests(&text));
            }
            Ok(CodeFile {
                name: name.clone(),
                format,
                text,
            })
        });
        let files: Result<_, SearchError> = read.collect();
        Ok(Self { files: files? })
    }

    /// The pairs that look alike where at least one place meets a stretch in `changed`.
    pub fn alike(&self, changed: &[Lines]) -> Vec<Pair> {
        // Weak leaves comments out. No cross_formats, or jscpd would leave the types out of TypeScript.
        let config = RunConfig {
            min_tokens: MIN_TOKENS,
            min_lines: MIN_LINES,
            mode: Mode::Weak,
            ..RunConfig::default()
        };
        let preparer = FilePreparer::new(&config);
        let mut languages: BTreeMap<&str, Vec<&CodeFile>> = BTreeMap::new();
        for file in &self.files {
            languages.entry(file.language()).or_default().push(file);
        }
        // its threads have the stack jscpd's parser needs for a deeply nested file, which would end the
        // program on one of ours
        let clones: Vec<CpdClone> = build_thread_pool(None).install(|| {
            let found = languages.into_values().flat_map(|mut files| {
                // the same order every time, so the same code gives the same pairs
                files.sort_by(|one, other| one.name.cmp(&other.name));
                let prepared = files.iter().filter_map(|file| {
                    let (name, text) = (file.name.clone(), &file.text);
                    preparer.prepare(name, String::new(), file.format, text)
                });
                let prepared = prepared.flat_map(|text| text.prepared).collect();
                let filters = PathFilters::default();
                detect_prepared(vec![prepared], MIN_TOKENS, MIN_LINES, &filters)
            });
            found.collect()
        });
        let pairs = clones.iter().filter_map(|clone| Pair::of(clone, changed));
        pairs.collect()
    }
}
