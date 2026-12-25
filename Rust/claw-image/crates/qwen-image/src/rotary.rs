//! Tables of cosines and sines for rotary position embedding.
//!
//! A head of width d is the direct sum of d/2 planes. A coordinate axis with
//! 2m of the d components rotates its plane k < m by the angle p * theta^(-k/m) at
//! position p. The transformer uses three axes (frame, height, width), the text
//! encoder one.

/// Angles for `rows` tokens, `head_width / 2` planes each.
#[derive(Debug, Clone, PartialEq)]
pub struct RotaryTable {
    pub rows: usize,
    pub cosine: Vec<f32>,
    pub sine: Vec<f32>,
}

impl RotaryTable {
    /// `axes`: number of components per axis; `positions`: one position per axis
    /// for every token.
    pub fn new<const N: usize>(
        axes: [usize; N],
        theta: f64,
        positions: impl IntoIterator<Item = [i64; N]>,
    ) -> Self {
        let (mut cosine, mut sine, mut rows) = (Vec::new(), Vec::new(), 0);
        for position in positions {
            rows += 1;
            for (width, p) in axes.iter().zip(position) {
                for k in 0..width / 2 {
                    let angle = p as f64 * theta.powf(-((2 * k) as f64) / *width as f64);
                    cosine.push(angle.cos() as f32);
                    sine.push(angle.sin() as f32);
                }
            }
        }
        Self { rows, cosine, sine }
    }
}

/// Text token p has the position p on every axis.
pub fn text_positions(tokens: usize) -> impl Iterator<Item = [i64; 3]> {
    (0..tokens as i64).map(|p| [p; 3])
}

/// Image tokens in row-major order. The frame coordinate is the number of
/// preceding text tokens; rows and columns are centered, for example -2, -1, 0, 1
/// for a height of 4 and -2, -1, 0 for a height of 3.
pub fn image_positions(
    text_tokens: usize,
    height: usize,
    width: usize,
) -> impl Iterator<Item = [i64; 3]> {
    let first = |n: usize| -((n - n / 2) as i64);
    (0..height as i64).flat_map(move |h| {
        (0..width as i64).map(move |w| [text_tokens as i64, first(height) + h, first(width) + w])
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn image_positions_are_centered_and_share_the_frame() {
        let p: Vec<_> = image_positions(7, 2, 3).collect();
        assert_eq!(
            p,
            [
                [7, -1, -2],
                [7, -1, -1],
                [7, -1, 0],
                [7, 0, -2],
                [7, 0, -1],
                [7, 0, 0]
            ]
        );
    }

    #[test]
    fn angles_follow_the_axis_layout() {
        let t = RotaryTable::new([4, 2], 100., [[3, 5]]);
        let angles = [3f64, 3. / 10., 5.];
        for (k, a) in angles.iter().enumerate() {
            assert_eq!(t.cosine[k], a.cos() as f32);
            assert_eq!(t.sine[k], a.sin() as f32);
        }
        assert_eq!((t.rows, t.cosine.len()), (1, 3));
    }
}
