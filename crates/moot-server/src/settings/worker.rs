//! The deploy form and the Worker use these names. Secrets are direct bindings, never file paths.
//! Keep the two operator-only keys out of the binary's flags and config files.

pub const URL: &str = "MOOT_URL";
pub const SETUP: &str = "MOOT_SETUP_KEY";
pub const RESCUE: &str = "MOOT_RESCUE_KEY";

#[cfg(test)]
#[test]
fn the_address_is_shared_but_dashboard_secrets_are_not_native_options() {
    assert!(super::variables().any(|name| name == URL));
    assert!(!super::variables().any(|name| [SETUP, RESCUE].contains(&name.as_str())));
}
