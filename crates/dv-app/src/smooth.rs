//! How scrolling input becomes movement, for every scroll area.
//!
//! Trackpad events don't arrive in step with the display (a trackpad sends them at its own
//! rate, and they wait while a frame renders), so moving the content by whatever arrived
//! since the last frame moves it unevenly: some frames get two events, some none. Instead
//! each frame shows where the input was a moment ago (one event interval), on a line
//! fitted through the last few events: even steps, a few ms behind the fingers, never past
//! what the input asked for.
//!
//! A mouse wheel moves a line per click, as VS Code does: macOS's acceleration (a slow
//! click a tenth of a line, a fast spin many) made it feel sluggish and uneven. Steps jump,
//! or glide with smooth scrolling.
//!
//! A glide slows down to its end, so glides of one length would stop the view between clicks that
//! come slowly in a row (as from a trackpad that a virtual machine passes on as a wheel): each
//! goes on at the speed the view has, and takes longer the further apart the clicks are.

use gpui::{ScrollDelta, ScrollEvent, ScrollHandle, Window, point, px};
use std::cell::Cell;
use std::collections::VecDeque;
use std::time::{Duration, Instant};

/// Events the line is fitted through.
const SAMPLES: usize = 6;
/// The delay: one event interval, within these bounds (ms).
const DELAY_MIN: f32 = 3.;
const DELAY_MAX: f32 = 17.;
/// The interval assumed before there are two events (ms).
const DELAY_FIRST: f32 = 8.;
/// No event for this long: the gesture is over, show the rest.
const IDLE: Duration = Duration::from_millis(40);
/// A wheel click, px (before the speed setting).
pub const WHEEL_LINE: f32 = 40.;
/// How long a glide takes (wheel steps and keyboard jumps with smooth scrolling).
pub const GLIDE: Duration = Duration::from_millis(160);
/// Wheel clicks no further apart than this are a row.
const ROW: Duration = Duration::from_millis(300);
/// A glide in a row takes this many times the time between two clicks, within these bounds. With
/// less the view stops when a click comes late; with more it trails behind the hand.
const OVERLAP: f32 = 1.6;
const ROW_GLIDE_MIN: Duration = Duration::from_millis(100);
const ROW_GLIDE_MAX: Duration = Duration::from_millis(300);
/// The speed a glide begins with, as a multiple of its mean speed: the first one's, which only
/// slows down from there (more would take it past its end), and the least of one in a row.
const FIRST_SPEED: f32 = 3.;
const ROW_SPEED: f32 = 1.5;

/// The settings scrolling follows (set by `settings::apply`).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Tuning {
    /// Multiplies wheel lines.
    pub wheel_speed: f32,
    /// Wheel steps and keyboard jumps glide.
    pub glide: bool,
}

impl Default for Tuning {
    fn default() -> Tuning {
        Tuning { wheel_speed: 1.5, glide: false }
    }
}

thread_local! {
    static TUNING: Cell<Tuning> = Cell::new(Tuning::default());
}

pub fn tuning() -> Tuning {
    TUNING.get()
}

pub fn set_tuning(t: Tuning) {
    TUNING.set(t);
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Source {
    #[default]
    Trackpad,
    Wheel,
}

/// The view on its way after a wheel click, by `way` px from `from`.
#[derive(Clone, Copy)]
struct Glide {
    start: Instant,
    takes: Duration,
    from: f32,
    way: f32,
    /// What it begins with, as a multiple of the mean speed; it ends standing.
    speed: f32,
}

impl Glide {
    /// The part of its time that has passed.
    fn part(&self, now: Instant) -> f32 {
        (now.saturating_duration_since(self.start).as_secs_f32() / self.takes.as_secs_f32()).min(1.)
    }

    fn at(&self, now: Instant) -> f32 {
        let (k, v) = (self.part(now), self.speed);
        self.from + self.way * k * (v + k * (3. - 2. * v + k * (v - 2.)))
    }

    /// Px a second.
    fn speed_at(&self, now: Instant) -> f32 {
        let (k, v) = (self.part(now), self.speed);
        self.way / self.takes.as_secs_f32() * (v + k * (2. * (3. - 2. * v) + k * 3. * (v - 2.)))
    }
}

/// The last click of a row.
#[derive(Clone, Copy)]
struct Click {
    at: Instant,
    lines: f32,
    /// The time between clicks lately, from the second click on.
    apart: Option<Duration>,
}

/// One scroll area's input not yet shown: positions are px moved since the gesture began.
#[derive(Default)]
pub struct Smooth {
    source: Source,
    /// (when, input so far) of the last trackpad events.
    samples: VecDeque<(Instant, f32)>,
    input: f32,
    shown: f32,
    glide: Option<Glide>,
    clicked: Option<Click>,
}

impl Smooth {
    /// A trackpad event at `at` asks to move `d` px.
    pub fn trackpad(&mut self, at: Instant, d: f32) {
        if self.source != Source::Trackpad {
            self.settle();
            self.source = Source::Trackpad;
        }
        let at = self.samples.back().map_or(at, |&(t, _)| at.max(t));
        self.input += d;
        self.samples.push_back((at, self.input));
        if self.samples.len() > SAMPLES {
            self.samples.pop_front();
        }
    }

    /// A mouse-wheel event at `now` asks to move `lines` lines.
    pub fn wheel(&mut self, now: Instant, lines: f32) {
        if self.source != Source::Wheel {
            self.settle();
            self.source = Source::Wheel;
        }
        let t = tuning();
        self.input += lines * WHEEL_LINE * t.wheel_speed;
        let apart = self.click(now, lines);
        self.glide = if t.glide { self.glide_on(now, apart) } else { None };
    }

    /// Notes a click; the time between clicks, if it goes on with a row.
    fn click(&mut self, at: Instant, lines: f32) -> Option<Duration> {
        let apart = self.clicked.filter(|c| c.lines * lines > 0.).and_then(|c| {
            let last = at.saturating_duration_since(c.at);
            (last <= ROW).then(|| c.apart.map_or(last, |lately| (lately + last) / 2))
        });
        self.clicked = Some(Click { at, lines, apart });
        apart
    }

    /// The glide from where the view is at `now` to all of the input.
    fn glide_on(&self, now: Instant, apart: Option<Duration>) -> Option<Glide> {
        let (from, has) = self.glide.map_or((self.shown, 0.), |g| (g.at(now), g.speed_at(now)));
        let way = self.input - from;
        let (takes, least) = apart.map_or((GLIDE, FIRST_SPEED), |t| (t.mul_f32(OVERLAP).clamp(ROW_GLIDE_MIN, ROW_GLIDE_MAX), ROW_SPEED));
        (way != 0.).then(|| Glide { start: now, takes, from, way, speed: (has * takes.as_secs_f32() / way).clamp(least, FIRST_SPEED) })
    }

    /// Forget what's in flight: it shows at once on the next step.
    fn settle(&mut self) {
        self.samples.clear();
        self.glide = None;
    }

    /// Whether input is still being shown (keep drawing frames).
    pub fn active(&self) -> bool {
        self.input != self.shown || !self.samples.is_empty() || self.glide.is_some()
    }

    /// How far to move in the frame at `now`.
    pub fn step(&mut self, now: Instant) -> f32 {
        if !self.active() {
            return 0.;
        }
        let want = match self.source {
            Source::Wheel => match self.glide {
                Some(g) if g.part(now) < 1. => g.at(now),
                _ => {
                    self.glide = None;
                    self.input
                }
            },
            Source::Trackpad => match self.samples.back() {
                Some(&(last, _)) if now.saturating_duration_since(last) <= IDLE => {
                    self.fitted(now).clamp(self.shown.min(self.input), self.shown.max(self.input))
                }
                _ => {
                    self.samples.clear();
                    self.input
                }
            },
        };
        let d = want - self.shown;
        self.shown = want;
        if !self.active() {
            *self = Smooth { source: self.source, clicked: self.clicked, ..Smooth::default() };
        }
        d
    }

    /// The input one event interval before `now`, on a line through the last events.
    fn fitted(&self, now: Instant) -> f32 {
        let t0 = self.samples[0].0;
        let ms = |t: Instant| t.saturating_duration_since(t0).as_secs_f32() * 1000.;
        let pts: Vec<(f32, f32)> = self.samples.iter().map(|&(t, p)| (ms(t), p)).collect();
        let mut gaps: Vec<f32> = pts.windows(2).map(|w| w[1].0 - w[0].0).collect();
        gaps.sort_by(f32::total_cmp);
        let delay = gaps.get(gaps.len() / 2).copied().unwrap_or(DELAY_FIRST).clamp(DELAY_MIN, DELAY_MAX);
        let at = ms(now) - delay;
        if pts.len() < 2 {
            return if at >= pts[0].0 { pts[0].1 } else { self.shown };
        }
        let n = pts.len() as f32;
        let (mt, mp) = (pts.iter().map(|p| p.0).sum::<f32>() / n, pts.iter().map(|p| p.1).sum::<f32>() / n);
        let sxx: f32 = pts.iter().map(|p| (p.0 - mt).powi(2)).sum();
        let slope = if sxx > 1e-6 { pts.iter().map(|p| (p.0 - mt) * (p.1 - mp)).sum::<f32>() / sxx } else { 0. };
        mp + slope * (at - mt)
    }
}

/// When the wheel event being handled happened, not when it got its turn on the main thread
/// (behind a frame, say).
pub fn event_time() -> Instant {
    #[cfg(feature = "dev-tools")]
    if let Some(t) = SCRIPT_EVENT_TIME.get() {
        return t;
    }
    let now = Instant::now();
    crate::system::desktop().wheel_age().map_or(now, |age| now - age)
}

#[cfg(feature = "dev-tools")]
thread_local! {
    /// When a scripted wheel event "happened" (scripts have no NSEvent).
    pub static SCRIPT_EVENT_TIME: Cell<Option<Instant>> = const { Cell::new(None) };
}

/// How far a wheel or a swipe moves what it is over sideways (points), when that is where it
/// mostly goes: a swipe to the side, or a wheel with shift.
pub fn sideways(ev: &gpui::ScrollEvent) -> Option<f32> {
    let (mut dx, mut dy, lines) = match ev.delta {
        gpui::ScrollDelta::Lines(p) => {
            let p = wheel_lines(p);
            (p.x, p.y, true)
        }
        gpui::ScrollDelta::Pixels(p) => (f32::from(p.x), f32::from(p.y), false),
    };
    if ev.modifiers.shift && dx == 0. {
        (dx, dy) = (dy, 0.);
    }
    let step = if lines { WHEEL_LINE * tuning().wheel_speed } else { 1. };
    (dx.abs() > dy.abs()).then_some(dx * step)
}

/// A mouse wheel's `lines` (GPUI's: on macOS an accelerated amount) as the wheel should move
/// the view: a line per click.
pub fn wheel_lines(lines: gpui::Point<f32>) -> gpui::Point<f32> {
    crate::system::desktop().wheel_clicks(lines).map_or(lines, |n| per_click(lines, n))
}

/// A line per click of `clicks`, in the direction of `lines` (which has the user's scroll
/// direction applied); `lines` where there were no clicks.
pub(crate) fn per_click(lines: gpui::Point<f32>, clicks: gpui::Point<f32>) -> gpui::Point<f32> {
    let one = |l: f32, n: f32| if n == 0. { l } else if l == 0. { n } else { n.abs() * l.signum() };
    gpui::point(one(lines.x, clicks.x), one(lines.y, clicks.y))
}

/// A wheel or trackpad event for `state`: true if it's vertical (taken), false if it's
/// sideways.
pub fn take(state: &mut Smooth, ev: &ScrollEvent) -> bool {
    match ev.delta {
        ScrollDelta::Pixels(d) if d.y.abs() >= d.x.abs() => state.trackpad(event_time(), f32::from(d.y)),
        ScrollDelta::Lines(d) => {
            let d = wheel_lines(d);
            if d.y.abs() < d.x.abs() {
                return false;
            }
            state.wheel(Instant::now(), d.y)
        }
        _ => return false,
    }
    true
}

/// The content of a list GPUI scrolls (`overflow_y_scroll`): wheel input over it goes to
/// the view's `Smooth`, which [`apply`] steps when `drawn`, the view that shows the list, renders.
/// None of it is left to GPUI, which moves such a list up or down by a movement to the side, at
/// once: fingers that go slowly are never quite straight, and the list would twitch.
pub fn content<T: 'static>(el: gpui::Div, drawn: gpui::EntityId, cx: &gpui::Context<T>, state: fn(&mut T) -> Option<&mut Smooth>) -> gpui::Div {
    use gpui::InteractiveElement;
    el.on_scroll(cx.listener(move |this, ev: &ScrollEvent, _, cx| {
        let Some(s) = state(this) else { return };
        if take(s, ev) {
            gpui::App::notify(cx, drawn);
        }
        cx.stop_propagation();
    }))
}

/// This frame's step of a list GPUI scrolls; call while rendering, before its offset is read.
pub fn apply(state: &mut Smooth, handle: &ScrollHandle, window: &mut Window) {
    let d = state.step(Instant::now());
    if d != 0. {
        let (o, max) = (handle.offset(), handle.max_offset());
        handle.set_offset(point(o.x, (o.y + px(d)).clamp(-max.y, px(0.))));
    }
    if state.active() {
        window.request_animation_frame();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ms(t0: Instant, ms: f32) -> Instant {
        t0 + Duration::from_secs_f32(ms / 1000.)
    }

    /// A steady scroll: events every `1000/rate` ms of `speed/rate` px, frames at 144 Hz;
    /// returns each frame's move from `from` ms to `to` ms.
    fn steady(rate: f32, speed: f32, to: f32, jitter: impl Fn(u32) -> f32, smooth: bool) -> Vec<f32> {
        let t0 = Instant::now();
        let mut s = Smooth::default();
        let (mut k, mut naive, mut moves) = (0u32, 0f32, Vec::new());
        let mut frame = 0u32;
        loop {
            let ft = 3. + frame as f32 * 1000. / 144.;
            if ft > to {
                break;
            }
            let before = naive;
            while (k as f32) * 1000. / rate + jitter(k) <= ft {
                s.trackpad(ms(t0, k as f32 * 1000. / rate + jitter(k)), speed / rate);
                naive += speed / rate;
                k += 1;
            }
            let d = s.step(ms(t0, ft));
            if ft > 100. {
                moves.push(if smooth { d } else { naive - before });
            }
            frame += 1;
        }
        moves
    }

    /// Spread of the moves: standard deviation over mean.
    fn unevenness(moves: &[f32]) -> f32 {
        let mean = moves.iter().sum::<f32>() / moves.len() as f32;
        (moves.iter().map(|m| (m - mean).powi(2)).sum::<f32>() / moves.len() as f32).sqrt() / mean
    }

    #[test]
    fn a_wheel_moves_a_line_per_click_in_its_direction() {
        let p = |x: f32, y: f32| point(x, y);
        // macOS's acceleration made a slow click tiny and a fast one big: a line each.
        assert_eq!(per_click(p(0., -0.1), p(0., 1.)), p(0., -1.));
        assert_eq!(per_click(p(0., 6.4), p(0., 1.)), p(0., 1.));
        assert_eq!(per_click(p(0., 3.), p(0., 2.)), p(0., 2.));
        // No accelerated amount (or no click): whichever there is.
        assert_eq!(per_click(p(0., 0.), p(0., -1.)), p(0., -1.));
        assert_eq!(per_click(p(1.5, 0.), p(0., 0.)), p(1.5, 0.));
    }

    #[test]
    fn frames_move_evenly_whatever_rate_events_come_at() {
        // Deterministic jitter of up to 1 ms, as the event timestamps have.
        let jitter = |k: u32| ((k * 7919) % 10) as f32 / 10.;
        for rate in [60., 90., 120., 144.] {
            let naive = unevenness(&steady(rate, 3000., 500., jitter, false));
            let smooth = unevenness(&steady(rate, 3000., 500., jitter, true));
            eprintln!("{rate} Hz: {smooth:.3} (naive {naive:.3})");
            assert!(smooth < 0.12, "{rate} Hz: {smooth:.2} (naive {naive:.2})");
            if naive > 0.2 {
                assert!(smooth < naive / 3., "{rate} Hz: {smooth:.2} vs naive {naive:.2}");
            }
        }
        // Events late by up to 4 ms (stamped when handled, behind a frame).
        let late = |k: u32| ((k * 7919) % 40) as f32 / 10.;
        for rate in [60., 90., 120., 144.] {
            let naive = unevenness(&steady(rate, 3000., 500., late, false));
            let smooth = unevenness(&steady(rate, 3000., 500., late, true));
            eprintln!("late {rate} Hz: {smooth:.3} (naive {naive:.3})");
            assert!(smooth < naive / 2., "late {rate} Hz: {smooth:.2} vs naive {naive:.2}");
        }
    }

    #[test]
    fn it_never_goes_past_the_input_and_ends_exactly_on_it() {
        let t0 = Instant::now();
        let mut s = Smooth::default();
        let (mut input, mut shown) = (0f32, 0f32);
        // 3000 px/s that stops dead after 200 ms.
        for k in 0..25 {
            s.trackpad(ms(t0, k as f32 * 8.33), 25.);
            input += 25.;
            for f in 0..2 {
                shown += s.step(ms(t0, k as f32 * 8.33 + 1. + f as f32 * 3.5));
                assert!(shown <= input + 1e-3, "{shown} past {input}");
            }
        }
        let mut t = 200.;
        while t < 300. {
            shown += s.step(ms(t0, t));
            assert!(shown <= input + 1e-3);
            t += 6.94;
        }
        assert_eq!(shown, input);
        assert!(!s.active(), "done once it caught up");
    }

    #[test]
    fn a_reversal_goes_back_without_jumping_past_either_end() {
        let t0 = Instant::now();
        let mut s = Smooth::default();
        let mut shown = 0f32;
        for k in 0..10 {
            s.trackpad(ms(t0, k as f32 * 8.), 10.);
            shown += s.step(ms(t0, k as f32 * 8. + 4.));
        }
        for k in 10..20 {
            s.trackpad(ms(t0, k as f32 * 8.), -10.);
            let d = s.step(ms(t0, k as f32 * 8. + 4.));
            shown += d;
            assert!((0. ..=100.).contains(&shown), "{shown}");
        }
        shown += s.step(ms(t0, 400.));
        assert!(shown.abs() < 1e-3, "back where it started: {shown}");
    }

    #[test]
    fn wheel_steps_glide_with_smooth_scrolling_and_jump_without() {
        let t0 = Instant::now();
        set_tuning(Tuning { wheel_speed: 1.5, glide: true });
        let mut s = Smooth::default();
        s.wheel(t0, 1.);
        let half = s.step(ms(t0, 80.));
        assert!(half > 30. && half < 60., "eased: well past half way at half time: {half}");
        assert_eq!(half + s.step(ms(t0, 160.)), 60.);
        assert!(!s.active());
        // A second step mid-glide carries on from where the view is.
        s.wheel(ms(t0, 200.), 1.);
        let a = s.step(ms(t0, 230.));
        s.wheel(ms(t0, 230.), 1.);
        let b = s.step(ms(t0, 500.)) + s.step(ms(t0, 501.));
        assert_eq!(a + b, 120.);
        set_tuning(Tuning { glide: false, ..tuning() });
        s.wheel(ms(t0, 600.), -2.);
        assert_eq!(s.step(ms(t0, 600.)), -120.);
    }

    /// The view's move in each frame (60 a second) while the wheel is turned by a click after each
    /// of `gaps` (ms), from the third click to the last.
    fn turned(gaps: &[f32]) -> Vec<f32> {
        set_tuning(Tuning { wheel_speed: 1.5, glide: true });
        let t0 = Instant::now();
        let mut s = Smooth::default();
        s.wheel(t0, 1.);
        let (mut clicked, mut next, mut moves) = (0., 0, Vec::new());
        for frame in 1.. {
            let at = frame as f32 * 1000. / 60.;
            while next < gaps.len() && clicked + gaps[next] <= at {
                clicked += gaps[next];
                next += 1;
                s.wheel(ms(t0, clicked), 1.);
            }
            let d = s.step(ms(t0, at));
            if next == gaps.len() {
                break;
            }
            if next >= 2 {
                moves.push(d);
            }
        }
        moves
    }

    #[test]
    fn clicks_in_a_row_move_the_view_without_stops() {
        for gap in [50., 100., 150., 200., 250.] {
            let moves = turned(&[gap; 20]);
            let (least, most) = moves.iter().fold((f32::MAX, 0f32), |(a, b), &d| (a.min(d), b.max(d)));
            assert!(least > most / 4., "a click every {gap} ms: frames of {least} to {most} px");
        }
        // As a hand turns it, slowly.
        let moves = turned(&[
            121., 144., 100., 145., 112., 129., 120., 116., 187., 158., 166., 162., 137., 99., 137., 116., 133., 129.,
            112., 208., 179., 150., 150., 116., 104., 147., 139., 195., 108., 172., 81., 99., 113., 99., 124., 74.,
        ]);
        let mean = moves.iter().sum::<f32>() / moves.len() as f32;
        let still = moves.iter().filter(|&&d| d < mean / 4.).count();
        assert!(still * 20 < moves.len(), "{still} of {} frames nearly still", moves.len());
    }

    #[test]
    fn the_view_stays_less_than_a_click_behind_the_wheel() {
        set_tuning(Tuning { wheel_speed: 1.5, glide: true });
        for gap in [50., 100., 150., 200., 250.] {
            let t0 = Instant::now();
            let (mut s, mut shown) = (Smooth::default(), 0.);
            for n in 0..20 {
                s.wheel(ms(t0, n as f32 * gap), 1.);
                shown += s.step(ms(t0, (n + 1) as f32 * gap));
                let behind = (n + 1) as f32 * 60. - shown;
                assert!(behind < 45., "a click every {gap} ms: {behind} px behind as the next one comes");
            }
        }
    }

    #[test]
    fn a_click_after_a_pause_or_the_other_way_glides_as_the_first_one() {
        set_tuning(Tuning { wheel_speed: 1.5, glide: true });
        let t0 = Instant::now();
        let glide = |s: &mut Smooth, at: f32, lines: f32| {
            s.wheel(ms(t0, at), lines);
            [40., 80., 120., 160.].map(|t| s.step(ms(t0, at + t)))
        };
        let mut s = Smooth::default();
        let first = glide(&mut s, 0., 1.);
        let same = |moves: [f32; 4]| moves.iter().zip(first).all(|(a, b)| (a - b).abs() < 1e-3);
        assert!(same(glide(&mut s, 500., 1.)));
        assert!(same(glide(&mut s, 700., -1.).map(|d| -d)));
        assert!(!s.active());
    }

    #[test]
    fn a_lone_event_shows_after_a_moment() {
        let t0 = Instant::now();
        let mut s = Smooth::default();
        s.trackpad(t0, 40.);
        assert_eq!(s.step(t0), 0.);
        assert_eq!(s.step(ms(t0, 20.)), 40.);
        assert_eq!(s.step(ms(t0, 30.)), 0.);
    }
}
