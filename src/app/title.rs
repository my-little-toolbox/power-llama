//! The title of the window, which the taskbar shows: it moves when it is too long.

use std::time::{Duration, Instant};

use eframe::egui::{self, ViewportCommand};

use super::view::TITLE_STEP;
use super::{App, NAME};
use crate::config::TitleScroll;
use crate::render::main_window::Playback;

/// Shown characters of a title that moves: about what a button of a taskbar has room for.
const ROOM: usize = 24;
/// Steps during which the title stays still, at its beginning and where it turns back.
const HOLD: usize = 5;

pub struct WindowTitle {
    whole: String,
    /// When `whole` changed.
    since: Instant,
    /// What the system was told.
    shown: String,
}

impl WindowTitle {
    pub fn new() -> Self {
        Self {
            whole: NAME.to_owned(),
            since: Instant::now(),
            shown: NAME.to_owned(),
        }
    }
}

/// The title of the main window. The name of the program only follows when nothing moves: otherwise, it
/// would be one more thing to wait for.
fn whole(title: String, scroll: TitleScroll) -> String {
    match scroll {
        TitleScroll::Off => format!("{title} - {NAME}"),
        TitleScroll::Loop | TitleScroll::Bounce => title,
    }
}

/// The part of a title to show after some steps. `None`: it does not move.
fn part(title: &str, scroll: TitleScroll, step: usize) -> Option<String> {
    let length = title.chars().count();
    if length <= ROOM {
        return None;
    }
    match scroll {
        TitleScroll::Off => None,
        TitleScroll::Loop => {
            // The same end as in the main window.
            let looped: Vec<char> = title.chars().chain("  ***  ".chars()).collect();
            let start = step.saturating_sub(HOLD) % looped.len();
            Some(looped.iter().cycle().skip(start).take(ROOM).collect())
        }
        TitleScroll::Bounce => {
            let travel = length - ROOM;
            let one_way = travel + HOLD;
            let step = step % (2 * one_way);
            let start = if step < one_way {
                step.saturating_sub(HOLD)
            } else {
                travel - (step - one_way).saturating_sub(HOLD)
            };
            Some(title.chars().skip(start).take(ROOM).collect())
        }
    }
}

impl App {
    /// Also while the window is minimized: the taskbar still shows the title.
    pub(super) fn update_window_title(&mut self, ctx: &egui::Context) {
        let whole = match self.playlist.current() {
            Some(_) if self.playback != Playback::Stopped => {
                whole(self.title(), self.config.title_scroll)
            }
            _ => NAME.to_owned(),
        };
        let title = &mut self.window_title;
        if title.whole != whole {
            title.whole = whole;
            title.since = Instant::now();
        }
        let elapsed = title.since.elapsed().as_millis();
        let step = (elapsed / TITLE_STEP.as_millis()) as usize;
        let shown = match part(&title.whole, self.config.title_scroll, step) {
            Some(part) => {
                let left = TITLE_STEP.as_millis() - elapsed % TITLE_STEP.as_millis();
                ctx.request_repaint_after(Duration::from_millis(left as u64));
                part
            }
            None => title.whole.clone(),
        };
        if title.shown != shown {
            ctx.send_viewport_cmd(ViewportCommand::Title(shown.clone()));
            title.shown = shown;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 26 characters: two more than there is room for.
    const LONG: &str = "abcdefghijklmnopqrstuvwxyé";

    #[test]
    fn only_a_title_that_never_moves_has_the_name_of_the_program() {
        let whole = |scroll| whole("1. Song (3:20)".to_owned(), scroll);
        assert_eq!(whole(TitleScroll::Off), "1. Song (3:20) - Power Llama");
        assert_eq!(whole(TitleScroll::Loop), "1. Song (3:20)");
        assert_eq!(whole(TitleScroll::Bounce), "1. Song (3:20)");
    }

    #[test]
    fn short_titles_and_those_that_are_off_stay_whole() {
        for scroll in [TitleScroll::Off, TitleScroll::Loop, TitleScroll::Bounce] {
            assert_eq!(part(&LONG[..ROOM], scroll, 9), None);
        }
        assert_eq!(part(LONG, TitleScroll::Off, 9), None);
    }

    #[test]
    fn loops_through_the_title_and_its_end() {
        let at = |step| part(LONG, TitleScroll::Loop, step).unwrap();
        assert_eq!(at(0), "abcdefghijklmnopqrstuvwx");
        assert_eq!(at(HOLD), at(0));
        assert_eq!(at(HOLD + 1), "bcdefghijklmnopqrstuvwxy");
        assert_eq!(at(HOLD + 25), "é  ***  abcdefghijklmnop");
        assert_eq!(at(HOLD + 26 + 7), at(0));
    }

    #[test]
    fn bounces_between_both_ends() {
        let starts: String = (0..2 * (2 + HOLD) + 1)
            .map(|step| part(LONG, TitleScroll::Bounce, step).unwrap())
            .inspect(|part| assert_eq!(part.chars().count(), ROOM))
            .map(|part| part.chars().next().unwrap())
            .collect();
        assert_eq!(starts, "aaaaaabccccccba");
    }
}
