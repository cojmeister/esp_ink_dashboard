// Power module - Deep sleep and update scheduling

/// Calculate seconds until wake time.
///
/// If current time equals wake time, returns 0 (wake immediately).
/// Handles cross-midnight correctly.
pub fn seconds_until_wake(
    current_hour: u8,
    current_minute: u8,
    wake_hour: u8,
    wake_minute: u8,
) -> u64 {
    let current_mins = current_hour as i32 * 60 + current_minute as i32;
    let wake_mins = wake_hour as i32 * 60 + wake_minute as i32;

    let diff = wake_mins - current_mins;
    let minutes = if diff > 0 {
        diff as u64
    } else if diff == 0 {
        return 0;
    } else {
        // Cross midnight: add 24 hours
        (diff + 24 * 60) as u64
    };

    minutes * 60
}

#[cfg(feature = "embedded")]
pub fn enter_deep_sleep(rtc: &mut esp_hal::rtc_cntl::Rtc<'_>, duration_secs: u64) -> ! {
    use core::time::Duration;
    use esp_hal::rtc_cntl::sleep::TimerWakeupSource;

    let wakeup = TimerWakeupSource::new(Duration::from_secs(duration_secs));
    rtc.sleep_deep(&[&wakeup])
}

#[cfg(feature = "embedded")]
pub fn woke_from_deep_sleep() -> bool {
    use esp_hal::rtc_cntl::{reset_reason, SocResetReason};
    use esp_hal::system::Cpu;

    reset_reason(Cpu::ProCpu) == Some(SocResetReason::CoreDeepSleep)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_same_day_wake() {
        // 01:00 -> wake at 08:00 = 7 hours = 25200s
        assert_eq!(seconds_until_wake(1, 0, 8, 0), 25200);
    }

    #[test]
    fn test_cross_midnight_wake() {
        // 22:00 -> wake at 08:00 = 10 hours = 36000s
        assert_eq!(seconds_until_wake(22, 0, 8, 0), 36000);
    }

    #[test]
    fn test_already_at_wake_time() {
        // 08:00 -> wake at 08:00 = 0s (wake immediately)
        assert_eq!(seconds_until_wake(8, 0, 8, 0), 0);
    }

    #[test]
    fn test_one_minute_before_wake() {
        // 07:59 -> wake at 08:00 = 60s
        assert_eq!(seconds_until_wake(7, 59, 8, 0), 60);
    }

    #[test]
    fn test_just_past_midnight() {
        // 00:30 -> wake at 08:00 = 7.5 hours = 27000s
        assert_eq!(seconds_until_wake(0, 30, 8, 0), 27000);
    }

    #[test]
    fn test_late_evening() {
        // 23:00 -> wake at 06:30 = 7.5 hours = 27000s
        assert_eq!(seconds_until_wake(23, 0, 6, 30), 27000);
    }
}
