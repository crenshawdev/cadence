//! What the window makes of a design's text, and why it can't show one.

use eframe::egui::{Color32, FontFamily, FontId, vec2};

use super::*;
use crate::design::{BRIGHT, Block, CODE, Design, Diagram, INK, shown_size, styled};

/// The design that's in these words, read from a file of the test's own.
fn design(test: &Test, words: &str) -> Design {
    let file = test.project().join("design.md");
    fs::write(&file, words).unwrap();
    Design::read(&file).unwrap()
}

#[test]
fn a_design_is_read_into_its_headings_paragraphs_and_points() {
    let test = Test::new();
    let words = "# A window\n\nIt shows a design.\n- one of them\n12. the twelfth\n";
    let read = design(&test, words);
    let [
        Block::Heading { level: 1, text },
        Block::Paragraph(paragraph),
        Block::Point {
            mark: bullet,
            text: first,
        },
        Block::Point {
            mark: number,
            text: second,
        },
    ] = &read.blocks[..]
    else {
        panic!("{} blocks", read.blocks.len());
    };
    assert_eq!(
        [text, paragraph, bullet, first, number, second],
        [
            "A window",
            "It shows a design.",
            "•",
            "one of them",
            "12.",
            "the twelfth"
        ]
    );
    assert_eq!(read.title(), "A window");
    assert_eq!(design(&test, "No heading here.").title(), "Design");
}

#[test]
fn a_line_shows_bold_in_the_bright_color_and_code_in_the_code_font() {
    let job = styled("Say **why** with `answer()`.", 900.0);
    let shown: Vec<(&str, Color32, FontFamily)> = job
        .sections
        .iter()
        .map(|part| {
            let FontId { family, .. } = part.format.font_id.clone();
            let range = part.byte_range.start.0..part.byte_range.end.0;
            (&job.text[range], part.format.color, family)
        })
        .collect();
    let plain = FontFamily::Proportional;
    assert_eq!(
        shown,
        [
            ("Say ", INK, plain.clone()),
            ("why", BRIGHT, plain.clone()),
            (" with ", INK, plain.clone()),
            ("answer()", CODE, FontFamily::Monospace),
            (".", INK, plain),
        ]
    );
}

#[test]
fn all_six_kinds_of_diagram_are_drawn() {
    // a kind that's missing from Cargo.toml only shows when one is drawn
    let sources = [
        "classDiagram\nA --> B",
        "sequenceDiagram\nA->>B: hello",
        "erDiagram\nA ||--o{ B : has",
        "flowchart TB\nA --> B",
        "swimlane-beta LR\nsubgraph You\nA[One]\nend\nsubgraph Them\nB[Two]\nend\nA --> B",
        "stateDiagram-v2\n[*] --> A\nA --> [*]",
    ];
    let words = sources.map(|source| format!("```mermaid\n{source}\n```\n"));
    let read = design(&Test::new(), &words.concat());
    assert_eq!(read.blocks.len(), sources.len());
    for (block, source) in read.blocks.iter().zip(sources) {
        let Block::Diagram(Diagram { drawn, .. }) = block else {
            panic!("{source} isn't a diagram");
        };
        assert!(drawn.is_ok(), "{source}: {:?}", drawn.as_ref().err());
    }
}

#[test]
fn a_diagram_gets_smaller_to_fit_its_room_and_never_larger() {
    let picture = vec2(1000.0, 400.0);
    assert_eq!(shown_size(picture, 425.0), vec2(425.0, 170.0));
    assert_eq!(shown_size(picture, 2000.0), vec2(850.0, 340.0));
}

#[test]
fn a_diagram_that_cant_be_drawn_keeps_mermans_words_and_what_follows_it() {
    let words = "Before.\n```mermaid\nnot a diagram\n```\nAfter.\n";
    let read = design(&Test::new(), words);
    let [
        Block::Paragraph(before),
        Block::Diagram(Diagram {
            drawn: Err(why), ..
        }),
        Block::Paragraph(after),
    ] = &read.blocks[..]
    else {
        panic!("{} blocks", read.blocks.len());
    };
    assert_eq!([before.as_str(), after], ["Before.", "After."]);
    assert_eq!(why.to_string(), "no Mermaid diagram detected");
}

#[test]
fn a_design_that_cant_be_read_is_refused_with_the_systems_words() {
    let test = Test::new();
    let missing = test.project().join("design.md");
    for file in [missing.to_str().unwrap(), ""] {
        let words = fs::read_to_string(file).unwrap_err();
        assert_eq!(
            answer("design", file).unwrap(),
            json!({
                "ok": false,
                "reason": "design",
                "detail": format!("can't read {file}: {words}"),
                "hint": round::FIX_IT,
            })
        );
    }
}

#[test]
fn a_window_that_cant_open_is_refused_with_eframes_words() {
    let error = DesignError::NoWindow(eframe::Error::AppCreation("no screen".into()));
    assert_eq!(
        round::Refusal::from(error).to_json(),
        json!({
            "ok": false,
            "reason": "window",
            "detail": "app creation error: no screen",
            "hint": round::FIX_IT,
        })
    );
}
