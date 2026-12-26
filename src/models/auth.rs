use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize, Deserialize, Default)]
pub enum AuthKind {
    #[default]
    Inherit,
    None,
    Bearer,
}

impl AuthKind {
    pub fn as_str(&self) -> &'static str {
        match self {
            Self::Inherit => "Inherit from parent",
            Self::None => "No Auth",
            Self::Bearer => "Bearer Token",
        }
    }

    pub fn all() -> &'static [AuthKind] {
        &[Self::Inherit, Self::None, Self::Bearer]
    }
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize, Default)]
#[serde(tag = "type", rename_all = "snake_case")]
pub enum AuthConfig {
    #[default]
    Inherit,
    None,
    Bearer {
        #[serde(default)]
        token: String,
    },
}

impl AuthConfig {
    pub fn kind(&self) -> AuthKind {
        match self {
            Self::Inherit => AuthKind::Inherit,
            Self::None => AuthKind::None,
            Self::Bearer { .. } => AuthKind::Bearer,
        }
    }
}
