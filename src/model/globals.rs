//! The file's own date settings: Agenda's Global Date Settings box.
//!
//! The *display* half of that box lives in [`DateFmt`](super::DateFmt), which
//! a column carries too -- a file's copy is what a column's is measured
//! against.  Everything else in the box is here.

/// The order the parts of a typed date come in: Agenda's Input Format box.
///
/// Agenda keeps this apart from the *display* order on purpose, and so does
/// beeswax: how a date is written down and how it is read back are two
/// questions.  Before this existed the parser guessed the typing order from
/// the display code, and only `DDMMYY` of the twenty got day-first.
#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum NumOrder { MDY, MYD, DMY, DYM, YDM, YMD }

impl NumOrder {
    /// Which of the three typed numbers is the month, day and year.
    ///
    /// Returned as indices into the typed parts, so a caller can read a
    /// two-part date (no year) by using only the first two.
    pub fn slots(self) -> (usize, usize, usize) {
        match self {
            NumOrder::MDY => (0, 1, 2),
            NumOrder::MYD => (0, 2, 1),
            NumOrder::DMY => (1, 0, 2),
            NumOrder::DYM => (2, 0, 1),
            NumOrder::YDM => (2, 1, 0),
            NumOrder::YMD => (1, 2, 0),
        }
    }
}

/// What a bare month name means: Agenda's `Month alone means`.
#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum MonthAlone { FirstDay, LastDay, NthDay }

/// What becomes of items marked done.
#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum DoneAction { NoAction, Discard, Export }

/// When that happens.  Only asked when the action is not `NoAction`.
#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum DoneWhen { Immediately, OnClose, EndOfDay }

/// A month and a day, with no year: `Jun 1`.
///
/// Agenda asks for three of these -- when the first quarter starts and when
/// the year begins and ends -- so that a file can keep a fiscal year.
#[derive(Clone, Copy, PartialEq, Debug, serde::Serialize, serde::Deserialize)]
pub struct MonthDay { pub month: u32, pub day: u32 }

/// A time of day, with no date: `9:15am` as hour and minute.
#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct HourMin { pub hour: u32, pub min: u32 }

/// Agenda's Input Format box: how a typed date is read.
#[derive(Clone, Copy, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct InputFmt {
    pub order: NumOrder,
    /// Agenda offers five here, not the display side's seven: a space or
    /// nothing between the numbers would leave them unsplittable.
    pub sep:   super::DateSep,
    pub clock: super::Clock,
}

impl Default for InputFmt {
    fn default() -> Self {
        InputFmt { order: NumOrder::MDY, sep: super::DateSep::Slash, clock: super::Clock::Hr12 }
    }
}

/// The Global Date Settings box, less its Display format half.
///
/// Kept apart from `SaveData::date_defaults` rather than wrapping it, so
/// that files written before these settings existed keep the display
/// format they already had instead of silently falling back to the
/// compiled-in one.
#[derive(Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct DateGlobals {
    pub input:     InputFmt,
    /// What `morning`, `afternoon` and `evening` resolve to when typed.
    pub morning:   HourMin,
    pub afternoon: HourMin,
    pub evening:   HourMin,
    /// 0 = Sunday .. 6 = Saturday, as `date_dow` counts.
    pub week_begin: u32,
    pub week_end:   u32,
    pub first_quarter: MonthDay,
    pub year_begin:    MonthDay,
    pub year_end:      MonthDay,
    pub month_alone: MonthAlone,
    /// 1..=31, and only asked when `month_alone` is `NthDay`.
    pub month_day:   u32,
    pub done_action: DoneAction,
    pub done_when:   DoneWhen,
    pub done_file:   String,
}

impl Default for DateGlobals {
    fn default() -> Self {
        DateGlobals {
            input:     InputFmt::default(),
            // Agenda's own example for Morning is 9:15am; the other two are
            // not given, so they take the obvious hours.
            morning:   HourMin { hour:  9, min: 15 },
            afternoon: HourMin { hour: 14, min:  0 },
            evening:   HourMin { hour: 19, min:  0 },
            week_begin: 0,
            week_end:   6,
            first_quarter: MonthDay { month: 1, day: 1 },
            year_begin:    MonthDay { month: 1, day: 1 },
            year_end:      MonthDay { month: 12, day: 31 },
            month_alone: MonthAlone::FirstDay,
            month_day:   1,
            done_action: DoneAction::NoAction,
            done_when:   DoneWhen::Immediately,
            done_file:   String::new(),
        }
    }
}
