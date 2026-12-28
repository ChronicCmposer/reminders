use std::ffi::CStr;
use std::net::Ipv4Addr;
use std::ptr::null_mut;

use libreminders::{ErrorCode, ErrorDetail};

use crate::preflight::{InterfaceChecker, InterfaceSelection};

pub const INTERFACE_RECHECK_SECONDS: u64 = 5;

pub struct SystemInterfaceChecker;

impl InterfaceChecker for SystemInterfaceChecker {
    fn check(&self, advertise_subnet: &str) -> Result<InterfaceSelection, ErrorDetail> {
        let interfaces = list_interfaces()?;
        select_interface(&interfaces, advertise_subnet)
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum InterfaceAction {
    Keep,
    Rebind(InterfaceSelection),
    Drop,
}

pub fn interface_transition(
    current: Option<&InterfaceSelection>,
    checked: &Result<InterfaceSelection, ErrorDetail>,
) -> InterfaceAction {
    match checked {
        Ok(selection) => match current {
            Some(existing) if existing == selection => InterfaceAction::Keep,
            _ => InterfaceAction::Rebind(selection.clone()),
        },
        Err(error) => match error.code {
            ErrorCode::InterfaceNotFound | ErrorCode::InterfaceAmbiguous => match current {
                Some(_) => InterfaceAction::Drop,
                None => InterfaceAction::Keep,
            },
            _ => InterfaceAction::Keep,
        },
    }
}

pub fn list_interfaces() -> Result<Vec<InterfaceSelection>, ErrorDetail> {
    unsafe {
        let mut head: *mut libc::ifaddrs = null_mut();
        if libc::getifaddrs(&mut head) != 0 {
            return Err(ErrorDetail::new(
                ErrorCode::InternalError,
                format!("getifaddrs failed: {}", std::io::Error::last_os_error()),
            ));
        }
        let mut interfaces = Vec::new();
        let mut failure: Option<ErrorDetail> = None;
        let mut current = head;
        while !current.is_null() {
            let entry = &*current;
            if !entry.ifa_addr.is_null()
                && !entry.ifa_name.is_null()
                && i32::from((*entry.ifa_addr).sa_family) == libc::AF_INET
            {
                let name = CStr::from_ptr(entry.ifa_name);
                if let Ok(name_text) = name.to_str() {
                    let sockaddr = &*(entry.ifa_addr as *const libc::sockaddr_in);
                    let address = Ipv4Addr::from(sockaddr.sin_addr.s_addr.to_ne_bytes());
                    let index = libc::if_nametoindex(name.as_ptr());
                    if index == 0 {
                        failure = Some(ErrorDetail::new(
                            ErrorCode::InternalError,
                            format!(
                                "if_nametoindex failed for {name_text}: {}",
                                std::io::Error::last_os_error()
                            ),
                        ));
                        break;
                    }
                    interfaces.push(InterfaceSelection {
                        name: name_text.to_string(),
                        address,
                        index,
                    });
                }
            }
            current = entry.ifa_next;
        }
        libc::freeifaddrs(head);
        if let Some(error) = failure {
            return Err(error);
        }
        interfaces.sort_by(|left, right| {
            left.name
                .cmp(&right.name)
                .then(left.address.octets().cmp(&right.address.octets()))
                .then(left.index.cmp(&right.index))
        });
        Ok(interfaces)
    }
}

pub fn select_interface(
    candidates: &[InterfaceSelection],
    advertise_subnet: &str,
) -> Result<InterfaceSelection, ErrorDetail> {
    let (network, prefix) = parse_ipv4_cidr(advertise_subnet)?;
    let mut matches: Vec<InterfaceSelection> = candidates
        .iter()
        .filter(|candidate| subnet_contains(network, prefix, candidate.address))
        .cloned()
        .collect();
    matches.sort_by(|left, right| {
        left.name
            .cmp(&right.name)
            .then(left.address.octets().cmp(&right.address.octets()))
            .then(left.index.cmp(&right.index))
    });
    match matches.as_slice() {
        [] => Err(ErrorDetail::new(
            ErrorCode::InterfaceNotFound,
            format!("no IPv4 interface address in {advertise_subnet}"),
        )),
        [only] => Ok(only.clone()),
        many => Err(ErrorDetail::new(
            ErrorCode::InterfaceAmbiguous,
            format!(
                "multiple IPv4 interface addresses in {advertise_subnet}: {}",
                many.iter()
                    .map(|candidate| format!(
                        "{} {} index {}",
                        candidate.name, candidate.address, candidate.index
                    ))
                    .collect::<Vec<_>>()
                    .join(", ")
            ),
        )),
    }
}

fn parse_ipv4_cidr(text: &str) -> Result<(Ipv4Addr, u8), ErrorDetail> {
    let invalid = || {
        ErrorDetail::new(
            ErrorCode::ConfigInvalid,
            format!("advertise_subnet {text:?} is not an IPv4 CIDR"),
        )
    };
    let (address_text, prefix_text) = text.split_once('/').ok_or_else(invalid)?;
    if prefix_text.contains('/') {
        return Err(invalid());
    }
    let address = address_text.parse::<Ipv4Addr>().map_err(|_| invalid())?;
    let prefix = prefix_text.parse::<u8>().map_err(|_| invalid())?;
    if prefix > 32 {
        return Err(invalid());
    }
    Ok((address, prefix))
}

fn subnet_contains(network: Ipv4Addr, prefix: u8, address: Ipv4Addr) -> bool {
    let mask: u32 = if prefix == 0 {
        0
    } else {
        u32::MAX << (32 - prefix)
    };
    (u32::from(address) & mask) == (u32::from(network) & mask)
}
