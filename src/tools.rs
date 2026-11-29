//! The tool palette.

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Tool {
    Pencil,
    Brush,
    Eraser,
    Line,
    Rectangle,
    Ellipse,
    Fill,
    Picker,
    Airbrush,
}

impl Tool {
    pub const ALL: [Self; 9] = [
        Self::Pencil,
        Self::Brush,
        Self::Eraser,
        Self::Line,
        Self::Rectangle,
        Self::Ellipse,
        Self::Fill,
        Self::Picker,
        Self::Airbrush,
    ];

    pub fn name(self) -> &'static str {
        match self {
            Self::Pencil => "Pencil",
            Self::Brush => "Brush",
            Self::Eraser => "Eraser",
            Self::Line => "Line",
            Self::Rectangle => "Rectangle",
            Self::Ellipse => "Ellipse",
            Self::Fill => "Fill",
            Self::Picker => "Eyedropper",
            Self::Airbrush => "Airbrush",
        }
    }

    pub fn shortcut(self) -> egui::Key {
        match self {
            Self::Pencil => egui::Key::P,
            Self::Brush => egui::Key::B,
            Self::Eraser => egui::Key::E,
            Self::Line => egui::Key::L,
            Self::Rectangle => egui::Key::R,
            Self::Ellipse => egui::Key::O,
            Self::Fill => egui::Key::F,
            Self::Picker => egui::Key::I,
            Self::Airbrush => egui::Key::A,
        }
    }

    pub fn shortcut_label(self) -> &'static str {
        match self {
            Self::Pencil => "P",
            Self::Brush => "B",
            Self::Eraser => "E",
            Self::Line => "L",
            Self::Rectangle => "R",
            Self::Ellipse => "O",
            Self::Fill => "F",
            Self::Picker => "I",
            Self::Airbrush => "A",
        }
    }

    pub fn hint(self) -> &'static str {
        match self {
            Self::Pencil => "Drag to draw a crisp one-pixel line.",
            Self::Brush => "Drag to paint with a soft round brush.",
            Self::Eraser => "Drag to erase to the secondary color.",
            Self::Line => "Drag to draw a straight line. Hold Shift for 45° steps.",
            Self::Rectangle => "Drag to draw a rectangle. Hold Shift for a square.",
            Self::Ellipse => "Drag to draw an ellipse. Hold Shift for a circle.",
            Self::Fill => "Click a region to fill it. Right-click uses the secondary color.",
            Self::Picker => "Click to pick a color. Right-click sets the secondary color.",
            Self::Airbrush => "Hold to spray a soft cloud of paint.",
        }
    }

    pub fn uses_size(self) -> bool {
        matches!(
            self,
            Self::Brush
                | Self::Eraser
                | Self::Line
                | Self::Rectangle
                | Self::Ellipse
                | Self::Airbrush
        )
    }

    pub fn is_shape(self) -> bool {
        matches!(self, Self::Line | Self::Rectangle | Self::Ellipse)
    }

    pub fn can_fill(self) -> bool {
        matches!(self, Self::Rectangle | Self::Ellipse)
    }

    pub fn from_shortcut(key: egui::Key) -> Option<Self> {
        Self::ALL.into_iter().find(|tool| tool.shortcut() == key)
    }

    pub fn icon(self) -> crate::icons::Icon {
        use crate::icons::Icon;
        match self {
            Self::Pencil => Icon::Pencil,
            Self::Brush => Icon::Brush,
            Self::Eraser => Icon::Eraser,
            Self::Line => Icon::Line,
            Self::Rectangle => Icon::Rectangle,
            Self::Ellipse => Icon::Ellipse,
            Self::Fill => Icon::Fill,
            Self::Picker => Icon::Picker,
            Self::Airbrush => Icon::Airbrush,
        }
    }
}
