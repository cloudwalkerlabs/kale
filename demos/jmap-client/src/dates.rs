use jiff::{Timestamp, ZonedDateTime, tz::TimeZone};

/// Formats a JMAP `receivedAt` timestamp the way mail clients display it:
/// the time for messages received today, the weekday for the past week, and
/// the day and month before that. Reactive has no locale-aware date
/// formatting, so this demo formats in English; see the gap log.
pub fn received(received_at: &str) -> String {
    let Ok(timestamp) = received_at.parse::<Timestamp>() else {
        return received_at.to_owned();
    };
    format_zoned(
        timestamp.to_zoned_datetime(TimeZone::system()),
        ZonedDateTime::now(),
    )
}

pub fn full(received_at: &str) -> String {
    received_at
        .parse::<Timestamp>()
        .map(|time| {
            time.to_zoned_datetime(TimeZone::system())
                .strftime("%a, %d %b %Y · %H:%M")
                .to_string()
        })
        .unwrap_or_else(|_| received_at.to_owned())
}

/// Buckets a parsed timestamp against `now`, both in the same time zone.
pub fn format_zoned(local: ZonedDateTime, now: ZonedDateTime) -> String {
    let today = now.date();
    let day = local.date();
    if day >= today {
        local.strftime("%H:%M").to_string()
    } else if (today - day).get_days() < 7 {
        local.strftime("%a").to_string()
    } else if day.year() == today.year() {
        local.strftime("%d %b").to_string()
    } else {
        local.strftime("%d %b %Y").to_string()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use jiff::{ToSpan, civil};

    fn zoned(year: i32, month: u8, day: u8, hour: u8, minute: u8) -> ZonedDateTime {
        civil::date(year as i16, month as i8, day as i8)
            .at(hour as i8, minute as i8, 0, 0)
            .to_zoned_datetime(TimeZone::UTC)
            .unwrap()
    }

    #[test]
    fn received_dates_follow_mail_client_buckets() {
        let now = zoned(2026, 12, 12, 15, 30); // A Saturday.
        assert_eq!(
            format_zoned(zoned(2026, 12, 12, 9, 41), now.clone()),
            "09:41"
        );
        assert_eq!(
            format_zoned(zoned(2026, 12, 12, 23, 59), now.clone()),
            "23:59"
        );
        // A clock that runs ahead still reads as today's time.
        assert_eq!(
            format_zoned(zoned(2026, 12, 12, 18, 5), now.clone()),
            "18:05"
        );
        assert_eq!(format_zoned(zoned(2026, 12, 11, 20, 0), now.clone()), "Fri");
        assert_eq!(format_zoned(zoned(2026, 12, 7, 8, 0), now.clone()), "Mon");
        // Seven days back leaves the weekday window.
        assert_eq!(
            format_zoned(zoned(2026, 12, 5, 8, 0), now.clone()),
            "05 Dec"
        );
        assert_eq!(format_zoned(zoned(2025, 12, 20, 8, 0), now), "20 Dec 2025");
        // Midnight boundaries compare calendar days, not hours.
        assert_eq!(
            format_zoned(zoned(2026, 12, 12, 0, 1), zoned(2026, 12, 12, 0, 5)),
            "00:01"
        );
    }

    #[test]
    fn unparsable_timestamps_display_unchanged() {
        assert_eq!(received("not a timestamp"), "not a timestamp");
        assert_eq!(received("2026-12-12"), "2026-12-12");
    }

    #[test]
    fn parsed_timestamps_bucket_relative_to_the_local_clock() {
        // Whatever the machine's zone, a timestamp an hour old is today.
        let recent = (Timestamp::now() - 60.minutes())
            .strftime("%Y-%m-%dT%H:%M:%SZ")
            .to_string();
        let formatted = received(&recent);
        assert!(formatted.contains(':'), "{formatted}");
    }
}
