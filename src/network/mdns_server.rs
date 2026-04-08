// mDNS responder for STA mode
//
// Responds to mDNS queries for "ink-dashboard.local" with the device's IP
// address, allowing users to access the web interface without knowing the
// DHCP-assigned IP. Follows the same pattern as dns_server.rs.

#[cfg(feature = "embedded")]
use defmt::{debug, error, info, warn};

#[cfg(feature = "embedded")]
use embassy_net::{udp::UdpSocket, Stack};

/// The hostname we respond to (without ".local" suffix in label form).
/// Wire format: \x0dink-dashboard\x05local\x00
#[cfg(any(feature = "embedded", test))]
const HOSTNAME_LABELS: &[u8] = b"\x0dink-dashboard\x05local\x00";

/// Check if the DNS question starting at `start` matches our hostname
/// (ink-dashboard.local, type A, class IN).
///
/// Returns `Some(end)` where `end` is the index past QTYPE+QCLASS if it
/// matches, or `None` otherwise.
#[cfg(any(feature = "embedded", test))]
fn matches_our_hostname(data: &[u8], start: usize) -> Option<usize> {
    let name_len = HOSTNAME_LABELS.len(); // 22 bytes
    let needed = start + name_len + 4; // +4 for QTYPE + QCLASS
    if needed > data.len() {
        return None;
    }

    // Case-insensitive comparison of the DNS name labels
    for i in 0..name_len {
        let a = data[start + i];
        let b = HOSTNAME_LABELS[i];
        // Length bytes and null terminator must match exactly
        if !(b'a'..=b'z').contains(&b) {
            if a != b {
                return None;
            }
        } else {
            // ASCII letter — compare case-insensitively
            if a.to_ascii_lowercase() != b {
                return None;
            }
        }
    }

    let qtype_offset = start + name_len;
    // QTYPE must be A (1) and QCLASS must be IN (1) — unicast bit (0x80) may be set on class
    let qtype = u16::from_be_bytes([data[qtype_offset], data[qtype_offset + 1]]);
    let qclass = u16::from_be_bytes([data[qtype_offset + 2], data[qtype_offset + 3]]);
    if qtype != 1 || (qclass & 0x7FFF) != 1 {
        return None;
    }

    Some(needed)
}

/// Build an mDNS response for our hostname.
///
/// Only responds to standard queries (QR=0) that match our hostname.
/// Returns `Some(len)` with the response length, or `None` to skip.
#[cfg(any(feature = "embedded", test))]
fn build_mdns_response(request: &[u8], response: &mut [u8], ip: [u8; 4]) -> Option<usize> {
    // Minimum DNS header
    if request.len() < 12 {
        return None;
    }

    // Only respond to queries (QR bit = 0)
    if request[2] & 0x80 != 0 {
        return None;
    }

    // Check the question section matches our hostname
    let q_end = matches_our_hostname(request, 12)?;
    let q_section_len = q_end - 12;

    // Response: 12 (header) + question + 16 (answer)
    let resp_len = 12 + q_section_len + 16;
    if resp_len > response.len() {
        return None;
    }

    // --- Header ---
    // Transaction ID (usually 0 for mDNS, but copy from request)
    response[0] = request[0];
    response[1] = request[1];
    // Flags: QR=1, AA=1 (authoritative)
    response[2] = 0x84;
    response[3] = 0x00;
    // Question count: 1
    response[4] = 0;
    response[5] = 1;
    // Answer count: 1
    response[6] = 0;
    response[7] = 1;
    // Authority + additional: 0
    response[8] = 0;
    response[9] = 0;
    response[10] = 0;
    response[11] = 0;

    // --- Question section (copy verbatim) ---
    response[12..12 + q_section_len].copy_from_slice(&request[12..q_end]);

    // --- Answer record ---
    let a = 12 + q_section_len;
    // Name pointer to offset 12
    response[a] = 0xC0;
    response[a + 1] = 0x0C;
    // Type A (1)
    response[a + 2] = 0;
    response[a + 3] = 1;
    // Class IN (1) with cache-flush bit set (0x8001)
    response[a + 4] = 0x80;
    response[a + 5] = 0x01;
    // TTL: 120 seconds
    response[a + 6] = 0;
    response[a + 7] = 0;
    response[a + 8] = 0;
    response[a + 9] = 120;
    // RDLENGTH: 4
    response[a + 10] = 0;
    response[a + 11] = 4;
    // RDATA: IP address
    response[a + 12] = ip[0];
    response[a + 13] = ip[1];
    response[a + 14] = ip[2];
    response[a + 15] = ip[3];

    Some(resp_len)
}

#[cfg(feature = "embedded")]
pub async fn mdns_server_task(stack: &'static Stack<'static>) -> ! {
    info!("mDNS responder starting...");

    // Wait for link + DHCP config
    loop {
        if stack.is_link_up() && stack.config_v4().is_some() {
            break;
        }
        embassy_time::Timer::after(embassy_time::Duration::from_millis(100)).await;
    }

    let mut rx_buffer = [0u8; 512];
    let mut tx_buffer = [0u8; 512];
    let mut rx_meta = [embassy_net::udp::PacketMetadata::EMPTY; 2];
    let mut tx_meta = [embassy_net::udp::PacketMetadata::EMPTY; 2];

    let mut socket = UdpSocket::new(
        *stack,
        &mut rx_meta,
        &mut rx_buffer,
        &mut tx_meta,
        &mut tx_buffer,
    );

    // Join mDNS multicast group
    let mdns_group = embassy_net::Ipv4Address::new(224, 0, 0, 251);
    if let Err(e) = stack.join_multicast_group(mdns_group) {
        error!("Failed to join mDNS multicast group: {:?}", e);
    }

    if let Err(e) = socket.bind(5353) {
        error!("Failed to bind mDNS to port 5353: {:?}", e);
        loop {
            embassy_time::Timer::after(embassy_time::Duration::from_secs(60)).await;
        }
    }

    info!("mDNS responder listening on port 5353 for ink-dashboard.local");

    let mut rx_buf = [0u8; 512];
    let mut tx_buf = [0u8; 512];

    let mdns_endpoint = embassy_net::IpEndpoint::new(
        embassy_net::IpAddress::Ipv4(embassy_net::Ipv4Address::new(224, 0, 0, 251)),
        5353,
    );

    loop {
        let (n, _from) = match socket.recv_from(&mut rx_buf).await {
            Ok(result) => result,
            Err(e) => {
                warn!("mDNS recv error: {:?}", e);
                continue;
            }
        };

        // Get our current IP
        let ip = match stack.config_v4() {
            Some(config) => config.address.address().octets(),
            None => continue,
        };

        if let Some(resp_len) = build_mdns_response(&rx_buf[..n], &mut tx_buf, ip) {
            debug!("mDNS: responding to query for ink-dashboard.local");
            if let Err(e) = socket.send_to(&tx_buf[..resp_len], mdns_endpoint).await {
                warn!("mDNS send error: {:?}", e);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    extern crate alloc;

    /// Build an mDNS query for a given set of labels
    fn make_mdns_query(domain_labels: &[&[u8]]) -> alloc::vec::Vec<u8> {
        let mut pkt = alloc::vec::Vec::new();
        // Header
        pkt.extend_from_slice(&[0x00, 0x00]); // ID = 0 (mDNS)
        pkt.extend_from_slice(&[0x00, 0x00]); // Flags: standard query
        pkt.extend_from_slice(&[0x00, 0x01]); // QDCOUNT = 1
        pkt.extend_from_slice(&[0x00, 0x00]); // ANCOUNT = 0
        pkt.extend_from_slice(&[0x00, 0x00]); // NSCOUNT = 0
        pkt.extend_from_slice(&[0x00, 0x00]); // ARCOUNT = 0
        // Question
        for label in domain_labels {
            pkt.push(label.len() as u8);
            pkt.extend_from_slice(label);
        }
        pkt.push(0); // null terminator
        pkt.extend_from_slice(&[0x00, 0x01]); // QTYPE = A
        pkt.extend_from_slice(&[0x00, 0x01]); // QCLASS = IN
        pkt
    }

    #[test]
    fn test_matches_our_hostname() {
        let query = make_mdns_query(&[b"ink-dashboard", b"local"]);
        let result = matches_our_hostname(&query, 12);
        assert!(result.is_some());
        assert_eq!(result.unwrap(), query.len());
    }

    #[test]
    fn test_ignores_other_hostname() {
        let query = make_mdns_query(&[b"other-device", b"local"]);
        let result = matches_our_hostname(&query, 12);
        assert!(result.is_none());
    }

    #[test]
    fn test_build_mdns_response() {
        let query = make_mdns_query(&[b"ink-dashboard", b"local"]);
        let mut resp = [0u8; 512];
        let ip = [192, 168, 1, 42];
        let len = build_mdns_response(&query, &mut resp, ip).unwrap();

        // Check flags: QR=1, AA=1
        assert_eq!(resp[2], 0x84);
        assert_eq!(resp[3], 0x00);
        // Answer count = 1
        assert_eq!(resp[6], 0);
        assert_eq!(resp[7], 1);
        // Cache-flush bit + class IN
        let a = len - 16;
        assert_eq!(resp[a + 4], 0x80);
        assert_eq!(resp[a + 5], 0x01);
        // TTL = 120
        assert_eq!(resp[a + 9], 120);
        // IP address in answer
        assert_eq!(resp[len - 4], 192);
        assert_eq!(resp[len - 3], 168);
        assert_eq!(resp[len - 2], 1);
        assert_eq!(resp[len - 1], 42);
    }

    #[test]
    fn test_ignores_responses() {
        // Build a packet with QR=1 (response, not query)
        let mut pkt = make_mdns_query(&[b"ink-dashboard", b"local"]);
        pkt[2] = 0x84; // Set QR bit
        let mut resp = [0u8; 512];
        let result = build_mdns_response(&pkt, &mut resp, [192, 168, 1, 1]);
        assert!(result.is_none());
    }

    #[test]
    fn test_too_short_packet() {
        let short = [0u8; 6];
        let mut resp = [0u8; 512];
        let result = build_mdns_response(&short, &mut resp, [192, 168, 1, 1]);
        assert!(result.is_none());
    }
}
