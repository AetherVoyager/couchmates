//! Drift correction for a rate-capable player (Open Watch Party SDK §11).
use std::time::{Duration, Instant};

#[derive(Default)]
pub(super) struct Follow {
    nudging: bool,
    last_seek: Option<Instant>,
    attempts: u32,
    catching_up: bool,
    last_motion: Option<Instant>,
    last_position: Option<f64>,
}

pub(super) struct Plan {
    pub speed: f64,
    pub pause: bool,
    pub seek: Option<f64>,
    pub status: &'static str,
}
impl Follow {
    pub fn step(
        &mut self,
        now: Instant,
        (goal, held, rate): (f64, bool, f64),
        position: f64,
        paused: bool,
        duration: f64,
    ) -> Plan {
        let end = (duration - 1.).max(0.);
        let mut plan = Plan { speed: rate, pause: held, seek: None, status: "ready" };
        let cooldown = if self.attempts < 3 { 2 } else { (5 << ((self.attempts - 3).min(3))).min(30) };
        let cooled = self.last_seek.is_none_or(|t| now.duration_since(t) >= Duration::from_secs(cooldown));
        let prev = self.last_position.replace(position);
        if paused || held || prev.is_none_or(|p| (position - p).abs() > 0.01) {
            self.last_motion = Some(now);
        }
        if held {
            self.nudging = false;
            self.catching_up = false;
            self.attempts = 0;
            let anchor = goal.min(end);
            if (anchor - position).abs() > 0.5 {
                plan.status = "loading";
                if cooled {
                    plan.seek = Some(anchor);
                    self.last_seek = Some(now);
                }
            }
            return plan;
        }
        if goal >= end && position >= end {
            self.catching_up = false;
            self.nudging = false;
            self.attempts = 0;
            plan.pause = position >= duration;
            return plan;
        }
        let drift = position - goal;
        if self.catching_up && paused && drift > 0. && drift / rate <= 10. {
            plan.pause = true;
            plan.status = "loading";
            return plan;
        }
        self.catching_up = false;
        if self.last_motion.is_some_and(|t| now.duration_since(t) > Duration::from_secs(1)) && !paused {
            plan.status = "buffering";
            return plan;
        }
        if drift.abs() > 2. {
            self.nudging = false;
            plan.status = "loading";
            if cooled {
                let landing = (goal + 0.25 * rate).min(end);
                plan.pause = landing < end;
                plan.seek = Some(landing);
                self.catching_up = plan.pause;
                self.last_seek = Some(now);
                self.attempts = self.attempts.saturating_add(1);
            }
        } else {
            if !paused {
                self.attempts = 0;
            }
            self.nudging = if self.nudging { drift.abs() >= 0.15 } else { drift.abs() > 0.35 };
            if self.nudging {
                plan.speed *= if drift > 0. { 0.96 } else { 1.04 };
            }
        }
        plan
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn soft_adjustment_and_backoff() {
        let mut f = Follow::default();
        let t = Instant::now();
        let goal = (15., false, 1.);
        assert_eq!(f.step(t, goal, 14.5, false, 90.).speed, 1.04);
        assert_eq!(f.step(t, goal, 14.8, false, 90.).speed, 1.04);
        assert_eq!(f.step(t, goal, 14.9, false, 90.).speed, 1.);
        assert_eq!(f.step(t, goal, 15.7, false, 90.).speed, 0.96);
        let plan = f.step(t, goal, 10., false, 90.);
        assert_eq!(plan.seek, Some(15.25));
        assert!(plan.pause);
        assert!(f.step(t, goal, 15.25, true, 90.).pause);
        assert!(!f.step(t, (15.25, false, 1.), 15.25, true, 90.).pause);
        assert_eq!(f.step(t, goal, 5., false, 90.).seek, None);
        assert_eq!(f.step(t + Duration::from_secs(2), goal, 6., false, 90.).seek, Some(15.25));
    }
    #[test]
    fn stall_then_recover_and_hold() {
        let mut f = Follow::default();
        let t = Instant::now();
        f.step(t, (10., false, 1.), 10., false, 90.);
        let later = t + Duration::from_secs(2);
        assert_eq!(f.step(later, (12., false, 1.), 10., false, 90.).status, "buffering");
        assert_eq!(f.step(later, (12., false, 1.), 12., false, 90.).status, "ready");
        let plan = f.step(later, (90., true, 1.), 12., false, 90.);
        assert_eq!(plan.seek, Some(89.));
        assert!(plan.pause);
    }
}
