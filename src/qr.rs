//! QR matrix, SVG and terminal rendering.

use qrcode::{Color, EcLevel, QrCode};

/// The quiet zone around the code, in modules.
const BORDER: usize = 2;

/// The module matrix, dark = true. Includes the quiet zone.
pub fn qr_matrix(data: &str) -> Option<Vec<Vec<bool>>> {
    let code = QrCode::with_error_correction_level(data.as_bytes(), EcLevel::M).ok()?;
    let colors = code.to_colors();
    let n = code.width();
    let mut matrix = vec![vec![false; n + BORDER * 2]; n + BORDER * 2];
    for y in 0..n {
        for x in 0..n {
            matrix[y + BORDER][x + BORDER] = colors[y * n + x] == Color::Dark;
        }
    }
    Some(matrix)
}

/// An SVG of the code, with adjacent modules merged into single rectangles.
pub fn qr_svg(data: &str, box_size: u32) -> Option<Vec<u8>> {
    let matrix = qr_matrix(data)?;
    let n = matrix.len();
    let side = n as u32 * box_size;
    let mut rects = String::new();
    for (y, row) in matrix.iter().enumerate() {
        let mut x = 0;
        while x < n {
            if row[x] {
                let start = x;
                while x < n && row[x] {
                    x += 1;
                }
                let box_size = box_size as usize;
                rects.push_str(&format!(
                    r#"<rect x="{}" y="{}" width="{}" height="{}"/>"#,
                    start * box_size,
                    y * box_size,
                    (x - start) * box_size,
                    box_size
                ));
            } else {
                x += 1;
            }
        }
    }
    Some(
        format!(
            r##"<svg xmlns="http://www.w3.org/2000/svg" width="{side}" height="{side}" viewBox="0 0 {side} {side}" shape-rendering="crispEdges"><rect width="{side}" height="{side}" fill="#fff"/><g fill="#000">{rects}</g></svg>"##
        )
        .into_bytes(),
    )
}

/// The code as text for the terminal. Each character cell holds two module rows,
/// so the modules stay square and the code stays scannable.
pub fn qr_ascii(data: &str) -> Option<String> {
    let matrix = qr_matrix(data)?;
    let n = matrix.len();
    let mut out = String::new();
    let mut y = 0;
    while y < n {
        let top = &matrix[y];
        let bottom = matrix.get(y + 1);
        for x in 0..n {
            let up = top[x];
            let down = bottom.map(|row| row[x]).unwrap_or(false);
            out.push(match (up, down) {
                (true, true) => '█',
                (true, false) => '▀',
                (false, true) => '▄',
                (false, false) => ' ',
            });
        }
        out.push('\n');
        y += 2;
    }
    while out.ends_with('\n') {
        out.pop();
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn svg_starts_with_the_svg_tag_and_has_a_background() {
        let svg = qr_svg("http://example", 8).unwrap();
        let text = String::from_utf8(svg).unwrap();
        assert!(text.starts_with("<svg"));
        assert!(text.contains("fill=\"#fff\""));
        assert!(text.contains("<rect"));
    }

    #[test]
    fn ascii_has_a_quiet_zone_and_block_characters() {
        let text = qr_ascii("http://example").unwrap();
        let lines: Vec<&str> = text.lines().collect();
        assert!(lines.len() >= 10);
        assert!(
            lines[0].trim().is_empty(),
            "the first row is the quiet zone"
        );
        assert!(text.contains('█') || text.contains('▀') || text.contains('▄'));
    }

    #[test]
    fn every_module_row_is_the_same_width() {
        let text = qr_ascii("http://example").unwrap();
        let widths: Vec<usize> = text.lines().map(|l| l.chars().count()).collect();
        assert!(widths.windows(2).all(|w| w[0] == w[1]));
    }
}
