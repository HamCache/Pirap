use gpui_kit::{App, Global, SharedString};
use jiff::civil::{Date, DateTime};
use jiff::{ToSpan as _, ZonedDateTime};
use pirap_domain::Timestamp;

pub use jiff::tz::TimeZone;

use super::{Msg, digits};

struct Zone(TimeZone);

impl Global for Zone {}

pub fn set_time_zone(zone: TimeZone, cx: &mut App) {
    cx.set_global(Zone(zone));
}

#[derive(Debug, Clone)]
pub struct Moment(ZonedDateTime);

fn zone(cx: &App) -> TimeZone {
    cx.try_global::<Zone>()
        .map_or_else(TimeZone::system, |zone| zone.0.clone())
}

const TYPED: &str = "%Y-%m-%d %H:%M";

impl Moment {
    pub fn new(at: Timestamp, cx: &App) -> Self {
        let at = jiff::Timestamp::from_millisecond(at.as_millis())
            .unwrap_or(jiff::Timestamp::UNIX_EPOCH);
        Self(at.to_zoned_datetime(zone(cx)))
    }

    pub fn from_typed(text: &str, cx: &App) -> Option<Timestamp> {
        let typed = DateTime::strptime(TYPED, text.trim()).ok()?;
        let at = zone(cx).to_zoned_datetime(typed).ok()?;
        Some(Timestamp::from_millis(at.timestamp().as_millisecond()))
    }

    pub fn typed(&self) -> SharedString {
        self.0.strftime(TYPED).to_string().into()
    }

    pub fn clock(&self) -> SharedString {
        self.0.strftime("%H:%M:%S").to_string().into()
    }

    pub fn hour_and_minute(&self) -> SharedString {
        self.0.strftime("%H:%M").to_string().into()
    }

    pub fn date(&self, cx: &App) -> SharedString {
        Msg::DateFull {
            day: self.0.day().to_string(),
            month: month(self.0.date()).text(cx).to_string(),
            year: self.0.year().to_string(),
        }
        .text(cx)
    }

    pub fn short_date(&self, cx: &App) -> SharedString {
        Msg::DateShort {
            day: self.0.day().to_string(),
            month: month(self.0.date()).text(cx).to_string(),
        }
        .text(cx)
    }

    pub fn start_of_day(&self, days_before: u16) -> Timestamp {
        self.0
            .checked_sub(i64::from(days_before).days())
            .and_then(|day| day.start_of_day())
            .map_or(Timestamp::from_millis(0), |start| {
                Timestamp::from_millis(start.timestamp().as_millisecond())
            })
    }

    pub fn age(&self, now: &Self) -> Msg {
        let minutes = (now.0.timestamp().as_second() - self.0.timestamp().as_second()) / 60;
        let days = (now.0.date() - self.0.date()).get_days();
        let count = |number: i64| digits(number.max(0).unsigned_abs());
        match (days, minutes) {
            (..=0, ..=0) => Msg::CommonJustNow,
            (..=0, 1..=59) => Msg::CommonMinutesAgo {
                count: count(minutes),
            },
            (..=0, _) => Msg::CommonHoursAgo {
                count: count(minutes / 60),
            },
            (1, _) => Msg::CommonYesterday,
            (days, _) => Msg::CommonDaysAgo {
                count: count(days.into()),
            },
        }
    }

    pub fn day_age(&self, now: &Self) -> Msg {
        match (now.0.date() - self.0.date()).get_days() {
            ..=0 => Msg::CommonToday,
            1 => Msg::CommonYesterday,
            days => Msg::CommonDaysAgo {
                count: digits(days.unsigned_abs()),
            },
        }
    }
}

fn month(date: Date) -> Msg {
    match date.month() {
        1 => Msg::DateJan,
        2 => Msg::DateFeb,
        3 => Msg::DateMar,
        4 => Msg::DateApr,
        5 => Msg::DateMay,
        6 => Msg::DateJun,
        7 => Msg::DateJul,
        8 => Msg::DateAug,
        9 => Msg::DateSep,
        10 => Msg::DateOct,
        11 => Msg::DateNov,
        _ => Msg::DateDec,
    }
}
