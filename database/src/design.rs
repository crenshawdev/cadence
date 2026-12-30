//! A design in a window of its own: what's read from its file, and how each part draws itself.

use std::{
    env, fmt, fs, io, iter,
    path::{Path, PathBuf},
    process::Command,
    sync::Arc,
    time::Duration,
};

use eframe::egui::{
    self, Align, CentralPanel, Color32, FontId, Frame, Image, Margin, ScrollArea, TextFormat, Ui,
    Vec2, text::LayoutJob,
};
use merman::{
    OperationControl, RenderError, Renderer, SvgRequest,
    svg::SvgPipeline,
    theme::{Appearance, BuiltinPreset, ThemeSelection},
};
use serde::Deserialize;
use serde_json::json;

use crate::{
    program::first_line,
    round::{self, FIX_IT, Refusal},
};

const PAPER: Color32 = Color32::from_rgb(0x16, 0x18, 0x1d);
pub const INK: Color32 = Color32::from_rgb(0xd8, 0xdc, 0xe4);
pub const BRIGHT: Color32 = Color32::from_rgb(0xff, 0xff, 0xff);
pub const CODE: Color32 = Color32::from_rgb(0x8b, 0xd5, 0xca);

/// Why there was no window to look at.
#[derive(Debug)]
pub enum DesignError {
    Unreadable {
        file: PathBuf,
        error: io::Error,
    },
    NoWindow(eframe::Error),
    NotWritten {
        file: PathBuf,
        error: io::Error,
    },
    /// The window we started didn't open, and this is what's known about why.
    NotOpened(String),
}

impl fmt::Display for DesignError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Unreadable { file, error } => {
                write!(f, "can't read {}: {error}", file.display())
            }
            Self::NoWindow(error) => error.fmt(f),
            Self::NotWritten { file, error } => {
                write!(f, "can't write {}: {error}", file.display())
            }
            Self::NotOpened(why) => why.fmt(f),
        }
    }
}

impl From<DesignError> for Refusal {
    fn from(error: DesignError) -> Self {
        let reason = match error {
            DesignError::Unreadable { .. } | DesignError::NotWritten { .. } => "design",
            DesignError::NoWindow(_) | DesignError::NotOpened(_) => "window",
        };
        Self::new(reason, error.to_string(), FIX_IT)
    }
}

/// What the window's program says once it's open, or in place of opening.
#[derive(Deserialize)]
struct Said {
    ok: bool,
    detail: Option<String>,
}

/// Longer than this and the window isn't coming.
const OPENING: Duration = Duration::from_secs(30);

/// Have this same program open the file in a window, which stays up by itself from there.
pub fn open(file: &Path) -> Result<(), DesignError> {
    let not_started = |error: io::Error| DesignError::NotOpened(error.to_string());
    let mut command = Command::new(env::current_exe().map_err(not_started)?);
    command.arg("design").arg(file);
    let Some(line) = first_line(&mut command, OPENING).map_err(not_started)? else {
        let why = "the window didn't open within 30 seconds";
        return Err(DesignError::NotOpened(why.to_owned()));
    };
    let said = serde_json::from_str::<Said>(&line).ok();
    if said.as_ref().is_some_and(|said| said.ok) {
        return Ok(());
    }
    let why = said.and_then(|said| said.detail);
    let why = why.unwrap_or_else(|| "the window closed without saying why".to_owned());
    Err(DesignError::NotOpened(why))
}

/// A stretch of a design's text.
enum Part<'a> {
    Line(&'a str),
    /// What's inside a Mermaid block.
    Mermaid(String),
}

fn parts(text: &str) -> impl Iterator<Item = Part<'_>> {
    let mut lines = text.lines();
    iter::from_fn(move || {
        let line = lines.next()?;
        if !line.starts_with("```mermaid") {
            return Some(Part::Line(line));
        }
        let inside = lines.by_ref().take_while(|one| !one.starts_with("```"));
        Some(Part::Mermaid(inside.collect::<Vec<_>>().join("\n")))
    })
}

/// One Mermaid block, drawn or not.
pub struct Diagram {
    /// egui keeps a loaded picture under its name, so no two can share one.
    name: String,
    /// The picture, or why merman wouldn't make one.
    pub drawn: Result<Arc<[u8]>, RenderError>,
}

impl Diagram {
    fn draw(number: usize, source: &str) -> Self {
        let theme = ThemeSelection::preset(BuiltinPreset::Studio, Some(Appearance::Dark));
        let mut request = SvgRequest::default().with_native_theme(theme);
        request.pipeline = Some(SvgPipeline::resvg_safe());
        let drawn = Renderer::new().render_svg_with(source, request, OperationControl::new());
        Self {
            name: format!("bytes://diagram-{number}.svg"),
            drawn: drawn.map(|svg| svg.svg().as_bytes().into()),
        }
    }

    fn show(&self, ui: &mut Ui) {
        let picture = match &self.drawn {
            Ok(picture) => egui::load::Bytes::Shared(picture.clone()),
            Err(why) => return say_why_not(ui, why),
        };
        ui.add_space(8.0);
        let image = Image::from_bytes(self.name.clone(), picture).fit_to_original_size(1.0);
        // the narrower of where it goes and the window itself
        let room = ui
            .max_rect()
            .width()
            .min(ui.ctx().content_rect().width() - 60.0);
        match image.load_for_size(ui.ctx(), Vec2::INFINITY) {
            Ok(loaded) => {
                // no size yet only while it's still loading, so any stand-in will do
                let size = loaded.size().unwrap_or(egui::vec2(600.0, 300.0));
                ui.add(image.fit_to_exact_size(shown_size(size, room)));
            }
            Err(why) => say_why_not(ui, &why),
        }
        ui.add_space(8.0);
    }
}

/// A picture at the size we like it, smaller when the room is, and never bigger.
pub fn shown_size(picture: Vec2, room: f32) -> Vec2 {
    let own = picture * 0.85;
    own * (room / own.x).min(1.0)
}

/// What goes where a diagram would have been.
fn say_why_not(ui: &mut Ui, why: &dyn fmt::Display) {
    let words = format!("The diagram can't be drawn: {why}");
    ui.colored_label(Color32::LIGHT_RED, words);
}

/// One part of a design, in the order it's written.
pub enum Block {
    Heading { level: usize, text: String },
    Paragraph(String),
    Point { mark: String, text: String },
    Diagram(Diagram),
}

impl Block {
    /// What one line of a design is. An empty one is nothing.
    fn read(line: &str) -> Option<Self> {
        let level = line.chars().take_while(|&c| c == '#').count();
        if level > 0 {
            let text = line[level..].trim().to_owned();
            Some(Self::Heading { level, text })
        } else if let Some(text) = line.strip_prefix("- ") {
            let (mark, text) = ("•".to_owned(), text.to_owned());
            Some(Self::Point { mark, text })
        } else if let Some((number, text)) = line.split_once(". ")
            && round::is_number(number)
        {
            let (mark, text) = (format!("{number}."), text.to_owned());
            Some(Self::Point { mark, text })
        } else {
            (!line.trim().is_empty()).then(|| Self::Paragraph(line.to_owned()))
        }
    }

    fn show(&self, ui: &mut Ui) {
        match self {
            Self::Heading { level, text } => {
                let (above, size) = if *level == 1 {
                    (4.0, 20.0)
                } else {
                    (18.0, 16.0)
                };
                ui.add_space(above);
                ui.label(egui::RichText::new(text).size(size).color(BRIGHT));
                ui.add_space(6.0);
            }
            Self::Paragraph(text) => {
                ui.label(styled(text, ui.available_width().min(900.0)));
                ui.add_space(6.0);
            }
            Self::Point { mark, text } => {
                ui.horizontal_top(|ui| {
                    ui.add_space(10.0);
                    ui.add_sized([20.0, 20.0], egui::Label::new(styled(mark, 40.0)));
                    let words = styled(text, ui.available_width().min(860.0));
                    // a label in a row only wraps when it's told to
                    ui.add(egui::Label::new(words).wrap());
                });
                ui.add_space(2.0);
            }
            Self::Diagram(diagram) => diagram.show(ui),
        }
    }
}

/// A line with its **bold** and `code` in it.
pub fn styled(text: &str, width: f32) -> LayoutJob {
    let mut job = LayoutJob::default();
    job.wrap.max_width = width;
    let plain = TextFormat {
        font_id: FontId::proportional(14.0),
        color: INK,
        line_height: Some(20.0),
        valign: Align::Center,
        ..Default::default()
    };
    for (at, part) in text.split("**").enumerate() {
        for (inner, piece) in part.split('`').enumerate() {
            let mut format = plain.clone();
            if at % 2 == 1 {
                format.color = BRIGHT;
            }
            if inner % 2 == 1 {
                format.font_id = FontId::monospace(13.0);
                format.color = CODE;
            }
            job.append(piece, 0.0, format);
        }
    }
    job
}

/// A design once it's read.
pub struct Design {
    pub blocks: Vec<Block>,
}

impl Design {
    pub fn read(file: &Path) -> Result<Self, DesignError> {
        let text = fs::read_to_string(file).map_err(|error| DesignError::Unreadable {
            file: file.to_owned(),
            error,
        })?;
        let mut blocks = Vec::new();
        for part in parts(&text) {
            match part {
                Part::Line(line) => blocks.extend(Block::read(line)),
                Part::Mermaid(source) => {
                    blocks.push(Block::Diagram(Diagram::draw(blocks.len(), &source)));
                }
            }
        }
        Ok(Self { blocks })
    }

    /// The text for where no diagram can be drawn, with a line that says where to see it.
    pub fn without_diagrams(text: &str, file: &Path) -> String {
        let file = file.display();
        let instead = format!("The diagram isn't shown here. It's in {file} on your computer.");
        let lines = parts(text).map(|part| match part {
            Part::Line(line) => line,
            Part::Mermaid(_) => &instead,
        });
        lines.collect::<Vec<_>>().join("\n")
    }

    /// The first heading there is, of any level.
    pub fn title(&self) -> &str {
        let heading = self.blocks.iter().find_map(|block| match block {
            Block::Heading { text, .. } => Some(text.as_str()),
            _ => None,
        });
        heading.unwrap_or("Design")
    }

    /// Opens the window, prints that it's open, and only comes back once you've closed it.
    pub fn show(self) -> Result<(), DesignError> {
        let options = eframe::NativeOptions {
            viewport: egui::ViewportBuilder::default().with_inner_size([1180.0, 900.0]),
            ..Default::default()
        };
        let title = self.title().to_owned();
        eframe::run_native(
            &title,
            options,
            Box::new(move |made| {
                // eframe only gets here once it has something to draw on, so now it's true
                println!("{}", json!({"ok": true}));
                egui_extras::install_image_loaders(&made.egui_ctx);
                made.egui_ctx.set_theme(egui::Theme::Dark);
                Ok(Box::new(self))
            }),
        )
        .map_err(DesignError::NoWindow)
    }
}

impl eframe::App for Design {
    fn ui(&mut self, ui: &mut Ui, _: &mut eframe::Frame) {
        if ui.input(|input| input.key_pressed(egui::Key::Escape)) {
            ui.ctx().send_viewport_cmd(egui::ViewportCommand::Close);
        }
        let paper = Frame::default().fill(PAPER).inner_margin(Margin::same(28));
        CentralPanel::default().frame(paper).show(ui, |ui| {
            ScrollArea::vertical().auto_shrink(false).show(ui, |ui| {
                self.blocks.iter().for_each(|block| block.show(ui));
            });
        });
    }
}
