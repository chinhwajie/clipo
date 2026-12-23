use chrono::{DateTime, Datelike, Local, NaiveDate};

use crate::core::history::EntrySummary;

pub(super) fn copy_time_labels(entry: &EntrySummary) -> [String; 2] {
    let today = Local::now().date_naive();
    let first = format_time(entry.first_copied_ms, today);
    let last = format_time(Some(entry.copied_ms), today);
    [
        format!("First copied · {first}"),
        format!("Last copied · {last}"),
    ]
}

fn format_time(millis: Option<u64>, today: NaiveDate) -> String {
    let Some(time) = millis
        .and_then(|millis| i64::try_from(millis).ok())
        .and_then(DateTime::from_timestamp_millis)
    else {
        return "Unknown".into();
    };
    let time = time.with_timezone(&Local);
    let format = if time.date_naive() == today {
        "Today %H:%M"
    } else if time.year() == today.year() {
        "%m-%d %H:%M"
    } else {
        "%Y-%m-%d %H:%M"
    };
    time.format(format).to_string()
}
