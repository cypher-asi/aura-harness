//! SVG path data turned into absolute segments: moves, lines, cubic
//! curves and closes, which any 2D library fills directly.
//!
//! Every command of the SVG grammar is read, absolute and relative:
//! `M L H V C S Q T A Z`, with a command's arguments repeated without
//! the letter and numbers packed the way SVG tools write them (`1.5.5`
//! is `1.5` then `.5`, `-1-2` is `-1` then `-2`). Quadratic curves become
//! cubics and arcs become cubics of a quarter turn at most, so the result
//! has four kinds of segment only.

use super::arc;
use thiserror::Error;

/// A point on an icon's grid.
#[derive(Debug, Clone, Copy, PartialEq, Default, serde::Serialize, serde::Deserialize)]
pub struct Point {
    pub x: f32,
    pub y: f32,
}

impl Point {
    #[must_use]
    pub const fn new(x: f32, y: f32) -> Self {
        Self { x, y }
    }

    /// `self` mirrored through `center`: where a smooth curve's first
    /// control point is, from the last curve's second one.
    fn mirrored(self, center: Self) -> Self {
        Self::new(2.0 * center.x - self.x, 2.0 * center.y - self.y)
    }

    /// The point `share` of the way from `self` to `to`.
    fn toward(self, to: Self, share: f32) -> Self {
        Self::new(
            self.x + (to.x - self.x) * share,
            self.y + (to.y - self.y) * share,
        )
    }
}

/// One step of an outline, in absolute coordinates.
#[derive(Debug, Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Segment {
    /// Start a new subpath here.
    MoveTo(Point),
    /// A straight line to the point.
    LineTo(Point),
    /// A cubic curve through two control points to the last one.
    CubicTo(Point, Point, Point),
    /// A line back to where the subpath started, closing it.
    Close,
}

/// Why path data could not be read.
#[derive(Debug, Clone, PartialEq, Eq, Error, serde::Serialize, serde::Deserialize)]
pub enum PathError {
    #[error("unexpected `{found}` at byte {at} of the path data")]
    Unexpected { found: char, at: usize },
    #[error("a number was expected at byte {at} of the path data")]
    Number { at: usize },
    #[error("path data must start with a move, not `{found}`")]
    NoMove { found: char },
}

/// The segments `data` draws.
///
/// # Errors
///
/// [`PathError`] when `data` is not SVG path data.
pub fn parse(data: &str) -> Result<Vec<Segment>, PathError> {
    let mut parser = Parser {
        lexer: Lexer {
            bytes: data.as_bytes(),
            at: 0,
        },
        out: Vec::new(),
        pen: Point::default(),
        start: Point::default(),
        cubic_control: None,
        quad_control: None,
    };
    let mut repeat = None;
    while let Some(byte) = parser.lexer.peek() {
        let command = if byte.is_ascii_alphabetic() {
            parser.lexer.at += 1;
            byte
        } else {
            repeat.ok_or(PathError::Unexpected {
                found: char::from(byte),
                at: parser.lexer.at,
            })?
        };
        if parser.out.is_empty() && !matches!(command, b'M' | b'm') {
            return Err(PathError::NoMove {
                found: char::from(command),
            });
        }
        parser.command(command)?;
        // Numbers after a move are lines; nothing may follow a close.
        repeat = match command {
            b'M' => Some(b'L'),
            b'm' => Some(b'l'),
            b'Z' | b'z' => None,
            other => Some(other),
        };
    }
    Ok(parser.out)
}

/// Reads numbers and command letters out of path data.
struct Lexer<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl Lexer<'_> {
    /// The next byte that is not a separator, left unread.
    fn peek(&mut self) -> Option<u8> {
        while let Some(&byte) = self.bytes.get(self.at) {
            if !matches!(byte, b' ' | b'\t' | b'\n' | b'\r' | b',') {
                return Some(byte);
            }
            self.at += 1;
        }
        None
    }

    fn digits(&mut self) -> usize {
        let from = self.at;
        while self.bytes.get(self.at).is_some_and(u8::is_ascii_digit) {
            self.at += 1;
        }
        self.at - from
    }

    fn number(&mut self) -> Result<f32, PathError> {
        self.peek();
        let from = self.at;
        let error = PathError::Number { at: from };
        if matches!(self.bytes.get(self.at), Some(b'-' | b'+')) {
            self.at += 1;
        }
        let mut digits = self.digits();
        if self.bytes.get(self.at) == Some(&b'.') {
            self.at += 1;
            digits += self.digits();
        }
        if digits == 0 {
            return Err(error);
        }
        if matches!(self.bytes.get(self.at), Some(b'e' | b'E')) {
            let mark = self.at;
            self.at += 1;
            if matches!(self.bytes.get(self.at), Some(b'-' | b'+')) {
                self.at += 1;
            }
            if self.digits() == 0 {
                self.at = mark;
            }
        }
        let text = self.bytes.get(from..self.at).ok_or(error.clone())?;
        std::str::from_utf8(text)
            .ok()
            .and_then(|text| text.parse().ok())
            .ok_or(error)
    }

    /// An arc's flag, which is one digit and may run into what follows.
    fn flag(&mut self) -> Result<bool, PathError> {
        let at = self.at;
        match self.peek() {
            Some(b'0') => {
                self.at += 1;
                Ok(false)
            }
            Some(b'1') => {
                self.at += 1;
                Ok(true)
            }
            _ => Err(PathError::Number { at }),
        }
    }
}

struct Parser<'a> {
    lexer: Lexer<'a>,
    out: Vec<Segment>,
    /// Where the path is
    pen: Point,
    /// Where the subpath started, where a close goes back to
    start: Point,
    /// The last cubic curve's second control point, while the last
    /// command drew one
    cubic_control: Option<Point>,
    /// The last quadratic curve's control point, while the last command
    /// drew one
    quad_control: Option<Point>,
}

impl Parser<'_> {
    fn command(&mut self, command: u8) -> Result<(), PathError> {
        let base = if command.is_ascii_lowercase() {
            self.pen
        } else {
            Point::default()
        };
        let cubic = self.cubic_control.take().unwrap_or(self.pen);
        let quad = self.quad_control.take().unwrap_or(self.pen);
        match command.to_ascii_uppercase() {
            b'M' => {
                let to = self.point(base)?;
                self.out.push(Segment::MoveTo(to));
                (self.pen, self.start) = (to, to);
            }
            b'L' => {
                let to = self.point(base)?;
                self.line(to);
            }
            b'H' => {
                let x = base.x + self.lexer.number()?;
                self.line(Point::new(x, self.pen.y));
            }
            b'V' => {
                let y = base.y + self.lexer.number()?;
                self.line(Point::new(self.pen.x, y));
            }
            b'C' | b'S' | b'Q' | b'T' => self.curve(command, base, (cubic, quad))?,
            b'A' => self.arc(base)?,
            b'Z' => {
                self.out.push(Segment::Close);
                self.pen = self.start;
            }
            _ => {
                return Err(PathError::Unexpected {
                    found: char::from(command),
                    at: self.lexer.at - 1,
                })
            }
        }
        Ok(())
    }

    /// A curve command; `cubic` and `quad` are the last curve's control
    /// points, or the pen when the last command drew no such curve.
    fn curve(
        &mut self,
        command: u8,
        base: Point,
        (cubic, quad): (Point, Point),
    ) -> Result<(), PathError> {
        match command.to_ascii_uppercase() {
            b'C' => {
                let (first, second) = (self.point(base)?, self.point(base)?);
                let to = self.point(base)?;
                self.cubic(first, second, to);
            }
            b'S' => {
                let (second, to) = (self.point(base)?, self.point(base)?);
                self.cubic(cubic.mirrored(self.pen), second, to);
            }
            b'Q' => {
                let (control, to) = (self.point(base)?, self.point(base)?);
                self.quad(control, to);
            }
            _ => {
                let to = self.point(base)?;
                self.quad(quad.mirrored(self.pen), to);
            }
        }
        Ok(())
    }

    fn point(&mut self, base: Point) -> Result<Point, PathError> {
        let x = self.lexer.number()?;
        let y = self.lexer.number()?;
        Ok(Point::new(base.x + x, base.y + y))
    }

    fn line(&mut self, to: Point) {
        self.out.push(Segment::LineTo(to));
        self.pen = to;
    }

    fn cubic(&mut self, first: Point, second: Point, to: Point) {
        self.out.push(Segment::CubicTo(first, second, to));
        self.pen = to;
        self.cubic_control = Some(second);
    }

    /// A quadratic curve, as the cubic that draws exactly the same curve.
    fn quad(&mut self, control: Point, to: Point) {
        let first = self.pen.toward(control, 2.0 / 3.0);
        let second = to.toward(control, 2.0 / 3.0);
        self.out.push(Segment::CubicTo(first, second, to));
        self.pen = to;
        self.quad_control = Some(control);
    }

    fn arc(&mut self, base: Point) -> Result<(), PathError> {
        let radii = (self.lexer.number()?, self.lexer.number()?);
        let rotation = self.lexer.number()?;
        let (large, sweep) = (self.lexer.flag()?, self.lexer.flag()?);
        let to = self.point(base)?;
        let shape = arc::Arc {
            from: self.pen,
            to,
            radii,
            rotation,
            large,
            sweep,
        };
        match shape.cubics() {
            Some(cubics) => {
                for [first, second, end] in cubics {
                    self.out.push(Segment::CubicTo(first, second, end));
                }
            }
            // No radius: SVG draws a straight line.
            None if self.pen != to => self.out.push(Segment::LineTo(to)),
            None => {}
        }
        self.pen = to;
        Ok(())
    }
}
