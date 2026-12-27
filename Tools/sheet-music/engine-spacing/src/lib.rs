// SPDX-License-Identifier: GPL-3.0-or-later
// Adapted from LilyPond 2.26.0, lily/spring.cc.
// Copyright (C) 2007--2026 Joe Neeman <joeneeman@gmail.com>

/// Force below which a spacing spring cannot shorten further.
#[no_mangle]
pub extern "C" fn claw_sheet_spring_blocking_force(
    ideal: f64,
    minimum: f64,
    stretch: f64,
    compression: f64,
) -> f64 {
    let flexibility = if minimum > ideal {
        stretch
    } else {
        compression
    };
    if flexibility > 0.0 {
        (minimum - ideal) / flexibility
    } else {
        0.0
    }
}

/// Length between two engraving columns for the supplied force.
/// LilyPond reports infinite forces before handing them to this function.
#[no_mangle]
pub extern "C" fn claw_sheet_spring_length(
    ideal: f64,
    minimum: f64,
    stretch: f64,
    compression: f64,
    blocking_force: f64,
    force: f64,
) -> f64 {
    // Match C++ std::max's behavior for equal values and unordered inputs.
    let force = if force < blocking_force {
        blocking_force
    } else {
        force
    };
    let force = if force.is_infinite() { 0.0 } else { force };
    let flexibility = if force < 0.0 { compression } else { stretch };
    let length = ideal + force * flexibility;
    if minimum < length {
        length
    } else {
        minimum
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compression_stretch_and_minimum() {
        let block = claw_sheet_spring_blocking_force(6.0, 2.0, 3.0, 2.0);
        assert_eq!(block, -2.0);
        assert_eq!(
            claw_sheet_spring_length(6.0, 2.0, 3.0, 2.0, block, -4.0),
            2.0
        );
        assert_eq!(
            claw_sheet_spring_length(6.0, 2.0, 3.0, 2.0, block, -1.0),
            4.0
        );
        assert_eq!(
            claw_sheet_spring_length(6.0, 2.0, 3.0, 2.0, block, 2.0),
            12.0
        );
    }

    #[test]
    fn minimum_above_ideal_and_fixed_springs() {
        let block = claw_sheet_spring_blocking_force(2.0, 6.0, 4.0, 0.0);
        assert_eq!(block, 1.0);
        assert_eq!(
            claw_sheet_spring_length(2.0, 6.0, 4.0, 0.0, block, 0.0),
            6.0
        );
        assert_eq!(
            claw_sheet_spring_length(2.0, 6.0, 4.0, 0.0, block, 2.0),
            10.0
        );
        let fixed = claw_sheet_spring_blocking_force(2.0, 6.0, 0.0, 0.0);
        assert_eq!(fixed, 0.0);
        assert_eq!(
            claw_sheet_spring_length(2.0, 6.0, 0.0, 0.0, fixed, 5.0),
            6.0
        );
    }
}
