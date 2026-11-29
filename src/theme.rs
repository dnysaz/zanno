use crossterm::style::Color;

/// Colors are taken from VS Code's Dark+ / Light+ defaults.
#[derive(Clone, Copy, Debug)]
pub struct Theme {
    pub name: &'static str,
    pub bg: Color,
    pub fg: Color,
    pub line_number: Color,
    pub status_bg: Color,
    pub status_fg: Color,
    pub selection_bg: Color,
    pub selection_fg: Color,
    pub match_bg: Color,
    pub match_fg: Color,
    pub current_match_bg: Color,
    pub current_match_fg: Color,
    pub message_bg: Color,
    pub message_fg: Color,
    pub keyword: Color,
    pub string: Color,
    pub comment: Color,
    pub number: Color,
    pub ty: Color,
    pub function: Color,
    pub preprocessor: Color,
    pub operator: Color,
    pub constant: Color,
}

impl Theme {
    pub fn named(name: &str) -> Self {
        if name.eq_ignore_ascii_case("light") {
            Self {
                name: "light",
                bg: Color::White,
                fg: Color::Black,
                line_number: Color::Rgb {
                    r: 37,
                    g: 123,
                    b: 156,
                },
                status_bg: Color::Rgb {
                    r: 0,
                    g: 122,
                    b: 204,
                },
                status_fg: Color::White,
                selection_bg: Color::Rgb {
                    r: 181,
                    g: 215,
                    b: 255,
                },
                selection_fg: Color::Black,
                match_bg: Color::Rgb {
                    r: 255,
                    g: 216,
                    b: 102,
                },
                match_fg: Color::Black,
                current_match_bg: Color::Rgb {
                    r: 255,
                    g: 176,
                    b: 0,
                },
                current_match_fg: Color::Black,
                message_bg: Color::Rgb {
                    r: 235,
                    g: 235,
                    b: 235,
                },
                message_fg: Color::Black,
                keyword: Color::Blue,
                string: Color::Rgb {
                    r: 163,
                    g: 21,
                    b: 21,
                },
                comment: Color::Rgb { r: 0, g: 128, b: 0 },
                number: Color::Rgb {
                    r: 9,
                    g: 134,
                    b: 88,
                },
                ty: Color::Rgb {
                    r: 38,
                    g: 127,
                    b: 153,
                },
                function: Color::Rgb {
                    r: 121,
                    g: 94,
                    b: 38,
                },
                preprocessor: Color::Rgb {
                    r: 175,
                    g: 0,
                    b: 219,
                },
                operator: Color::Black,
                constant: Color::Blue,
            }
        } else {
            Self {
                name: "dark",
                bg: Color::Rgb {
                    r: 30,
                    g: 30,
                    b: 30,
                },
                fg: Color::Rgb {
                    r: 212,
                    g: 212,
                    b: 212,
                },
                line_number: Color::Rgb {
                    r: 110,
                    g: 118,
                    b: 129,
                },
                status_bg: Color::Rgb {
                    r: 0,
                    g: 122,
                    b: 204,
                },
                status_fg: Color::White,
                selection_bg: Color::Rgb {
                    r: 38,
                    g: 79,
                    b: 120,
                },
                selection_fg: Color::White,
                match_bg: Color::Rgb {
                    r: 128,
                    g: 96,
                    b: 16,
                },
                match_fg: Color::Rgb {
                    r: 255,
                    g: 255,
                    b: 255,
                },
                current_match_bg: Color::Rgb {
                    r: 234,
                    g: 178,
                    b: 0,
                },
                current_match_fg: Color::Rgb {
                    r: 20,
                    g: 20,
                    b: 20,
                },
                message_bg: Color::Rgb {
                    r: 37,
                    g: 37,
                    b: 38,
                },
                message_fg: Color::Rgb {
                    r: 212,
                    g: 212,
                    b: 212,
                },
                keyword: Color::Rgb {
                    r: 86,
                    g: 156,
                    b: 214,
                },
                string: Color::Rgb {
                    r: 206,
                    g: 145,
                    b: 120,
                },
                comment: Color::Rgb {
                    r: 106,
                    g: 153,
                    b: 85,
                },
                number: Color::Rgb {
                    r: 181,
                    g: 206,
                    b: 168,
                },
                ty: Color::Rgb {
                    r: 78,
                    g: 201,
                    b: 176,
                },
                function: Color::Rgb {
                    r: 220,
                    g: 220,
                    b: 170,
                },
                preprocessor: Color::Rgb {
                    r: 197,
                    g: 134,
                    b: 192,
                },
                operator: Color::Rgb {
                    r: 212,
                    g: 212,
                    b: 212,
                },
                constant: Color::Rgb {
                    r: 86,
                    g: 156,
                    b: 214,
                },
            }
        }
    }

    pub fn color_for(&self, kind: crate::highlight::Kind) -> Color {
        use crate::highlight::Kind;
        match kind {
            Kind::Plain => self.fg,
            Kind::Keyword => self.keyword,
            Kind::String => self.string,
            Kind::Comment => self.comment,
            Kind::Number => self.number,
            Kind::Type => self.ty,
            Kind::Function => self.function,
            Kind::Preprocessor => self.preprocessor,
            Kind::Operator => self.operator,
            Kind::Constant => self.constant,
        }
    }

    /// Maps RGB colors to what the terminal can really display.
    pub fn adapted(self, depth: crate::color::Depth) -> Self {
        use crate::color;
        Self {
            name: self.name,
            bg: color::adapt(self.bg, depth),
            fg: color::adapt(self.fg, depth),
            line_number: color::adapt(self.line_number, depth),
            status_bg: color::adapt(self.status_bg, depth),
            status_fg: color::adapt(self.status_fg, depth),
            selection_bg: color::adapt(self.selection_bg, depth),
            selection_fg: color::adapt(self.selection_fg, depth),
            match_bg: color::adapt(self.match_bg, depth),
            match_fg: color::adapt(self.match_fg, depth),
            current_match_bg: color::adapt(self.current_match_bg, depth),
            current_match_fg: color::adapt(self.current_match_fg, depth),
            message_bg: color::adapt(self.message_bg, depth),
            message_fg: color::adapt(self.message_fg, depth),
            keyword: color::adapt(self.keyword, depth),
            string: color::adapt(self.string, depth),
            comment: color::adapt(self.comment, depth),
            number: color::adapt(self.number, depth),
            ty: color::adapt(self.ty, depth),
            function: color::adapt(self.function, depth),
            preprocessor: color::adapt(self.preprocessor, depth),
            operator: color::adapt(self.operator, depth),
            constant: color::adapt(self.constant, depth),
        }
    }
}
