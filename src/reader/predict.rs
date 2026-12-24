use crate::{Error, Result};

const DAMAGED: Error = Error::InvalidSource("a stream has a damaged predictor");

/// How the values lie in a row.
pub(super) struct Layout {
    pub(super) columns: usize,
    pub(super) colors: usize,
    pub(super) bits: usize,
}

impl Layout {
    fn pixel_bits(&self) -> Result<usize> {
        self.colors.checked_mul(self.bits).ok_or(DAMAGED)
    }

    /// Bytes of a row.
    fn row(&self) -> Result<usize> {
        let bits = self.pixel_bits()?.checked_mul(self.columns);
        Ok(bits.ok_or(DAMAGED)?.div_ceil(8).max(1))
    }
}

/// Undoes the PNG filters. The last row can be short.
pub(super) fn undo_png(rows: &[u8], layout: &Layout) -> Result<Vec<u8>> {
    let row = layout.row()?;
    let pixel = layout.pixel_bits()?.div_ceil(8);
    let mut plain: Vec<u8> = Vec::with_capacity(rows.len());
    for coded in rows.chunks(row.saturating_add(1)) {
        let Some((filter, coded)) = coded.split_first() else {
            break;
        };
        for (column, byte) in coded.iter().enumerate() {
            let at = plain.len();
            let before = |distance: usize| {
                let byte = at.checked_sub(distance).and_then(|at| plain.get(at));
                byte.copied().unwrap_or(0)
            };
            let has_left = column >= pixel;
            let left = if has_left { before(pixel) } else { 0 };
            let above = before(row);
            let guess = match filter {
                0 => 0,
                1 => left,
                2 => above,
                3 => left.midpoint(above),
                4 if has_left => paeth(left, above, before(row.saturating_add(pixel))),
                4 => above,
                _ => return Err(DAMAGED),
            };
            plain.push(byte.wrapping_add(guess));
        }
    }
    Ok(plain)
}

fn paeth(left: u8, above: u8, corner: u8) -> u8 {
    let [a, b, c] = [left, above, corner].map(i16::from);
    let distance = |value: i16| (a + b - c - value).abs();
    if distance(a) <= distance(b) && distance(a) <= distance(c) {
        left
    } else if distance(b) <= distance(c) {
        above
    } else {
        corner
    }
}

/// Undoes the TIFF predictor: each value is the difference to the same color of the pixel before.
pub(super) fn undo_tiff(rows: &mut [u8], layout: &Layout) -> Result<()> {
    let bits = layout.bits;
    if !matches!(bits, 1 | 2 | 4 | 8 | 16) || layout.colors > 256 {
        return Err(DAMAGED);
    }
    for row in rows.chunks_mut(layout.row()?) {
        let mut previous = vec![0_u16; layout.colors];
        let mut color = 0;
        let mut sum = |difference: u16| {
            let mask = u16::MAX >> (16 - bits);
            let value = previous.get_mut(color).map_or(0, |value| {
                *value = value.wrapping_add(difference) & mask;
                *value
            });
            color = (color + 1) % layout.colors;
            value
        };
        if bits == 16 {
            for value in row.as_chunks_mut::<2>().0 {
                *value = sum(u16::from_be_bytes(*value)).to_be_bytes();
            }
            continue;
        }
        for byte in row {
            let shifts = (0..8).step_by(bits).rev();
            let coded = u16::from(*byte);
            let [_, plain] = shifts
                .fold(0, |plain, shift| {
                    let difference = coded >> shift & (0xFF >> (8 - bits));
                    plain | sum(difference) << shift
                })
                .to_be_bytes();
            *byte = plain;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    const fn layout(columns: usize, colors: usize, bits: usize) -> Layout {
        Layout {
            columns,
            colors,
            bits,
        }
    }

    #[test]
    fn png_filters() {
        // One row for each filter, with a short last one.
        let rows = [
            [0, 10, 20, 30],
            [1, 1, 1, 1],
            [2, 1, 1, 1],
            [3, 1, 1, 1],
            [4, 1, 1, 1],
        ];
        let mut coded = rows.concat();
        coded.extend([2, 5]);
        let plain = undo_png(&coded, &layout(3, 1, 8)).unwrap();
        // The average rounds down, and Paeth takes the nearest neighbour.
        assert_eq!(plain[..9], [10, 20, 30, 1, 2, 3, 2, 3, 4]);
        assert_eq!(plain[9..], [2, 3, 4, 3, 4, 5, 8]);
        assert!(undo_png(&[5, 1], &layout(1, 1, 8)).is_err());
        // Eight columns of one bit are one byte.
        let plain = undo_png(&[2, 1, 2, 1], &layout(8, 1, 1)).unwrap();
        assert_eq!(plain, [1, 2]);
    }

    #[test]
    fn tiff_differences() {
        let undo = |rows: &[u8], layout: Layout| {
            let mut rows = rows.to_vec();
            undo_tiff(&mut rows, &layout).unwrap();
            rows
        };
        assert_eq!(undo(&[1, 1, 1, 5, 255], layout(3, 1, 8)), [1, 2, 3, 5, 4]);
        assert_eq!(undo(&[1, 9, 1, 1], layout(2, 2, 8)), [1, 9, 2, 10]);
        assert_eq!(undo(&[0, 255, 0, 1], layout(2, 1, 16)), [0, 255, 1, 0]);
        assert_eq!(undo(&[0x1F], layout(2, 1, 4)), [0x10]);
        assert_eq!(undo(&[0b1100_0000], layout(8, 1, 1)), [0b1000_0000]);
        assert!(undo_tiff(&mut [1], &layout(1, 1, 3)).is_err());
    }
}
