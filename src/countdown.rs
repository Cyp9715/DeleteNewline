//! The editor's transient messages use elapsed time so delayed frames never
//! extend their lifetime. Windows controls desktop notification duration.
use std::time::Duration;

pub const LIFETIME: Duration = Duration::from_secs(5);
pub const STEP_MS: u32 = 33;

pub struct Frame {
    pub remaining: f32,
    pub opacity: f32,
}

pub fn frame(elapsed: Duration) -> Frame {
    let left = LIFETIME.saturating_sub(elapsed).as_secs_f32();
    Frame {
        remaining: left / LIFETIME.as_secs_f32(),
        opacity: (left / 2.).min(1.),
    }
}

// Start at twelve o'clock. A full ring shrinks clockwise toward zero.
pub fn ring(fraction: f32) -> impl Iterator<Item = (f32, f32)> {
    let count = (64. * fraction).ceil().max(1.) as u32;
    (0..=count).map(move |i| {
        let angle = std::f32::consts::TAU * (1. - fraction + fraction * i as f32 / count as f32);
        let (sin, cos) = angle.sin_cos();
        (sin, -cos)
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn notification_fades_only_during_last_two_seconds() {
        let sample = |ms| frame(Duration::from_millis(ms));
        assert_eq!(sample(0).remaining, 1.);
        assert_eq!(sample(3000).opacity, 1.);
        assert_eq!(sample(4000).opacity, 0.5);
        assert_eq!(sample(4500).remaining, 0.1);
        assert_eq!(sample(5000).opacity, 0.);
        assert_eq!(sample(9000).remaining, 0.);
        let points = ring(1.).collect::<Vec<_>>();
        assert_eq!(points[0], (0., -1.));
        assert!((points[16].0 - 1.).abs() < 1e-5);
    }
}
