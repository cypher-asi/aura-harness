//! The banner's widest size: the figlet "Sub-Zero" style, five rows of
//! slanted `/\ \` strokes with an `_` top bar and a `\/_/` shadow.
//!
//! The style is figlet's Sub-Zero font, by the ASCII artist "Sub-Zero".
//! Its `.flf` file carries no license, so none of its data is copied
//! here. The glyphs of `w`, `i`, `l`, `d`, `e`, `r`, `o` and the space are
//! taken from the user's "wilder world" sample; every other character a
//! slug can hold (`a-z`, `0-9`, `-`) was drawn by hand with the same
//! strokes.
//!
//! ## Kerning
//!
//! Each glyph carries its own trailing blank columns, as figlet's
//! full-width layout lays them out, so glyphs are joined row by row with
//! nothing between them and each row's trailing blanks cut. That gives
//! the sample exactly. Most letters take 11 columns, `i` and `1` 7, `m`
//! and `w` 13 and 14.

/// Rows of every glyph.
pub(super) const ROWS: usize = 5;

/// One glyph: its rows, top first, all as wide as the glyph.
type Glyph = [&'static str; ROWS];

/// Every glyph, by the character it draws.
const GLYPHS: &[(char, Glyph)] = &[
    (
        'a',
        [
            r#" ______    "#,
            r#"/\  __ \   "#,
            r#"\ \  __ \  "#,
            r#" \ \_\ \_\ "#,
            r#"  \/_/\/_/ "#,
        ],
    ),
    (
        'b',
        [
            r#" ______    "#,
            r#"/\  == \   "#,
            r#"\ \  __<   "#,
            r#" \ \_____\ "#,
            r#"  \/_____/ "#,
        ],
    ),
    (
        'c',
        [
            r#" ______    "#,
            r#"/\  ___\   "#,
            r#"\ \ \____  "#,
            r#" \ \_____\ "#,
            r#"  \/_____/ "#,
        ],
    ),
    (
        'd',
        [
            r#" _____    "#,
            r#"/\  __-.  "#,
            r#"\ \ \/\ \ "#,
            r#" \ \____- "#,
            r#"  \/____/ "#,
        ],
    ),
    (
        'e',
        [
            r#" ______    "#,
            r#"/\  ___\   "#,
            r#"\ \  __\   "#,
            r#" \ \_____\ "#,
            r#"  \/_____/ "#,
        ],
    ),
    (
        'f',
        [
            r#" ______    "#,
            r#"/\  ___\   "#,
            r#"\ \  __\   "#,
            r#" \ \_\     "#,
            r#"  \/_/     "#,
        ],
    ),
    (
        'g',
        [
            r#" ______    "#,
            r#"/\  ___\   "#,
            r#"\ \ \__ \  "#,
            r#" \ \_____\ "#,
            r#"  \/_____/ "#,
        ],
    ),
    (
        'h',
        [
            r#" __  __    "#,
            r#"/\ \_\ \   "#,
            r#"\ \  __ \  "#,
            r#" \ \_\ \_\ "#,
            r#"  \/_/\/_/ "#,
        ],
    ),
    (
        'i',
        [
            r#" __    "#,
            r#"/\ \   "#,
            r#"\ \ \  "#,
            r#" \ \_\ "#,
            r#"  \/_/ "#,
        ],
    ),
    (
        'j',
        [
            r#"   __    "#,
            r#"  /\ \   "#,
            r#" _\_\ \  "#,
            r#"/\_____\ "#,
            r#"\/_____/ "#,
        ],
    ),
    (
        'k',
        [
            r#" __  __    "#,
            r#"/\ \/ /    "#,
            r#"\ \  _"-.  "#,
            r#" \ \_\ \_\ "#,
            r#"  \/_/\/_/ "#,
        ],
    ),
    (
        'l',
        [
            r#" __        "#,
            r#"/\ \       "#,
            r#"\ \ \____  "#,
            r#" \ \_____\ "#,
            r#"  \/_____/ "#,
        ],
    ),
    (
        'm',
        [
            r#" __    __    "#,
            r#"/\ "-./  \   "#,
            r#"\ \ \-./\ \  "#,
            r#" \ \_\ \ \_\ "#,
            r#"  \/_/  \/_/ "#,
        ],
    ),
    (
        'n',
        [
            r#" __   __    "#,
            r#"/\ "-.\ \   "#,
            r#"\ \ \-.  \  "#,
            r#" \ \_\\"\_\ "#,
            r#"  \/_/ \/_/ "#,
        ],
    ),
    (
        'o',
        [
            r#" ______    "#,
            r#"/\  __ \   "#,
            r#"\ \ \/\ \  "#,
            r#" \ \_____\ "#,
            r#"  \/_____/ "#,
        ],
    ),
    (
        'p',
        [
            r#" ______    "#,
            r#"/\  == \   "#,
            r#"\ \  _-/   "#,
            r#" \ \_\     "#,
            r#"  \/_/     "#,
        ],
    ),
    (
        'q',
        [
            r#" ______    "#,
            r#"/\  __ \   "#,
            r#"\ \ \/\_\  "#,
            r#" \ \___\_\ "#,
            r#"  \/___/_/ "#,
        ],
    ),
    (
        'r',
        [
            r#" ______    "#,
            r#"/\  == \   "#,
            r#"\ \  __<   "#,
            r#" \ \_\ \_\ "#,
            r#"  \/_/ /_/ "#,
        ],
    ),
    (
        's',
        [
            r#" ______    "#,
            r#"/\  ___\   "#,
            r#"\ \___  \  "#,
            r#" \/\_____\ "#,
            r#"  \/_____/ "#,
        ],
    ),
    (
        't',
        [
            r#" ______  "#,
            r#"/\__  _\ "#,
            r#"\/_/\ \/ "#,
            r#"   \ \_\ "#,
            r#"    \/_/ "#,
        ],
    ),
    (
        'u',
        [
            r#" __  __    "#,
            r#"/\ \/\ \   "#,
            r#"\ \ \_\ \  "#,
            r#" \ \_____\ "#,
            r#"  \/_____/ "#,
        ],
    ),
    (
        'v',
        [
            r#" __   __  "#,
            r#"/\ \ / /  "#,
            r#"\ \ \'/   "#,
            r#" \ \__|   "#,
            r#"  \/_/    "#,
        ],
    ),
    (
        'w',
        [
            r#" __     __    "#,
            r#"/\ \  _ \ \   "#,
            r#"\ \ \/ ".\ \  "#,
            r#" \ \__/".~\_\ "#,
            r#"  \/_/   \/_/ "#,
        ],
    ),
    (
        'x',
        [
            r#" __  __    "#,
            r#"/\_\_\_\   "#,
            r#"\/_/\_\/_  "#,
            r#"  /\_\/\_\ "#,
            r#"  \/_/\/_/ "#,
        ],
    ),
    (
        'y',
        [
            r#" __  __    "#,
            r#"/\ \_\ \   "#,
            r#"\ \____ \  "#,
            r#" \/\_____\ "#,
            r#"  \/_____/ "#,
        ],
    ),
    (
        'z',
        [
            r#" ______    "#,
            r#"/\___  \   "#,
            r#"\/_/  /__  "#,
            r#"  /\_____\ "#,
            r#"  \/_____/ "#,
        ],
    ),
    (
        '0',
        [
            r#" ______    "#,
            r#"/\  __ \   "#,
            r#"\ \ \.\ \  "#,
            r#" \ \_____\ "#,
            r#"  \/_____/ "#,
        ],
    ),
    (
        '1',
        [
            r#" __    "#,
            r#"/\_\   "#,
            r#"\/\ \  "#,
            r#" \ \_\ "#,
            r#"  \/_/ "#,
        ],
    ),
    (
        '2',
        [
            r#" ______    "#,
            r#"/\___  \   "#,
            r#"\/_/ __/_  "#,
            r#"  /\_____\ "#,
            r#"  \/_____/ "#,
        ],
    ),
    (
        '3',
        [
            r#" ______    "#,
            r#"/\___  \   "#,
            r#"\/_/__  \  "#,
            r#"  /\_____\ "#,
            r#"  \/_____/ "#,
        ],
    ),
    (
        '4',
        [
            r#" __ __     "#,
            r#"/\ \\ \    "#,
            r#"\ \__  \   "#,
            r#" \/_/\__\  "#,
            r#"    \/__/  "#,
        ],
    ),
    (
        '5',
        [
            r#" ______    "#,
            r#"/\  ___\   "#,
            r#"\ \___ "\  "#,
            r#" \/\_____\ "#,
            r#"  \/_____/ "#,
        ],
    ),
    (
        '6',
        [
            r#" ______    "#,
            r#"/\  ___\   "#,
            r#"\ \  __ \  "#,
            r#" \ \_____\ "#,
            r#"  \/_____/ "#,
        ],
    ),
    (
        '7',
        [
            r#" ______    "#,
            r#"/\___  \   "#,
            r#"\/_/ / /   "#,
            r#"   / /_/   "#,
            r#"   \/_/    "#,
        ],
    ),
    (
        '8',
        [
            r#" ______    "#,
            r#"/\  __ \   "#,
            r#"\ \  __ \  "#,
            r#" \ \_____\ "#,
            r#"  \/_____/ "#,
        ],
    ),
    (
        '9',
        [
            r#" ______    "#,
            r#"/\  __ \   "#,
            r#"\ \___  \  "#,
            r#" \/\_____\ "#,
            r#"  \/_____/ "#,
        ],
    ),
    (
        '-',
        [
            r#"         "#,
            r#" ______  "#,
            r#"/\_____\ "#,
            r#"\/_____/ "#,
            r#"         "#,
        ],
    ),
    (' ', [r#"   "#, r#"   "#, r#"   "#, r#"   "#, r#"   "#]),
];

/// The glyph of `c`, in either case; `None` for one the font lacks.
fn glyph(c: char) -> Option<&'static Glyph> {
    let c = c.to_ascii_lowercase();
    GLYPHS
        .iter()
        .find(|(known, _)| *known == c)
        .map(|(_, glyph)| glyph)
}

/// Whether the font draws every character of `text`.
pub(super) fn draws(text: &str) -> bool {
    !text.is_empty() && text.chars().all(|c| glyph(c).is_some())
}

/// `text` drawn, a string per row, each row's trailing blanks cut. `None`
/// when the font lacks one of its characters.
pub(super) fn render(text: &str) -> Option<Vec<String>> {
    let glyphs: Vec<&Glyph> = text.chars().map(glyph).collect::<Option<_>>()?;
    let rows = (0..ROWS)
        .map(|row| {
            let joined: String = glyphs.iter().map(|glyph| glyph[row]).collect();
            joined.trim_end().to_string()
        })
        .collect();
    Some(rows)
}

/// Columns `text` takes drawn: its widest row. `None` when the font lacks
/// one of its characters.
pub(super) fn width(text: &str) -> Option<usize> {
    render(text).map(|rows| {
        rows.iter()
            .map(|row| row.chars().count())
            .max()
            .unwrap_or(0)
    })
}

#[cfg(test)]
pub(super) fn glyphs() -> &'static [(char, Glyph)] {
    GLYPHS
}
