//! `Profiles::ensure`, `Downloads::clear`, `Permissions::clear` (profile management and
//! "Borrar datos de navegación").

use sl_core::{DEFAULT_PROFILE_ID, NewDownload, PermissionDecision, Store};

#[test]
fn ensure_inserts_once_and_validates_ids() {
    let s = Store::open_in_memory().unwrap();
    let id = "3f2504e0-4f89-41d3-9a0c-0305e82c3301";
    let p = s.profiles().ensure(id, "Trabajo", false).unwrap();
    assert_eq!((p.id.as_str(), p.name.as_str(), p.private), (id, "Trabajo", false));
    // Existing profiles are left untouched.
    let again = s.profiles().ensure(id, "Otro", true).unwrap();
    assert_eq!(again.name, "Trabajo");
    assert!(!again.private);
    assert_eq!(s.profiles().ensure(DEFAULT_PROFILE_ID, "x", true).unwrap().id, DEFAULT_PROFILE_ID);
    for bad in ["", "..", "a/b", "a b"] {
        assert!(s.profiles().ensure(bad, "x", false).is_err(), "{bad:?}");
    }
    assert!(s.profiles().ensure("ok-id", "  ", false).is_err(), "names are validated");
}

#[test]
fn clear_downloads_and_permissions_of_one_profile() {
    let s = Store::open_in_memory().unwrap();
    let other = s.profiles().create("Otro", false).unwrap();
    for (profile, id) in [(DEFAULT_PROFILE_ID, "d1"), (other.id.as_str(), "d2")] {
        let dl = NewDownload { id: Some(id.into()), url: "https://a/x".into(), file: "C:\\x".into(), mime: None, total: None };
        s.downloads().start(profile, dl).unwrap();
    }
    let n = s.downloads().clear(DEFAULT_PROFILE_ID, None, None).unwrap();
    assert_eq!(n, 1);
    assert!(s.downloads().list(DEFAULT_PROFILE_ID).unwrap().is_empty());
    assert_eq!(s.downloads().list(&other.id).unwrap().len(), 1, "other profiles keep theirs");
    // A range in the past removes nothing new.
    assert_eq!(s.downloads().clear(&other.id, Some(0), Some(1)).unwrap(), 0);

    for profile in [DEFAULT_PROFILE_ID, other.id.as_str()] {
        s.permissions().set(profile, "https://a.example", "camera", PermissionDecision::Allow, true).unwrap();
    }
    assert_eq!(s.permissions().clear(DEFAULT_PROFILE_ID).unwrap(), 1);
    assert!(s.permissions().list(DEFAULT_PROFILE_ID).unwrap().is_empty());
    assert_eq!(s.permissions().list(&other.id).unwrap().len(), 1);
}
