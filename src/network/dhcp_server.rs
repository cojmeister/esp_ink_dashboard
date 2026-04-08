// Minimal DHCP server for AP mode provisioning
//
// Hands out a single IP address (192.168.4.100) to clients connecting to the AP.
// Only supports DISCOVER->OFFER and REQUEST->ACK flows.

#[cfg(feature = "embedded")]
use defmt::{debug, error, info, warn};

#[cfg(feature = "embedded")]
use embassy_net::{udp::UdpSocket, Stack};

// DHCP message types
#[cfg(feature = "embedded")]
const DHCP_DISCOVER: u8 = 1;
#[cfg(feature = "embedded")]
const DHCP_OFFER: u8 = 2;
#[cfg(feature = "embedded")]
const DHCP_REQUEST: u8 = 3;
#[cfg(feature = "embedded")]
const DHCP_ACK: u8 = 5;

// DHCP opcodes
#[cfg(feature = "embedded")]
const BOOTREQUEST: u8 = 1;
#[cfg(feature = "embedded")]
const BOOTREPLY: u8 = 2;

// DHCP magic cookie
#[cfg(feature = "embedded")]
const MAGIC_COOKIE: [u8; 4] = [99, 130, 83, 99];

// Our AP network settings
#[cfg(feature = "embedded")]
const SERVER_IP: [u8; 4] = [192, 168, 4, 1];
#[cfg(feature = "embedded")]
const CLIENT_IP: [u8; 4] = [192, 168, 4, 100];
#[cfg(feature = "embedded")]
const SUBNET_MASK: [u8; 4] = [255, 255, 255, 0];
#[cfg(feature = "embedded")]
const LEASE_TIME: u32 = 3600; // 1 hour

#[cfg(feature = "embedded")]
pub async fn dhcp_server_task(stack: &'static Stack<'static>) -> ! {
    info!("DHCP server starting...");

    // Wait for stack to be ready
    loop {
        if stack.is_link_up() {
            break;
        }
        embassy_time::Timer::after(embassy_time::Duration::from_millis(100)).await;
    }

    let mut rx_buffer = [0u8; 600];
    let mut tx_buffer = [0u8; 600];
    let mut rx_meta = [embassy_net::udp::PacketMetadata::EMPTY; 2];
    let mut tx_meta = [embassy_net::udp::PacketMetadata::EMPTY; 2];

    let mut socket = UdpSocket::new(
        *stack,
        &mut rx_meta,
        &mut rx_buffer,
        &mut tx_meta,
        &mut tx_buffer,
    );

    // Bind to DHCP server port
    if let Err(e) = socket.bind(67) {
        error!("Failed to bind DHCP server to port 67: {:?}", e);
        loop {
            embassy_time::Timer::after(embassy_time::Duration::from_secs(60)).await;
        }
    }

    info!("DHCP server listening on port 67");

    let mut rx_buf = [0u8; 576];
    let mut tx_buf = [0u8; 576];

    loop {
        let (n, _from) = match socket.recv_from(&mut rx_buf).await {
            Ok(result) => result,
            Err(e) => {
                warn!("DHCP recv error: {:?}", e);
                continue;
            }
        };

        if n < 240 {
            debug!("DHCP packet too short: {} bytes", n);
            continue;
        }

        // Verify this is a BOOTREQUEST
        if rx_buf[0] != BOOTREQUEST {
            continue;
        }

        // Check magic cookie at offset 236
        if rx_buf[236..240] != MAGIC_COOKIE {
            debug!("Invalid DHCP magic cookie");
            continue;
        }

        // Find DHCP message type option (option 53)
        let msg_type = find_dhcp_option(&rx_buf[240..n], 53);
        let msg_type = match msg_type {
            Some(&[t]) => t,
            _ => {
                debug!("No DHCP message type option found");
                continue;
            }
        };

        debug!("DHCP message type: {}", msg_type);

        let response_type = match msg_type {
            DHCP_DISCOVER => {
                info!("DHCP DISCOVER received");
                DHCP_OFFER
            }
            DHCP_REQUEST => {
                info!("DHCP REQUEST received");
                DHCP_ACK
            }
            _ => {
                debug!("Ignoring DHCP message type {}", msg_type);
                continue;
            }
        };

        // Build response in tx_buf using data from rx_buf
        let response_len = build_dhcp_response(
            &mut tx_buf,
            &rx_buf[..n],
            response_type,
        );

        // Send to broadcast (255.255.255.255:68)
        let dest = embassy_net::IpEndpoint::new(
            embassy_net::IpAddress::v4(255, 255, 255, 255),
            68,
        );

        if let Err(e) = socket.send_to(&tx_buf[..response_len], dest).await {
            warn!("DHCP send error: {:?}", e);
        } else {
            info!("DHCP {} sent to client", if response_type == DHCP_OFFER { "OFFER" } else { "ACK" });
        }
    }
}

/// Find a DHCP option by code in the options section
/// Returns a slice of the option's data bytes, or None
#[cfg(feature = "embedded")]
fn find_dhcp_option<'a>(options: &'a [u8], code: u8) -> Option<&'a [u8]> {
    let mut i = 0;
    while i < options.len() {
        let opt_code = options[i];
        if opt_code == 255 {
            // End option
            break;
        }
        if opt_code == 0 {
            // Padding
            i += 1;
            continue;
        }
        if i + 1 >= options.len() {
            break;
        }
        let opt_len = options[i + 1] as usize;
        if i + 2 + opt_len > options.len() {
            break;
        }
        if opt_code == code {
            return Some(&options[i + 2..i + 2 + opt_len]);
        }
        i += 2 + opt_len;
    }
    None
}

/// Build a DHCP response (OFFER or ACK) in-place
/// Uses the request packet to extract transaction ID and client MAC
/// Returns the length of the response
#[cfg(feature = "embedded")]
fn build_dhcp_response(
    response: &mut [u8; 576],
    request: &[u8],
    msg_type: u8,
) -> usize {
    // Copy transaction ID (xid) and client hardware address from request
    let xid = [request[4], request[5], request[6], request[7]];
    let chaddr = &request[28..44]; // Client hardware address (16 bytes)

    // Clear response buffer
    response.fill(0);

    // BOOTP header
    response[0] = BOOTREPLY; // op
    response[1] = 1; // htype (Ethernet)
    response[2] = 6; // hlen (MAC = 6 bytes)
    response[3] = 0; // hops

    // Transaction ID
    response[4..8].copy_from_slice(&xid);

    // Flags - broadcast
    response[10] = 0x80;
    response[11] = 0x00;

    // yiaddr (your IP address - the IP we're giving the client)
    response[16..20].copy_from_slice(&CLIENT_IP);

    // siaddr (server IP address)
    response[20..24].copy_from_slice(&SERVER_IP);

    // chaddr (client hardware address)
    response[28..44].copy_from_slice(chaddr);

    // Magic cookie
    response[236..240].copy_from_slice(&MAGIC_COOKIE);

    // DHCP options starting at offset 240
    let mut pos = 240;

    // Option 53: DHCP Message Type
    response[pos] = 53;
    response[pos + 1] = 1;
    response[pos + 2] = msg_type;
    pos += 3;

    // Option 54: Server Identifier
    response[pos] = 54;
    response[pos + 1] = 4;
    response[pos + 2..pos + 6].copy_from_slice(&SERVER_IP);
    pos += 6;

    // Option 51: Lease Time
    response[pos] = 51;
    response[pos + 1] = 4;
    response[pos + 2..pos + 6].copy_from_slice(&LEASE_TIME.to_be_bytes());
    pos += 6;

    // Option 1: Subnet Mask
    response[pos] = 1;
    response[pos + 1] = 4;
    response[pos + 2..pos + 6].copy_from_slice(&SUBNET_MASK);
    pos += 6;

    // Option 3: Router (Gateway)
    response[pos] = 3;
    response[pos + 1] = 4;
    response[pos + 2..pos + 6].copy_from_slice(&SERVER_IP);
    pos += 6;

    // Option 6: DNS Server (point to ourselves for captive portal DNS)
    response[pos] = 6;
    response[pos + 1] = 4;
    response[pos + 2..pos + 6].copy_from_slice(&SERVER_IP);
    pos += 6;

    // Option 255: End
    response[pos] = 255;
    pos += 1;

    pos
}
