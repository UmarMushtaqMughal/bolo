//! Which program is connected to what, straight from the system's TCP table.

use std::ffi::c_void;
use std::net::{IpAddr, Ipv4Addr, Ipv6Addr, SocketAddr};

use windows::Win32::NetworkManagement::IpHelper::{
    GetExtendedTcpTable, MIB_TCP6ROW_OWNER_PID, MIB_TCPROW_OWNER_PID, TCP_TABLE_OWNER_PID_ALL,
};
use windows::Win32::Networking::WinSock::{AF_INET, AF_INET6};

use crate::Connection;

pub fn connections() -> Vec<Connection> {
    let mut found = Vec::new();
    // SAFETY: the row types match the address family and table class asked for.
    unsafe {
        for row in rows::<MIB_TCPROW_OWNER_PID>(u32::from(AF_INET.0)) {
            found.push(connection(
                IpAddr::V4(Ipv4Addr::from(row.dwLocalAddr.to_ne_bytes())),
                row.dwLocalPort,
                IpAddr::V4(Ipv4Addr::from(row.dwRemoteAddr.to_ne_bytes())),
                row.dwRemotePort,
                row.dwOwningPid,
            ));
        }
        for row in rows::<MIB_TCP6ROW_OWNER_PID>(u32::from(AF_INET6.0)) {
            found.push(connection(
                IpAddr::V6(Ipv6Addr::from(row.ucLocalAddr)),
                row.dwLocalPort,
                IpAddr::V6(Ipv6Addr::from(row.ucRemoteAddr)),
                row.dwRemotePort,
                row.dwOwningPid,
            ));
        }
    }
    found
}

fn connection(local: IpAddr, local_port: u32, remote: IpAddr, remote_port: u32, process: u32) -> Connection {
    // Ports are in network byte order in the low half of the field.
    let port = |raw: u32| u16::from_be(raw as u16);
    let (local, remote) = (
        SocketAddr::new(local, port(local_port)),
        SocketAddr::new(remote, port(remote_port)),
    );
    Connection {
        local,
        // A listener has no remote port. The state column would say the same,
        // but some Windows builds report other numbers there.
        remote: (remote.port() != 0).then_some(remote),
        process,
    }
}

/// The table is a row count followed by the rows.
///
/// # Safety
/// `Row` must be the owner-PID row type of `family`.
unsafe fn rows<Row: Copy>(family: u32) -> Vec<Row> {
    let mut size = 0u32;
    // The table can grow between the two calls.
    for _ in 0..5 {
        // u64 elements keep the buffer aligned for the rows.
        let mut buffer = vec![0u64; (size as usize).div_ceil(8) + 1];
        let status = GetExtendedTcpTable(
            Some(buffer.as_mut_ptr().cast::<c_void>()),
            &mut size,
            false,
            family,
            TCP_TABLE_OWNER_PID_ALL,
            0,
        );
        if status == 0 {
            let bytes = buffer.as_ptr().cast::<u8>();
            let count = bytes.cast::<u32>().read() as usize;
            let start = std::mem::size_of::<u32>().next_multiple_of(std::mem::align_of::<Row>());
            let room = (buffer.len() * 8 - start) / std::mem::size_of::<Row>();
            return (0..count.min(room))
                .map(|index| bytes.add(start).cast::<Row>().add(index).read_unaligned())
                .collect();
        }
        size += 4096;
    }
    Vec::new()
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::{TcpListener, TcpStream};

    #[test]
    fn own_sockets_are_found_with_address_port_and_process() {
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let address = listener.local_addr().unwrap();
        let client = TcpStream::connect(address).unwrap();
        let ours: Vec<Connection> = connections()
            .into_iter()
            .filter(|connection| connection.process == std::process::id())
            .collect();
        assert!(
            ours.iter().any(|c| c.local == address && c.remote.is_none()),
            "listener: {ours:?}"
        );
        assert!(
            ours.iter()
                .any(|c| c.local == client.local_addr().unwrap() && c.remote == Some(address)),
            "connection: {ours:?}"
        );
        assert!(ours.iter().all(Connection::stays_on_this_computer));
    }
}
