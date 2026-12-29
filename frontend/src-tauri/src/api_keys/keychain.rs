//! One item of the login keychain of macOS, which only this app may read without a question.
//!
//! It is the keychain in a file. The newer one of macOS needs an entitlement with a provisioning profile.

use super::{Error, Store};
use core_foundation::data::CFData;
use security_framework::item::{ItemAddOptions, ItemAddValue, ItemClass, Location};
use security_framework::os::macos::keychain::SecKeychain;
use security_framework::os::macos::keychain_item::SecKeychainItem;
use std::ffi::c_void;
use std::sync::Mutex;

/// The name in the app Keychain Access and in the question of macOS
const LABEL: &str = "Meetily API keys";
const ACCOUNT: &str = "API keys";

// The names are those of the Security framework
const ERR_SEC_USER_CANCELED: i32 = -128;
const ERR_SEC_AUTH_FAILED: i32 = -25293;
const ERR_SEC_ITEM_NOT_FOUND: i32 = -25300;
const ERR_SEC_INTERACTION_NOT_ALLOWED: i32 = -25308;
const ERR_SEC_INTERACTION_REQUIRED: i32 = -25315;
const SEC_UNLOCK_STATE_STATUS: u32 = 1;

extern "C" {
    // https://developer.apple.com/documentation/security/seckeychaingetstatus(_:_:)
    fn SecKeychainGetStatus(keychain: *mut c_void, status: *mut u32) -> i32;
}

/// The default keychain. This asks the user nothing.
fn is_locked() -> bool {
    let mut status = 0;
    let code = unsafe { SecKeychainGetStatus(std::ptr::null_mut(), &mut status) };
    code == 0 && status & SEC_UNLOCK_STATE_STATUS == 0
}

pub struct Keychain {
    service: String,
    /// What was read last. A change goes into this item without a search, which would read it and could ask again.
    item: Mutex<Option<SecKeychainItem>>,
}

impl Keychain {
    /// With the identifier of the app, so that a build with another one never touches the item of the real app
    pub fn new(service: &str) -> Self {
        Self { service: service.to_string(), item: Mutex::new(None) }
    }

    fn item(&self) -> std::sync::MutexGuard<'_, Option<SecKeychainItem>> {
        self.item.lock().unwrap_or_else(|e| e.into_inner())
    }

    fn add(&self, secret: &[u8]) -> security_framework::base::Result<()> {
        ItemAddOptions::new(ItemAddValue::Data { class: ItemClass::generic_password(), data: CFData::from_buffer(secret) })
            .set_service(&self.service)
            .set_account_name(ACCOUNT)
            .set_label(LABEL)
            .set_location(Location::FileKeychain(SecKeychain::default()?))
            .add()
    }
}

impl Store for Keychain {
    fn read(&self) -> Result<Option<Vec<u8>>, Error> {
        // Not in all keychains: if this one cannot be read, that would be "no item" as long as another one can
        match SecKeychain::default().and_then(|keychain| keychain.find_generic_password(&self.service, ACCOUNT)) {
            Ok((secret, item)) => {
                *self.item() = Some(item);
                Ok(Some(secret.to_vec()))
            }
            Err(e) if e.code() == ERR_SEC_ITEM_NOT_FOUND => {
                *self.item() = None;
                Ok(None)
            }
            Err(e) => Err(error(e, is_locked)),
        }
    }

    fn write(&self, secret: &[u8]) -> Result<(), Error> {
        match &mut *self.item() {
            Some(item) => item.set_password(secret),
            // Fails if there is an item after all
            None => self.add(secret),
        }
        .map_err(|e| error(e, is_locked))
    }

    fn remove(&self) -> Result<(), Error> {
        let Some(item) = self.item().take() else { return Ok(()) };
        // It does not tell whether it has worked
        item.delete();
        match self.read()? {
            None => Ok(()),
            Some(_) => Err(Error::Failed("the item is still there".to_string())),
        }
    }
}

fn error(error: security_framework::base::Error, is_locked: impl Fn() -> bool) -> Error {
    match error.code() {
        // "Cancel" in the question for the password of the keychain, which has no "Always Allow"
        ERR_SEC_USER_CANCELED | ERR_SEC_AUTH_FAILED if is_locked() => Error::Locked,
        // "Deny", "Cancel", or a wrong password
        ERR_SEC_USER_CANCELED | ERR_SEC_AUTH_FAILED => Error::Refused,
        ERR_SEC_INTERACTION_NOT_ALLOWED | ERR_SEC_INTERACTION_REQUIRED => Error::Locked,
        code => Error::Failed(format!("{} ({code})", error.message().unwrap_or_default())),
    }
}

#[cfg(test)]
mod tests {
    use super::super::{tests::database, Vault};
    use super::*;
    use core_foundation::base::TCFType;
    use std::ffi::{c_char, CStr};
    use std::path::PathBuf;

    extern "C" {
        fn SecKeychainGetPath(keychain: *mut c_void, length: *mut u32, path: *mut c_char) -> i32;
        fn SecKeychainLock(keychain: *mut c_void) -> i32;
    }

    #[test]
    fn a_refusal_and_a_locked_keychain_are_no_missing_key() {
        let of = |code, is_locked| error(security_framework::base::Error::from_code(code), || is_locked);
        for code in [ERR_SEC_USER_CANCELED, ERR_SEC_AUTH_FAILED] {
            assert_eq!([of(code, false), of(code, true)], [Error::Refused, Error::Locked]);
        }
        assert_eq!(of(ERR_SEC_INTERACTION_NOT_ALLOWED, false), Error::Locked);
        // There is no default keychain
        assert!(matches!(of(-25307, false), Error::Failed(reason) if reason.ends_with("(-25307)")));
    }

    fn default_keychain() -> PathBuf {
        let keychain = SecKeychain::default().expect("there is no default keychain");
        let mut path = [0 as c_char; 1024];
        let mut length = path.len() as u32;
        assert_eq!(unsafe { SecKeychainGetPath(keychain.as_concrete_TypeRef().cast(), &mut length, path.as_mut_ptr()) }, 0);
        PathBuf::from(unsafe { CStr::from_ptr(path.as_ptr()) }.to_str().unwrap()).canonicalize().unwrap()
    }

    /// Never in the keychain of a person: the folder in MEETILY_TEST_KEYCHAIN has to have the default keychain in it, so
    /// it needs a home folder of its own with a keychain that is made for this and unlocked.
    #[tokio::test]
    #[ignore = "writes to a real keychain, see the comment"]
    async fn a_real_keychain_keeps_and_forgets_the_keys() {
        let folder = std::env::var_os("MEETILY_TEST_KEYCHAIN").expect("set MEETILY_TEST_KEYCHAIN to the home folder of the test");
        let folder = PathBuf::from(folder).canonicalize().unwrap();
        assert!(default_keychain().starts_with(&folder), "the default keychain is not in this folder");
        // An error instead of a dialog on the screen
        let _quiet = SecKeychain::disable_user_interaction().unwrap();
        let service = format!("test.meetily.{}", uuid::Uuid::new_v4());
        let reader = Keychain::new(&service);
        assert_eq!(reader.read(), Ok(None));

        let (_dir, pool) = database(&[("settings.openaiApiKey", "made-up-1"), ("transcript_settings.deepgramApiKey", "made-up-2")]).await;
        let vault = Vault::new(Keychain::new(&service));
        vault.move_in(&pool).await.unwrap();
        assert_eq!(super::super::database::keys(&pool).await.unwrap().len(), 0);
        let both = br#"{"settings.openaiApiKey":"made-up-1","transcript_settings.deepgramApiKey":"made-up-2"}"#;
        assert_eq!(reader.read(), Ok(Some(both.to_vec())));
        // A second item instead of a change would be an error
        assert!(matches!(Keychain::new(&service).write(b"{}"), Err(Error::Failed(_))));

        vault.save(&pool, "settings.openaiApiKey", "made-up-3").await.unwrap();
        vault.save(&pool, "transcript_settings.deepgramApiKey", "").await.unwrap();
        assert_eq!(reader.read(), Ok(Some(br#"{"settings.openaiApiKey":"made-up-3"}"#.to_vec())));
        vault.save(&pool, "settings.openaiApiKey", "").await.unwrap();
        assert_eq!(reader.read(), Ok(None));

        // Goes with the folder: a locked keychain cannot be opened again without its password
        vault.save(&pool, "settings.openaiApiKey", "made-up-4").await.unwrap();
        assert!(!is_locked());
        assert_eq!(unsafe { SecKeychainLock(SecKeychain::default().unwrap().as_concrete_TypeRef().cast()) }, 0);
        assert!(is_locked());
        assert_eq!(reader.read(), Err(Error::Locked));
    }
}
