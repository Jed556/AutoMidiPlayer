use semver::Version;
use serde::{Deserialize, Serialize};
use serde_json::Value;

pub(super) const PROTOCOL: u32 = 1;
// Patch releases of the template are interchangeable on this protocol.
const MIN_TEMPLATE: Version = Version::new(0, 3, 0);

#[derive(Clone, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub(super) struct Versions {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub template_version: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub min_app_version: Option<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
#[serde(rename_all = "camelCase")]
pub enum Warning {
    OutdatedAddon,
    OutdatedApp,
}

pub(super) struct Compatibility {
    pub warning: Option<Warning>,
    pub accounts_supported: bool,
}

impl Versions {
    pub fn from_manifest(manifest: &Value) -> Self {
        let field = |key: &str| {
            manifest
                .get(key)
                .filter(|v| !v.is_null())
                .map(|v| v.as_str().unwrap_or_default().to_owned())
        };
        Self {
            template_version: field("templateVersion"),
            min_app_version: field("minAppVersion"),
        }
    }

    pub fn check(&self, protocol: u64, unsupported_auth: bool) -> Compatibility {
        let needs_app = Compatibility {
            warning: Some(Warning::OutdatedApp),
            accounts_supported: false,
        };
        if protocol > u64::from(PROTOCOL) || unsupported_auth {
            return needs_app;
        }
        if let Some(minimum) = self.min_app_version.as_deref() {
            let Ok(minimum) = Version::parse(minimum) else {
                return Compatibility {
                    warning: Some(Warning::OutdatedAddon),
                    accounts_supported: false,
                };
            };
            let app = Version::parse(env!("CARGO_PKG_VERSION")).expect("Cargo package version");
            if minimum.cmp_precedence(&app).is_gt() {
                return needs_app;
            }
        }
        let template = self
            .template_version
            .as_deref()
            .and_then(|v| Version::parse(v).ok());
        let current_protocol = protocol == u64::from(PROTOCOL);
        let old_template = template.is_none_or(|v| v.cmp_precedence(&MIN_TEMPLATE).is_lt());
        Compatibility {
            warning: (!current_protocol || old_template).then_some(Warning::OutdatedAddon),
            accounts_supported: current_protocol,
        }
    }
}
