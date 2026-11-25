//! 撮影日時（Exif の `DateTimeOriginal`）の解釈と、振り分け先のフォルダー名

/// Exif の日時（タイムゾーンなし。カメラの時計のまま）
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct CaptureTime {
    year: i32,
    month: u32,
    day: u32,
    hour: u32,
    minute: u32,
    second: u32,
}

fn is_leap(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

fn days_in_month(year: i32, month: u32) -> u32 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        _ if is_leap(year) => 29,
        _ => 28,
    }
}

/// `YYYY:MM:DD HH:MM:SS`（末尾の NUL・空白は許す）。空欄・存在しない日時は `None`
pub(crate) fn parse_exif_datetime(text: &str) -> Option<CaptureTime> {
    let text = text.trim_end_matches(['\0', ' ']);
    let bytes = text.as_bytes();
    if bytes.len() != 19 {
        return None;
    }
    // 区切りの位置と、数字の位置を固定で確かめる
    for (i, &b) in bytes.iter().enumerate() {
        let ok = match i {
            4 | 7 | 13 | 16 => b == b':',
            10 => b == b' ',
            _ => b.is_ascii_digit(),
        };
        if !ok {
            return None;
        }
    }
    let num = |range: std::ops::Range<usize>| text[range].parse::<u32>().ok();
    let year = i32::try_from(num(0..4)?).ok()?;
    let (month, day) = (num(5..7)?, num(8..10)?);
    let (hour, minute, second) = (num(11..13)?, num(14..16)?, num(17..19)?);
    let valid = year >= 1
        && (1..=12).contains(&month)
        && (1..=days_in_month(year, month)).contains(&day)
        && hour < 24
        && minute < 60
        && second < 60;
    valid.then_some(CaptureTime {
        year,
        month,
        day,
        hour,
        minute,
        second,
    })
}

impl CaptureTime {
    /// `YYYY-MM-DD HH:MM:SS`
    pub(crate) fn display(&self) -> String {
        format!(
            "{:04}-{:02}-{:02} {:02}:{:02}:{:02}",
            self.year, self.month, self.day, self.hour, self.minute, self.second
        )
    }
}

/// 振り分け先のフォルダー名 `yymmdd`。`cutoff_hour` より前の時刻は前日に数える（0 は暦どおり）
pub(crate) fn folder_name(time: &CaptureTime, cutoff_hour: u8) -> String {
    let (mut year, mut month, mut day) = (time.year, time.month, time.day);
    if time.hour < u32::from(cutoff_hour) {
        if day > 1 {
            day -= 1;
        } else {
            if month > 1 {
                month -= 1;
            } else {
                month = 12;
                year -= 1;
            }
            day = days_in_month(year, month);
        }
    }
    format!("{:02}{month:02}{day:02}", year.rem_euclid(100))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(text: &str, cutoff: u8) -> String {
        folder_name(&parse_exif_datetime(text).expect("valid datetime"), cutoff)
    }

    #[test]
    fn before_the_cutoff_goes_to_the_previous_day() {
        assert_eq!(folder("2026:11:24 03:59:59", 4), "261123");
        assert_eq!(folder("2026:11:24 04:00:00", 4), "261124");
    }

    #[test]
    fn the_spec_examples() {
        assert_eq!(folder("2026:11:23 23:00:00", 4), "261123");
        assert_eq!(folder("2026:11:24 01:30:00", 4), "261123");
    }

    #[test]
    fn crossing_a_year_and_a_month() {
        assert_eq!(folder("2027:01:01 02:00:00", 4), "261231");
        assert_eq!(folder("2028:03:01 01:00:00", 4), "280229"); // 閏年
        assert_eq!(folder("2026:03:01 01:00:00", 4), "260228");
    }

    #[test]
    fn cutoff_zero_is_the_calendar_day() {
        assert_eq!(folder("2026:11:24 00:00:01", 0), "261124");
    }

    #[test]
    fn parse_accepts_trailing_nul_and_spaces() {
        for text in [
            "2026:11:24 04:00:00\0",
            "2026:11:24 04:00:00  ",
            "2026:11:24 04:00:00 \0",
        ] {
            let time = parse_exif_datetime(text).unwrap_or_else(|| panic!("{text:?}"));
            assert_eq!(time.display(), "2026-11-24 04:00:00");
        }
    }

    #[test]
    fn parse_rejects_blank_and_impossible_values() {
        for text in [
            "    :  :     :  :  ",
            "0000:00:00 00:00:00",
            "2026:02:30 10:00:00",
            "2026:11:24 24:00:00",
            "2026:11:24 10:60:00",
            "2027:02:29 10:00:00",
            "",
            "2026-11-24 04:00:00",
        ] {
            assert_eq!(parse_exif_datetime(text), None, "{text:?}");
        }
    }
}
