//! Nombre e imagen del usuario de la sesión, por AccountsService.

use std::{fs, os::unix::fs::MetadataExt};

use zbus::{Connection, OwnedObjectPath, Proxy, proxy::MethodFlags};

use crate::{Read, call, properties};

const SERVICE: &str = "org.freedesktop.Accounts";
const USER: &str = "org.freedesktop.Accounts.User";

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Account {
    path: String,
    /// Con el que se inicia sesión.
    pub login: String,
    pub name: String,
    /// Archivo de la imagen. Vacío si no eligió una.
    pub picture: String,
    pub administrator: bool,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Request {
    Name(String),
    Picture(String),
}

pub async fn read(connection: &Connection) -> zbus::Result<Account> {
    let owner = fs::metadata("/proc/self").map_err(|error| zbus::Error::Failure(error.to_string()))?;
    let accounts = (SERVICE, "/org/freedesktop/Accounts", SERVICE);
    let user = i64::from(owner.uid());
    let path: OwnedObjectPath = call(connection, accounts, "FindUserById", &(user,)).await?;
    let values = properties(connection, SERVICE, path.as_str(), USER).await?;
    Ok(Account {
        path: path.to_string(),
        login: values.text("UserName").unwrap_or_default(),
        name: values.text("RealName").unwrap_or_default(),
        picture: values.text("IconFile").unwrap_or_default(),
        administrator: values.number("AccountType") == Some(1),
    })
}

pub async fn act(connection: &Connection, account: &Account, request: &Request) -> zbus::Result<()> {
    let user = Proxy::new(connection, SERVICE, account.path.as_str(), USER).await?;
    let (method, value) = match request {
        Request::Name(name) => ("SetRealName", name),
        Request::Picture(path) => ("SetIconFile", path),
    };
    // Permite que se pregunte la contraseña.
    let flags = MethodFlags::ALLOW_INTERACTIVE_AUTH;
    user.call_with_flags::<_, _, ()>(method, flags, &(value,)).await?;
    Ok(())
}
