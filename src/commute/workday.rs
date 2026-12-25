//! The days there is a commute to plan: Monday to Friday, but for England's
//! bank holidays. By rule, so no list runs out; a one-off (a coronation) is a
//! working day here, and costs a card nobody needs.

use chrono::{Datelike, Duration, NaiveDate, Weekday};

pub fn working_day(day: NaiveDate) -> bool {
    !matches!(day.weekday(), Weekday::Sat | Weekday::Sun) && !bank_holiday(day)
}

/// Whether `day`, a weekday, is a bank holiday in England.
fn bank_holiday(day: NaiveDate) -> bool {
    let easter = easter(day.year());
    let monday = day.weekday() == Weekday::Mon;
    match (day.month(), day.day()) {
        // New Year's Day, or the Monday after a weekend it falls on.
        (1, d) => d == 1 || (monday && d <= 3),
        // The first Monday and the last one.
        (5, d) if monday => d <= 7 || d > 24,
        (8, d) if monday => d > 24,
        // Christmas and Boxing Day, each moved to the next weekday when on a
        // weekend: the 27th and 28th stand in on a Monday or Tuesday.
        (12, 25 | 26) => true,
        (12, 27 | 28) => matches!(day.weekday(), Weekday::Mon | Weekday::Tue),
        _ => day == easter - Duration::days(2) || day == easter + Duration::days(1),
    }
}

/// Easter Sunday, by the Gregorian reckoning (Meeus, Jones and Butcher).
fn easter(year: i32) -> NaiveDate {
    let (a, b, c) = (year % 19, year / 100, year % 100);
    let (d, e) = (b / 4, b % 4);
    let g = (8 * b + 13) / 25;
    let h = (19 * a + b - d - g + 15) % 30;
    let (i, k) = (c / 4, c % 4);
    let l = (32 + 2 * e + 2 * i - h - k) % 7;
    let m = (a + 11 * h + 19 * l) / 433;
    let n = h + l - 7 * m;
    let month = (n + 90) / 25;
    let day = (n + 33 * month + 19) % 32;
    NaiveDate::from_ymd_opt(year, month.unsigned_abs(), day.unsigned_abs())
        .expect("the reckoning gives a day in March or April")
}
