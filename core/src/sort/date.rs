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

/// `+09:00` / `-07:00` の時差を秒にする（末尾の NUL・空白は許す）。空欄・ありえない値は `None`
pub(crate) fn parse_exif_offset(text: &str) -> Option<i64> {
    let bytes = text.trim_end_matches(['\0', ' ']).as_bytes();
    let &[sign @ (b'+' | b'-'), h1, h2, b':', m1, m2] = bytes else {
        return None;
    };
    let two = |a: u8, b: u8| {
        (a.is_ascii_digit() && b.is_ascii_digit())
            .then(|| i64::from(a - b'0') * 10 + i64::from(b - b'0'))
    };
    let (hours, minutes) = (two(h1, h2)?, two(m1, m2)?);
    if hours > 14 || minutes > 59 {
        return None;
    }
    let seconds = (hours * 60 + minutes) * 60;
    Some(if sign == b'-' { -seconds } else { seconds })
}

impl CaptureTime {
    /// 西暦 1 年 1 月 1 日 0 時からの秒数（差を取るために使う）
    pub(crate) fn seconds(&self) -> i64 {
        let past = i64::from(self.year) - 1;
        let days = past * 365 + past / 4 - past / 100
            + past / 400
            + (1..self.month)
                .map(|month| i64::from(days_in_month(self.year, month)))
                .sum::<i64>()
            + i64::from(self.day)
            - 1;
        let minutes = (days * 24 + i64::from(self.hour)) * 60 + i64::from(self.minute);
        minutes * 60 + i64::from(self.second)
    }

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
    fn offsets_are_read_in_seconds() {
        assert_eq!(parse_exif_offset("+09:00"), Some(32_400));
        assert_eq!(parse_exif_offset("-03:30\0"), Some(-12_600));
        for text in ["", "   :  ", "09:00", "+0900", "+99:00", "+09:60", "Z"] {
            assert_eq!(parse_exif_offset(text), None, "{text:?}");
        }
    }

    /// 1970 年と 2000 年の間は 10,957 日。うるう日と年の境目も通る
    #[test]
    fn seconds_count_real_days() {
        let at = |text| parse_exif_datetime(text).unwrap().seconds();
        let day = 86_400;
        assert_eq!(
            at("2000:01:01 00:00:00") - at("1970:01:01 00:00:00"),
            10_957 * day
        );
        assert_eq!(
            at("2028:03:01 00:00:00") - at("2028:02:28 00:00:00"),
            2 * day
        );
        assert_eq!(at("2027:01:01 00:00:00") - at("2026:12:31 23:59:59"), 1);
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
