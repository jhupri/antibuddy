use std::collections::HashMap;
use std::fmt;
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use super::{
    AUTH_SCHEMA_VERSION, AUTH_WRITE_OPTIONS, MAX_AUTH_FILE_BYTES, SecretString,
    auth_dir_for_config_path, default_auth_schema_version, is_header_safe_ascii,
};
use crate::config::{CoreError, validate_custom_provider_id};
use crate::fs_safe::{self, FsError, SymlinkPolicy};
use crate::validation::{is_placeholder_api_key, is_printable_ascii_with_space};

pub const CUSTOM_AUTH_DIR_NAME: &str = "custom";
pub const CUSTOM_CREDENTIALS_SCHEMA_VERSION: u32 = AUTH_SCHEMA_VERSION;
pub const MAX_CUSTOM_API_KEY_BYTES: usize = 512;

/// Derives `<auth_dir>/custom/<id>.json` after validating `id` (`[a-z0-9-]`, 1..=32).
pub fn custom_auth_path(auth_dir: &Path, id: &str) -> Result<PathBuf, CoreError> {
    fs_safe::validate_path(auth_dir)?;
    validate_custom_provider_id(id)?;
    Ok(auth_dir
        .join(CUSTOM_AUTH_DIR_NAME)
        .join(format!("{id}.json")))
}

/// Validates and trims a custom provider API key.
pub fn validate_custom_api_key(raw: &str) -> Result<String, CoreError> {
    if !is_printable_ascii_with_space(raw.as_bytes()) {
        return Err(CoreError::InvalidAuthCredentials {
            reason:
                "custom provider api_key must contain only printable ASCII characters without control characters"
                    .to_string(),
        });
    }
    let trimmed = raw.trim_matches(' ');
    if trimmed.is_empty() || !is_header_safe_ascii(trimmed) {
        return Err(CoreError::InvalidAuthCredentials {
            reason:
                "custom provider api_key must be non-empty header-safe ASCII without internal spaces"
                    .to_string(),
        });
    }
    if trimmed.len() > MAX_CUSTOM_API_KEY_BYTES {
        return Err(CoreError::InvalidAuthCredentials {
            reason: format!(
                "custom provider api_key exceeds maximum length of {MAX_CUSTOM_API_KEY_BYTES} bytes"
            ),
        });
    }
    if is_placeholder_api_key(trimmed) {
        return Err(CoreError::InvalidAuthCredentials {
            reason:
                "custom provider api_key cannot be set to the internal proxy placeholder ('antibuddy-local')"
                    .to_string(),
        });
    }
    Ok(trimmed.to_string())
}

#[derive(Deserialize)]
struct RawCustomCredentials {
    #[serde(default = "default_auth_schema_version")]
    schema_version: u32,
    #[serde(default)]
    api_key: Option<String>,
}

/// Stored custom provider API credentials persisted in `<auth_dir>/custom/<id>.json`.
#[derive(Clone, PartialEq, Eq, Serialize, Deserialize)]
pub struct CustomCredentials {
    pub schema_version: u32,
    pub api_key: SecretString,
}

impl fmt::Debug for CustomCredentials {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("CustomCredentials")
            .field("schema_version", &self.schema_version)
            .field("api_key", &"[REDACTED]")
            .finish()
    }
}

impl CustomCredentials {
    pub fn new(api_key: SecretString) -> Self {
        Self {
            schema_version: CUSTOM_CREDENTIALS_SCHEMA_VERSION,
            api_key,
        }
    }

    pub fn parse(raw: &str) -> Result<Self, CoreError> {
        let clean = validate_custom_api_key(raw)?;
        Ok(Self::new(SecretString::new(clean)))
    }

    pub fn validate(&self) -> Result<(), CoreError> {
        if self.schema_version != CUSTOM_CREDENTIALS_SCHEMA_VERSION {
            return Err(CoreError::UnsupportedAuthSchemaVersion {
                found: self.schema_version,
                supported: CUSTOM_CREDENTIALS_SCHEMA_VERSION,
            });
        }
        let raw = self.api_key.expose();
        if !is_header_safe_ascii(raw) {
            return Err(CoreError::InvalidAuthCredentials {
                reason: "custom provider api_key must be non-empty header-safe ASCII".to_string(),
            });
        }
        validate_custom_api_key(raw)?;
        Ok(())
    }

    pub fn api_key_hint(&self) -> Option<String> {
        crate::redaction::api_key_hint(Some(self.api_key.expose()))
    }

    pub fn from_json_str(raw: &str, path: &Path) -> Result<Option<Self>, CoreError> {
        let version_probe: serde_json::Value =
            serde_json::from_str(raw).map_err(|err| CoreError::ParseAuth {
                path: path.to_path_buf(),
                line: err.line(),
                column: err.column(),
            })?;
        if let Some(found) = version_probe
            .get("schema_version")
            .and_then(serde_json::Value::as_u64)
            && found != u64::from(CUSTOM_CREDENTIALS_SCHEMA_VERSION)
        {
            return Err(CoreError::UnsupportedAuthSchemaVersion {
                found: u32::try_from(found).unwrap_or(u32::MAX),
                supported: CUSTOM_CREDENTIALS_SCHEMA_VERSION,
            });
        }

        let raw_creds: RawCustomCredentials =
            serde_json::from_str(raw).map_err(|err| CoreError::ParseAuth {
                path: path.to_path_buf(),
                line: err.line(),
                column: err.column(),
            })?;

        if raw_creds.schema_version != CUSTOM_CREDENTIALS_SCHEMA_VERSION {
            return Err(CoreError::UnsupportedAuthSchemaVersion {
                found: raw_creds.schema_version,
                supported: CUSTOM_CREDENTIALS_SCHEMA_VERSION,
            });
        }

        let Some(ref raw_key) = raw_creds.api_key else {
            return Ok(None);
        };
        if !is_printable_ascii_with_space(raw_key.as_bytes()) {
            return Err(CoreError::InvalidAuthCredentials {
                reason:
                    "custom provider api_key must contain only printable ASCII characters without control characters"
                        .to_string(),
            });
        }
        let trimmed = raw_key.trim_matches(' ');
        if trimmed.is_empty() || is_placeholder_api_key(trimmed) {
            return Ok(None);
        }
        let clean = validate_custom_api_key(trimmed)?;
        Ok(Some(Self::new(SecretString::new(clean))))
    }

    pub fn from_json_bytes(bytes: &[u8], path: &Path) -> Result<Option<Self>, CoreError> {
        let raw = std::str::from_utf8(bytes).map_err(|_| FsError::InvalidUtf8 {
            path: path.to_path_buf(),
        })?;
        Self::from_json_str(raw, path)
    }
}

/// Manages `<auth_dir>/custom/<id>.json` credential files with `0700` dir / `0600` file modes.
#[derive(Debug, Clone)]
pub struct CustomAuthStore {
    auth_dir: PathBuf,
}

impl CustomAuthStore {
    pub fn new(auth_dir: PathBuf) -> Result<Self, CoreError> {
        fs_safe::validate_path(&auth_dir)?;
        Ok(Self { auth_dir })
    }

    pub fn from_config_path(config_path: &Path) -> Result<Self, CoreError> {
        let auth_dir = auth_dir_for_config_path(config_path)?;
        Ok(Self { auth_dir })
    }

    pub fn auth_dir(&self) -> &Path {
        &self.auth_dir
    }

    pub fn custom_dir(&self) -> PathBuf {
        self.auth_dir.join(CUSTOM_AUTH_DIR_NAME)
    }

    pub fn path_for(&self, id: &str) -> Result<PathBuf, CoreError> {
        custom_auth_path(&self.auth_dir, id)
    }

    pub fn load(&self, id: &str) -> Result<Option<CustomCredentials>, CoreError> {
        let path = self.path_for(id)?;
        if fs_safe::inspect_existing_dir(&self.auth_dir)?.is_none() {
            return Ok(None);
        }
        if fs_safe::inspect_existing_dir(&self.custom_dir())?.is_none() {
            return Ok(None);
        }
        let Some((raw, _meta)) = fs_safe::read_regular_file_utf8_bounded(
            &path,
            MAX_AUTH_FILE_BYTES,
            SymlinkPolicy::Reject,
        )?
        else {
            return Ok(None);
        };
        CustomCredentials::from_json_str(&raw, &path)
    }

    pub fn load_all(&self, ids: &[&str]) -> Result<HashMap<String, CustomCredentials>, CoreError> {
        let mut out = HashMap::new();
        for id in ids {
            if let Some(creds) = self.load(id)? {
                out.insert((*id).to_string(), creds);
            }
        }
        Ok(out)
    }

    pub fn save(&self, id: &str, creds: &CustomCredentials) -> Result<(), CoreError> {
        creds.validate()?;
        let path = self.path_for(id)?;
        fs_safe::inspect_existing_dir(&self.auth_dir)?;
        fs_safe::inspect_existing_dir(&self.custom_dir())?;

        let mut payload =
            serde_json::to_string_pretty(creds).map_err(|err| CoreError::SerializeAuth {
                reason: err.to_string(),
            })?;
        payload.push('\n');

        fs_safe::write_atomic(&path, payload.as_bytes(), AUTH_WRITE_OPTIONS)?;
        Ok(())
    }

    pub fn clear(&self, id: &str) -> Result<(), CoreError> {
        let path = self.path_for(id)?;
        if fs_safe::inspect_existing_dir(&self.auth_dir)?.is_none() {
            return Ok(());
        }
        if fs_safe::inspect_existing_dir(&self.custom_dir())?.is_none() {
            return Ok(());
        }
        if fs_safe::inspect_regular_file_if_exists(&path, None)?.is_none() {
            return Ok(());
        }
        match fs::remove_file(&path) {
            Ok(()) => Ok(()),
            Err(err) if err.kind() == ErrorKind::NotFound => Ok(()),
            Err(source) => Err(CoreError::Io { path, source }),
        }
    }

    /// Lists all custom provider IDs that currently have a `<id>.json` file in `auth/custom/`.
    pub fn list_ids(&self) -> Result<Vec<String>, CoreError> {
        if fs_safe::inspect_existing_dir(&self.auth_dir)?.is_none() {
            return Ok(Vec::new());
        }
        let custom_dir = self.custom_dir();
        if fs_safe::inspect_existing_dir(&custom_dir)?.is_none() {
            return Ok(Vec::new());
        }
        let mut ids = Vec::new();
        let entries = fs::read_dir(&custom_dir).map_err(|source| CoreError::Io {
            path: custom_dir.clone(),
            source,
        })?;
        for entry in entries {
            let entry = entry.map_err(|source| CoreError::Io {
                path: custom_dir.clone(),
                source,
            })?;
            let name = entry.file_name();
            let Some(name_str) = name.to_str() else {
                continue;
            };
            if let Some(id) = name_str.strip_suffix(".json")
                && validate_custom_provider_id(id).is_ok()
            {
                ids.push(id.to_string());
            }
        }
        ids.sort();
        Ok(ids)
    }
}
