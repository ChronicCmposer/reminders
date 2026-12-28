use libreminders::{ErrorCode, ErrorDetail};
use reminders_service::{
    BonjourRegistration, InterfaceAction, InterfaceSelection, interface_transition,
    list_interfaces, select_interface,
};

fn candidate(name: &str, address: &str, index: u32) -> InterfaceSelection {
    InterfaceSelection {
        name: name.to_string(),
        address: address.parse().unwrap(),
        index,
    }
}

#[test]
fn select_interface_picks_the_single_address_inside_the_subnet() {
    let candidates = vec![
        candidate("en0", "192.168.4.44", 5),
        candidate("bridge100", "10.211.55.2", 28),
        candidate("lo0", "127.0.0.1", 1),
    ];
    let selected = select_interface(&candidates, "10.211.55.0/24").unwrap();
    assert_eq!(selected, candidate("bridge100", "10.211.55.2", 28));
}

#[test]
fn select_interface_reports_not_found_when_no_address_matches() {
    let candidates = vec![
        candidate("en0", "192.168.4.44", 5),
        candidate("lo0", "127.0.0.1", 1),
    ];
    let error = select_interface(&candidates, "10.211.55.0/24").unwrap_err();
    assert_eq!(error.code, ErrorCode::InterfaceNotFound);
    assert!(error.message.contains("10.211.55.0/24"));
    let empty = select_interface(&[], "10.211.55.0/24").unwrap_err();
    assert_eq!(empty.code, ErrorCode::InterfaceNotFound);
}

#[test]
fn select_interface_reports_ambiguous_when_several_addresses_match() {
    let candidates = vec![
        candidate("bridge101", "10.211.55.3", 29),
        candidate("bridge100", "10.211.55.2", 28),
    ];
    let error = select_interface(&candidates, "10.211.55.0/24").unwrap_err();
    assert_eq!(error.code, ErrorCode::InterfaceAmbiguous);
    assert!(error.message.contains("bridge100 10.211.55.2 index 28"));
    assert!(error.message.contains("bridge101 10.211.55.3 index 29"));
}

#[test]
fn select_interface_honours_subnet_boundaries_and_prefixes() {
    let candidates = vec![candidate("bridge100", "10.211.55.2", 28)];
    assert_eq!(
        select_interface(&candidates, "10.211.55.2/32").unwrap().index,
        28
    );
    assert_eq!(
        select_interface(&candidates, "10.211.55.3/32")
            .unwrap_err()
            .code,
        ErrorCode::InterfaceNotFound
    );
    assert_eq!(
        select_interface(&candidates, "10.211.55.128/25")
            .unwrap_err()
            .code,
        ErrorCode::InterfaceNotFound
    );
    assert_eq!(
        select_interface(&candidates, "10.0.0.0/8").unwrap().index,
        28
    );
    assert_eq!(select_interface(&candidates, "0.0.0.0/0").unwrap().index, 28);
}

#[test]
fn select_interface_rejects_a_malformed_subnet() {
    let candidates = vec![candidate("bridge100", "10.211.55.2", 28)];
    for subnet in ["10.211.55.0", "10.211.55.0/33", "300.1.1.0/24", "a/b", "10.1.1.0/8/8"] {
        let error = select_interface(&candidates, subnet).unwrap_err();
        assert_eq!(
            error.code,
            ErrorCode::ConfigInvalid,
            "subnet {subnet:?} should be rejected"
        );
    }
}

#[test]
fn interface_transition_reports_keep_rebind_and_drop() {
    let current = candidate("bridge100", "10.211.55.2", 28);
    let same = Ok(current.clone());
    assert_eq!(
        interface_transition(Some(&current), &same),
        InterfaceAction::Keep
    );
    let moved = candidate("bridge100", "10.211.55.9", 31);
    assert_eq!(
        interface_transition(Some(&current), &Ok(moved.clone())),
        InterfaceAction::Rebind(moved.clone())
    );
    assert_eq!(
        interface_transition(None, &Ok(moved.clone())),
        InterfaceAction::Rebind(moved)
    );
    let missing = Err(ErrorDetail::new(
        ErrorCode::InterfaceNotFound,
        "none",
    ));
    assert_eq!(
        interface_transition(Some(&current), &missing),
        InterfaceAction::Drop
    );
    assert_eq!(
        interface_transition(None, &missing),
        InterfaceAction::Keep
    );
    let enumeration_error = Err(ErrorDetail::new(
        ErrorCode::InternalError,
        "getifaddrs failed",
    ));
    assert_eq!(
        interface_transition(Some(&current), &enumeration_error),
        InterfaceAction::Keep
    );
}

#[test]
fn list_interfaces_returns_sorted_ipv4_addresses() {
    let interfaces = list_interfaces().unwrap();
    assert!(!interfaces.is_empty());
    for pair in interfaces.windows(2) {
        let left = (&pair[0].name, pair[0].address.octets(), pair[0].index);
        let right = (&pair[1].name, pair[1].address.octets(), pair[1].index);
        assert!(left <= right);
    }
    assert!(interfaces.iter().all(|entry| entry.index > 0));
    assert!(interfaces.iter().all(|entry| !entry.name.is_empty()));
}

#[test]
fn bonjour_registration_uses_the_stub_callback() {
    let selection = candidate("bridge100", "10.211.55.2", 28);
    let registration = BonjourRegistration::register(&selection, 47222, None).unwrap();
    let event = registration.latest().unwrap();
    assert_eq!(event.status, 0);
    assert_eq!(event.name, "Reminders Bridge");
    drop(registration);
}

#[test]
fn bonjour_registration_rejects_unusable_inputs() {
    let selection = candidate("bridge100", "10.211.55.2", 28);
    let error = BonjourRegistration::register(&selection, 0, None).err().unwrap();
    assert_eq!(error.code, ErrorCode::InvalidArgument);
    let zero_index = candidate("bridge100", "10.211.55.2", 0);
    let error = BonjourRegistration::register(&zero_index, 47222, None).err().unwrap();
    assert_eq!(error.code, ErrorCode::InvalidArgument);
}
