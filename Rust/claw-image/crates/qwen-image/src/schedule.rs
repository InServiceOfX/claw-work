//! Noise levels of the flow-matching Euler sampler.
//!
//! The latent array at level s is x_s = (1 - s) x_0 + s e with Gaussian e, and the
//! transformer predicts v = dx/ds. Sampling integrates from s = 1 to s = 0 on the
//! grid returned by [`noise_levels`].

use anyhow::{Result, ensure};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct ScheduleOptions {
    pub steps: usize,
    /// Smallest level before the final 0, reached by an affine stretch. The
    /// few-step adapters were trained without it.
    pub terminal: Option<f64>,
}

/// Token counts between which the shift exponent is interpolated linearly, and the
/// exponents there (scheduler_config.json of the base model).
const TOKENS: (f64, f64) = (256., 8192.);
const EXPONENTS: (f64, f64) = (0.5, 0.9);

/// `steps + 1` decreasing levels, the first equal to 1 and the last to 0.
pub fn noise_levels(options: ScheduleOptions, image_tokens: usize) -> Result<Vec<f64>> {
    let n = options.steps;
    ensure!(n >= 1, "at least one step is required");
    let slope = (EXPONENTS.1 - EXPONENTS.0) / (TOKENS.1 - TOKENS.0);
    let shift = (EXPONENTS.0 + slope * (image_tokens as f64 - TOKENS.0)).exp();
    let mut levels: Vec<f64> = (0..n)
        .map(|i| {
            // Equally spaced from 1 to 1/n.
            let s = if n == 1 {
                1.
            } else {
                1. + (1. / n as f64 - 1.) * i as f64 / (n - 1) as f64
            };
            shift / (shift + 1. / s - 1.)
        })
        .collect();
    if let Some(terminal) = options.terminal {
        ensure!(
            (0. ..1.).contains(&terminal),
            "the terminal level must lie in [0, 1)"
        );
        let last = levels[n - 1];
        if last < 1. {
            let factor = (1. - last) / (1. - terminal);
            for s in &mut levels {
                *s = 1. - (1. - *s) / factor;
            }
        }
    }
    levels.push(0.);
    Ok(levels)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn levels_match_the_upstream_formula() {
        // Four steps, 4096 tokens: mu = 0.5 + 3840 * 0.4 / 7936.
        let shift = (0.5f64 + 3840. * 0.4 / 7936.).exp();
        let options = ScheduleOptions {
            steps: 4,
            terminal: None,
        };
        let got = noise_levels(options, 4096).unwrap();
        for (g, s) in got.iter().zip([1., 0.75, 0.5, 0.25]) {
            assert!((g - shift / (shift + 1. / s - 1.)).abs() < 1e-12);
        }
        assert_eq!((got.len(), got[0], got[4]), (5, 1., 0.));
    }

    #[test]
    fn the_terminal_stretch_fixes_both_ends() {
        let options = ScheduleOptions {
            steps: 35,
            terminal: Some(0.02),
        };
        let got = noise_levels(options, 4096).unwrap();
        assert!((got[0] - 1.).abs() < 1e-12 && (got[34] - 0.02).abs() < 1e-12);
        assert!(got.windows(2).all(|w| w[0] > w[1]));
        let one = ScheduleOptions {
            steps: 1,
            terminal: Some(0.02),
        };
        assert_eq!(noise_levels(one, 4096).unwrap(), [1., 0.]);
        assert!(
            noise_levels(
                ScheduleOptions {
                    steps: 0,
                    terminal: None
                },
                1
            )
            .is_err()
        );
    }
}
