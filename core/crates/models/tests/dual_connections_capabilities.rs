#![forbid(unsafe_code)]

#[cfg(test)]
mod tests {
    use openscl4_models::registry;

    // Captured from ModelDriver::capabilities at c21232befddb64b595785837c6a867d760cdddca.
    // Columns are the public code, write, read, forget and connect/disconnect flags.
    const EXPECTED: &[(&str, bool, bool, bool, bool)] = &[
        ("A3004", false, false, false, false),
        ("A3005", true, true, true, true),
        ("A3027", false, false, false, false),
        ("A3028", false, false, false, false),
        ("A3029", false, false, false, false),
        ("A3030", false, false, false, false),
        ("A3031", false, false, false, false),
        ("A3033", false, false, false, false),
        ("A3035", true, true, true, true),
        ("A3040", true, true, true, true),
        ("A3062", true, true, true, true),
        ("A3116", false, false, false, false),
        ("A3330", true, true, true, true),
        ("A3388", true, true, true, true),
        ("A3876", true, true, true, true),
        ("A3909", false, false, false, false),
        ("A3926", false, false, false, false),
        ("A3930", false, false, false, false),
        ("A3931", false, false, false, false),
        ("A3933", false, false, false, false),
        ("A3935", false, false, false, false),
        ("A3936", true, true, true, true),
        ("A3939", false, false, false, false),
        ("A3944", false, false, false, false),
        ("A3945", false, false, false, false),
        ("A3947", false, false, false, false),
        ("A3948", false, false, false, false),
        ("A3949", false, false, false, false),
        ("A3951", false, false, false, false),
        ("A3952", false, false, false, false),
        ("A3953", true, true, true, true),
        ("A3954", true, true, true, true),
        ("A3955", true, true, true, true),
        ("A3957", true, true, true, true),
        ("A3959", true, true, true, true),
        ("A3968", true, true, true, true),
        ("D1101", true, true, true, true),
        ("D1202", true, true, true, true),
        ("D1202C", true, true, true, true),
        ("D1301", false, false, false, false),
    ];

    #[test]
    fn dual_connection_capabilities_match_each_public_model() {
        let mut drivers = registry::DRIVERS;
        drivers.sort_unstable_by_key(|driver| driver.code());
        assert_eq!(drivers.len(), EXPECTED.len());
        for (driver, &(code, write, read, forget, connect)) in drivers.into_iter().zip(EXPECTED) {
            assert_eq!(driver.code(), code);
            let caps = driver.capabilities();
            assert_eq!(
                caps.dual_connections_write, write,
                "{code} dual_connections_write"
            );
            assert_eq!(
                caps.dual_connections_peer_read, read,
                "{code} dual_connections_peer_read"
            );
            assert_eq!(
                caps.dual_connections_peer_forget, forget,
                "{code} dual_connections_peer_forget"
            );
            assert_eq!(
                caps.dual_connections_peer_connect, connect,
                "{code} dual_connections_peer_connect"
            );
        }
    }
}
