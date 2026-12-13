//! Keys stay in the login Keychain. A missing key never resets existing history.
use anyhow::{Context, Result, ensure};
use security_framework::passwords::{
    delete_generic_password, get_generic_password, set_generic_password,
};
use security_framework_sys::base::errSecItemNotFound;
use std::path::Path;
use zeroize::Zeroizing;

const HISTORY: &str = "dev.binbandit.tex.history";
const GATEWAY: &str = "dev.binbandit.tex.gateway";

pub fn history(path: &Path) -> Result<Zeroizing<Vec<u8>>> {
    let account = if cfg!(debug_assertions) {
        "development"
    } else {
        "local"
    };
    let bytes = match get_generic_password(HISTORY, account) {
        Ok(key) => Zeroizing::new(key),
        Err(err) if err.code() == errSecItemNotFound && !path.try_exists()? => {
            let mut key = Zeroizing::new(vec![0u8; 32]);
            getrandom::fill(&mut key)
                .map_err(|_| anyhow::anyhow!("Could not generate history key"))?;
            set_generic_password(HISTORY, account, &key)
                .context("Cannot save the history key to Keychain")?;
            key
        }
        Err(err) => return Err(err).context("Unlock the Tex history key in macOS Keychain"),
    };
    ensure!(bytes.len() == 32, "Invalid history key");
    Ok(bytes)
}

pub fn save(account: &str, key: &str) -> Result<()> {
    set_generic_password(GATEWAY, account, key.as_bytes()).context("Could not save gateway key")
}
pub fn load(account: &str) -> Result<String> {
    let key = get_generic_password(GATEWAY, account)
        .context("Unlock the gateway key in macOS Keychain")?;
    String::from_utf8(key).map_err(|_| anyhow::anyhow!("Invalid gateway key"))
}
pub fn forget(account: &str) -> Result<()> {
    match delete_generic_password(GATEWAY, account) {
        Err(err) if err.code() == errSecItemNotFound => Ok(()),
        result => result.context("Could not remove gateway key"),
    }
}
