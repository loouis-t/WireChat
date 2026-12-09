use std::net::{IpAddr, SocketAddr};

const COOKIE: [u8; 4] = [0x21, 0x12, 0xA4, 0x42];
const HEADER: usize = 20;
const MAX_REQUEST: usize = 512;
const BINDING_REQUEST: [u8; 2] = [0x00, 0x01];
const BINDING_SUCCESS: [u8; 2] = [0x01, 0x01];
const XOR_MAPPED_ADDRESS: [u8; 2] = [0x00, 0x20];

pub fn answer(request: &[u8], from: SocketAddr) -> Option<Vec<u8>> {
    if request.len() < HEADER
        || request.len() > MAX_REQUEST
        || request[..2] != BINDING_REQUEST
        || request[4..8] != COOKIE
        || usize::from(u16::from_be_bytes([request[2], request[3]])) != request.len() - HEADER
    {
        return None;
    }
    let transaction = &request[8..HEADER];
    let mut mask = COOKIE.to_vec();
    mask.extend_from_slice(transaction);
    let (family, address): (u8, Vec<u8>) = match from.ip().to_canonical() {
        IpAddr::V4(v4) => (1, v4.octets().to_vec()),
        IpAddr::V6(v6) => (2, v6.octets().to_vec()),
    };
    let port = from.port() ^ u16::from_be_bytes([COOKIE[0], COOKIE[1]]);
    let mut value = vec![0, family];
    value.extend_from_slice(&port.to_be_bytes());
    value.extend(address.iter().zip(&mask).map(|(byte, mask)| byte ^ mask));

    let mut response = Vec::with_capacity(HEADER + 4 + value.len());
    response.extend_from_slice(&BINDING_SUCCESS);
    response.extend_from_slice(&((4 + value.len()) as u16).to_be_bytes());
    response.extend_from_slice(&COOKIE);
    response.extend_from_slice(transaction);
    response.extend_from_slice(&XOR_MAPPED_ADDRESS);
    response.extend_from_slice(&(value.len() as u16).to_be_bytes());
    response.extend_from_slice(&value);
    Some(response)
}

#[cfg(test)]
mod tests {
    use super::*;

    const TRANSACTION: [u8; 12] = [
        0xb7, 0xe7, 0xa7, 0x01, 0xbc, 0x34, 0xd6, 0x86, 0xfa, 0x87, 0xdf, 0xae,
    ];

    fn request(length: u16) -> Vec<u8> {
        let mut request = vec![0, 1];
        request.extend_from_slice(&length.to_be_bytes());
        request.extend_from_slice(&COOKIE);
        request.extend_from_slice(&TRANSACTION);
        request
    }

    #[test]
    fn answers_with_the_rfc_5769_ipv4_attribute() {
        let response = answer(&request(0), "192.0.2.1:32853".parse().unwrap()).unwrap();
        assert_eq!(&response[..2], &BINDING_SUCCESS);
        assert_eq!(&response[8..20], &TRANSACTION);
        assert_eq!(
            &response[20..],
            &[0, 0x20, 0, 8, 0, 1, 0xa1, 0x47, 0xe1, 0x12, 0xa6, 0x43]
        );
    }

    #[test]
    fn answers_with_the_rfc_5769_ipv6_attribute() {
        let response = answer(
            &request(0),
            "[2001:db8:1234:5678:11:2233:4455:6677]:32853"
                .parse()
                .unwrap(),
        )
        .unwrap();
        assert_eq!(
            &response[24..],
            &[
                0x00, 0x02, 0xa1, 0x47, 0x01, 0x13, 0xa9, 0xfa, 0xa5, 0xd3, 0xf1, 0x79, 0xbc, 0x25,
                0xf4, 0xb5, 0xbe, 0xd2, 0xb9, 0xd9
            ]
        );
    }

    #[test]
    fn a_dual_stack_socket_reports_the_ipv4_address() {
        let mapped = answer(&request(0), "[::ffff:192.0.2.1]:32853".parse().unwrap()).unwrap();
        let plain = answer(&request(0), "192.0.2.1:32853".parse().unwrap()).unwrap();
        assert_eq!(mapped, plain);
    }

    #[test]
    fn ignores_anything_that_is_not_a_well_formed_binding_request() {
        let from = "192.0.2.1:1".parse().unwrap();
        assert!(answer(&[0u8; 8], from).is_none());
        assert!(answer(&request(4), from).is_none());
        let mut foreign = request(0);
        foreign[4] = 0;
        assert!(answer(&foreign, from).is_none());
        assert!(answer(&[vec![0, 2], request(0)[2..].to_vec()].concat(), from).is_none());
    }
}
