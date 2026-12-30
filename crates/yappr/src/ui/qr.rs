//! The pairing code as a picture, for phones.

use super::theme::Theme;
use gpui_kit::{prelude::*, *};
use qrcode::{Color, EcLevel, QrCode};

/// Pixels per square. Whole ones, or the edges would blur.
const SQUARE: usize = 4;
/// The empty edge that scanners need, in squares.
const QUIET: usize = 4;

/// Dark squares next to each other: their line, the first one, and how many.
type Run = (usize, usize, usize);

/// All of them, and how many squares a side has.
fn runs(words: &str) -> Option<(Vec<Run>, usize)> {
    let code = QrCode::with_error_correction_level(words, EcLevel::L).ok()?;
    let side = code.width();
    let squares = code.into_colors();
    let mut runs: Vec<Run> = Vec::new();
    for (at, _) in squares
        .iter()
        .enumerate()
        .filter(|(_, c)| **c == Color::Dark)
    {
        let (line, column) = (at / side, at % side);
        match runs.last_mut() {
            Some((l, first, long)) if *l == line && *first + *long == column => *long += 1,
            _ => runs.push((line, column, 1)),
        }
    }
    Some((runs, side))
}

/// Dark on light in both themes, because not every scanner reads it the other
/// way round. Nothing if there is no code.
pub fn qr(words: &str, t: &Theme) -> Option<Div> {
    let (runs, side) = runs(words)?;
    let whole = px(((side + 2 * QUIET) * SQUARE) as f32);
    let ink = t.pill;
    let picture = canvas(
        |_, _, _| {},
        move |bounds, (), window, _| {
            let at = |n: usize| px(((n + QUIET) * SQUARE) as f32);
            for (line, first, long) in runs {
                let place = bounds.origin + point(at(first), at(line));
                let size = size(px((long * SQUARE) as f32), px(SQUARE as f32));
                window.paint_quad(fill(Bounds::new(place, size), ink));
            }
        },
    )
    .size_full();
    Some(
        div()
            .flex_none()
            .size(whole)
            .rounded(px(20.))
            .overflow_hidden()
            .bg(t.on_pill)
            .child(picture),
    )
}

#[cfg(test)]
mod tests {
    use super::{QUIET, SQUARE, runs};
    use qrcode::{Color, EcLevel, QrCode};

    #[test]
    fn the_picture_has_every_dark_square_once() {
        let words = "yappr://192.168.178.120:7411/d3on-2nJY-fqwQ-m5aH-U4r7-dQfY-3Fk9-abcd-efgh-ijkm-nopq-rstu-vwxy";
        let (runs, side) = runs(words).unwrap();
        let code = QrCode::with_error_correction_level(words, EcLevel::L).unwrap();
        let dark = code
            .to_colors()
            .iter()
            .filter(|c| **c == Color::Dark)
            .count();
        assert_eq!(runs.iter().map(|r| r.2).sum::<usize>(), dark);
        assert!(
            runs.iter()
                .all(|(l, first, long)| *l < side && first + long <= side)
        );
        // It has to fit next to the words.
        assert!((side + 2 * QUIET) * SQUARE <= 230, "{side}");
    }
}
