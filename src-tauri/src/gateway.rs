use anyhow::{Result, ensure};
use serde::{Deserialize, Serialize};
use tex_provider::Provider;
use uuid::Uuid;
use zeroize::Zeroize;

use crate::secrets;

#[derive(Deserialize, Serialize, Clone, PartialEq, Debug)]
pub struct Gateway {
    pub id: String,
    pub url: String,
    pub portkey: bool,
    pub models: Vec<String>,
}

#[derive(Deserialize)]
pub struct Configure {
    pub id: String,
    pub url: String,
    pub portkey: bool,
    pub models: Vec<String>,
    pub key: String,
}

impl Drop for Configure {
    fn drop(&mut self) {
        self.key.zeroize();
    }
}

impl Gateway {
    pub fn configure(input: &Configure, previous: Option<&Self>) -> Result<Self> {
        let url = input.url.trim().trim_end_matches('/');
        tex_provider::validate_url(url)?;
        ensure!(
            url.len() <= 2048 && !url.contains(char::is_whitespace),
            "Invalid gateway URL"
        );
        ensure!(
            !input.key.trim().is_empty() && !input.key.trim().contains(char::is_control),
            "Enter a valid gateway API key"
        );
        ensure!(
            !input.models.is_empty()
                && input.models.len() <= 1000
                && input.models.iter().all(|m| !m.is_empty()
                    && !m.starts_with('-')
                    && m.len() <= 180
                    && !m.contains(char::is_whitespace)
                    && !m.contains(char::is_control)),
            "Enter one or more model IDs"
        );
        let id = match previous {
            Some(g) => {
                ensure!(
                    g.id == input.id && g.url == url && g.portkey == input.portkey,
                    "Add a separate connection to change the gateway destination"
                );
                g.id.clone()
            }
            None => {
                ensure!(input.id.is_empty(), "Gateway unavailable");
                Uuid::new_v4().to_string()
            }
        };
        Ok(Self {
            id,
            url: url.into(),
            portkey: input.portkey,
            models: input.models.clone(),
        })
    }

    pub fn provider(&self) -> Result<Provider> {
        Ok(Provider {
            base_url: self.url.clone(),
            portkey: self.portkey,
            api_key: secrets::load(&self.id)?,
        })
    }
}

pub async fn discover(mut input: Configure) -> Result<Vec<String>> {
    tex_provider::validate_url(input.url.trim())?;
    ensure!(!input.key.trim().is_empty(), "Enter your gateway key first");
    let provider = Provider {
        base_url: input.url.trim().into(),
        portkey: input.portkey,
        api_key: std::mem::take(&mut input.key),
    };
    provider.models().await
}
