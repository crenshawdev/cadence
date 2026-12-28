//! A design in a window of its own: what's read from its file, and how each part draws itself.

use std::{
    fmt, fs, io,
    path::{Path, PathBuf},
};

use eframe::egui::{
    self, Align, CentralPanel, Color32, FontId, Frame, Margin, ScrollArea, TextFormat, Ui,
    text::LayoutJob,
};

use crate::round::{self, FIX_IT, Refusal};

const PAPER: Color32 = Color32::from_rgb(0x16, 0x18, 0x1d);
pub const INK: Color32 = Color32::from_rgb(0xd8, 0xdc, 0xe4);
pub const BRIGHT: Color32 = Color32::from_rgb(0xff, 0xff, 0xff);
pub const CODE: Color32 = Color32::from_rgb(0x8b, 0xd5, 0xca);

/// Why there was no window to look at.
#[derive(Debug)]
pub enum DesignError {
    Unreadable { file: PathBuf, error: io::Error },
    NoWindow(eframe::Error),
}

impl fmt::Display for DesignError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            Self::Unreadable { file, error } => {
                write!(f, "can't read {}: {error}", file.display())
            }
            Self::NoWindow(error) => error.fmt(f),
        }
    }
}

impl From<DesignError> for Refusal {
    fn from(error: DesignError) -> Self {
        let reason = match error {
            DesignError::Unreadable { .. } => "design",
            DesignError::NoWindow(_) => "window",
        };
        Self::new(reason, error.to_string(), FIX_IT)
    }
}

/// One part of a design, in the order it's written.
pub enum Block {
    Heading { level: usize, text: String },
    Paragraph(String),
    Point { mark: String, text: String },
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
                    ui.label(styled(text, ui.available_width().min(860.0)));
                });
                ui.add_space(2.0);
            }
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
        let blocks = text.lines().filter_map(Block::read).collect();
        Ok(Self { blocks })
    }

    /// The first heading there is, of any level.
    pub fn title(&self) -> &str {
        let heading = self.blocks.iter().find_map(|block| match block {
            Block::Heading { text, .. } => Some(text.as_str()),
            _ => None,
        });
        heading.unwrap_or("Design")
    }

    /// Opens the window, and comes back once it's closed.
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
