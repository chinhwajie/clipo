use chrono::{DateTime, Datelike, Local, NaiveDate};

use crate::core::history::{EntryKind, EntrySummary};

pub(super) const COPY_TIME_LABELS: [&str; 2] = ["First copied", "Last copied"];
pub(super) const PREVIEW_FOOTER_SIDE_BY_SIDE: i32 = 244;

pub(super) fn entry_metadata(entry: &EntrySummary) -> String {
    let kind = match entry.kind {
        EntryKind::Text => "Text",
        EntryKind::Link => "Link",
        EntryKind::Image => "Image",
        EntryKind::Files => "Files",
    };
    format!("{kind} · {}", size_label(entry.byte_count))
}

pub(super) fn size_label(bytes: usize) -> String {
    match bytes {
        0..1024 => format!("{bytes} B"),
        1024..1048576 => format!("{:.1} KiB", bytes as f64 / 1024.),
        _ => format!("{:.2} MiB", bytes as f64 / 1048576.),
    }
}

pub(super) fn copy_time_values(entry: &EntrySummary) -> [String; 2] {
    let today = Local::now().date_naive();
    [
        format_time(entry.first_copied_ms, today),
        format_time(Some(entry.copied_ms), today),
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
