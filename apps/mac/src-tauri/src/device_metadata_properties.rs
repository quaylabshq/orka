use super::{derive_id, display_name};
use proptest::prelude::*;
use uuid::Uuid;

fn uuid() -> impl Strategy<Value = Uuid> {
    any::<u128>().prop_map(Uuid::from_u128)
}

fn profile() -> impl Strategy<Value = String> {
    prop_oneof![Just("default".to_string()), "[a-z0-9:-]{0,12}"]
}

proptest! {
    #![proptest_config(ProptestConfig {
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    /// #116: resetting local data on the same Mac, account and profile returns
    /// to the same Devices row instead of adding one.
    #[test]
    fn the_same_mac_account_and_profile_keep_one_device_id(
        hardware in uuid(),
        account in uuid(),
        profile in profile(),
    ) {
        prop_assert_eq!(
            derive_id(&hardware, &account, &profile),
            derive_id(&hardware, &account, &profile)
        );
    }

    /// #116: different Macs, accounts and profiles stay separate devices, and
    /// the hardware UUID never leaves the Mac.
    #[test]
    fn distinct_inputs_get_distinct_ids_without_the_hardware_uuid(
        a in (uuid(), uuid(), profile()),
        b in (uuid(), uuid(), profile()),
    ) {
        let id = derive_id(&a.0, &a.1, &a.2);
        prop_assert!(!id.contains(&a.0.to_string()));
        if a != b {
            prop_assert_ne!(id, derive_id(&b.0, &b.1, &b.2));
        }
    }

    /// #116: a reported computer name is either absent or a trimmed,
    /// non-empty name of at most 100 characters.
    #[test]
    fn a_reported_name_is_bounded_and_never_blank(reported in any::<String>()) {
        if let Some(name) = display_name(&reported) {
            prop_assert!(!name.trim().is_empty());
            prop_assert!(name.chars().count() <= 100);
            prop_assert!(!name.starts_with(char::is_whitespace));
        } else {
            prop_assert!(reported.trim().is_empty());
        }
    }
}
