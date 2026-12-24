use serde::Serialize;
use std::collections::BTreeMap;
use std::io::ErrorKind;
use std::net::{Ipv4Addr, SocketAddr, UdpSocket};
use std::time::{Duration, Instant};

const BROWSER_PORT: u16 = 3657;
const GAME_PORT: u16 = 3658;
const SCAN_DURATION: Duration = Duration::from_millis(2500);

// SWBF 2004 LAN browser request for the Steam/GOG build.
// https://lancommander.app/GameServers/StarWarsBattlefront/
const QUERY: [u8; 13] = [
    0x00, 0xff, 0xff, 0x00, 0x00, 0xca, 0xf7, 0xcf, 0x0e, 0x04, 0x10, 0x00, 0x00,
];

#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Found {
    pub name: String,
    pub ip: String,
}

// The reply is bit-packed in least-significant-bit-first order. A byte starting
// six bits into a packet spans the boundary between two physical bytes.
fn read_byte(data: &[u8], offset: usize) -> Option<u8> {
    let physical_byte = offset / 8;
    let bits_into_byte = offset % 8;
    let low = *data.get(physical_byte)?;
    if bits_into_byte == 0 {
        return Some(low);
    }
    let high = *data.get(physical_byte + 1)?;
    Some((low >> bits_into_byte) | (high << (8 - bits_into_byte)))
}

fn parse_reply(data: &[u8]) -> Option<String> {
    if data == QUERY {
        return None;
    }
    let length = usize::from(read_byte(data, 6)?);
    if length == 0 {
        return None;
    }
    // Require room for the advertised string and the subsequent server metadata.
    if data.len() * 8 < 6 + 8 + length * 8 + 8 {
        return None;
    }
    let bytes: Vec<u8> = (0..length)
        .map(|index| read_byte(data, 14 + index * 8))
        .collect::<Option<_>>()?;
    let decoded = String::from_utf8_lossy(&bytes);
    let name = decoded.trim();
    if name.is_empty() || decoded.chars().any(char::is_control) {
        return None;
    }
    Some(name.to_owned())
}

pub fn scan() -> Result<Vec<Found>, String> {
    let deadline = Instant::now() + SCAN_DURATION;
    let socket = UdpSocket::bind((Ipv4Addr::UNSPECIFIED, BROWSER_PORT)).map_err(|err| {
        format!(
            "Can't open UDP {BROWSER_PORT} for LAN discovery. Close the game or another LAN scan first. ({err})"
        )
    })?;
    socket
        .set_broadcast(true)
        .map_err(|err| format!("Can't enable LAN broadcast: {err}"))?;
    socket
        .set_write_timeout(Some(Duration::from_millis(200)))
        .map_err(|err| format!("Can't set LAN broadcast timeout: {err}"))?;
    socket
        .send_to(&QUERY, (Ipv4Addr::BROADCAST, BROWSER_PORT))
        .map_err(|err| format!("Can't send LAN discovery request: {err}"))?;

    let mut found = BTreeMap::new();
    // A maximal IPv4 UDP datagram fits without truncation.
    let mut packet = [0u8; 65536];
    loop {
        let remaining = deadline.saturating_duration_since(Instant::now());
        if remaining.is_zero() {
            break;
        }
        socket
            .set_read_timeout(Some(remaining))
            .map_err(|err| format!("Can't set LAN scan timeout: {err}"))?;
        match socket.recv_from(&mut packet) {
            Ok((length, SocketAddr::V4(source))) if source.port() == BROWSER_PORT => {
                let ip = *source.ip();
                if ip.is_unspecified() || ip.is_broadcast() || ip.is_multicast() {
                    continue;
                }
                if let Some(name) = parse_reply(&packet[..length]) {
                    found.insert(
                        ip,
                        Found {
                            name,
                            ip: ip.to_string(),
                        },
                    );
                }
            }
            Ok(_) => {}
            Err(err) if matches!(err.kind(), ErrorKind::WouldBlock | ErrorKind::TimedOut) => {
                break;
            }
            Err(err)
                if matches!(
                    err.kind(),
                    ErrorKind::Interrupted | ErrorKind::ConnectionReset
                ) =>
            {
                continue;
            }
            Err(err) => return Err(format!("LAN discovery failed: {err}")),
        }
    }
    drop(socket);
    Ok(found.into_values().collect())
}

// The Windows IPv4 MIB_UDPTABLE_OWNER_PID structure consists of a DWORD row
// count followed by rows of three DWORDs (local address, network-order port,
// owner process ID). Merely finding the port is insufficient when another
// process, such as a LAN browser, owns it.
#[cfg(any(windows, test))]
fn contains_game_ports(table: &[u32], pid: u32) -> bool {
    if pid == 0 {
        return false;
    }
    let Some((&count, rows)) = table.split_first() else {
        return false;
    };
    let count = count as usize;
    if count > rows.len() / 3 {
        return false;
    }
    let mut browser = false;
    let mut game = false;
    for row in rows.chunks_exact(3).take(count) {
        if row[2] == pid {
            let port = u16::from_be(row[1] as u16);
            browser |= port == BROWSER_PORT;
            game |= port == GAME_PORT;
        }
    }
    browser && game
}

#[cfg(windows)]
pub fn listening(pid: u32) -> bool {
    use std::ffi::c_void;

    #[link(name = "iphlpapi")]
    unsafe extern "system" {
        fn GetExtendedUdpTable(
            table: *mut c_void,
            size: *mut u32,
            order: i32,
            address_family: u32,
            table_class: i32,
            reserved: u32,
        ) -> u32;
    }

    const AF_INET: u32 = 2;
    const UDP_TABLE_OWNER_PID: i32 = 1;
    const ERROR_INSUFFICIENT_BUFFER: u32 = 122;

    let mut bytes = 0u32;
    // SAFETY: The API permits a null table and writes its required length to
    // the supplied size pointer on ERROR_INSUFFICIENT_BUFFER.
    let status = unsafe {
        GetExtendedUdpTable(
            std::ptr::null_mut(),
            &mut bytes,
            0,
            AF_INET,
            UDP_TABLE_OWNER_PID,
            0,
        )
    };
    if status != ERROR_INSUFFICIENT_BUFFER {
        return false;
    }

    // The table can grow between size and data calls. Retry a bounded number
    // of times with the new length. DWORD storage preserves native alignment.
    for _ in 0..3 {
        let mut table = vec![0u32; (bytes as usize).div_ceil(4)];
        // SAFETY: table is initialized, DWORD-aligned writable storage at least
        // bytes long. The API receives the length and does not retain the pointer.
        let status = unsafe {
            GetExtendedUdpTable(
                table.as_mut_ptr().cast(),
                &mut bytes,
                0,
                AF_INET,
                UDP_TABLE_OWNER_PID,
                0,
            )
        };
        if status == 0 {
            return contains_game_ports(&table, pid);
        }
        if status != ERROR_INSUFFICIENT_BUFFER {
            return false;
        }
    }
    false
}

#[cfg(not(windows))]
pub fn listening(_pid: u32) -> bool {
    false
}

#[cfg(test)]
mod tests {
    use super::*;

    // Synthetic reply with the documented field positions. No UDP traffic.
    fn packed_reply(name: &[u8]) -> Vec<u8> {
        let mut data = vec![0u8; name.len() + 4];
        data[0] = 0x21;
        for (index, byte) in std::iter::once(name.len() as u8)
            .chain(name.iter().copied())
            .enumerate()
        {
            let offset = 6 + index * 8;
            data[offset / 8] |= byte << 6;
            data[offset / 8 + 1] |= byte >> 2;
        }
        data
    }

    #[test]
    fn extracts_unaligned_server_name() {
        let data = packed_reply(b"Hello World");
        assert_eq!(parse_reply(&data), Some("Hello World".into()));
    }

    #[test]
    fn ignores_own_query_and_malformed_replies() {
        assert_eq!(parse_reply(&QUERY), None);
        assert_eq!(parse_reply(&[]), None);
        assert_eq!(parse_reply(&[0xff]), None);
        assert_eq!(parse_reply(&packed_reply(b"")), None);
        assert_eq!(parse_reply(&packed_reply(b"  ")), None);
        assert_eq!(parse_reply(&packed_reply(b"foo\0bar")), None);
        let data = packed_reply(b"Hello World");
        assert_eq!(parse_reply(&data[..4]), None);
    }

    #[test]
    fn requires_both_ports_on_the_requested_process() {
        let browser = u32::from(BROWSER_PORT.to_be());
        let game = u32::from(GAME_PORT.to_be());
        let table = [3, 0, browser, 111, 0, game, 111, 0, browser, 222];
        assert!(contains_game_ports(&table, 111));
        assert!(!contains_game_ports(&table, 222));
        assert!(!contains_game_ports(&table, 0));
        assert!(!contains_game_ports(&table[..5], 111));
        assert!(!contains_game_ports(
            &[2, 0, browser, 111, 0, game, 222],
            111
        ));
    }
}
