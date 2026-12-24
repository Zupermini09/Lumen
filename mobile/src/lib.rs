//! The shared core as Kotlin and Swift see it: plain records, ready to be shown, and one object per signed-in user.
//! Every call that asks the server something blocks; call it away from the main thread.

mod cards;
mod play;
#[cfg(target_os = "android")]
mod android;

use std::sync::Arc;

use lumen_core::jellyfin::{self, ApiError, Client, find_server};

pub use cards::*;
pub use play::*;

uniffi::setup_scaffolding!();

/// `reason` is a sentence for the user.
#[derive(Debug, PartialEq, uniffi::Error)]
pub enum Trouble {
    /// The session is no longer valid: back to the sign-in page.
    SignedOut { reason: String },
    WrongPassword { reason: String },
    /// Trying again may help.
    Offline { reason: String },
    Other { reason: String },
}

impl std::fmt::Display for Trouble {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let (Self::SignedOut { reason } | Self::WrongPassword { reason } | Self::Offline { reason } | Self::Other { reason }) = self;
        f.write_str(reason)
    }
}

impl std::error::Error for Trouble {}

impl From<ApiError> for Trouble {
    fn from(error: ApiError) -> Self {
        let reason = error.to_string();
        match error {
            ApiError::SignedOut => Self::SignedOut { reason },
            ApiError::WrongPassword => Self::WrongPassword { reason },
            ApiError::NotFound(_) | ApiError::Refused(_) | ApiError::Timeout(_) | ApiError::Unreachable(_) => Self::Offline { reason },
            _ => Self::Other { reason },
        }
    }
}

pub(crate) type Result<T> = std::result::Result<T, Trouble>;

/// This device, as the server gets to know it. The id has to be different on every device, or signing in on one signs
/// out the other.
#[derive(Clone, Debug, uniffi::Record)]
pub struct Device {
    pub id: String,
    pub name: String,
}

#[derive(Debug, uniffi::Record)]
pub struct NearbyServer {
    pub name: String,
    pub address: String,
}

/// Servers in the home network. Takes two seconds.
#[uniffi::export]
pub fn nearby_servers() -> Vec<NearbyServer> {
    jellyfin::nearby::nearby().into_iter().map(|s| NearbyServer { name: s.name, address: s.address }).collect()
}

/// Everything needed to come back without signing in again. Holds the token: keep it encrypted.
#[derive(Clone, uniffi::Record)]
pub struct Account {
    pub address: String,
    pub server_name: String,
    pub user_id: String,
    pub user_name: String,
    pub avatar: Option<String>,
    pub token: String,
}

/// Somebody who can sign in, for the row of faces.
#[derive(Debug, uniffi::Record)]
pub struct Person {
    pub name: String,
    pub picture: Option<String>,
    pub has_password: bool,
}

#[derive(uniffi::Record)]
pub struct QuickCode {
    /// To type in on another device.
    pub code: String,
    pub secret: String,
}

/// A server that was found, before anybody signed in.
#[derive(uniffi::Object)]
pub struct Server {
    client: Client,
    name: String,
}

#[uniffi::export]
pub fn connect(address: String, device: Device) -> Result<Arc<Server>> {
    let (client, info) = find_server(&address, &device.id)?;
    let client = client.on_device(&device.name);
    let name = info.server_name.filter(|n| !n.trim().is_empty()).unwrap_or_else(|| client.host().into());
    Ok(Arc::new(Server { client, name }))
}

#[uniffi::export]
impl Server {
    pub fn address(&self) -> String {
        self.client.address.clone()
    }

    pub fn name(&self) -> String {
        self.name.clone()
    }

    /// Empty when the server does not show who there is.
    pub fn people(&self) -> Vec<Person> {
        let users = self.client.public_users().unwrap_or_default();
        users
            .into_iter()
            .map(|u| Person { picture: u.primary_image_tag.map(|tag| self.client.avatar_url(&u.id, &tag)), name: u.name, has_password: u.has_password.unwrap_or(true) })
            .collect()
    }

    pub fn quick_connect(&self) -> bool {
        self.client.quick_connect_enabled()
    }

    pub fn sign_in(&self, name: String, password: String) -> Result<Account> {
        Ok(self.account(self.client.sign_in(name.trim(), &password)?))
    }

    pub fn quick_code(&self) -> Result<QuickCode> {
        let quick = self.client.quick_connect_start()?;
        Ok(QuickCode { code: quick.code, secret: quick.secret })
    }

    /// None as long as nobody has typed in the code. Ask every few seconds.
    pub fn quick_sign_in(&self, secret: String) -> Result<Option<Account>> {
        if !self.client.quick_connect_approved(&secret)? {
            return Ok(None);
        }
        Ok(Some(self.account(self.client.quick_connect_finish(&secret)?)))
    }
}

impl Server {
    fn account(&self, auth: jellyfin::AuthResult) -> Account {
        Account {
            address: self.client.address.clone(),
            server_name: self.name.clone(),
            avatar: auth.user.primary_image_tag.map(|tag| self.client.avatar_url(&auth.user.id, &tag)),
            user_id: auth.user.id,
            user_name: auth.user.name,
            token: auth.access_token,
        }
    }
}
