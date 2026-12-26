//! Steps of the wheel, for what goes by steps and not by points.

use rune::{GesturePhase, WheelEvent};

/// Points that fingers move on a touchpad for what a notch of a wheel does.
const POINTS: f32 = 40.0;

/// The wheel as steps. A wheel that turns finely and a touchpad give parts of a step, which are
/// kept until they are a whole one.
#[derive(Clone, Copy, Debug, Default)]
pub struct Notches {
    rest: f32,
}

impl Notches {
    /// The whole steps that `wheel` completes, away from the person above zero.
    pub fn take(&mut self, wheel: &WheelEvent) -> i32 {
        let points = wheel.unrouted_dy.unwrap_or(wheel.dy) / POINTS;
        let by = wheel.ticks.unwrap_or(points);
        // What was left over is of no use for another gesture, or for the way back.
        if wheel.phase == GesturePhase::Began || self.rest * by < 0.0 {
            self.rest = 0.0;
        }
        self.rest = (self.rest + by).clamp(-8.0, 8.0);
        let whole = self.rest.trunc();
        self.rest -= whole;
        #[expect(clippy::cast_possible_truncation, reason = "eight at most")]
        let whole = whole as i32;
        whole
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parts_of_a_step_add_up_and_the_way_back_begins_anew() {
        let mut notches = Notches::default();
        let turned = |by: f32| {
            let mut wheel = WheelEvent::new(0.0, by * 53.0);
            wheel.ticks = Some(by);
            wheel
        };
        assert_eq!(notches.take(&turned(1.0)), 1);
        let small: Vec<i32> = (0..5).map(|_| notches.take(&turned(0.5))).collect();
        assert_eq!(small, [0, 1, 0, 1, 0]);
        assert_eq!(notches.take(&turned(-0.5)), 0);
        assert_eq!(notches.take(&turned(-0.5)), -1);
        let fingers: i32 = (0..20)
            .map(|_| notches.take(&WheelEvent::new(0.0, 4.0)))
            .sum();
        assert_eq!(fingers, 2);
    }
}
