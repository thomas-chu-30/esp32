//! 區網 mDNS responder：回答 `{hostname}.local` 的 A 記錄。
//!
//! 同網段瀏覽器即可開 `http://tdisplay.local/`，不必記 DHCP / 靜態 IP。

use core::fmt::Write as _;

use embassy_executor::Spawner;
use embassy_futures::select::{Either, select};
use embassy_net::{
    IpAddress, IpEndpoint, Ipv4Address, Stack,
    udp::{PacketMetadata, UdpSocket},
};
use embassy_time::{Duration, Timer};
use heapless::String;
use log::info;
use static_cell::StaticCell;

pub const HOSTNAME: &str = include_str!(concat!(env!("OUT_DIR"), "/mdns_hostname.txt"));

const MDNS_PORT: u16 = 5353;
const MDNS_GROUP: Ipv4Address = Ipv4Address::new(224, 0, 0, 251);
const TTL_SECS: u32 = 120;
const DNS_A: u16 = 1;
const DNS_ANY: u16 = 255;
const CLASS_IN: u16 = 1;
const QU_BIT: u16 = 0x8000;
const QR_BIT: u16 = 0x8000;
const AA_FLAG: u16 = 0x0400;
const CACHE_FLUSH: u16 = 0x8000;

struct MdnsBuffers {
    rx_meta: [PacketMetadata; 4],
    rx: [u8; 1024],
    tx_meta: [PacketMetadata; 2],
    tx: [u8; 256],
    pkt: [u8; 1024],
    answer: [u8; 256],
}

static BUFFERS: StaticCell<MdnsBuffers> = StaticCell::new();

/// 寫入網站網址；80 埠不顯示 port。
pub fn write_site_url<const N: usize>(out: &mut String<N>, port: u16) {
    if port == 80 {
        let _ = write!(out, "http://{HOSTNAME}.local/");
    } else {
        let _ = write!(out, "http://{HOSTNAME}.local:{port}/");
    }
}

pub fn start(spawner: &Spawner, stack: Stack<'static>) {
    spawner.spawn(mdns_task(stack).unwrap());
}

#[embassy_executor::task]
async fn mdns_task(stack: Stack<'static>) {
    let buffers = BUFFERS.uninit().write(MdnsBuffers {
        rx_meta: [PacketMetadata::EMPTY; 4],
        rx: [0; 1024],
        tx_meta: [PacketMetadata::EMPTY; 2],
        tx: [0; 256],
        pkt: [0; 1024],
        answer: [0; 256],
    });

    if let Err(err) = stack.join_multicast_group(MDNS_GROUP) {
        info!("mDNS join 224.0.0.251 failed: {err:?}");
        return;
    }

    let mut socket = UdpSocket::new(
        stack,
        &mut buffers.rx_meta,
        &mut buffers.rx,
        &mut buffers.tx_meta,
        &mut buffers.tx,
    );
    socket.set_hop_limit(Some(255));
    if let Err(err) = socket.bind(MDNS_PORT) {
        info!("mDNS bind :{MDNS_PORT} failed: {err:?}");
        return;
    }

    info!("mDNS answering {HOSTNAME}.local");
    announce(&socket, stack, &mut buffers.answer).await;

    let mut announce_every = Duration::from_secs(1);
    loop {
        match select(
            socket.recv_from(&mut buffers.pkt),
            Timer::after(announce_every),
        )
        .await
        {
            Either::First(Ok((n, meta))) => {
                handle_query(
                    &socket,
                    stack,
                    &buffers.pkt[..n],
                    meta.endpoint,
                    &mut buffers.answer,
                )
                .await;
            }
            Either::First(Err(err)) => {
                info!("mDNS recv error: {err:?}");
                Timer::after(Duration::from_millis(50)).await;
            }
            Either::Second(()) => {
                announce(&socket, stack, &mut buffers.answer).await;
                announce_every = core::cmp::min(announce_every * 2, Duration::from_secs(60));
            }
        }
    }
}

async fn announce(socket: &UdpSocket<'_>, stack: Stack<'static>, answer: &mut [u8]) {
    let Some(ip) = current_ip(stack) else {
        return;
    };
    let Some(n) = write_a_response(answer, ip) else {
        return;
    };
    let dest = IpEndpoint::new(IpAddress::Ipv4(MDNS_GROUP), MDNS_PORT);
    if let Err(err) = socket.send_to(&answer[..n], dest).await {
        info!("mDNS announce failed: {err:?}");
    }
}

async fn handle_query(
    socket: &UdpSocket<'_>,
    stack: Stack<'static>,
    pkt: &[u8],
    from: IpEndpoint,
    answer: &mut [u8],
) {
    let Some(ip) = current_ip(stack) else {
        return;
    };
    let Some(unicast) = query_wants_us(pkt) else {
        return;
    };
    let Some(n) = write_a_response(answer, ip) else {
        return;
    };
    let dest = if unicast {
        from
    } else {
        IpEndpoint::new(IpAddress::Ipv4(MDNS_GROUP), MDNS_PORT)
    };
    let _ = socket.send_to(&answer[..n], dest).await;
}

fn current_ip(stack: Stack<'_>) -> Option<Ipv4Address> {
    stack.config_v4().map(|v4| v4.address.address())
}

fn query_wants_us(pkt: &[u8]) -> Option<bool> {
    if pkt.len() < 12 {
        return None;
    }
    let flags = u16::from_be_bytes([pkt[2], pkt[3]]);
    if flags & QR_BIT != 0 {
        return None;
    }
    let qdcount = u16::from_be_bytes([pkt[4], pkt[5]]);
    let mut offset = 12usize;
    let mut hit = false;
    let mut unicast = false;
    for _ in 0..qdcount {
        let (next, ours) = parse_name_is_ours(pkt, offset)?;
        offset = next;
        if offset + 4 > pkt.len() {
            return None;
        }
        let qtype = u16::from_be_bytes([pkt[offset], pkt[offset + 1]]);
        let qclass = u16::from_be_bytes([pkt[offset + 2], pkt[offset + 3]]);
        offset += 4;
        if ours && (qtype == DNS_A || qtype == DNS_ANY) && (qclass & !QU_BIT) == CLASS_IN {
            hit = true;
            if qclass & QU_BIT != 0 {
                unicast = true;
            }
        }
    }
    hit.then_some(unicast)
}

fn parse_name_is_ours(pkt: &[u8], start: usize) -> Option<(usize, bool)> {
    let mut labels: heapless::Vec<&str, 6> = heapless::Vec::new();
    let mut offset = start;
    let mut end = start;
    let mut jumped = false;
    for _ in 0..8 {
        if offset >= pkt.len() {
            return None;
        }
        let len = pkt[offset];
        if len & 0xC0 == 0xC0 {
            if offset + 1 >= pkt.len() {
                return None;
            }
            let ptr = (((len as usize) & 0x3F) << 8) | (pkt[offset + 1] as usize);
            if ptr >= pkt.len() {
                return None;
            }
            if !jumped {
                end = offset + 2;
                jumped = true;
            }
            offset = ptr;
            continue;
        }
        if len == 0 {
            if !jumped {
                end = offset + 1;
            }
            let ours = matches!(labels.as_slice(), [host, local]
                if host.eq_ignore_ascii_case(HOSTNAME) && local.eq_ignore_ascii_case("local"));
            return Some((end, ours));
        }
        offset += 1;
        let label_end = offset + len as usize;
        if label_end > pkt.len() {
            return None;
        }
        let label = core::str::from_utf8(&pkt[offset..label_end]).ok()?;
        labels.push(label).ok()?;
        offset = label_end;
    }
    None
}

fn write_a_response(buf: &mut [u8], ip: Ipv4Address) -> Option<usize> {
    let host = HOSTNAME.as_bytes();
    let local = b"local";
    let needed = 12 + 1 + host.len() + 1 + local.len() + 1 + 10 + 4;
    if buf.len() < needed || host.is_empty() || host.len() > 63 {
        return None;
    }

    buf[0..2].copy_from_slice(&0u16.to_be_bytes());
    buf[2..4].copy_from_slice(&(QR_BIT | AA_FLAG).to_be_bytes());
    buf[4..6].copy_from_slice(&0u16.to_be_bytes());
    buf[6..8].copy_from_slice(&1u16.to_be_bytes());
    buf[8..10].copy_from_slice(&0u16.to_be_bytes());
    buf[10..12].copy_from_slice(&0u16.to_be_bytes());

    let mut i = 12;
    buf[i] = host.len() as u8;
    i += 1;
    buf[i..i + host.len()].copy_from_slice(host);
    i += host.len();
    buf[i] = local.len() as u8;
    i += 1;
    buf[i..i + local.len()].copy_from_slice(local);
    i += local.len();
    buf[i] = 0;
    i += 1;

    buf[i..i + 2].copy_from_slice(&DNS_A.to_be_bytes());
    i += 2;
    buf[i..i + 2].copy_from_slice(&(CLASS_IN | CACHE_FLUSH).to_be_bytes());
    i += 2;
    buf[i..i + 4].copy_from_slice(&TTL_SECS.to_be_bytes());
    i += 4;
    buf[i..i + 2].copy_from_slice(&4u16.to_be_bytes());
    i += 2;
    buf[i..i + 4].copy_from_slice(&ip.octets());
    i += 4;
    Some(i)
}
