//! Resting appearance and small, bounded changes of position for a single bar.
use crate::config::{Bar, Edge};
use crate::Rect;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Light {
    #[default]
    Normal,
    Dim,
    Black,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rest {
    pub light: Light,
    /// Physical pixels along the bar and towards the inside of the screen.
    pub shift: (i32, i32),
}

/// Adjacent points are one pixel apart, including the last and the first.
const PATH: [(i32, i32); 16] = [(-2, -2), (-1, -2), (0, -2), (1, -2), (2, -2), (2, -1), (2, 0), (2, 1), (2, 2), (1, 2), (0, 2), (-1, 2), (-2, 2), (-2, 1), (-2, 0), (-2, -1)];

#[derive(Default)]
pub struct Activity<'a> {
    pub screen: &'a str,
    pub primary: bool,
    pub high_contrast: bool,
    pub reduced_motion: bool,
    pub using_bar: bool,
    pub hovering: bool,
    pub playing: bool,
    pub idle_seconds: u32,
    pub minute: i64,
}

impl Rest {
    pub fn next(self, bar: &Bar, a: Activity<'_>) -> Self {
        if !bar.oled_on(a.screen, a.primary) || a.high_contrast {
            return Self::default();
        }
        let light = if a.using_bar {
            Light::Normal
        } else if bar.oled_away_minutes != 0 && a.idle_seconds >= bar.oled_away_minutes.saturating_mul(60) && !a.playing {
            Light::Black
        } else if a.hovering && a.idle_seconds < 15 {
            Light::Normal
        } else {
            Light::Dim
        };
        let shift = if !bar.oled_motion || a.reduced_motion {
            (0, 0)
        } else if a.using_bar || a.hovering || light == Light::Black {
            self.shift
        } else {
            PATH[a.minute.rem_euclid(PATH.len() as i64) as usize]
        };
        Self { light, shift }
    }

    /// Move the actual layout before hit testing. Keep every island on the display
    /// and preserve their spacing even on a bar packed right up to the edge.
    pub fn offset(self, edge: Edge, screen: (f32, f32), scale: f32, rects: impl Iterator<Item = Rect>) -> (f32, f32) {
        let (len, deep) = edge.turn(screen);
        let (mut along, mut inward) = self.shift;
        for r in rects {
            let s = edge.seat(screen, r);
            let fit = |n: i32, before: f32, after: f32| n.clamp(-((before.max(0.0) * scale).floor() as i32), (after.max(0.0) * scale).floor() as i32);
            along = fit(along, s.at, len - s.end());
            inward = fit(inward, s.off, deep - s.far());
        }
        let (x, y) = edge.turn((along as f32 / scale, 0.0));
        let (dx, dy) = edge.inward(inward as f32 / scale);
        (x + dx, y + dy)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{config::Config, rect};

    fn main_screen() -> Activity<'static> {
        Activity { primary: true, ..Default::default() }
    }

    #[test]
    fn dim_then_black_and_wake_even_when_the_pointer_was_parked() {
        let mut b = Config::default().bar;
        let next = |a| Rest::default().next(&b, a).light;
        assert_eq!(next(main_screen()), Light::Dim);
        assert_eq!(next(Activity { hovering: true, ..main_screen() }), Light::Normal);
        assert_eq!(next(Activity { hovering: true, idle_seconds: 599, ..main_screen() }), Light::Dim);
        assert_eq!(next(Activity { hovering: true, idle_seconds: 600, ..main_screen() }), Light::Black);
        assert_eq!(next(Activity { playing: true, idle_seconds: 600, ..main_screen() }), Light::Dim);
        assert_eq!(next(Activity { using_bar: true, idle_seconds: 600, ..main_screen() }), Light::Normal);
        b.oled_away_minutes = 0;
        assert_eq!(Rest::default().next(&b, Activity { idle_seconds: 3600, ..main_screen() }).light, Light::Dim);
    }

    #[test]
    fn preserve_other_displays_accessibility_and_an_explicit_opt_out() {
        let mut b = Config::default().bar;
        let off = Rest::default();
        assert_eq!(off.next(&b, Activity::default()), off);
        b.oled_all_screens = true;
        let dim = off.next(&b, Activity::default());
        assert_eq!(dim.light, Light::Dim);
        assert_eq!(dim.next(&b, Activity { high_contrast: true, ..main_screen() }), off);
        assert_eq!(dim.next(&b, Activity { reduced_motion: true, ..main_screen() }).shift, (0, 0));
        b.oled = false;
        assert_eq!(dim.next(&b, main_screen()), off);
    }

    #[test]
    fn shift_pauses_for_input_and_never_clips_on_any_edge() {
        let b = Config::default().bar;
        let mut last = *PATH.last().unwrap();
        for minute in 0..PATH.len() as i64 {
            let rest = Rest::default().next(&b, Activity { minute, ..main_screen() });
            let (x, y) = rest.shift;
            assert_eq!((x - last.0).abs() + (y - last.1).abs(), 1);
            assert!(x.abs() <= 2 && y.abs() <= 2);
            last = rest.shift;
            assert_eq!(rest.next(&b, Activity { hovering: true, minute: minute + 1, ..main_screen() }).shift, last);
            for edge in [Edge::Left, Edge::Top, Edge::Right, Edge::Bottom] {
                let screen = (800.0, 600.0);
                let (dx, dy) = rest.offset(edge, screen, 1.5, [rect(20.0, 20.0, 300.0, 40.0)].into_iter());
                assert_eq!(edge.turn((dx, dy)).0 * 1.5, x as f32);
                assert_eq!(rest.offset(edge, screen, 1.5, [rect(0.0, 0.0, 800.0, 600.0)].into_iter()), (0.0, 0.0));
            }
        }
    }
}
