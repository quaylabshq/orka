use super::*;
use std::{
    fs,
    os::unix::{
        fs::{DirBuilderExt, PermissionsExt},
        net::UnixListener,
    },
};

#[test]
fn a_registration_the_broker_turns_away_is_tried_again() {
    let _f = crate::tests::Fixture::new();
    let directory = plugin_broker::directory().unwrap();
    fs::DirBuilder::new()
        .mode(0o700)
        .create(&directory)
        .unwrap();
    let socket = directory.join("broker.sock");
    let full = UnixListener::bind(&socket).unwrap();
    fs::set_permissions(&socket, fs::Permissions::from_mode(0o600)).unwrap();
    // A broker already serving its limit closes a connection unanswered.
    let broker = std::thread::spawn(move || drop(full.accept().unwrap()));
    let message = json!({"version":1,"sessionId":uuid::Uuid::new_v4().to_string(),"secret":"e".repeat(64),"operation":"initialize","clientName":"Fixture"});
    let turned_away = register(&message);
    broker.join().unwrap();
    assert!(turned_away.retryable());
    fs::remove_file(&socket).unwrap();
    let broker = plugin_broker::start().unwrap();
    assert!(matches!(register(&message), Registration::Ready));
    drop(broker);
    fs::remove_dir_all(directory).unwrap();
}
