//! The words and numbers that `Services.java` and `system.rs` share. Apart from
//! the calls, so that it is tested on the desktop.

use sagui_core::system::{Permission, PermissionState, SystemError};

/// What Java says about something it was asked to do.
pub fn outcome(said: Option<String>) -> Result<(), SystemError> {
    match said.as_deref() {
        None => Ok(()),
        Some("denied") => Err(SystemError::Denied),
        Some("cancelled") => Err(SystemError::Cancelled),
        Some(why) => Err(SystemError::Failed(why.to_owned())),
    }
}

pub fn permission(permission: Permission) -> i32 {
    // handles every Permission
    match permission {
        Permission::Notifications => 0,
        Permission::Camera => 1,
        Permission::Microphone => 2,
        Permission::Location => 3,
        // One that `Services.java` does not know: not declared.
        _ => 4,
    }
}

/// `Unsupported` is what an application gets that did not declare the permission.
pub fn state(code: i32) -> PermissionState {
    match code {
        0 => PermissionState::Granted,
        1 => PermissionState::Denied,
        2 => PermissionState::Prompt,
        _ => PermissionState::Unsupported,
    }
}

/// The text of a share: Android has one field for the words and the address.
pub fn words(text: Option<String>, url: Option<String>) -> Option<String> {
    match (text, url) {
        (Some(text), Some(url)) => Some(format!("{text}\n{url}")),
        (text, url) => text.or(url),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn java_answers_become_errors() {
        assert_eq!(outcome(None), Ok(()));
        assert_eq!(outcome(Some("denied".into())), Err(SystemError::Denied));
        assert_eq!(
            outcome(Some("cancelled".into())),
            Err(SystemError::Cancelled)
        );
        assert_eq!(
            outcome(Some("no camera".into())),
            Err(SystemError::Failed("no camera".into()))
        );
    }

    #[test]
    fn permissions_are_the_numbers_of_services_java() {
        let java = include_str!("../java/dev/sagui/android/Services.java");
        assert!(java.contains("NOTIFICATIONS = 0, CAMERA = 1, MICROPHONE = 2, LOCATION = 3;"));
        assert!(java.contains("GRANTED = 0, DENIED = 1, PROMPT = 2, UNDECLARED = 3;"));
        assert_eq!(permission(Permission::Location), 3);
        assert_eq!(state(2), PermissionState::Prompt);
        assert_eq!(state(3), PermissionState::Unsupported);
    }

    #[test]
    fn an_address_follows_the_text_it_is_shared_with() {
        let both = words(Some("Look".into()), Some("https://a.b".into()));
        assert_eq!(both.as_deref(), Some("Look\nhttps://a.b"));
        assert_eq!(words(None, Some("x".into())).as_deref(), Some("x"));
        assert_eq!(words(None, None), None);
    }
}
