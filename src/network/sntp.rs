// Simple SNTP client for getting current UTC time from pool.ntp.org
//
// Sends a single NTP v3 request and parses the transmit timestamp.
// Returns a UnixTimestamp that callers can convert to local time.

#[cfg(feature = "embedded")]
use embassy_net::{udp, Stack};

/// Seconds between NTP epoch (1900-01-01) and Unix epoch (1970-01-01)
#[cfg(feature = "embedded")]
const NTP_UNIX_OFFSET: u64 = 2_208_988_800;

/// Default Jerusalem offset (UTC+2) used before weather data provides the real offset
const DEFAULT_JERUSALEM_OFFSET_SECS: i32 = 2 * 3600;

/// NTP pool server
#[cfg(feature = "embedded")]
const NTP_SERVER: &str = "pool.ntp.org";

/// Result of an SNTP query: Unix timestamp in seconds
#[derive(Debug, Clone, Copy)]
pub struct SntpTime {
    /// Unix timestamp (seconds since 1970-01-01 00:00:00 UTC)
    pub unix_secs: u64,
}

impl SntpTime {
    /// Convert to a local DateTime using the given UTC offset (in seconds).
    /// The offset comes from OpenWeatherMap's `timezone` field and is DST-aware.
    pub fn to_local(&self, offset_secs: i32) -> LocalDateTime {
        let local_secs = self.unix_secs as i64 + offset_secs as i64;
        LocalDateTime::from_unix_secs(local_secs as u64)
    }

    /// Convert to Jerusalem time using default UTC+2.
    /// Prefer `to_local()` with the weather-provided offset for DST correctness.
    pub fn to_jerusalem(&self) -> LocalDateTime {
        self.to_local(DEFAULT_JERUSALEM_OFFSET_SECS)
    }
}

/// Simple date/time struct for display purposes
#[derive(Debug, Clone, Copy)]
pub struct LocalDateTime {
    pub year: u16,
    pub month: u8,
    pub day: u8,
    pub hour: u8,
    pub minute: u8,
    pub weekday: u8, // 0=Sun, 1=Mon, ... 6=Sat
}

impl LocalDateTime {
    fn from_unix_secs(secs: u64) -> Self {
        // Days since Unix epoch
        let days = (secs / 86400) as u32;
        let time_of_day = (secs % 86400) as u32;

        let hour = (time_of_day / 3600) as u8;
        let minute = ((time_of_day % 3600) / 60) as u8;

        // Jan 1, 1970 was a Thursday (weekday=4)
        let weekday = ((days + 4) % 7) as u8;

        // Convert days to year/month/day using a civil calendar algorithm
        // Based on Howard Hinnant's algorithm
        let z = days + 719468;
        let era = z / 146097;
        let doe = z - era * 146097;
        let yoe = (doe - doe / 1460 + doe / 36524 - doe / 146096) / 365;
        let y = yoe + era * 400;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let d = doy - (153 * mp + 2) / 5 + 1;
        let m = if mp < 10 { mp + 3 } else { mp - 9 };
        let year = if m <= 2 { y + 1 } else { y };

        Self {
            year: year as u16,
            month: m as u8,
            day: d as u8,
            hour,
            minute,
            weekday,
        }
    }

    /// Format as "Fri, Feb 14 2026"
    pub fn format_date(&self, buf: &mut heapless::String<32>) {
        let weekday = match self.weekday {
            0 => "Sun",
            1 => "Mon",
            2 => "Tue",
            3 => "Wed",
            4 => "Thu",
            5 => "Fri",
            6 => "Sat",
            _ => "???",
        };
        let month = match self.month {
            1 => "Jan",
            2 => "Feb",
            3 => "Mar",
            4 => "Apr",
            5 => "May",
            6 => "Jun",
            7 => "Jul",
            8 => "Aug",
            9 => "Sep",
            10 => "Oct",
            11 => "Nov",
            12 => "Dec",
            _ => "???",
        };
        let _ = core::fmt::Write::write_fmt(
            buf,
            format_args!("{}, {} {} {}", weekday, month, self.day, self.year),
        );
    }

    /// Format as "HH:MM"
    pub fn format_time(&self, buf: &mut heapless::String<8>) {
        let _ = core::fmt::Write::write_fmt(
            buf,
            format_args!("{:02}:{:02}", self.hour, self.minute),
        );
    }
}

/// Query an NTP server and return the current time.
#[cfg(feature = "embedded")]
pub async fn sync_time(stack: Stack<'_>) -> Result<SntpTime, &'static str> {
    use embassy_net::dns::DnsQueryType;

    // Resolve NTP server
    let addrs = stack
        .dns_query(NTP_SERVER, DnsQueryType::A)
        .await
        .map_err(|_| "DNS failed")?;

    let server_addr = addrs.first().ok_or("no DNS result")?;

    // Open UDP socket
    let mut rx_meta = [udp::PacketMetadata::EMPTY; 1];
    let mut rx_buf = [0u8; 64];
    let mut tx_meta = [udp::PacketMetadata::EMPTY; 1];
    let mut tx_buf = [0u8; 64];

    let mut socket = udp::UdpSocket::new(
        stack,
        &mut rx_meta,
        &mut rx_buf,
        &mut tx_meta,
        &mut tx_buf,
    );
    socket.bind(0).map_err(|_| "bind failed")?;

    // Build NTP request (48 bytes, client mode v3)
    let mut request = [0u8; 48];
    request[0] = 0x1B; // LI=0, Version=3, Mode=3 (client)

    let endpoint = embassy_net::IpEndpoint::new(*server_addr, 123);
    socket
        .send_to(&request, endpoint)
        .await
        .map_err(|_| "send failed")?;

    // Wait for response with timeout
    let mut resp_buf = [0u8; 48];
    let result = embassy_time::with_timeout(
        embassy_time::Duration::from_secs(5),
        socket.recv_from(&mut resp_buf),
    )
    .await;

    let (n, _) = match result {
        Ok(Ok(r)) => r,
        Ok(Err(_)) => return Err("recv failed"),
        Err(_) => return Err("timeout"),
    };

    if n < 48 {
        return Err("short response");
    }

    // Extract transmit timestamp (bytes 40-43 = seconds since 1900)
    let ntp_secs = u32::from_be_bytes([resp_buf[40], resp_buf[41], resp_buf[42], resp_buf[43]]);

    if ntp_secs == 0 {
        return Err("zero timestamp");
    }

    let unix_secs = ntp_secs as u64 - NTP_UNIX_OFFSET;

    Ok(SntpTime { unix_secs })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn test_local_datetime_known_date() {
        // 2026-02-14 12:00:00 UTC = Saturday
        // Unix timestamp: calculated from known epoch
        // 2026-02-14 = 56 years + leap days + days in 2026
        // Let's use a known value: 2026-02-14T00:00:00Z = 1771027200
        let dt = LocalDateTime::from_unix_secs(1771027200);
        assert_eq!(dt.year, 2026);
        assert_eq!(dt.month, 2);
        assert_eq!(dt.day, 14);
        assert_eq!(dt.weekday, 6); // Saturday
    }

    #[test]
    fn test_unix_epoch() {
        let dt = LocalDateTime::from_unix_secs(0);
        assert_eq!(dt.year, 1970);
        assert_eq!(dt.month, 1);
        assert_eq!(dt.day, 1);
        assert_eq!(dt.hour, 0);
        assert_eq!(dt.minute, 0);
        assert_eq!(dt.weekday, 4); // Thursday
    }

    #[test]
    fn test_jerusalem_offset() {
        // 2026-02-14T10:30:00 UTC -> 12:30 Jerusalem (UTC+2 winter)
        let sntp = SntpTime {
            unix_secs: 1771065000, // ~10:30 UTC on Feb 14
        };
        let local = sntp.to_local(2 * 3600);
        assert_eq!(local.hour, 12);
        assert_eq!(local.minute, 30);

        // Same time with UTC+3 (summer) -> 13:30
        let local_summer = sntp.to_local(3 * 3600);
        assert_eq!(local_summer.hour, 13);
        assert_eq!(local_summer.minute, 30);
    }

    #[test]
    fn test_format_date() {
        let dt = LocalDateTime {
            year: 2026,
            month: 2,
            day: 14,
            hour: 12,
            minute: 30,
            weekday: 6,
        };
        let mut buf = heapless::String::<32>::new();
        dt.format_date(&mut buf);
        assert_eq!(buf.as_str(), "Sat, Feb 14 2026");
    }

    #[test]
    fn test_format_time() {
        let dt = LocalDateTime {
            year: 2026,
            month: 2,
            day: 14,
            hour: 9,
            minute: 5,
            weekday: 6,
        };
        let mut buf = heapless::String::<8>::new();
        dt.format_time(&mut buf);
        assert_eq!(buf.as_str(), "09:05");
    }
}
