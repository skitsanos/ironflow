//! Evaluate civil time in UTC so only ScheduleZone applies zone rules (IF-231).
use std::str::FromStr;

use jiff::{civil, tz::TimeZone};

/// One parsed expression in the six-field form `cron` reads.
#[derive(Clone, Debug)]
pub(super) struct Expression(cron::Schedule);

impl Expression {
    /// Parse `seconds minute hour day month weekday`. `None` when `cron`
    /// rejects the expression.
    pub(super) fn parse(six_fields: &str) -> Option<Self> {
        cron::Schedule::from_str(six_fields).ok().map(Self)
    }

    /// The first matching wall-clock time strictly after `after`, or `None`
    /// once the expression has no later match within IronFlow's 1970–2100 range.
    pub(super) fn next_after(&self, after: civil::DateTime) -> Option<civil::DateTime> {
        let cursor = after.to_zoned_datetime(TimeZone::UTC).ok()?;
        let next = self.0.after(cursor).next()?.datetime();
        (next.year() <= 2100).then_some(next)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn every_minute() -> Expression {
        Expression::parse("0 * * * * *").unwrap()
    }

    #[test]
    fn the_next_match_is_strictly_after_the_cursor_to_the_nanosecond() {
        let minutely = every_minute();
        let four = civil::datetime(2026, 5, 1, 4, 0, 0, 0);
        let just_before = civil::datetime(2026, 5, 1, 3, 59, 59, 999_999_999);
        let just_after = civil::datetime(2026, 5, 1, 4, 0, 0, 1);
        let next = civil::datetime(2026, 5, 1, 4, 1, 0, 0);
        assert_eq!(minutely.next_after(just_before), Some(four));
        assert_eq!(minutely.next_after(four), Some(next));
        assert_eq!(minutely.next_after(just_after), Some(next));
    }

    #[test]
    fn matches_stop_at_the_existing_schedule_horizon() {
        let minutely = every_minute();
        let last = civil::datetime(2100, 12, 31, 23, 59, 0, 0);
        assert_eq!(
            minutely.next_after(civil::datetime(2100, 12, 31, 23, 58, 30, 0)),
            Some(last)
        );
        assert_eq!(minutely.next_after(last), None);
        assert_eq!(minutely.next_after(civil::DateTime::MAX), None);
        // Before the first year the next match is the first one of 1970.
        assert_eq!(
            minutely.next_after(civil::datetime(1900, 1, 1, 0, 0, 0, 0)),
            Some(civil::datetime(1970, 1, 1, 0, 0, 0, 0))
        );
    }

    #[test]
    fn an_expression_cron_rejects_does_not_parse() {
        assert!(Expression::parse("0 61 * * * *").is_none());
    }
}
