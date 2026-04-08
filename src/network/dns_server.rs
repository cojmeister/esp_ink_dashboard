// Captive portal DNS server for AP mode provisioning
//
// Answers ALL A-record queries with 192.168.4.1 so that client devices'
// connectivity-check probes land on our web server, triggering the captive
// portal popup.

#[cfg(feature = "embedded")]
use defmt::{debug, error, info, warn};

#[cfg(feature = "embedded")]
use embassy_net::{udp::UdpSocket, Stack};

#[cfg(any(feature = "embedded", test))]
const AP_IP: [u8; 4] = [192, 168, 4, 1];

/// Scan past a DNS label-encoded domain name, returning the index of the first
/// byte after the name (i.e. the start of QTYPE). Returns `None` if the name
/// is malformed or runs past `data.len()`.
#[cfg(any(feature = "embedded", test))]
fn find_question_end(data: &[u8], mut pos: usize) -> Option<usize> {
    loop {
        if pos >= data.len() {
            return None;
        }
        let len = data[pos] as usize;
        if len == 0 {
            // Null terminator — skip it, then 4 bytes for QTYPE + QCLASS
            pos += 1;
            if pos + 4 > data.len() {
                return None;
            }
            return Some(pos + 4);
        }
        if len & 0xC0 == 0xC0 {
            // Pointer (2 bytes) — skip pointer, then 4 bytes for QTYPE + QCLASS
            pos += 2;
            if pos + 4 > data.len() {
                return None;
            }
            return Some(pos + 4);
        }
        pos += 1 + len;
    }
}

/// Build a DNS response that answers with `AP_IP` for any A query.
///
/// Returns the response length, or `None` if the request is too short /
/// malformed.
#[cfg(any(feature = "embedded", test))]
fn build_dns_response(request: &[u8], response: &mut [u8]) -> Option<usize> {
    // Minimum DNS header is 12 bytes
    if request.len() < 12 {
        return None;
    }

    // Find where the first question section ends
    let q_end = find_question_end(request, 12)?;
    // Total question section bytes (header excluded)
    let q_section_len = q_end - 12;

    // We need: 12 (header) + question section + 16 (answer record)
    let resp_len = 12 + q_section_len + 16;
    if resp_len > response.len() {
        return None;
    }

    // --- Header ---
    // Transaction ID (copy from request)
    response[0] = request[0];
    response[1] = request[1];
    // Flags: response (0x80) | authoritative (0x04) | recursion available (0x80)
    response[2] = 0x81;
    response[3] = 0x80;
    // Question count (copy from request)
    response[4] = request[4];
    response[5] = request[5];
    // Answer count: 1
    response[6] = 0;
    response[7] = 1;
    // Authority + additional counts: 0
    response[8] = 0;
    response[9] = 0;
    response[10] = 0;
    response[11] = 0;

    // --- Question section (copy verbatim) ---
    response[12..12 + q_section_len].copy_from_slice(&request[12..q_end]);

    // --- Answer record ---
    let a = 12 + q_section_len;
    // Name pointer to offset 12 (the question name)
    response[a] = 0xC0;
    response[a + 1] = 0x0C;
    // Type A (1)
    response[a + 2] = 0;
    response[a + 3] = 1;
    // Class IN (1)
    response[a + 4] = 0;
    response[a + 5] = 1;
    // TTL: 60 seconds
    response[a + 6] = 0;
    response[a + 7] = 0;
    response[a + 8] = 0;
    response[a + 9] = 60;
    // RDLENGTH: 4
    response[a + 10] = 0;
    response[a + 11] = 4;
    // RDATA: IP address
    response[a + 12] = AP_IP[0];
    response[a + 13] = AP_IP[1];
    response[a + 14] = AP_IP[2];
    response[a + 15] = AP_IP[3];

    Some(resp_len)
}

#[cfg(feature = "embedded")]
pub async fn dns_server_task(stack: &'static Stack<'static>) -> ! {
    info!("DNS server starting...");

    // Wait for link
    loop {
        if stack.is_link_up() {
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

    if let Err(e) = socket.bind(53) {
        error!("Failed to bind DNS server to port 53: {:?}", e);
        loop {
            embassy_time::Timer::after(embassy_time::Duration::from_secs(60)).await;
        }
    }

    info!("DNS server listening on port 53");

    let mut rx_buf = [0u8; 512];
    let mut tx_buf = [0u8; 512];

    loop {
        let (n, from) = match socket.recv_from(&mut rx_buf).await {
            Ok(result) => result,
            Err(e) => {
                warn!("DNS recv error: {:?}", e);
                continue;
            }
        };

        debug!("DNS query received ({} bytes)", n);

        if let Some(resp_len) = build_dns_response(&rx_buf[..n], &mut tx_buf) {
            if let Err(e) = socket.send_to(&tx_buf[..resp_len], from).await {
                warn!("DNS send error: {:?}", e);
            }
        } else {
            debug!("Malformed DNS query, ignoring");
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Build a minimal DNS query for "example.com" type A class IN
    fn make_query(domain_labels: &[&[u8]], id: u16) -> alloc::vec::Vec<u8> {
        let mut pkt = alloc::vec::Vec::new();
        // Header
        pkt.extend_from_slice(&id.to_be_bytes()); // ID
        pkt.extend_from_slice(&[0x01, 0x00]); // Flags: standard query, recursion desired
        pkt.extend_from_slice(&[0x00, 0x01]); // QDCOUNT = 1
        pkt.extend_from_slice(&[0x00, 0x00]); // ANCOUNT = 0
        pkt.extend_from_slice(&[0x00, 0x00]); // NSCOUNT = 0
        pkt.extend_from_slice(&[0x00, 0x00]); // ARCOUNT = 0
        // Question: domain name in label format
        for label in domain_labels {
            pkt.push(label.len() as u8);
            pkt.extend_from_slice(label);
        }
        pkt.push(0); // null terminator
        pkt.extend_from_slice(&[0x00, 0x01]); // QTYPE = A
        pkt.extend_from_slice(&[0x00, 0x01]); // QCLASS = IN
        pkt
    }

    extern crate alloc;

    #[test]
    fn test_build_dns_response_basic() {
        let query = make_query(&[b"captive", b"apple", b"com"], 0x1234);
        let mut resp = [0u8; 512];
        let len = build_dns_response(&query, &mut resp).unwrap();

        // Check transaction ID preserved
        assert_eq!(resp[0], 0x12);
        assert_eq!(resp[1], 0x34);
        // Check flags (response + authoritative + recursion available)
        assert_eq!(resp[2], 0x81);
        assert_eq!(resp[3], 0x80);
        // Check answer count = 1
        assert_eq!(resp[6], 0);
        assert_eq!(resp[7], 1);
        // Check the answer IP at the end
        assert_eq!(resp[len - 4], 192);
        assert_eq!(resp[len - 3], 168);
        assert_eq!(resp[len - 2], 4);
        assert_eq!(resp[len - 1], 1);
    }

    #[test]
    fn test_build_dns_response_too_short() {
        // Less than 12 bytes should fail
        let short = [0u8; 6];
        let mut resp = [0u8; 512];
        assert!(build_dns_response(&short, &mut resp).is_none());
    }

    #[test]
    fn test_find_question_end_simple() {
        // "a.bc" → \x01a\x02bc\x00 + QTYPE(2) + QCLASS(2)
        let data = [0x01, b'a', 0x02, b'b', b'c', 0x00, 0x00, 0x01, 0x00, 0x01];
        // Starting at pos 0 in this slice:
        let end = find_question_end(&data, 0).unwrap();
        assert_eq!(end, 10); // 6 (name) + 4 (type+class)
    }

    #[test]
    fn test_find_question_end_truncated() {
        // Name that runs off the end
        let data = [0x05, b'h', b'e'];
        assert!(find_question_end(&data, 0).is_none());
    }

    #[test]
    fn test_different_transaction_ids() {
        let q1 = make_query(&[b"example", b"com"], 0xAABB);
        let q2 = make_query(&[b"example", b"com"], 0xCCDD);
        let mut r1 = [0u8; 512];
        let mut r2 = [0u8; 512];
        build_dns_response(&q1, &mut r1).unwrap();
        build_dns_response(&q2, &mut r2).unwrap();
        assert_eq!(r1[0..2], [0xAA, 0xBB]);
        assert_eq!(r2[0..2], [0xCC, 0xDD]);
    }
}
