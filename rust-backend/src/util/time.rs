use chrono::{DateTime, Datelike, NaiveDate, SecondsFormat, TimeZone, Utc};
use chrono_tz::Tz;

/// Python `str(datetime)` equivalent upgraded to ISO-8601 with a UTC marker,
/// which is what the admin frontend can parse reliably.
pub fn iso(timestamp: DateTime<Utc>) -> String {
    timestamp.to_rfc3339_opts(SecondsFormat::AutoSi, true)
}

pub fn local_today(tz: Tz) -> NaiveDate {
    Utc::now().with_timezone(&tz).date_naive()
}

pub fn month_start(date: NaiveDate) -> NaiveDate {
    date.with_day(1).unwrap_or(date)
}

/// Converts local midnight for `date` into a UTC instant.
pub fn local_midnight_utc(tz: Tz, date: NaiveDate) -> DateTime<Utc> {
    let naive = date.and_hms_opt(0, 0, 0).expect("valid midnight");
    match tz.from_local_datetime(&naive) {
        chrono::LocalResult::Single(value) => value.with_timezone(&Utc),
        chrono::LocalResult::Ambiguous(first, _) => first.with_timezone(&Utc),
        chrono::LocalResult::None => tz.from_utc_datetime(&naive).with_timezone(&Utc),
    }
}

#[cfg(test)]
mod tests {
    use chrono::NaiveDate;
    use chrono_tz::Asia::Jakarta;

    use super::local_midnight_utc;

    #[test]
    fn converts_jakarta_midnight_to_utc() {
        let date = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
        let midnight = local_midnight_utc(Jakarta, date);
        assert_eq!(midnight.to_rfc3339(), "2025-12-31T17:00:00+00:00");
    }
}
