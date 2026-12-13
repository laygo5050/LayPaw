//! One horizontal walk. The caller supplies time; this module does not schedule.

use crate::config::WorkRect;

const EASE_SECS: f32 = 0.17;
const MIN_BODIES: f32 = 0.8;
const MAX_BODIES: f32 = 3.5;
const CYCLE_BODIES: f32 = 0.48;

#[derive(Debug, Clone, Copy)]
pub struct Trip {
    start: i32,
    goal: i32,
    size: i32,
    left: bool,
    elapsed: f32,
    duration: f32,
    peak: f32,
    ease: f32,
    span: f32,
}

#[derive(Debug, Clone, Copy)]
pub struct Stride {
    pub x: i32,
    pub phase: f32,
    pub left: bool,
    pub done: bool,
}

impl Trip {
    pub fn plan(
        x: i32,
        size: i32,
        area: WorkRect,
        prefer_left: bool,
        body_lengths: f32,
        speed: f32,
    ) -> Option<Self> {
        if size <= 0
            || !body_lengths.is_finite()
            || body_lengths <= 0.0
            || !speed.is_finite()
            || speed <= 0.0
        {
            return None;
        }
        let (lo, hi) = legal_bounds(area, size)?;
        let requested = body_lengths.clamp(MIN_BODIES, MAX_BODIES) * size as f32;
        if !requested.is_finite() {
            return None;
        }

        let x64 = x as i64;
        let room_left = (x64 - lo as i64).max(0);
        let room_right = (hi as i64 - x64).max(0);
        let mut go_left = prefer_left;
        let mut room = if go_left { room_left } else { room_right };
        let other = if go_left { room_right } else { room_left };
        if (room as f64) < requested as f64 * 0.7 && other > room {
            go_left = !go_left;
            room = other;
        }

        let travel = travel_px(requested, room);
        let raw = if go_left { x64 - travel } else { x64 + travel };
        let goal64 = raw.clamp(lo as i64, hi as i64);
        if goal64 == x64 {
            return None;
        }
        let goal = goal64 as i32;
        let span = (goal64 - x64).unsigned_abs() as f32;
        let (duration, peak, ease) = profile(span, speed * size as f32)?;
        Some(Self {
            start: x,
            goal,
            size,
            left: goal64 < x64,
            elapsed: 0.0,
            duration,
            peak,
            ease,
            span,
        })
    }

    pub fn advance(&mut self, dt: f32) -> Stride {
        if self.elapsed < self.duration && dt.is_finite() && dt > 0.0 {
            let next = self.elapsed + dt;
            self.elapsed = if next < self.duration {
                next
            } else {
                self.duration
            };
        }
        let done = self.elapsed >= self.duration;
        let dist = if done {
            self.span
        } else {
            along(self, self.elapsed)
        };
        Stride {
            x: if done { self.goal } else { place(self, dist) },
            phase: cycle_phase(dist, self.size),
            left: self.left,
            done,
        }
    }
}

fn legal_bounds(area: WorkRect, size: i32) -> Option<(i32, i32)> {
    let lo = area.left as i64 + 3;
    let hi = area.right as i64 - 3 - size as i64;
    if lo > hi || lo < i32::MIN as i64 || hi > i32::MAX as i64 {
        None
    } else {
        Some((lo as i32, hi as i32))
    }
}

fn travel_px(requested: f32, room: i64) -> i64 {
    if room <= 0 || !(requested > 0.0) {
        return 0;
    }
    let px = requested.min(room as f32).round();
    if !px.is_finite() || px < 1.0 {
        return 0;
    }
    let px = px.min(room as f32) as i64;
    if px < 1 {
        1
    } else {
        px
    }
}

/// Linear ramp over `EASE_SECS`, constant `cruise` in the middle.
/// Short trips use the same shape scaled so the ramps meet.
fn profile(span: f32, cruise: f32) -> Option<(f32, f32, f32)> {
    if !(span >= 1.0) || !span.is_finite() || !(cruise > 0.0) || !cruise.is_finite() {
        return None;
    }
    let (duration, peak, ease) = if span >= cruise * EASE_SECS {
        (span / cruise + EASE_SECS, cruise, EASE_SECS)
    } else {
        let duration = 2.0 * (EASE_SECS * span / cruise).sqrt();
        if !(duration > 0.0) {
            return None;
        }
        (duration, 2.0 * span / duration, duration / 2.0)
    };
    if duration.is_finite()
        && peak.is_finite()
        && ease.is_finite()
        && duration > 0.0
        && peak > 0.0
        && ease > 0.0
    {
        Some((duration, peak, ease))
    } else {
        None
    }
}

fn along(trip: &Trip, t: f32) -> f32 {
    if !(t > 0.0) {
        return 0.0;
    }
    if t >= trip.duration {
        return trip.span;
    }
    let ease = trip.ease;
    let ramp = 0.5 * trip.peak * ease;
    let dist = if t < ease {
        ramp * (t / ease) * (t / ease)
    } else if t <= trip.duration - ease {
        ramp + trip.peak * (t - ease)
    } else {
        let u = trip.duration - t;
        trip.span - ramp * (u / ease) * (u / ease)
    };
    if dist.is_finite() {
        dist.clamp(0.0, trip.span)
    } else {
        0.0
    }
}

fn place(trip: &Trip, dist: f32) -> i32 {
    if !(dist > 0.0) {
        return trip.start;
    }
    if dist >= trip.span {
        return trip.goal;
    }
    let t = (dist / trip.span).clamp(0.0, 1.0);
    let pos = trip.start as f32 + (trip.goal as f32 - trip.start as f32) * t;
    let rounded = if pos.is_finite() {
        let r = pos.round();
        if r >= i32::MAX as f32 {
            i32::MAX
        } else if r <= i32::MIN as f32 {
            i32::MIN
        } else {
            r as i32
        }
    } else {
        trip.start
    };
    let (lo, hi) = if trip.start <= trip.goal {
        (trip.start, trip.goal)
    } else {
        (trip.goal, trip.start)
    };
    rounded.clamp(lo, hi)
}

fn cycle_phase(dist: f32, size: i32) -> f32 {
    let cycle = CYCLE_BODIES * size as f32;
    if !dist.is_finite() || !cycle.is_finite() || !(cycle > 0.0) {
        return 0.0;
    }
    let phase = (dist / cycle).fract();
    if phase.is_finite() && (0.0..1.0).contains(&phase) {
        phase
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn work(left: i32, right: i32) -> WorkRect {
        WorkRect {
            left,
            top: 0,
            right,
            bottom: 1080,
        }
    }

    fn assert_sane(s: &Stride) {
        assert!(s.phase.is_finite() && (0.0..1.0).contains(&s.phase));
    }

    fn finish(trip: &mut Trip) -> Stride {
        let mut prev = trip.advance(0.0);
        assert_sane(&prev);
        let mut steps = 0;
        while !prev.done {
            let next = trip.advance(1.0 / 60.0);
            if prev.left {
                assert!(next.x <= prev.x);
            } else {
                assert!(next.x >= prev.x);
            }
            assert_sane(&next);
            prev = next;
            steps += 1;
            assert!(steps < 20_000, "trip did not arrive");
        }
        let stayed = trip.advance(0.5);
        assert!(stayed.done && stayed.x == prev.x && stayed.left == prev.left);
        assert_eq!(stayed.phase.to_bits(), prev.phase.to_bits());
        prev
    }

    #[test]
    fn preferred_directions() {
        let area = work(0, 3000);
        let left = Trip::plan(1000, 100, area, true, 1.5, 0.7).unwrap();
        let right = Trip::plan(1000, 100, area, false, 1.5, 0.72).unwrap();
        let mut l = left;
        let mut r = right;
        let ls = l.advance(0.45);
        let rs = r.advance(0.45);
        assert!(ls.left && ls.x < 1000 && !ls.done);
        assert!(!rs.left && rs.x > 1000 && !rs.done);
        assert_eq!(finish(&mut l).x, 850);
        assert_eq!(finish(&mut r).x, 1150);
    }

    #[test]
    fn switches_when_the_preferred_side_is_short() {
        // lo=3, hi=543. Left room at x=43 is 40px, under 70% of 100, right side is larger.
        let area = work(0, 646);
        let mut to_right = Trip::plan(43, 100, area, true, 1.0, 0.8).unwrap();
        let end = finish(&mut to_right);
        assert!(!end.left && end.x == 143);

        // Mirror: right room 40px, so a right preference turns around.
        let mut to_left = Trip::plan(503, 100, area, false, 1.0, 0.8).unwrap();
        let end = finish(&mut to_left);
        assert!(end.left && end.x == 403);

        // Equal short rooms keep the preferred side and use whatever distance exists.
        let tie = work(0, 206);
        assert_eq!(
            finish(&mut Trip::plan(53, 100, tie, true, 1.0, 0.7).unwrap()).x,
            3
        );
        assert_eq!(
            finish(&mut Trip::plan(53, 100, tie, false, 1.0, 0.7).unwrap()).x,
            103
        );
    }

    #[test]
    fn negative_monitor_coordinates() {
        let area = WorkRect {
            left: -1920,
            top: -40,
            right: 0,
            bottom: 1040,
        };
        let mut left = Trip::plan(-800, 100, area, true, 1.0, 0.66).unwrap();
        let end = finish(&mut left);
        assert!(end.left && end.x == -900);
        assert!((-1917..=-103).contains(&end.x));

        let mut right = Trip::plan(-800, 100, area, false, 1.0, 0.66).unwrap();
        let end = finish(&mut right);
        assert!(!end.left && end.x == -700);
        assert!((-1917..=-103).contains(&end.x));
    }

    #[test]
    fn respects_edges_and_margins() {
        // Legal left edge is work.left+3=103, right edge is work.right-3-size=1017.
        let area = WorkRect {
            left: 100,
            top: -20,
            right: 1100,
            bottom: 700,
        };
        let mut from_left = Trip::plan(103, 80, area, true, 2.0, 0.7).unwrap();
        let end = finish(&mut from_left);
        assert!(!end.left && end.x == 263);

        let mut from_right = Trip::plan(1017, 80, area, false, 1.0, 0.7).unwrap();
        let end = finish(&mut from_right);
        assert!(end.left && end.x == 937);

        // 50px remains on the preferred side: enough to avoid a switch, so the walk stops on the margin.
        assert_eq!(
            finish(&mut Trip::plan(153, 80, area, true, 0.8, 0.9).unwrap()).x,
            103
        );
        assert_eq!(
            finish(&mut Trip::plan(967, 80, area, false, 0.8, 0.9).unwrap()).x,
            1017
        );
    }

    #[test]
    fn rejects_tiny_work_area_or_no_distance() {
        assert!(Trip::plan(10, 100, work(0, 80), true, 1.0, 0.7).is_none());
        assert!(Trip::plan(10, 100, work(200, 100), false, 1.0, 0.7).is_none());
        // Exactly one legal pixel and we are already there.
        assert!(Trip::plan(3, 100, work(0, 106), true, 1.2, 0.7).is_none());
        assert!(Trip::plan(3, 100, work(0, 106), false, 0.8, 0.96).is_none());
        assert!(Trip::plan(20, 0, work(0, 800), true, 1.0, 0.7).is_none());
        assert!(Trip::plan(20, -4, work(0, 800), true, 1.0, 0.7).is_none());

        // Outside that single pixel, step inward onto it.
        let mut into = Trip::plan(-8, 100, work(0, 106), true, 1.2, 0.7).unwrap();
        let end = finish(&mut into);
        assert!(!end.left && end.x == 3 && end.done);
    }

    #[test]
    fn clipped_start_moves_inward() {
        let area = work(0, 1600);
        let src = Trip::plan(-30, 100, area, true, 1.2, 0.61).unwrap();
        let hold = {
            let mut t = src;
            t.advance(0.0)
        };
        assert_eq!(hold.x, -30);
        assert!(!hold.left && !hold.done && hold.phase == 0.0);
        let near = {
            let mut t = src;
            t.advance(0.5)
        };
        assert!(near.x > -30 && near.x < 3 && !near.done);
        assert_eq!(finish(&mut { src }).x, 90);

        let src = Trip::plan(1600, 100, area, false, 1.0, 0.61).unwrap();
        let near = {
            let mut t = src;
            t.advance(0.5)
        };
        assert!(near.left && near.x < 1600 && near.x > 1497);
        let end = finish(&mut { src });
        assert!(end.left && end.x == 1497 && end.done);
    }

    #[test]
    fn zero_dt_holds_position() {
        let src = Trip::plan(500, 100, work(0, 2000), false, 1.0, 0.8).unwrap();
        let mut t = src;
        let a = t.advance(0.0);
        let b = t.advance(-0.0);
        assert_eq!(a.x, 500);
        assert_eq!(b.x, a.x);
        assert_eq!(b.phase, 0.0);
        assert!(!b.done && !b.left);
        let c = t.advance(0.2);
        let d = t.advance(0.0);
        assert!(!d.done);
        assert_eq!(d.x, c.x);
        assert_eq!(d.phase.to_bits(), c.phase.to_bits());
        assert_eq!(d.left, c.left);
    }

    #[test]
    fn nan_and_invalid_values_are_inert() {
        let area = work(0, 2000);
        assert!(Trip::plan(100, 100, area, true, f32::NAN, 0.7).is_none());
        assert!(Trip::plan(100, 100, area, true, f32::INFINITY, 0.7).is_none());
        assert!(Trip::plan(100, 100, area, true, f32::NEG_INFINITY, 0.7).is_none());
        assert!(Trip::plan(100, 100, area, true, 0.0, 0.7).is_none());
        assert!(Trip::plan(100, 100, area, true, -1.5, 0.7).is_none());
        assert!(Trip::plan(100, 100, area, true, 1.0, f32::NAN).is_none());
        assert!(Trip::plan(100, 100, area, true, 1.0, f32::INFINITY).is_none());
        assert!(Trip::plan(100, 100, area, true, 1.0, 0.0).is_none());
        assert!(Trip::plan(100, 100, area, true, 1.0, -0.4).is_none());

        let src = Trip::plan(400, 100, area, false, 2.0, 0.75).unwrap();
        let mut poisoned = src;
        let mut clean = src;
        let step = poisoned.advance(0.3);
        poisoned.advance(f32::NAN);
        poisoned.advance(f32::INFINITY);
        poisoned.advance(f32::NEG_INFINITY);
        poisoned.advance(-0.5);
        let held = poisoned.advance(0.0);
        assert_eq!(held.x, step.x);
        assert_eq!(held.phase.to_bits(), step.phase.to_bits());
        assert_eq!(held.done, step.done);
        clean.advance(0.3);
        let a = poisoned.advance(0.3);
        let b = clean.advance(0.3);
        assert_eq!(a.x, b.x);
        assert_eq!(a.phase.to_bits(), b.phase.to_bits());
        assert_eq!(a.left, b.left);
        assert_eq!(a.done, b.done);
        assert_sane(&a);
    }

    #[test]
    fn deterministic_across_variable_steps() {
        let src = Trip::plan(400, 200, work(0, 4000), false, 3.0, 0.8).unwrap();
        let mut stepped = src;
        let mut replay = src;
        for dt in [0.125f32, 0.125, 0.125, 0.125] {
            let a = stepped.advance(dt);
            let b = replay.advance(dt);
            assert_eq!(a.x, b.x);
            assert_eq!(a.phase.to_bits(), b.phase.to_bits());
            assert_eq!(a.left, b.left);
            assert_eq!(a.done, b.done);
            assert!(a.phase < 1.0);
        }
        let once = {
            let mut t = src;
            t.advance(0.5)
        };
        let held = stepped.advance(0.0);
        assert_eq!(held.x, once.x);
        assert_eq!(held.phase.to_bits(), once.phase.to_bits());
        let mut split = src;
        split.advance(0.25);
        let split = split.advance(0.25);
        assert_eq!(split.x, once.x);
        assert_eq!(split.phase.to_bits(), once.phase.to_bits());
        assert!(!once.done);
    }

    #[test]
    fn arrives_and_settles() {
        let src = Trip::plan(400, 200, work(0, 4000), false, 3.0, 0.8).unwrap();
        let mut stepped = src;
        let end = finish(&mut stepped);
        assert_eq!(end.x, 1000);
        assert!(end.done && !end.left);
        let expect = (600.0f32 / (0.48 * 200.0)).fract();
        assert_eq!(end.phase.to_bits(), expect.to_bits());
        assert!(end.phase < 1.0);
        let extra = stepped.advance(4.0);
        let nan = stepped.advance(f32::NAN);
        assert_eq!(extra.x, 1000);
        assert_eq!(nan.x, 1000);
        assert!(extra.done && nan.done);
        assert_eq!(extra.phase.to_bits(), end.phase.to_bits());
        assert_eq!(nan.phase.to_bits(), end.phase.to_bits());

        let jumped = {
            let mut t = src;
            t.advance(50.0)
        };
        assert!(jumped.done && jumped.x == 1000);
        assert_eq!(jumped.phase.to_bits(), end.phase.to_bits());

        let early = {
            let mut t = src;
            t.advance(0.25)
        };
        assert!(!early.done && early.x > 400 && early.x < 450);
    }

    #[test]
    fn eases_start_and_end() {
        let src = Trip::plan(400, 200, work(0, 4000), false, 3.0, 0.8).unwrap();
        let at = |dt: f32| {
            let mut t = src;
            t.advance(dt).x
        };
        let opened = at(0.17) - 400;
        let cruised = at(0.37) - at(0.17);
        // Opening 0.17s is a ramp from rest, so it covers about half of cruise * 0.17 (~14px).
        // The next 0.20s is the constant pace (~32px).
        assert!((8..=22).contains(&opened), "opened {opened}");
        assert!((28..=36).contains(&cruised), "cruised {cruised}");

        let cruise = 0.8f32 * 200.0;
        let duration = 600.0f32 / cruise + 0.17;
        let mut late = src;
        let before = late.advance(duration - 0.17);
        assert!(!before.done);
        let remain = 1000 - before.x;
        assert!((8..=22).contains(&remain), "remain {remain}");
        let done = late.advance(0.17 + 1.0);
        assert!(done.done && done.x == 1000);
    }
}
