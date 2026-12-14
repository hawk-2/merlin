use chrono::{DateTime, Datelike, NaiveDate, NaiveTime, Utc};
use prost_types::Timestamp;

use crate::google::models::{Date, TimeOfDay};

fn instant(value: DateTime<Utc>) -> Option<Timestamp> {
    let nanos = value.timestamp_subsec_nanos();
    // Protobuf timestamps stop at year 9999 and have no leap seconds.
    ((1..=9999).contains(&value.year()) && nanos < 1_000_000_000).then(|| Timestamp {
        seconds: value.timestamp(),
        nanos: nanos as i32,
    })
}

pub fn timestamp(value: Option<&str>) -> Option<Timestamp> {
    instant(DateTime::parse_from_rfc3339(value?).ok()?.to_utc())
}

/// Google sends due dates in UTC. A date without a time means 23:59 that day.
pub fn due(date: Option<&Date>, time: Option<&TimeOfDay>) -> Option<Timestamp> {
    let date = date?;
    let date = NaiveDate::from_ymd_opt(date.year, date.month, date.day)?;
    let time = match time {
        Some(time) => {
            NaiveTime::from_hms_nano_opt(time.hours, time.minutes, time.seconds, time.nanos)?
        }
        None => NaiveTime::from_hms_opt(23, 59, 0)?,
    };
    instant(date.and_time(time).and_utc())
}
