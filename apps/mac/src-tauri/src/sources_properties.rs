use super::too_broad;
use proptest::prelude::*;
use std::path::PathBuf;

fn name() -> impl Strategy<Value = String> {
    "[A-Za-z0-9][A-Za-z0-9 ._-]{0,12}".prop_filter("not a dot segment", |s| s != "." && s != "..")
}

fn names(range: std::ops::Range<usize>) -> impl Strategy<Value = Vec<String>> {
    proptest::collection::vec(name(), range)
}

fn join(base: &str, parts: &[String]) -> PathBuf {
    parts
        .iter()
        .fold(PathBuf::from(base), |path, part| path.join(part))
}

proptest! {
    #![proptest_config(ProptestConfig {
        failure_persistence: None,
        ..ProptestConfig::default()
    })]

    /// #155: the home folder and every folder above it are refused, because
    /// the instruction walk would cover the whole home folder.
    #[test]
    fn home_and_every_folder_above_it_are_refused(user in name(), depth in 0usize..3) {
        let home = PathBuf::from("/Users").join(&user);
        let root = home.ancestors().nth(depth).unwrap();
        prop_assert!(too_broad(root, Some(&home)).is_some(), "{} accepted", root.display());
    }

    /// #155: `~/Library` and everything inside it are refused.
    #[test]
    fn anything_inside_library_is_refused(user in name(), parts in names(0..4)) {
        let home = PathBuf::from("/Users").join(&user);
        let root = join(&home.join("Library").to_string_lossy(), &parts);
        prop_assert!(too_broad(&root, Some(&home)).is_some(), "{} accepted", root.display());
    }

    /// #155: system folders and everything below `/System` and `/Library`
    /// are refused.
    #[test]
    fn system_folders_are_refused(
        base in prop_oneof![Just("/System"), Just("/Library")],
        parts in names(0..4),
    ) {
        let root = join(base, &parts);
        prop_assert!(too_broad(&root, None).is_some(), "{} accepted", root.display());
    }

    /// #155 must not over-refuse: a project folder inside the home folder, a
    /// checkout on an external drive or a temporary folder is accepted.
    #[test]
    fn project_folders_are_accepted(
        user in name(),
        first in name().prop_filter("not Library", |s| s != "Library"),
        rest in names(0..4),
        drive in name(),
        on_drive in names(1..4),
    ) {
        let home = PathBuf::from("/Users").join(&user);
        let project = join(&home.join(&first).to_string_lossy(), &rest);
        prop_assert_eq!(too_broad(&project, Some(&home)), None, "{}", project.display());
        let checkout = join(&format!("/Volumes/{drive}"), &on_drive);
        prop_assert_eq!(too_broad(&checkout, Some(&home)), None, "{}", checkout.display());
        let temporary = join("/private/var/folders", &on_drive);
        prop_assert_eq!(too_broad(&temporary, Some(&home)), None, "{}", temporary.display());
    }

    /// Another account's folders are not this user's home, so connecting
    /// `/Users/sam/code` while signed in as alex stays allowed, but `/Users`
    /// itself never is.
    #[test]
    fn only_this_users_home_is_special(
        user in name(),
        other in name(),
        parts in names(1..4),
    ) {
        prop_assume!(user != other);
        let home = PathBuf::from("/Users").join(&user);
        let root = join(&format!("/Users/{other}"), &parts);
        prop_assert_eq!(too_broad(&root, Some(&home)), None, "{}", root.display());
        prop_assert!(too_broad(&PathBuf::from("/Users"), Some(&home)).is_some());
    }
}
